//! Pure `ratatui` responsive renderer for Pane mode (`< 88 cols`) and World mode (`>= 88 cols`).

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use shared::{
    Activity, ArcadeGame, ArcadeRunStatus, ArcadeSnapshot, BlackjackStatus, ChatChannel,
    MineCellView, sanitize_text,
};

use crate::app::{App, BbsField, FocusMode};

/// Width threshold separating Pane mode (stacked) from World mode (two-column).
pub const WORLD_MODE_MIN_WIDTH: u16 = 88;

/// Semantic palette respecting `NO_COLOR`.
#[derive(Debug, Clone, Copy)]
struct Theme {
    no_color: bool,
}

impl Theme {
    fn border(self, active: bool) -> Style {
        if self.no_color {
            return if active {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
        }
        if active {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        }
    }

    fn muted(self) -> Style {
        if self.no_color {
            Style::default().add_modifier(Modifier::DIM)
        } else {
            Style::default().fg(Color::DarkGray)
        }
    }

    fn accent(self) -> Style {
        if self.no_color {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        }
    }

    fn activity(self, act: Activity) -> Style {
        if self.no_color {
            return match act {
                Activity::Blocked | Activity::Error => {
                    Style::default().add_modifier(Modifier::BOLD)
                }
                _ => Style::default(),
            };
        }
        match act {
            Activity::Working => Style::default().fg(Color::Green),
            Activity::Blocked => Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
            Activity::Done => Style::default().fg(Color::Cyan),
            Activity::Error => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            Activity::Idle | Activity::Off => Style::default().fg(Color::DarkGray),
        }
    }

    fn terrain(self, ch: char) -> Style {
        if self.no_color {
            return Style::default();
        }
        match ch {
            '#' => Style::default().fg(Color::Gray),
            '~' => Style::default().fg(Color::Blue),
            ',' => Style::default().fg(Color::Green),
            'C' => Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
            'A' => Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
            'B' => Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            '+' => Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
            'T' => Style::default()
                .fg(Color::LightYellow)
                .add_modifier(Modifier::BOLD),
            _ => Style::default().fg(Color::DarkGray),
        }
    }

    fn tile_2048(self, value: u32) -> Style {
        if self.no_color {
            return if value >= 64 {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
        }
        match value {
            0 => Style::default().fg(Color::DarkGray),
            2 => Style::default().fg(Color::White),
            4 => Style::default().fg(Color::Cyan),
            8 => Style::default().fg(Color::Green),
            16 => Style::default().fg(Color::LightGreen),
            32 => Style::default().fg(Color::Yellow),
            64 => Style::default()
                .fg(Color::LightYellow)
                .add_modifier(Modifier::BOLD),
            128 | 256 => Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
            512 | 1024 => Style::default()
                .fg(Color::LightRed)
                .add_modifier(Modifier::BOLD),
            _ => Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD),
        }
    }
}

/// Pure render entrypoint: transforms `&App` into terminal cells with zero side effects.
pub fn render(frame: &mut Frame<'_>, app: &App) {
    let area = frame.area();
    if area.width < 8 || area.height < 5 {
        return;
    }

    let theme = Theme {
        no_color: app.no_color,
    };

    if app.focus == FocusMode::HandlePrompt {
        render_handle_prompt(frame, app, area, theme);
        return;
    }

    let is_world_layout = area.width >= WORLD_MODE_MIN_WIDTH;
    if is_world_layout {
        render_world_layout(frame, app, area, theme);
    } else {
        render_pane_layout(frame, app, area, theme);
    }

    // Overlays: full-pane in narrow mode, centered modal in wide mode.
    match app.focus {
        FocusMode::Blackjack => {
            let target = overlay_rect(area, is_world_layout, 50, 18);
            render_blackjack(frame, app, target, theme);
        }
        FocusMode::Arcade2048 => {
            let target = overlay_rect(area, is_world_layout, 48, 17);
            render_2048(frame, app, target, theme);
        }
        FocusMode::ArcadeMinesweeper => {
            let target = overlay_rect(area, is_world_layout, 54, 24);
            render_minesweeper(frame, app, target, theme);
        }
        FocusMode::Leaderboard => {
            let target = overlay_rect(area, is_world_layout, 52, 18);
            render_leaderboard(frame, app, target, theme);
        }
        FocusMode::Bbs => {
            let target = overlay_rect(area, is_world_layout, 64, 22);
            render_bbs(frame, app, target, theme);
        }
        FocusMode::BbsCompose => {
            let target = overlay_rect(area, is_world_layout, 60, 18);
            render_bbs_compose(frame, app, target, theme);
        }
        FocusMode::Help => {
            let target = overlay_rect(area, is_world_layout, 56, 18);
            render_help(frame, target, theme);
        }
        FocusMode::HandlePrompt | FocusMode::World | FocusMode::ChatInput => {}
    }
}

fn overlay_rect(area: Rect, centered: bool, max_w: u16, max_h: u16) -> Rect {
    if !centered {
        return area;
    }
    let w = max_w.min(area.width.saturating_sub(4)).max(24);
    let h = max_h.min(area.height.saturating_sub(2)).max(10);
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect::new(x, y, w, h)
}

fn render_handle_prompt(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let box_area = overlay_rect(area, area.width >= 52, 48, 11);
    frame.render_widget(Clear, box_area);

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled("Welcome to the plaza.", theme.accent())),
        Line::from(""),
        Line::from(vec![
            Span::raw("Pick a handle: "),
            Span::styled(format!("{}_", app.handle_input), theme.accent()),
        ]),
        Line::from(Span::styled("(3-20 chars: a-z, 0-9, _, -)", theme.muted())),
    ];

    if app.claiming_handle {
        lines.push(Line::from(Span::styled("Joining plaza...", theme.accent())));
    } else if let Some(err) = &app.handle_error {
        let style = if theme.no_color {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Red)
        };
        lines.push(Line::from(Span::styled(err.clone(), style)));
    } else {
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled(
        "[Enter] Join plaza   [Esc] Quit",
        theme.muted(),
    )));

    let p = Paragraph::new(lines).alignment(Alignment::Center).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(" TERMINAL UNITED "),
    );
    frame.render_widget(p, box_area);
}

