//! Terminal timeline UI (Phase 2): merged multi-session frame list with
//! filtering, live tail, a detail pane and a help overlay. Color is redundant
//! with text markers (ERR/SLOW) so the UI stays readable under `NO_COLOR`
//! (DESIGN_LANGUAGE §4).

use std::io::stdout;
use std::time::Duration;

use base64::Engine as _;
use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::Print;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::stats::{LoadedSession, frame_tool_name};
use crate::store::{FrameRow, Result, Store, format_ts_us};

/// How often open stores are polled for newly committed frames.
const POLL: Duration = Duration::from_millis(250);
/// Maximum number of list lines rendered per draw (the rest is scrolled).
const WINDOW: usize = 500;

/// One timeline line for a frame: `HH:MM:SS.mmm -> tools/call echo 42ms 1.2kB`
pub fn format_frame_line(row: &FrameRow) -> String {
    let ts = format_ts_us(row.ts_us);
    let time = &ts[11..]; // HH:MM:SS.mmm
    let arrow = if row.direction == "c2s" { "->" } else { "<-" };
    let mut label = row.method.clone().unwrap_or_else(|| row.kind.clone());
    if row.method.as_deref() == Some("tools/call")
        && let Some(tool) = frame_tool_name(row)
    {
        label = format!("tools/call {tool}");
    }
    let latency = match row.latency_us {
        Some(us) => format!("{:.1}ms", us as f64 / 1000.0),
        None => "-".to_string(),
    };
    let marker = if row.is_error {
        " ERR"
    } else if row.latency_us.unwrap_or(0) > 1_000_000 {
        " SLOW"
    } else {
        ""
    };
    format!(
        "{time} {arrow} {label:<36} {latency:>9} {:>7}B{marker}",
        row.payload_bytes
    )
}

fn line_style(row: &FrameRow) -> Style {
    if row.is_error {
        Style::default().fg(Color::Red)
    } else if row.latency_us.unwrap_or(0) > 1_000_000 {
        Style::default().fg(Color::Yellow)
    } else if row.direction == "c2s" {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    }
}

/// A frame plus the index of the session it came from. Frame row ids are only
/// unique within one store file, so pairing must stay inside one `src`.
struct TuiFrame {
    row: FrameRow,
    src: usize,
}

/// An open store kept for polling new frames of one session.
struct Tail {
    store: Store,
    session_id: i64,
    uid: String,
    last_rowid: i64,
    ended: bool,
    dropped: i64,
}

impl Tail {
    /// Fetch frames committed since the last poll; refresh ended/dropped.
    fn poll(&mut self) -> Vec<FrameRow> {
        let mut out = self.load_new();
        if !self.ended
            && let Ok(Some(s)) = self.store.session_by_uid(&self.uid)
        {
            self.dropped = s.dropped_records;
            if s.ended_at_us.is_some() {
                self.ended = true;
                // The session may have committed its last batch between the
                // query above and the ended flag: drain once more.
                out.extend(self.load_new());
            }
        }
        out
    }

    fn load_new(&mut self) -> Vec<FrameRow> {
        let Ok(frames) = self
            .store
            .load_frames_after(self.session_id, self.last_rowid)
        else {
            return Vec::new();
        };
        if let Some(last) = frames.last() {
            self.last_rowid = last.rowid;
        }
        frames
    }
}

