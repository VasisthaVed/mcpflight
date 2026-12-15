//! Terminal timeline UI (Phase 2): merged multi-session frame list with
//! filtering. Color is redundant with text markers (ERR/SLOW) so the UI
//! stays readable under `NO_COLOR` (DESIGN_LANGUAGE §4).

use std::io::stdout;

use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph};

use crate::stats::{LoadedSession, frame_tool_name};
use crate::store::{FrameRow, Result, format_ts_us};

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

/// Run the interactive timeline over the given sessions (merged, time-ordered).
pub fn run(sessions: Vec<LoadedSession>) -> Result<()> {
    let mut rows: Vec<FrameRow> = sessions.iter().flat_map(|s| s.frames.clone()).collect();
    rows.sort_by_key(|r| r.ts_us);
    let session_count = sessions.len();
    let dropped_records: i64 = sessions.iter().map(|s| s.session.dropped_records).sum();

    enable_raw_mode()?;
    let mut out = stdout();
    out.execute(EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;

    // The loop can fail (draw/read errors), so restore the terminal on both
    // the success and the error path before returning.
    let loop_result = event_loop(&mut terminal, rows, session_count, dropped_records);
    let restore_result = restore_terminal(&mut terminal);
    loop_result.and(restore_result)
}

/// Draw/input loop; returns when the user quits or on a terminal error.
fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    rows: Vec<FrameRow>,
    session_count: usize,
    dropped_records: i64,
) -> Result<()> {
    let mut scroll: usize = 0;
    let mut filter = String::new();
    let mut filtering = false;
    let mut quit = false;

    while !quit {
        let filtered: Vec<&FrameRow> = rows
            .iter()
            .filter(|r| {
                filter.is_empty()
                    || format_frame_line(r)
                        .to_lowercase()
                        .contains(&filter.to_lowercase())
            })
            .collect();

        terminal.draw(|frame| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(1),
                    Constraint::Min(0),
                    Constraint::Length(1),
                ])
                .split(frame.area());

            let header = Paragraph::new(format!(
                "mcpflight tui — {session_count} session(s), {} frame(s), {dropped_records} dropped{}",
                filtered.len(),
                if filter.is_empty() {
                    String::new()
                } else {
                    format!("  filter: {filter}")
                }
            ));
            frame.render_widget(header, chunks[0]);

            let items: Vec<ListItem> = filtered
                .iter()
                .skip(scroll)
                .take(500)
                .map(|r| {
                    ListItem::new(Line::from(Span::styled(
                        format_frame_line(r),
                        line_style(r),
                    )))
                })
                .collect();
            let list = List::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("timeline (↑/↓ or j/k scroll · / filter · g/G top/bottom · q quit)"),
            );
            let mut state = ListState::default();
            frame.render_stateful_widget(list, chunks[1], &mut state);

            let footer = Paragraph::new(
                "red=error · yellow=slow (>1s) · cyan=client→server · markers ERR/SLOW are text, color is redundant"
                    .to_string(),
            );
            frame.render_widget(footer, chunks[2]);
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                // Ctrl-C arrives as a key event in raw mode; quit even while
                // filtering (the filter would otherwise swallow it as 'c').
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => quit = true,
                KeyCode::Char('q') if !filtering => quit = true,
                KeyCode::Char('j') if !filtering => scroll = scroll.saturating_add(1),
                KeyCode::Char('k') if !filtering => scroll = scroll.saturating_sub(1),
                KeyCode::Char('g') if !filtering => scroll = 0,
                KeyCode::Char('G') if !filtering => scroll = rows.len(),
                KeyCode::Down => scroll = scroll.saturating_add(1),
                KeyCode::Up => scroll = scroll.saturating_sub(1),
                KeyCode::Char('/') => filtering = true,
                KeyCode::Esc => {
                    filtering = false;
                    filter.clear();
                    scroll = 0;
                }
                KeyCode::Backspace if filtering => {
                    filter.pop();
                }
                KeyCode::Char(c) if filtering => filter.push(c),
                _ => {}
            }
            let max_scroll = filtered.len().saturating_sub(1);
            if scroll > max_scroll {
                scroll = max_scroll;
            }
        }
    }
    Ok(())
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
    use crate::store::FrameRow;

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
}