fn render_top_bar(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme, pane: bool) {
    let conn_style = if theme.no_color {
        Style::default().add_modifier(Modifier::BOLD)
    } else if app.connected {
        Style::default().fg(Color::Green)
    } else {
        Style::default().fg(Color::Yellow)
    };
    let conn_dot = if app.connected { "●" } else { "○" };

    let sys_style = if theme.no_color {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Yellow)
    };

    let room_style = if theme.no_color {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    };

    let mut spans = if pane {
        vec![
            Span::styled(" TC ", theme.accent()),
            Span::styled("│ ", theme.muted()),
            Span::styled(format!("{conn_dot} "), conn_style),
            Span::styled(app.room.display_name().to_uppercase(), room_style),
        ]
    } else {
        vec![
            Span::styled(" TERMINAL CLUB ", theme.accent()),
            Span::styled("│ ", theme.muted()),
            Span::styled(format!("{conn_dot} {} ", app.connection_note), conn_style),
            Span::styled("│ ", theme.muted()),
            Span::styled(
                format!(
                    "{} ({}) ",
                    app.room.display_name().to_uppercase(),
                    app.players.len()
                ),
                room_style,
            ),
        ]
    };

    if let Some(banner) = &app.status_banner {
        spans.push(Span::styled("│ ", theme.muted()));
        spans.push(Span::styled(banner.clone(), sys_style));
    }

    let bar_style = if theme.no_color {
        Style::default().add_modifier(Modifier::REVERSED)
    } else {
        Style::default().bg(Color::Rgb(24, 28, 34))
    };

    let p = Paragraph::new(Line::from(spans)).style(bar_style);
    frame.render_widget(p, area);
}