/// Run the interactive timeline over the given sessions (merged, time-ordered).
pub fn run(sessions: Vec<LoadedSession>) -> Result<()> {
    let mut rows: Vec<TuiFrame> = Vec::new();
    let mut tails: Vec<Option<Tail>> = Vec::new();
    for (src, s) in sessions.iter().enumerate() {
        for row in &s.frames {
            rows.push(TuiFrame {
                row: row.clone(),
                src,
            });
        }
        let last_rowid = s.frames.iter().map(|r| r.rowid).max().unwrap_or(0);
        // Re-open read-only to poll for new frames (D-023). A store that cannot
        // be reopened is still shown with the frames loaded at launch.
        tails.push(Store::open_existing(&s.path).ok().map(|store| Tail {
            store,
            session_id: s.session.id,
            uid: s.session.uid.clone(),
            last_rowid,
            ended: s.session.ended_at_us.is_some(),
            dropped: s.session.dropped_records,
        }));
    }
    rows.sort_by_key(|f| f.row.ts_us);
    let session_count = sessions.len();

    enable_raw_mode()?;
    let mut out = stdout();
    out.execute(EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;

    // The loop can fail (draw/read errors), so restore the terminal on both
    // the success and the error path before returning.
    let loop_result = event_loop(&mut terminal, rows, tails, session_count);
    let restore_result = restore_terminal(&mut terminal);
    loop_result.and(restore_result)
}

/// Indices into `rows` passing the text filter and the toggle filters.
fn visible_indices(
    rows: &[TuiFrame],
    filter: &str,
    errors_only: bool,
    tools_only: bool,
) -> Vec<usize> {
    let needle = filter.to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, f)| {
            (!errors_only || f.row.is_error)
                && (!tools_only || f.row.method.as_deref() == Some("tools/call"))
                && (needle.is_empty() || format_frame_line(&f.row).to_lowercase().contains(&needle))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The counterpart of a frame within its own session: for a response, the
/// request it answered (`request_id` holds the request's row id); for a
/// request, the first response that points back at it.
fn paired(rows: &[TuiFrame], frame_idx: usize) -> Option<usize> {
    let frame = &rows[frame_idx];
    if let Some(req_rowid) = frame.row.request_id {
        return rows
            .iter()
            .position(|r| r.src == frame.src && r.row.rowid == req_rowid);
    }
    rows.iter()
        .position(|r| r.src == frame.src && r.row.request_id == Some(frame.row.rowid))
}

/// Pretty-print a JSON payload; non-JSON raw lines are shown as-is.
fn pretty(raw: &str) -> String {
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| raw.to_string())
}

/// Full detail text for one frame: metadata, pretty payload, paired frame.
fn detail_text(rows: &[TuiFrame], idx: usize) -> String {
    let row = &rows[idx].row;
    let mut out = format!(
        "{} {} {}  [{}]  {}B\n",
        format_ts_us(row.ts_us),
        row.direction,
        row.method.clone().unwrap_or_else(|| row.kind.clone()),
        row.kind,
        row.payload_bytes
    );
    if let Some(lat) = row.latency_us {
        out.push_str(&format!("latency: {:.1}ms\n", lat as f64 / 1000.0));
    }
    if row.is_error {
        out.push_str("ERROR");
        if let Some(code) = row.error_code {
            out.push_str(&format!(" (code {code})"));
        }
        out.push('\n');
    }
    out.push_str(&pretty(&row.raw));
    if let Some(p) = paired(rows, idx) {
        let other = &rows[p].row;
        out.push_str(&format!(
            "\n--- paired: {} {} {} ---\n",
            format_ts_us(other.ts_us),
            other.direction,
            other.method.clone().unwrap_or_else(|| other.kind.clone())
        ));
        out.push_str(&pretty(&other.raw));
    }
    out
}

/// Keymap shown by the `?` overlay.
fn help_lines() -> Vec<Line<'static>> {
    [
        "j / k, Up / Down    move selection",
        "g / G               top / bottom (G re-follows the tail)",
        "PgUp / PgDn         jump 20 lines",
        "Enter               toggle detail pane",
        "/                   filter text (Esc clears)",
        "e / t               toggle errors-only / tools-call-only",
        "y                   copy selected frame (OSC 52)",
        "?                   this help",
        "q                   quit",
    ]
    .iter()
    .map(|l| Line::from(Span::raw(*l)))
    .collect()
}

