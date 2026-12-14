use crate::{
    Adb, Config,
    actions::{Action, execute},
    ui::{KEYS, Model, NAV, size},
};
use anyhow::Result;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode as K, KeyEventKind, KeyModifiers, MouseEventKind,
    },
    execute,
    terminal::*,
};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Wrap},
};
use std::{io, time::Duration};
use unicode_width::UnicodeWidthStr;

struct Screen;
impl Screen {
    fn enter() -> Result<Self> {
        enable_raw_mode()?;
        let guard = Self;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste
        )?;
        Ok(guard)
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen,
            crossterm::cursor::Show
        );
    }
}
fn clip(s: &str, n: usize) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if out.width() + unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) > n {
            break;
        }
        out.push(c);
    }
    out
}
fn draw(f: &mut Frame, m: &Model, mono: bool) {
    let area = f.area();
    let [header, body, status, keys] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(2),
        Constraint::Length(1),
    ])
    .areas(area);
    let muted = mono || m.cfg.theme == "terminal";
    let light = m.cfg.theme == "light";
    let base = if muted {
        Style::default()
    } else if light {
        Style::default().bg(Color::White).fg(Color::Black)
    } else {
        Style::default()
            .bg(Color::Rgb(24, 21, 27))
            .fg(Color::Rgb(249, 242, 244))
    };
    let accent = if muted {
        base.bold()
    } else {
        base.fg(if light {
            Color::Rgb(162, 23, 45)
        } else {
            Color::Rgb(255, 116, 121)
        })
        .bold()
    };
    let panel = if muted {
        base
    } else if light {
        base.bg(Color::Rgb(249, 241, 243))
    } else {
        base.bg(Color::Rgb(36, 29, 37))
    };
    let selected = if muted {
        accent.reversed()
    } else {
        base.bg(Color::Rgb(104, 34, 50)).fg(Color::White).bold()
    };
    let badge = if muted {
        accent
    } else {
        base.bg(Color::Rgb(190, 32, 56)).fg(Color::White).bold()
    };
    f.render_widget(Block::default().style(base), area);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("  ORBIT  ", badge),
            Span::styled(
                format!(
                    "   {}   ",
                    if m.picker { "Choose device" } else { &m.label }
                ),
                panel.bold(),
            ),
            Span::styled("Ctrl+K", accent),
            Span::styled(" Command", panel),
        ]))
        .style(panel),
        header,
    );
    if m.help || !m.report.is_empty() {
        let s = if m.help { KEYS } else { &m.report };
        f.render_widget(
            Paragraph::new(s)
                .wrap(Wrap { trim: false })
                .scroll((m.offset as u16, 0)),
            body,
        );
    } else if m.picker {
        let rows: Vec<Line> = m
            .devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                Line::styled(
                    format!(" {} {}", if i == m.cursor { ">" } else { " " }, d.label()),
                    if i == m.cursor { selected } else { base },
                )
            })
            .collect();
        if rows.is_empty() {
            f.render_widget(Paragraph::new("  No devices found. Connect a phone and press r to refresh.\n  Enable USB debugging and approve this computer on the phone.").wrap(Wrap { trim: false }), body);
        } else {
            f.render_widget(
                Paragraph::new(rows).scroll((
                    m.cursor
                        .saturating_sub(body.height.saturating_sub(1) as usize)
                        as u16,
                    0,
                )),
                body,
            );
        }
    } else {
        let dual = body.width >= 110;
        let [nav, panels] = Layout::horizontal([
            Constraint::Length(if dual { 16 } else { 0 }),
            Constraint::Min(1),
        ])
        .areas(body);
        if dual {
            f.render_widget(
                Paragraph::new(
                    NAV.iter()
                        .enumerate()
                        .map(|(i, s)| {
                            Line::styled(
                                format!(" {} {s:<12}", (i + 1) % 10),
                                if i == m.page { selected } else { panel },
                            )
                        })
                        .collect::<Vec<_>>(),
                ),
                nav,
            );
        }
        let parts = Layout::horizontal([Constraint::Percentage(50); 2]).split(panels);
        for (i, p) in m.panes.iter().enumerate() {
            if !dual && i != m.side {
                continue;
            }
            let rect = if dual { parts[i] } else { panels };
            let width = rect.width.saturating_sub(2) as usize;
            let height = rect.height.saturating_sub(3) as usize;
            let columns = format!("  Name{:>w$}", "Size", w = width.saturating_sub(6));
            let mut rows = vec![
                Line::styled(
                    format!(
                        "{} {}  {} marked",
                        if i == m.side { ">" } else { " " },
                        ["COMPUTER", "ANDROID"][i],
                        p.selected.len()
                    ),
                    if i == m.side { badge } else { panel.bold() },
                ),
                Line::styled(p.dir.as_str(), if i == m.side { accent } else { base }),
                Line::styled(columns, panel.bold()),
            ];
            for (j, e) in p
                .visible()
                .into_iter()
                .enumerate()
                .skip(p.index.saturating_sub(height.saturating_sub(1)))
                .take(height)
            {
                let n = size(e.size);
                let focused = j == p.index && i == m.side;
                let s = clip(&p.row(focused, e), width.saturating_sub(n.len() + 1));
                let pad = width.saturating_sub(s.width() + n.len());
                rows.push(Line::styled(
                    format!("{s}{}{n}", " ".repeat(pad)),
                    if focused {
                        selected
                    } else if e.dir || p.selected.contains(&e.name) {
                        accent
                    } else {
                        base
                    },
                ));
            }
            f.render_widget(Paragraph::new(rows), rect);
        }
    }
    let s = if m.prompt.is_empty() {
        m.status()
    } else {
        format!(
            "{} > {}_",
            m.prompt,
            if m.prompt == "Pairing code" {
                "******"
            } else {
                &m.input
            }
        )
    };
    f.render_widget(
        Paragraph::new(s)
            .wrap(Wrap { trim: false })
            .style(if m.error && !muted {
                base.fg(if light {
                    Color::Red
                } else {
                    Color::Rgb(255, 194, 129)
                })
            } else {
                accent
            }),
        status,
    );
    f.render_widget(
        Paragraph::new(Line::from(
            if !m.prompt.is_empty() {
                vec![("Enter", "Submit"), ("Esc", "Cancel")]
            } else if m.busy() || m.sampling.is_some() {
                vec![("x", "Stop"), ("q", "Quit")]
            } else if m.help || !m.report.is_empty() {
                vec![("j/k", "Scroll"), ("Esc", "Back"), ("q", "Quit")]
            } else if m.picker {
                vec![
                    ("Enter", "Select"),
                    ("r", "Refresh"),
                    ("Ctrl+K", "Command"),
                    ("?", "Keys"),
                    ("q", "Quit"),
                ]
            } else {
                vec![
                    ("Tab", "Switch"),
                    ("F5", "Copy"),
                    ("/", "Filter"),
                    ("?", "Keys"),
                    ("Esc", "Back"),
                    ("d", "Devices"),
                    ("q", "Quit"),
                ]
            }
            .into_iter()
            .flat_map(|(key, label)| {
                [
                    Span::styled(format!(" {key} "), selected),
                    Span::styled(format!(" {label} "), panel),
                ]
            })
            .collect::<Vec<_>>(),
        ))
        .style(panel),
        keys,
    );
}
fn step(m: &mut Model, delta: isize) {
    if !m.report.is_empty() || m.help {
        m.offset = m.offset.saturating_add_signed(delta);
        return;
    }
    if m.picker {
        m.cursor = m
            .cursor
            .saturating_add_signed(delta)
            .min(m.devices.len().saturating_sub(1));
        return;
    }
    let p = &mut m.panes[m.side];
    p.index = p
        .index
        .saturating_add_signed(delta)
        .min(p.visible().len().saturating_sub(1));
}
pub fn run(a: Adb, c: Config, mono: bool) -> Result<()> {
    let mut m = Model::new(a, c);
    let mut screen = Screen::enter()?;
    let mut t = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    loop {
        m.tick();
        t.draw(|f| draw(f, &m, mono))?;
        if (m.busy() || m.sampling.is_some()) && !event::poll(Duration::from_millis(100))? {
            continue;
        }
        match event::read()? {
            Event::Paste(s) if !m.prompt.is_empty() => {
                m.input.extend(s.chars().filter(|c| !c.is_control()))
            }
            Event::Mouse(e) if m.prompt.is_empty() => match e.kind {
                MouseEventKind::ScrollDown => step(&mut m, 1),
                MouseEventKind::ScrollUp => step(&mut m, -1),
                MouseEventKind::Down(_) if !m.help && m.report.is_empty() => {
                    let rect = t.size()?;
                    if e.row < 2 || e.row >= rect.height.saturating_sub(3) {
                        continue;
                    }
                    let row = e.row.saturating_sub(2) as usize;
                    if m.picker {
                        let index = row
                            + m.cursor
                                .saturating_sub(rect.height.saturating_sub(6) as usize);
                        if index < m.devices.len() {
                            m.cursor = index;
                            m.open()
                        }
                    } else if rect.width >= 110 && e.column < 16 && row < NAV.len() {
                        m.page(row)
                    } else if row >= 3 {
                        if rect.width >= 110 {
                            m.side = usize::from(e.column >= (rect.width + 16) / 2);
                        }
                        let p = &mut m.panes[m.side];
                        let index = p
                            .index
                            .saturating_sub(rect.height.saturating_sub(9) as usize)
                            + row
                            - 3;
                        if index == p.index {
                            m.open()
                        } else if index < p.visible().len() {
                            p.index = index
                        }
                    }
                }
                _ => {}
            },
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                if k.code == K::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                    if m.busy() {
                        m.cancel();
                        continue;
                    }
                    break;
                }
                if !m.prompt.is_empty() {
                    match k.code {
                        K::Esc => m.escape(),
                        K::Enter => m.submit(),
                        K::Backspace => {
                            m.input.pop();
                        }
                        K::Char(c) => m.input.push(c),
                        _ => {}
                    }
                } else {
                    match k.code {
                        K::Char('q') => break,
                        K::Esc => m.escape(),
                        K::Char('x') => m.cancel(),
                        K::Char('p') if !m.picker => m.sample(),
                        K::Char('k') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                            m.ask("Command", "")
                        }
                        K::Char('?') => {
                            m.help = !m.help;
                            m.offset = 0
                        }
                        K::Char('r') => m.refresh(),
                        K::Char('d') => {
                            m.escape();
                            m.discover(false)
                        }
                        K::Up | K::Char('k') => step(&mut m, -1),
                        K::Down | K::Char('j') => step(&mut m, 1),
                        _ if m.help || !m.report.is_empty() => {
                            if k.code == K::Char('t') && m.error {
                                m.retry();
                            }
                        }
                        K::Enter | K::Right | K::Char('l') => m.open(),
                        _ if m.picker => {}
                        K::Tab => m.side = 1 - m.side,
                        K::Left | K::Backspace | K::Char('h') => m.up(),
                        K::Char(' ') => m.panes[m.side].mark(),
                        K::Char('/') => m.ask("Filter", ""),
                        K::Char('g') => m.ask("Path", ""),
                        K::Char('n') => m.ask("New folder", ""),
                        K::F(2) => m.ask("Rename", ""),
                        K::Delete => m.delete(),
                        K::F(5) => m.copy(false, None),
                        K::Char('m') => m.copy(true, None),
                        K::Char('t') => m.retry(),
                        K::Char('b') => m.bookmark(false),
                        K::Char('B') => m.bookmark(true),
                        K::Char('[') => m.history(true),
                        K::Char(']') => m.history(false),
                        K::Char('s') => {
                            let p = &mut m.panes[m.side];
                            p.by_size = !p.by_size;
                            p.sort();
                        }
                        K::Char(c) if c.is_ascii_digit() => {
                            m.page((c as usize - '0' as usize + 9) % 10)
                        }
                        K::Char(c) if c == m.cfg.shortcut => m.copy(false, None),
                        _ => {}
                    }
                }
                if m.shell {
                    m.shell = false;
                    drop(screen);
                    if let Err(e) =
                        execute(&mut m.adb, &mut m.cfg, &Action::Shell, false, false, None)
                    {
                        m.failure(e)
                    }
                    screen = Screen::enter()?;
                    t.clear()?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{adb::parse_devices, files::Entry};
    use ratatui::backend::TestBackend;

    fn render(m: &Model, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| draw(f, m, true)).unwrap();
        let b = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| b[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn layouts_and_connection_states() {
        let adb = Adb {
            exe: String::new(),
            serial: None,
            progress: Default::default(),
        };
        let mut m = Model::empty(adb, Config::default());
        assert!(render(&m, 80, 24).contains("Choose device"));
        m.devices = parse_devices("first offline\nsecond unauthorized");
        let picker = render(&m, 80, 24);
        assert!(picker.contains("offline") && picker.contains("unauthorized"));
        m.picker = false;
        m.panes[0].dir = "Downloads".into();
        m.panes[0].rows.push(Entry {
            name: "雪".repeat(200),
            dir: false,
            size: Some(1024),
        });
        let small = render(&m, 80, 24);
        assert!(small.contains("> COMPUTER  0 marked\nDownloads\n  Name"));
        assert!(small.contains("Size\n> 雪"));
        assert!(small.contains("1.0 KiB") && !small.contains("ANDROID"));
        m.side = 1;
        assert!(render(&m, 80, 24).contains("> ANDROID"));
        let wide = render(&m, 120, 32);
        assert!(wide.contains("COMPUTER") && wide.contains("> ANDROID"));
        assert!(!wide.contains("> 雪"));
        for msg in ["Permission denied", "Device disconnected", "24 B   1 MiB/s"] {
            m.message = msg.into();
            assert!(render(&m, 80, 24).contains(msg));
        }
    }
}