fn render_pane_layout(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Top status bar + system text
            Constraint::Min(6),    // Clamped map viewport
            Constraint::Length(3), // Inline 1-line roster
            Constraint::Length(6), // Compact chat tail
            Constraint::Length(3), // Input & persistent keybind footer
        ])
        .split(area);

    render_top_bar(frame, app, chunks[0], theme, true);
    render_map_viewport(frame, app, chunks[1], theme, true);
    render_inline_roster(frame, app, chunks[2], theme);
    render_chat_tail(frame, app, chunks[3], theme);
    render_input_footer(frame, app, chunks[4], theme, true);
}

fn render_world_layout(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Top status bar + system text
            Constraint::Min(9),    // Map + sidebar
            Constraint::Length(3), // Input & persistent keybind footer
        ])
        .split(area);

    render_top_bar(frame, app, vertical[0], theme, false);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(40), Constraint::Length(32)])
        .split(vertical[1]);

    render_map_viewport(frame, app, body[0], theme, false);

    let sidebar = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // Status card
            Constraint::Length(8), // Room roster
            Constraint::Min(6),    // Chat tail
        ])
        .split(body[1]);

    render_status_card(frame, app, sidebar[0], theme);
    render_sidebar_roster(frame, app, sidebar[1], theme);
    render_chat_tail(frame, app, sidebar[2], theme);
    render_input_footer(frame, app, vertical[2], theme, false);
}

fn render_map_viewport(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme, pane: bool) {
    let balance = app.you.as_ref().map_or(0, |u| u.balance);
    let title = if pane {
        format!(
            " {} ({}) · {} cr · {} {} ",
            app.room.display_name(),
            app.players.len(),
            balance,
            app.my_activity.symbol(),
            app.my_activity.label()
        )
    } else {
        format!(
            " {} ({}) · {} ",
            app.room.display_name(),
            app.players.len(),
            app.connection_note
        )
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.border(app.focus == FocusMode::World))
        .title(title);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let Some(map) = &app.map else {
        let waiting = Paragraph::new(format!("Connecting: {}", app.connection_note))
            .alignment(Alignment::Center)
            .style(theme.muted());
        frame.render_widget(waiting, inner);
        return;
    };

    let vw = i32::from(inner.width);
    let vh = i32::from(inner.height);
    let (cam_x, cam_y) = compute_camera(map.width, map.height, vw, vh, app.my_player());

    // Build cell buffer as rows of styled chars.
    let mut grid: Vec<Vec<(char, Style)>> = Vec::with_capacity(inner.height as usize);
    for vy in 0..vh {
        let my = cam_y + vy;
        let mut row = Vec::with_capacity(inner.width as usize);
        let map_row_chars: Option<Vec<char>> = if my >= 0 && my < map.height {
            map.visuals.get(my as usize).map(|s| s.chars().collect())
        } else {
            None
        };
        for vx in 0..vw {
            let mx = cam_x + vx;
            let ch = map_row_chars
                .as_ref()
                .and_then(|r| {
                    if mx >= 0 && mx < map.width {
                        r.get(mx as usize).copied()
                    } else {
                        None
                    }
                })
                .unwrap_or(' ');
            row.push((ch, theme.terrain(ch)));
        }
        grid.push(row);
    }

    let my_id = app.you.as_ref().map(|u| u.id.as_str());

    // Draw other players, then local player on top, plus overhead presence/proximity markers.
    let mut ordered: Vec<&shared::PlayerSnapshot> = app.players.values().collect();
    ordered.sort_by_key(|p| usize::from(Some(p.id.as_str()) == my_id));

    for player in ordered {
        let sx = player.x - cam_x;
        let sy = player.y - cam_y;
        if sx < 0 || sy < 0 || sx >= vw || sy >= vh {
            continue;
        }
        let is_me = Some(player.id.as_str()) == my_id;
        let style = if theme.no_color {
            Style::default().add_modifier(Modifier::BOLD)
        } else if is_me {
            Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        };
        grid[sy as usize][sx as usize] = ('@', style);

        // Draw compact presence marker right next to avatar if space permits.
        if player.activity != Activity::Idle
            && player.activity != Activity::Off
            && sx + 1 < vw
            && let Some(sym) = player.activity.symbol().chars().next()
        {
            grid[sy as usize][(sx + 1) as usize] = (sym, theme.activity(player.activity));
        }

        // Draw brief proximity speech bubble 1 row above the speaker.
        if sy > 0
            && let Some((bubble, _)) = app.speech_bubbles.get(&player.handle)
        {
            let clean = sanitize_text(bubble, false);
            let label: String = format!("\"{}\"", clean.chars().take(18).collect::<String>());
            let start_x = sx.saturating_sub((label.len() as i32) / 2).max(0);
            let b_style = if theme.no_color {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default().fg(Color::Yellow)
            };
            for (i, ch) in label.chars().enumerate() {
                let bx = start_x + i as i32;
                if bx < vw {
                    grid[(sy - 1) as usize][bx as usize] = (ch, b_style);
                }
            }
        }
    }

    let lines: Vec<Line<'_>> = grid
        .into_iter()
        .map(|row| {
            let spans: Vec<Span<'_>> = row
                .into_iter()
                .map(|(ch, style)| Span::styled(ch.to_string(), style))
                .collect();
            Line::from(spans)
        })
        .collect();

    frame.render_widget(Paragraph::new(lines), inner);
}