/// Draw/input loop; returns when the user quits or on a terminal error.
fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    mut rows: Vec<TuiFrame>,
    mut tails: Vec<Option<Tail>>,
    session_count: usize,
) -> Result<()> {
    let mut selected: usize = 0;
    let mut filter = String::new();
    let mut filtering = false;
    let mut detail = false;
    let mut help = false;
    let mut errors_only = false;
    let mut tools_only = false;
    let mut follow = true;
    let mut quit = false;

    while !quit {
        // Live tail: poll open stores for newly committed frames.
        let mut added = false;
        for (src, slot) in tails.iter_mut().enumerate() {
            if let Some(tail) = slot {
                for row in tail.poll() {
                    rows.push(TuiFrame { row, src });
                    added = true;
                }
            }
        }
        if added {
            rows.sort_by_key(|f| f.row.ts_us);
        }

        let vis = visible_indices(&rows, &filter, errors_only, tools_only);
        if vis.is_empty() {
            selected = 0;
        } else {
            if follow && added {
                selected = vis.len() - 1;
            }
            if selected >= vis.len() {
                selected = vis.len() - 1;
            }
        }

        let live_count = tails.iter().flatten().filter(|t| !t.ended).count();
        let dropped: i64 = tails.iter().flatten().map(|t| t.dropped).sum();

        terminal.draw(|frame| {
            let mut constraints = vec![
                Constraint::Length(1),
                Constraint::Min(0),
                Constraint::Length(1),
            ];
            if detail {
                constraints.insert(2, Constraint::Percentage(40));
            }
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints(constraints)
                .split(frame.area());

            let mut flags = String::new();
            if !filter.is_empty() {
                flags.push_str(&format!("  filter: {filter}"));
            }
            if errors_only {
                flags.push_str("  [errors]");
            }
            if tools_only {
                flags.push_str("  [tools]");
            }
            let header = Paragraph::new(format!(
                "mcpflight tui - {session_count} session(s), {live_count} live, {} frame(s), {dropped} dropped{flags}",
                vis.len(),
            ));
            frame.render_widget(header, chunks[0]);

            let start = {
                let half = WINDOW / 2;
                selected
                    .saturating_sub(half)
                    .min(vis.len().saturating_sub(WINDOW))
            };
            let items: Vec<ListItem> = vis
                .iter()
                .skip(start)
                .take(WINDOW)
                .enumerate()
                .map(|(offset, &idx)| {
                    let row = &rows[idx].row;
                    let style = line_style(row);
                    let item = ListItem::new(Line::from(Span::styled(format_frame_line(row), style)));
                    if start + offset == selected {
                        item.style(Style::default().add_modifier(Modifier::REVERSED))
                    } else {
                        item
                    }
                })
                .collect();
            let list = List::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("timeline (j/k move · / filter · e errors · t tools · Enter detail · y copy · ? help · q quit)"),
            );
            let mut state = ListState::default();
            frame.render_stateful_widget(list, chunks[1], &mut state);

            if detail {
                let text = if let Some(&idx) = vis.get(selected) {
                    detail_text(&rows, idx)
                } else {
                    "no frame selected".to_string()
                };
                let pane = Paragraph::new(text)
                    .block(Block::default().borders(Borders::ALL).title(
                        "detail (Enter closes) - paired request/response shown when found",
                    ))
                    .wrap(Wrap { trim: false });
                frame.render_widget(pane, chunks[2]);
            }

            let footer = Paragraph::new(
                "red=error · yellow=slow (>1s) · cyan=client→server · markers ERR/SLOW are text, color is redundant",
            );
            frame.render_widget(footer, *chunks.last().unwrap_or(&chunks[0]));

            if help {
                let area = centered(frame.area(), 60, 50);
                frame.render_widget(Clear, area);
                let popup = Paragraph::new(help_lines())
                    .block(Block::default().borders(Borders::ALL).title("help (? closes)"))
                    .wrap(Wrap { trim: false });
                frame.render_widget(popup, area);
            }
        })?;

        // Input: block up to POLL; without an event we loop straight back to
        // the tail above, which is what makes the view live.
        if !event::poll(POLL)? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            // Ctrl-C arrives as a key event in raw mode; quit even while
            // filtering (the filter would otherwise swallow it as 'c').
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => quit = true,
            KeyCode::Char('q') if !filtering => quit = true,
            KeyCode::Char('?') if !filtering => help = !help,
            KeyCode::Char('j') | KeyCode::Down if !filtering => {
                selected = selected.saturating_add(1);
                follow = false;
            }
            KeyCode::Char('k') | KeyCode::Up if !filtering => {
                selected = selected.saturating_sub(1);
                follow = false;
            }
            KeyCode::PageDown if !filtering => {
                selected = selected.saturating_add(20);
                follow = false;
            }
            KeyCode::PageUp if !filtering => {
                selected = selected.saturating_sub(20);
                follow = false;
            }
            KeyCode::Char('g') if !filtering => selected = 0,
            KeyCode::Char('G') if !filtering => {
                selected = vis.len().saturating_sub(1);
                follow = true;
            }
            KeyCode::Char('e') if !filtering => errors_only = !errors_only,
            KeyCode::Char('t') if !filtering => tools_only = !tools_only,
            KeyCode::Enter if !filtering => detail = !detail,
            KeyCode::Char('y') if !filtering => {
                if let Some(&idx) = vis.get(selected) {
                    // OSC 52: clipboard write understood by modern terminals,
                    // and it also works over SSH - no platform glue needed.
                    let encoded = base64::engine::general_purpose::STANDARD
                        .encode(rows[idx].row.raw.as_bytes());
                    terminal
                        .backend_mut()
                        .execute(Print(format!("\x1b]52;c;{encoded}\x07")))?;
                }
            }
            KeyCode::Char('/') => filtering = true,
            KeyCode::Esc => {
                if filtering {
                    filtering = false;
                    filter.clear();
                } else if help {
                    help = false;
                } else if detail {
                    detail = false;
                }
            }
            KeyCode::Backspace if filtering => {
                filter.pop();
            }
            KeyCode::Char(c) if filtering => filter.push(c),
            _ => {}
        }
    }
    Ok(())
}

