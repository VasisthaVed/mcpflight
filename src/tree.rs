//! Process-tree termination for wrapped servers (F-08).
//!
//! `Child::kill` signals the direct child only; a server that spawns helpers
//! (node workers, shell wrappers, tool subprocesses) would leave them running
//! after `wrap` exits. This module owns the tree for the whole wrap lifetime:
//!
//! - **Windows**: an anonymous Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
//!   The child is assigned right after spawn; `terminate` calls
//!   `TerminateJobObject`. Keeping the job handle alive until wrap returns means
//!   closing it also reaps anything the server left behind.
//! - **Unix**: the child starts in its own process group (`process_group(0)`);
//!   `terminate` sends `SIGKILL` to the whole group (`-pid`).
//! - **Other platforms**: falls back to `Child::kill`.
//!
//! Assignment happens after `CreateProcess` returns, so a grandchild forked in
//! that tiny window is not captured (the same caveat `tokio-process-tools`
//! documents). The window is a few instructions wide; see D-025.

use std::process::{Child, Command, ExitStatus};

/// Handle to a spawned child's process tree.
///
/// Held for the lifetime of the wrapped server. On Windows, dropping it closes
/// the Job Object, which kills any remaining members; on Unix, dropping it does
/// nothing (the process group is only signalled by [`ProcessTree::terminate`]).
pub struct ProcessTree(imp::Tree);

impl ProcessTree {
    /// Spawn `command` and start tracking its whole process tree.
    ///
    /// Unix callers get a child in a fresh process group; Windows callers get a
    /// child assigned to a kill-on-close Job Object.
    pub fn spawn(command: &mut Command) -> std::io::Result<(Child, ProcessTree)> {
        let (child, tree) = imp::spawn(command)?;
        Ok((child, ProcessTree(tree)))
    }

    /// Kill every process in the tree and reap the direct child.
    ///
    /// Returns the direct child's exit status. If the platform-specific
    /// mechanism failed, the direct child is killed instead, so this never
    /// returns while the child could still be running.
    pub fn terminate(&self, child: &mut Child) -> std::io::Result<ExitStatus> {
        imp::terminate(&self.0, child)
    }
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::{Child, Command, ExitStatus};
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    /// Owned Job Object handle: closing the last handle kills what is left.
    struct Job(HANDLE);

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a live job handle owned by this value.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Tree {
        job: Option<Job>,
    }

    pub fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {
        // The job exists (and is limited) before the child does; only the
        // assignment must wait for CreateProcess to return.
        let job = create_job();
        let child = command.spawn()?;
        let job = match job {
            Some(job) => {
                // SAFETY: `job.0` is a live job handle and the process handle
                // comes from the live child.
                let assigned =
                    unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) };
                if assigned != 0 { Some(job) } else { None }
            }
            None => None,
        };
        Ok((child, Tree { job }))
    }

    fn create_job() -> Option<Job> {
        // SAFETY: null attributes/name ask for an anonymous, non-inheritable
        // job object.
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let job = Job(handle);

        // SAFETY: the Win32 limit struct is plain old data and all-zero is a
        // valid starting value.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` outlives the call and its size matches the class.
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                ptr::addr_of!(info).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        };
        if ok == 0 { None } else { Some(job) }
    }

    pub fn terminate(tree: &Tree, child: &mut Child) -> io::Result<ExitStatus> {
        match &tree.job {
            Some(job) => {
                // SAFETY: `job.0` is a live job handle; exit code 1 marks a kill.
                if unsafe { TerminateJobObject(job.0, 1) } == 0 {
                    let _ = child.kill();
                }
            }
            None => {
                let _ = child.kill();
            }
        }
        child.wait()
    }
}