fn compute_camera(
    map_w: i32,
    map_h: i32,
    view_w: i32,
    view_h: i32,
    me: Option<&shared::PlayerSnapshot>,
) -> (i32, i32) {
    let (px, py) = me.map_or((map_w / 2, map_h / 2), |p| (p.x, p.y));
    let cx = if map_w <= view_w {
        0
    } else {
        (px - view_w / 2).clamp(0, map_w - view_w)
    };
    let cy = if map_h <= view_h {
        0
    } else {
        (py - view_h / 2).clamp(0, map_h - view_h)
    };
    (cx, cy)
}

fn render_inline_roster(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let mut spans = Vec::new();
    for (idx, p) in app.players.values().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            format!("{}{}", p.activity.symbol(), p.handle),
            theme.activity(p.activity),
        ));
    }
    if spans.is_empty() {
        spans.push(Span::styled("room is quiet", theme.muted()));
    }
    let p = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(false))
            .title(" WHO "),
    );
    frame.render_widget(p, area);
}

fn render_status_card(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let (handle, balance) = app
        .you
        .as_ref()
        .map_or(("guest", 0), |u| (u.handle.as_str(), u.balance));
    let lines = vec![
        Line::from(vec![
            Span::styled(format!("@{handle}"), theme.accent()),
            Span::raw(format!(" · {balance} cr")),
        ]),
        Line::from(vec![
            Span::styled("Agent: ", theme.muted()),
            Span::styled(
                format!("{} {}", app.my_activity.symbol(), app.my_activity.label()),
                theme.activity(app.my_activity),
            ),
        ]),
    ];
    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(false))
            .title(" YOU "),
    );
    frame.render_widget(p, area);
}

fn render_sidebar_roster(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let my_id = app.you.as_ref().map(|u| u.id.as_str());
    let items: Vec<ListItem<'_>> = app
        .players
        .values()
        .map(|p| {
            let suffix = if Some(p.id.as_str()) == my_id {
                " (you)"
            } else {
                ""
            };
            let line = Line::from(vec![
                Span::styled(
                    format!("{} ", p.activity.symbol()),
                    theme.activity(p.activity),
                ),
                Span::raw(format!("{}{suffix} ", p.handle)),
                Span::styled(p.activity.label(), theme.muted()),
            ]);
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(false))
            .title(format!(" IN ROOM ({}) ", app.players.len())),
    );
    frame.render_widget(list, area);
}

fn render_chat_tail(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    let visible = area.height.saturating_sub(2) as usize;
    let start = app.chat.len().saturating_sub(visible);
    let lines: Vec<Line<'_>> = app
        .chat
        .iter()
        .skip(start)
        .map(|msg| {
            let clean = sanitize_text(&msg.text, false);
            match msg.channel {
                ChatChannel::Proximity => Line::from(vec![
                    Span::styled(
                        "[near] ",
                        if theme.no_color {
                            Style::default().add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::Yellow)
                        },
                    ),
                    Span::styled(format!("{}: ", msg.from), theme.accent()),
                    Span::raw(clean),
                ]),
                ChatChannel::Room => Line::from(vec![
                    Span::styled(format!("{}: ", msg.from), theme.accent()),
                    Span::raw(clean),
                ]),
            }
        })
        .collect();

    let p = Paragraph::new(lines).wrap(Wrap { trim: true }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(false))
            .title(" CHAT "),
    );
    frame.render_widget(p, area);
}