/// A rectangle `pct_w` x `pct_h` percent of `area`, centered.
fn centered(area: Rect, pct_w: u16, pct_h: u16) -> Rect {
    let w = area.width * pct_w / 100;
    let h = area.height * pct_h / 100;
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

/// Undo raw mode, the alternate screen and the hidden cursor, attempting
/// every step even if an earlier one fails.
fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>) -> Result<()> {
    let mut first_err: Option<Box<dyn std::error::Error>> = None;
    if let Err(e) = disable_raw_mode() {
        first_err = Some(e.into());
    }
    if let Err(e) = terminal.backend_mut().execute(LeaveAlternateScreen)
        && first_err.is_none()
    {
        first_err = Some(e.into());
    }
    if let Err(e) = terminal.show_cursor()
        && first_err.is_none()
    {
        first_err = Some(e.into());
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        kind: &str,
        method: Option<&str>,
        latency: Option<i64>,
        err: bool,
        raw: &str,
    ) -> FrameRow {
        FrameRow {
            rowid: 1,
            session_id: 1,
            seq: 0,
            ts_us: 1_797_206_400_123_000,
            direction: if kind == "request" {
                "c2s".into()
            } else {
                "s2c".into()
            },
            kind: kind.into(),
            method: method.map(str::to_string),
            rpc_id: Some("1".into()),
            request_id: None,
            latency_us: latency,
            result_type: None,
            is_error: err,
            error_code: None,
            payload_bytes: raw.len() as i64,
            raw: raw.into(),
        }
    }

    fn tf(r: FrameRow, src: usize) -> TuiFrame {
        TuiFrame { row: r, src }
    }

    #[test]
    fn line_format_includes_time_tool_latency_and_markers() {
        let r = row(
            "request",
            Some("tools/call"),
            None,
            false,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo","arguments":{}}}"#,
        );
        let line = format_frame_line(&r);
        assert!(line.starts_with("00:00:00.123"), "got: {line}");
        assert!(line.contains("->"));
        assert!(line.contains("tools/call echo"));

        let slow = row("response", None, Some(2_500_000), false, "{}");
        assert!(format_frame_line(&slow).contains("SLOW"));
        assert!(format_frame_line(&slow).contains("2500.0ms"));

        let err = row("response", None, Some(10), true, "{}");
        assert!(format_frame_line(&err).contains("ERR"));
    }

    #[test]
    fn visible_indices_applies_text_and_toggle_filters() {
        let mut err = row("response", None, Some(5), true, r#"{"error":"boom"}"#);
        err.rowid = 3;
        let rows = vec![
            tf(row("request", Some("tools/call"), None, false, "{}"), 0),
            tf(row("request", Some("tools/list"), None, false, "{}"), 0),
            tf(err, 0),
        ];
        assert_eq!(visible_indices(&rows, "", false, false), vec![0, 1, 2]);
        assert_eq!(visible_indices(&rows, "", true, false), vec![2]);
        assert_eq!(visible_indices(&rows, "", false, true), vec![0]);
        assert_eq!(visible_indices(&rows, "tools/list", false, false), vec![1]);
        assert_eq!(visible_indices(&rows, "ERR", false, false), vec![2]);
    }

    #[test]
    fn paired_finds_request_and_response_within_one_session() {
        let mut req = row("request", Some("tools/call"), None, false, r#"{"id":7}"#);
        req.rowid = 7;
        let mut resp = row("response", None, Some(100), false, r#"{"id":7}"#);
        resp.rowid = 9;
        resp.request_id = Some(7);
        // Same row ids in a different session must not pair across stores.
        let mut other = row("request", Some("tools/call"), None, false, r#"{"id":7}"#);
        other.rowid = 7;
        let rows = vec![tf(req, 0), tf(resp, 0), tf(other, 1)];
        assert_eq!(paired(&rows, 1), Some(0)); // response -> its request
        assert_eq!(paired(&rows, 0), Some(1)); // request -> its response
    }

    #[test]
    fn detail_text_pretty_prints_and_includes_the_pair() {
        let mut req = row(
            "request",
            Some("tools/call"),
            None,
            false,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"echo"}}"#,
        );
        req.rowid = 5;
        let mut resp = row(
            "response",
            None,
            Some(1500),
            false,
            r#"{"jsonrpc":"2.0","id":5,"result":{"content":[]}}"#,
        );
        resp.rowid = 6;
        resp.request_id = Some(5);
        let rows = vec![tf(req, 0), tf(resp, 0)];
        let text = detail_text(&rows, 1);
        assert!(text.contains("latency: 1.5ms"), "got: {text}");
        assert!(
            text.contains("\"method\": \"tools/call\""),
            "pretty JSON expected"
        );
        assert!(text.contains("--- paired:"), "pair section expected");
        assert!(text.contains("\"name\": \"echo\""));
    }

    #[test]
    fn centered_popup_stays_inside_the_area() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 40,
        };
        let popup = centered(area, 60, 50);
        assert_eq!(popup.width, 60);
        assert_eq!(popup.height, 20);
        assert_eq!(popup.x, 20);
        assert_eq!(popup.y, 10);
    }
}