#[cfg(unix)]
mod imp {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, ExitStatus};

    /// Marker: on Unix the child's process group *is* the tree.
    pub struct Tree;

    pub fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {
        // New group whose id equals the child's pid, so one signal later
        // reaches the child and everything it forks.
        command.process_group(0);
        Ok((command.spawn()?, Tree))
    }

    pub fn terminate(_tree: &Tree, child: &mut Child) -> io::Result<ExitStatus> {
        let pid = child.id() as i32;
        // SAFETY: plain libc call; `-pid` addresses only the child's group.
        let killed = unsafe { libc::kill(-pid, libc::SIGKILL) };
        if killed != 0 {
            let _ = child.kill();
        }
        child.wait()
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    use std::io;
    use std::process::{Child, Command, ExitStatus};

    pub struct Tree;

    pub fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {
        Ok((command.spawn()?, Tree))
    }

    pub fn terminate(_tree: &Tree, child: &mut Child) -> io::Result<ExitStatus> {
        let _ = child.kill();
        child.wait()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    #[cfg(any(windows, unix))]
    use std::time::{Duration, Instant};

    /// The tree mechanism is created for a simple child and `terminate`
    /// returns an exit status.
    #[test]
    fn terminate_simple_child_returns_exit_status() {
        #[cfg(windows)]
        let mut command = {
            let mut c = Command::new("cmd");
            c.args(["/c", "ping", "-n", "30", "127.0.0.1"]);
            c
        };
        #[cfg(unix)]
        let mut command = {
            let mut c = Command::new("sleep");
            c.arg("30");
            c
        };
        #[cfg(not(any(windows, unix)))]
        let mut command = {
            let mut c = Command::new("echo");
            c.arg("hi");
            c
        };
        command.stdout(Stdio::null()).stderr(Stdio::null());

        let (mut child, tree) = ProcessTree::spawn(&mut command).expect("spawn child");
        let status = tree.terminate(&mut child).expect("terminate child");
        #[cfg(any(windows, unix))]
        assert!(
            !status.success(),
            "a killed child must not exit successfully: {status}"
        );
        #[cfg(not(any(windows, unix)))]
        let _ = status;
    }

    /// A direct child spawns a grandchild, reports its pid, and sleeps. Killing
    /// the tree must take the grandchild down too.
    #[test]
    #[cfg(any(windows, unix))]
    fn terminate_kills_the_whole_process_tree() {
        let dir = std::env::temp_dir().join(format!("mcpflight-tree-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pidfile = dir.join("grandchild.pid");
        let _ = std::fs::remove_file(&pidfile);

        let mut command = spawn_tree_command(&pidfile);
        command.stdout(Stdio::null()).stderr(Stdio::null());

        // Hosts under memory/desktop-heap pressure can refuse the spawn with
        // ERROR_NO_SYSTEM_RESOURCES (232). Retry briefly, then skip: this test
        // is about tree termination, not about how loaded the box is.
        let mut attempts = 0;
        let spawned = loop {
            attempts += 1;
            match ProcessTree::spawn(&mut command) {
                Ok(pair) => break Some(pair),
                Err(e) if e.raw_os_error() == Some(232) && attempts < 3 => {
                    std::thread::sleep(Duration::from_millis(500));
                }
                Err(e) if e.raw_os_error() == Some(232) => {
                    eprintln!(
                        "skipping terminate_kills_the_whole_process_tree: \
                         host refused to spawn the test tree ({e})"
                    );
                    break None;
                }
                Err(e) => panic!("spawn tree: {e}"),
            }
        };
        let Some((mut child, tree)) = spawned else {
            let _ = std::fs::remove_dir(&dir);
            return;
        };

        let Some(pid) = wait_for_pidfile(&pidfile, &mut child) else {
            let _ = std::fs::remove_file(&pidfile);
            let _ = std::fs::remove_dir(&dir);
            return;
        };
        assert!(
            pid_running(pid),
            "grandchild {pid} must be alive before terminate"
        );

        let status = tree.terminate(&mut child).expect("terminate tree");
        assert!(
            !status.success(),
            "killed child must not exit successfully: {status}"
        );

        assert!(
            wait_pid_gone(pid, Duration::from_secs(5)),
            "grandchild {pid} survived the tree kill"
        );

        let _ = std::fs::remove_file(&pidfile);
        let _ = std::fs::remove_dir(&dir);
    }

    #[cfg(windows)]
    fn spawn_tree_command(pidfile: &std::path::Path) -> Command {
        // PowerShell's single-quoted string escapes a quote by doubling it.
        let pidfile = pidfile.display().to_string().replace('\'', "''");
        // One powershell (the direct child) starts a lightweight native
        // grandchild: nested powershells can exhaust host resources.
        let script = format!(
            "$p = Start-Process ping -ArgumentList '-n','30','127.0.0.1' -WindowStyle Hidden -PassThru; \
             $p.Id | Out-File -Encoding ascii '{pidfile}'; Start-Sleep 30"
        );
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", &script]);
        c
    }

    #[cfg(unix)]
    fn spawn_tree_command(pidfile: &std::path::Path) -> Command {
        let pidfile = pidfile.display().to_string().replace('\'', "'\\''");
        let mut c = Command::new("sh");
        c.args(["-c", &format!("sleep 30 & echo $! > '{pidfile}'; sleep 30")]);
        c
    }

    /// Wait for the pid file, bounded. Returns `None` (skip) when the direct
    /// child died before writing it: under host resource pressure that is an
    /// environment failure, not a tree-kill failure.
    #[cfg(any(windows, unix))]
    fn wait_for_pidfile(path: &std::path::Path, child: &mut Child) -> Option<u32> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(text) = std::fs::read_to_string(path)
                && let Ok(pid) = text.trim().parse::<u32>()
            {
                return Some(pid);
            }
            if let Some(status) = child.try_wait().expect("try_wait tree child") {
                eprintln!(
                    "skipping terminate_kills_the_whole_process_tree: \
                     tree child exited before reporting the grandchild pid ({status})"
                );
                return None;
            }
            assert!(
                Instant::now() < deadline,
                "grandchild pid file was never written"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[cfg(windows)]
    fn pid_running(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        const STILL_ACTIVE: u32 = 259;
        // SAFETY: query-only handle; `code` is a valid out pointer. A
        // terminated process can linger in the job, so check its exit code
        // rather than mere existence.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(handle, &mut code);
            CloseHandle(handle);
            ok != 0 && code == STILL_ACTIVE
        }
    }

    #[cfg(unix)]
    fn pid_running(pid: u32) -> bool {
        // SAFETY: plain libc call; signal 0 only checks for existence.
        if unsafe { libc::kill(pid as i32, 0) } != 0 {
            return false;
        }
        // A zombie still answers signal 0; treat it as gone.
        #[cfg(target_os = "linux")]
        if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            && let Some(state) = stat
                .rsplit(')')
                .next()
                .and_then(|rest| rest.split_whitespace().next())
        {
            return state != "Z";
        }
        true
    }

    #[cfg(any(windows, unix))]
    fn wait_pid_gone(pid: u32, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if !pid_running(pid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        !pid_running(pid)
    }
}