fn render_input_footer(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme, pane: bool) {
    let channel_tag = match app.chat_channel {
        ChatChannel::Room => "[room]",
        ChatChannel::Proximity => "[near]",
    };

    let content = if app.focus == FocusMode::ChatInput {
        Line::from(vec![
            Span::styled(format!("{channel_tag} > "), theme.accent()),
            Span::raw(format!("{}_", app.chat_input)),
        ])
    } else if pane {
        Line::from(vec![
            Span::styled(format!("{channel_tag} "), theme.accent()),
            Span::styled(
                "WASD · Enter chat · B bj · 1 2048 · 2 mines · N bbs · ? help",
                theme.muted(),
            ),
        ])
    } else {
        Line::from(vec![
            Span::styled(format!("{channel_tag} "), theme.accent()),
            Span::styled(
                "WASD move · E interact · Enter chat · Tab near/room · B bj · 1 2048 · 2 mines · N bbs · ? help · Q quit",
                theme.muted(),
            ),
        ])
    };

    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.border(app.focus == FocusMode::ChatInput));
    if app.focus == FocusMode::ChatInput {
        block = block.title(" CHAT [Enter send · Esc cancel] ");
    }

    let p = Paragraph::new(content).block(block);
    frame.render_widget(p, area);
}

fn render_blackjack(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let balance = app.you.as_ref().map_or(0, |u| u.balance);
    let mut lines = Vec::new();

    if let Some(bj) = &app.blackjack {
        let mut dealer_str: Vec<String> = bj.dealer_cards.iter().map(|c| c.display()).collect();
        for _ in 0..bj.dealer_hidden_count {
            dealer_str.push("??".to_owned());
        }
        let player_str: Vec<String> = bj.player_cards.iter().map(|c| c.display()).collect();

        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("DEALER ", theme.muted()),
            Span::raw(format!("({})  ", bj.dealer_total)),
            Span::styled(dealer_str.join("  "), theme.accent()),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("YOU    ", theme.muted()),
            Span::raw(format!("({})  ", bj.player_total)),
            Span::styled(player_str.join("  "), theme.accent()),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(format!(
            "Bet: {} cr   Balance: {} cr",
            bj.bet, bj.balance
        )));
        if let Some(msg) = &bj.message {
            lines.push(Line::from(Span::styled(msg.clone(), theme.accent())));
        }
        lines.push(Line::from(""));
        if bj.status == BlackjackStatus::PlayerTurn {
            lines.push(Line::from(Span::styled(
                "[H] Hit   [S] Stand   [Esc] Back",
                theme.muted(),
            )));
        } else {
            lines.push(Line::from(format!(
                "Next bet: {} cr  ([+/-] adjust)",
                app.blackjack_bet_amount
            )));
            lines.push(Line::from(Span::styled(
                "[Enter] Deal   [T] Bailout (at 0)   [Esc] Back",
                theme.muted(),
            )));
        }
    } else {
        lines.push(Line::from(""));
        lines.push(Line::from(format!("Balance: {balance} cr")));
        lines.push(Line::from(format!(
            "Wager:   {} cr  ([+/-] adjust)",
            app.blackjack_bet_amount
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "[Enter] Deal   [T] Bailout (at 0)   [Esc] Back",
            theme.muted(),
        )));
    }

    let p = Paragraph::new(lines).alignment(Alignment::Center).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(format!(" CASINO · BLACKJACK ({balance} cr) ")),
    );
    frame.render_widget(p, area);
}

fn render_2048(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let mut lines = Vec::new();
    let mut title = " ARCADE · 2048 ".to_owned();

    if let Some(ArcadeSnapshot::Game2048 {
        grid,
        score,
        best_score,
        reached_2048,
        status,
    }) = &app.arcade_2048
    {
        title = format!(" ARCADE · 2048 · SCORE {score} · BEST {best_score} ");
        lines.push(Line::from(""));
        lines.push(Line::from("┌──────┬──────┬──────┬──────┐"));
        for (r, row) in grid.iter().enumerate() {
            let mut spans = vec![Span::raw("│")];
            for &val in row {
                let cell = if val == 0 {
                    "      ".to_owned()
                } else {
                    format!("{val:>5} ")
                };
                spans.push(Span::styled(cell, theme.tile_2048(val)));
                spans.push(Span::raw("│"));
            }
            lines.push(Line::from(spans));
            if r < 3 {
                lines.push(Line::from("├──────┼──────┼──────┼──────┤"));
            }
        }
        lines.push(Line::from("└──────┴──────┴──────┴──────┘"));
        let status_line = match status {
            ArcadeRunStatus::Won => "2048 reached! Run complete.",
            ArcadeRunStatus::Lost => "No moves left — press [R] to play again.",
            ArcadeRunStatus::Playing if *reached_2048 => "2048 reached! Keep going!",
            ArcadeRunStatus::Playing => "Turn-based — drop anytime when your agent finishes.",
        };
        lines.push(Line::from(Span::styled(status_line, theme.accent())));
    } else {
        lines.push(Line::from("Starting 2048..."));
    }

    lines.push(Line::from(Span::styled(
        "WASD/Arrows slide · [L] Board · [R] New · [Esc] Back",
        theme.muted(),
    )));

    let p = Paragraph::new(lines).alignment(Alignment::Center).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(title),
    );
    frame.render_widget(p, area);
}

fn render_minesweeper(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let mut lines = Vec::new();
    let mut title = " ARCADE · MINESWEEPER ".to_owned();

    if let Some(ArcadeSnapshot::Minesweeper {
        preset,
        width,
        height,
        mines_total,
        flags_placed,
        moves,
        cells,
        status,
        best_moves,
    }) = &app.arcade_minesweeper
    {
        let best_txt = best_moves
            .map(|b| format!(" · BEST {b}"))
            .unwrap_or_default();
        title = format!(
            " MINESWEEPER ({}) · ⚑ {}/{} · Mv {}{} ",
            preset.as_str(),
            flags_placed,
            mines_total,
            moves,
            best_txt
        );

        for y in 0..*height {
            let mut spans = Vec::with_capacity(*width);
            for x in 0..*width {
                let cell = cells[y * *width + x];
                let is_cur = app.ms_cursor == (x, y);
                let (glyph, mut style) = match cell {
                    MineCellView::Hidden => ("■".to_owned(), theme.muted()),
                    MineCellView::Flagged => (
                        "⚑".to_owned(),
                        if theme.no_color {
                            Style::default().add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::Yellow)
                        },
                    ),
                    MineCellView::Revealed(0) => (".".to_owned(), theme.muted()),
                    MineCellView::Revealed(n) => (
                        n.to_string(),
                        if theme.no_color {
                            Style::default()
                        } else {
                            match n {
                                1 => Style::default().fg(Color::Cyan),
                                2 => Style::default().fg(Color::Green),
                                3 => Style::default().fg(Color::Red),
                                _ => Style::default().fg(Color::Magenta),
                            }
                        },
                    ),
                    MineCellView::Mine => (
                        "*".to_owned(),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                    MineCellView::ExplodedMine => (
                        "X".to_owned(),
                        if theme.no_color {
                            Style::default().add_modifier(Modifier::REVERSED)
                        } else {
                            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
                        },
                    ),
                };
                if is_cur {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                spans.push(Span::styled(format!(" {glyph}"), style));
            }
            lines.push(Line::from(spans));
        }

        let status_msg = match status {
            ArcadeRunStatus::Won => "Board cleared! Score recorded.",
            ArcadeRunStatus::Lost => "Boom! Press [R] for a fresh board.",
            ArcadeRunStatus::Playing => "First reveal is always safe.",
        };
        lines.push(Line::from(Span::styled(status_msg, theme.accent())));
    } else {
        lines.push(Line::from("Starting Minesweeper..."));
    }

    lines.push(Line::from(Span::styled(
        "WASD move · Space open · F flag · C chord · M size · R new · Esc",
        theme.muted(),
    )));

    let p = Paragraph::new(lines).alignment(Alignment::Center).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(title),
    );
    frame.render_widget(p, area);
}

fn render_leaderboard(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let mut lines = vec![Line::from("")];
    if let Some(lb) = &app.leaderboard {
        let unit = match lb.game {
            ArcadeGame::Game2048 => "pts",
            ArcadeGame::Minesweeper => "moves",
        };
        if lb.entries.is_empty() {
            lines.push(Line::from(Span::styled(
                "No scores recorded yet — claim the #1 spot!",
                theme.muted(),
            )));
        } else {
            for (idx, entry) in lb.entries.iter().enumerate() {
                lines.push(Line::from(format!(
                    "{:>2}. {:<16} {:>6} {unit}",
                    idx + 1,
                    entry.handle,
                    entry.score
                )));
            }
        }
    } else {
        lines.push(Line::from("Loading leaderboard..."));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "[Tab] Switch 2048/Minesweeper   [R] Refresh   [Esc] Back",
        theme.muted(),
    )));

    let title = format!(" LEADERBOARD · {} ", app.leaderboard_game.as_str());
    let p = Paragraph::new(lines).alignment(Alignment::Center).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(title),
    );
    frame.render_widget(p, area);
}

fn render_bbs(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let mut lines = Vec::new();
    if app.bbs_posts.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "No BBS posts yet. Press [N] to leave the first note.",
            theme.muted(),
        )));
    } else {
        for (idx, post) in app.bbs_posts.iter().take(6).enumerate() {
            let marker = if idx == app.bbs_selected { ">" } else { " " };
            lines.push(Line::from(vec![
                Span::styled(format!("{marker} "), theme.accent()),
                Span::styled(sanitize_text(&post.title, false), theme.accent()),
                Span::styled(format!("  by @{}", post.author), theme.muted()),
            ]));
        }
        if let Some(selected) = app.bbs_posts.get(app.bbs_selected) {
            lines.push(Line::from("────────────────────────────────────────"));
            lines.push(Line::from(sanitize_text(&selected.body, true)));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Up/Down browse · [N] New post · [R] Refresh · [Esc] Back",
        theme.muted(),
    )));

    let p = Paragraph::new(lines).wrap(Wrap { trim: true }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(" CLUBHOUSE BBS "),
    );
    frame.render_widget(p, area);
}

fn render_bbs_compose(frame: &mut Frame<'_>, app: &App, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let t_cur = if app.bbs_compose_field == BbsField::Title {
        "_"
    } else {
        ""
    };
    let b_cur = if app.bbs_compose_field == BbsField::Body {
        "_"
    } else {
        ""
    };

    let lines = vec![
        Line::from(vec![
            Span::styled("Title: ", theme.accent()),
            Span::raw(format!("{}{t_cur}", app.bbs_compose_title)),
        ]),
        Line::from(""),
        Line::from(Span::styled("Body:", theme.accent())),
        Line::from(format!("{}{b_cur}", app.bbs_compose_body)),
        Line::from(""),
        Line::from(Span::styled(
            "[Tab] Switch field · [Enter] Next/Post · [Esc] Cancel",
            theme.muted(),
        )),
    ];

    let p = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(" NEW BBS POST "),
    );
    frame.render_widget(p, area);
}

fn render_help(frame: &mut Frame<'_>, area: Rect, theme: Theme) {
    frame.render_widget(Clear, area);
    let lines = vec![
        Line::from(Span::styled("Navigation & Social", theme.accent())),
        Line::from("  WASD / Arrows  Walk one tile (step on C/A/B/+ portals)"),
        Line::from("  E              Interact with adjacent table / cabinet / BBS"),
        Line::from("  Enter or /     Focus chat input (Tab toggles [room] / [near])"),
        Line::from(""),
        Line::from(Span::styled("Quick Pane Shortcuts", theme.accent())),
        Line::from("  B              Blackjack (Casino)"),
        Line::from("  1              2048 (Arcade)"),
        Line::from("  2              Minesweeper (Arcade)"),
        Line::from("  L              Arcade Leaderboards"),
        Line::from("  N              Clubhouse BBS"),
        Line::from("  ? / Q          Toggle help / Quit"),
    ];
    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.border(true))
            .title(" HELP "),
    );
    frame.render_widget(p, area);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use shared::{Dir, MapSnapshot, MinesweeperPreset, PlayerSnapshot, RoomId, UserProfile};

    use super::*;

    fn sample_app() -> App {
        let mut app = App::new(false, false, false);
        app.connected = true;
        app.connection_note = "online".to_owned();
        app.you = Some(UserProfile {
            id: "u1".to_owned(),
            handle: "kenny".to_owned(),
            balance: 500,
        });
        app.players.insert(
            "u1".to_owned(),
            PlayerSnapshot {
                id: "u1".to_owned(),
                handle: "kenny".to_owned(),
                x: 4,
                y: 2,
                facing: Dir::Down,
                activity: Activity::Working,
            },
        );
        app.map = Some(MapSnapshot {
            id: RoomId::Plaza,
            name: "Plaza".to_owned(),
            width: 10,
            height: 5,
            visuals: vec![
                "##########".to_owned(),
                "#........#".to_owned(),
                "#..,,,,..#".to_owned(),
                "#...~~...#".to_owned(),
                "##########".to_owned(),
            ],
            interactables: Vec::new(),
            portals: Vec::new(),
        });
        app
    }

    #[test]
    fn renders_pane_mode_world_mode_and_tiny_sizes_without_panicking() {
        let app = sample_app();

        for (w, h) in [(48, 22), (108, 30), (12, 6), (0, 0)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).expect("test backend");
            terminal.draw(|f| render(f, &app)).expect("draw ok");
        }
    }

    #[test]
    fn renders_all_minigame_and_handle_overlays_cleanly() {
        let mut app = sample_app();
        app.arcade_2048 = Some(ArcadeSnapshot::Game2048 {
            grid: [[2, 4, 8, 16], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]],
            score: 120,
            best_score: 512,
            reached_2048: false,
            status: ArcadeRunStatus::Playing,
        });
        app.arcade_minesweeper = Some(ArcadeSnapshot::Minesweeper {
            preset: MinesweeperPreset::Small,
            width: 9,
            height: 9,
            mines_total: 10,
            flags_placed: 1,
            moves: 3,
            cells: vec![MineCellView::Hidden; 81],
            status: ArcadeRunStatus::Playing,
            best_moves: Some(14),
        });

        for mode in [
            FocusMode::HandlePrompt,
            FocusMode::Blackjack,
            FocusMode::Arcade2048,
            FocusMode::ArcadeMinesweeper,
            FocusMode::Leaderboard,
            FocusMode::Bbs,
            FocusMode::BbsCompose,
            FocusMode::Help,
        ] {
            app.focus = mode;
            let backend = TestBackend::new(50, 24);
            let mut terminal = Terminal::new(backend).expect("backend");
            terminal.draw(|f| render(f, &app)).expect("draw overlay");
        }
    }

    #[test]
    fn top_bar_shows_system_text_without_hiding_footer_instructions() {
        let mut app = sample_app();
        app.status_banner = Some("Entered Plaza".to_owned());

        let backend = TestBackend::new(112, 30);
        let mut terminal = Terminal::new(backend).expect("backend");
        terminal.draw(|f| render(f, &app)).expect("draw ok");

        let buf = terminal.backend().buffer();
        let top_row: String = (0..112)
            .map(|x| buf[(x, 0)].symbol())
            .collect::<Vec<_>>()
            .join("");
        let footer_row: String = (0..112)
            .map(|x| buf[(x, 28)].symbol())
            .collect::<Vec<_>>()
            .join("");

        assert!(top_row.contains("TERMINAL CLUB"));
        assert!(top_row.contains("PLAZA"));
        assert!(top_row.contains("Entered Plaza"));
        assert!(footer_row.contains("WASD move"));
        assert!(footer_row.contains("? help"));
    }
}
