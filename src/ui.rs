use crate::App;
use bass_trainer::lesson::{Technique, note_to_midi};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Gauge, List, ListItem, ListState, Paragraph, Sparkline},
};
use std::time::Duration;

pub(crate) fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(4), // Header
            Constraint::Length(8), // Fretboard
            Constraint::Length(6), // Tuner & Hold Gauge
            Constraint::Min(3),    // Controls & Hints
        ])
        .split(f.area());

    draw_header(f, app, chunks[0]);
    draw_fretboard(f, app, chunks[1]);
    draw_tuner_panel(f, app, chunks[2]);
    draw_footer(f, app, chunks[3]);

    if app.show_lesson_menu {
        draw_lesson_popup(f, app);
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(area);

    let lesson = app.current_lesson();
    let is_done = app.progress.is_completed(&lesson.id);
    let done_badge = if is_done { " ✓" } else { "" };

    // Left: Lesson Title & Input Info
    let header_text = vec![
        Line::from(vec![
            Span::styled(
                &lesson.title,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                done_badge,
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("  [{}]  |  {}", lesson.difficulty, app.device_name)),
        ]),
        Line::from(lesson.description.as_str()),
    ];

    f.render_widget(
        Paragraph::new(header_text)
            .block(Block::default().borders(Borders::ALL).title("Bass Trainer")),
        cols[0],
    );

    // Right: Visual BPM Metronome Pulse
    draw_metronome(f, app, cols[1]);
}

fn draw_metronome(f: &mut Frame, app: &App, area: Rect) {
    let bpm = app.current_lesson().tempo_bpm;
    let (active_beat, phase) = app.metronome_state();
    let is_flash = app.metronome_active && phase < 0.25;

    let mut beat_spans = Vec::new();
    for b in 0..4 {
        if b > 0 {
            beat_spans.push(Span::raw(" "));
        }

        let label = format!(" {} ", b + 1);
        let style = if !app.metronome_active {
            Style::default().fg(Color::DarkGray)
        } else if b == active_beat {
            let accent = if b == 0 { Color::Cyan } else { Color::Green };
            if is_flash {
                // Bright inverse flash on the downbeat attack
                Style::default()
                    .fg(Color::Black)
                    .bg(accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(accent).add_modifier(Modifier::BOLD)
            }
        } else {
            Style::default().fg(Color::DarkGray)
        };

        beat_spans.push(Span::styled(format!("[{}]", label), style));
    }

    let status_line = if app.metronome_active {
        Line::from(beat_spans)
    } else {
        Line::from(Span::styled(
            "PAUSED (press [m])",
            Style::default().fg(Color::DarkGray),
        ))
    };

    let border_style = if is_flash && active_beat == 0 {
        Style::default().fg(Color::Cyan)
    } else if is_flash {
        Style::default().fg(Color::Green)
    } else {
        Style::default()
    };

    f.render_widget(
        Paragraph::new(vec![status_line]).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(border_style)
                .title(format!("Metronome ({} BPM)", bpm)),
        ),
        area,
    );
}

fn draw_fretboard(f: &mut Frame, app: &App, area: Rect) {
    let lesson = app.current_lesson();
    let step = &lesson.steps[app.step_idx];
    // (string_num, label, open_midi)
    let strings = [
        (1u8, "G", 43i32),
        (2u8, "D", 38i32),
        (3u8, "A", 33i32),
        (4u8, "E", 28i32),
    ];

    let detected_midi = app
        .current_pitch
        .as_ref()
        .and_then(|p| note_to_midi(&p.note_full));

    let mut board_lines = vec![Line::from(
        "    0   1   2   3   4   5   6   7   8   9  10  11  12",
    )];

    for (str_num, label, open_midi) in strings {
        let is_target_string = !app.free_play && !app.completed && step.string == Some(str_num);
        let is_vibrating = if app.free_play {
            detected_midi.is_some()
        } else {
            is_target_string && app.current_pitch.is_some()
        };

        let wire_segment = if is_vibrating {
            match app.frame_count % 4 {
                0 => "~~~|",
                1 => "===|",
                2 => "~~~|",
                _ => "---|",
            }
        } else {
            "---|"
        };

        let mut spans = vec![Span::styled(
            format!("{} |", label),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )];

        for fret in 0..=12u8 {
            let cell_midi = open_midi + (fret as i32);

            if app.free_play {
                if let (Some(det_midi), Some(p)) = (detected_midi, app.current_pitch.as_ref()) {
                    if cell_midi == det_midi {
                        // Exact pitch match across the neck
                        let marker = format!("{:^4}", format!("[{}]", p.note_full));
                        spans.push(Span::styled(
                            marker,
                            Style::default()
                                .fg(Color::Black)
                                .bg(Color::Green)
                                .add_modifier(Modifier::BOLD),
                        ));
                    } else if cell_midi.rem_euclid(12) == det_midi.rem_euclid(12) {
                        // Octave match (same note name, different octave)
                        let note_only = p
                            .note_full
                            .trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
                        let marker = format!("{:^4}", format!("({})", note_only));
                        spans.push(Span::styled(
                            marker,
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        ));
                    } else {
                        spans.push(Span::raw(wire_segment));
                    }
                } else {
                    spans.push(Span::raw(wire_segment));
                }
            } else {
                let is_target_fret = is_target_string && step.fret == Some(fret);
                if is_target_fret {
                    let (bg, icon) = if app.flash_frames > 0 {
                        (Color::LightCyan, "")
                    } else {
                        match step.technique {
                            Some(Technique::Slap) => (Color::LightMagenta, "S"),
                            Some(Technique::Pop) => (Color::LightYellow, "P"),
                            Some(t) => (Color::Cyan, t.short_icon()),
                            None => (Color::Green, ""),
                        }
                    };

                    // Keeps every cell strictly 4 chars wide (e.g. "SF1|" or "[C2]")
                    let marker = if icon.is_empty() {
                        format!("{:^4}", format!("[{}]", step.note))
                    } else {
                        format!("{:^3}|", format!("{}{}", icon, step.note))
                    };

                    spans.push(Span::styled(
                        marker,
                        Style::default()
                            .fg(Color::Black)
                            .bg(bg)
                            .add_modifier(Modifier::BOLD),
                    ));
                } else {
                    spans.push(Span::raw(wire_segment));
                }
            }
        }
        board_lines.push(Line::from(spans));
    }

    let (title, border_style) = if app.free_play {
        (
            "Fretboard [FREE-PLAY / JAM MODE]",
            Style::default().fg(Color::Cyan),
        )
    } else if app.flash_frames > 0 {
        ("Fretboard", Style::default().fg(Color::LightCyan))
    } else {
        ("Fretboard", Style::default())
    };

    f.render_widget(
        Paragraph::new(board_lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(border_style)
                .title(title),
        ),
        area,
    );
}

fn draw_tuner_panel(f: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    // Left: Tuner & Hold Gauge
    let block = Block::default()
        .borders(Borders::ALL)
        .title("Pitch & Progress");
    let inner = block.inner(cols[0]);
    f.render_widget(block, cols[0]);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);

    let lesson = app.current_lesson();
    let step = &lesson.steps[app.step_idx];

    let target_line = if app.free_play {
        Line::from(Span::styled(
            "Free-Play Mode: Pluck any note to map unisons [..] & octaves (..)",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
    } else if app.completed {
        Line::from(Span::styled(
            "Lesson Complete! [r] repeat | [n] next",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        let mut spans = vec![
            Span::raw(format!(
                "Step {}/{}: Play ",
                app.step_idx + 1,
                lesson.steps.len()
            )),
            Span::styled(
                &step.note,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        ];

        if let Some(tech) = step.technique {
            let badge_color = match tech {
                Technique::Slap => Color::LightMagenta,
                Technique::Pop => Color::LightYellow,
                _ => Color::Cyan,
            };
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                format!("[{}]", tech.label()),
                Style::default()
                    .fg(badge_color)
                    .add_modifier(Modifier::BOLD),
            ));
        }

        Line::from(spans)
    };
    f.render_widget(Paragraph::new(target_line), rows[0]);

    let detected_line = match &app.current_pitch {
        Some(p) => Line::from(vec![
            Span::raw("Detected: "),
            Span::styled(
                format!("{:<4}", p.note_full),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(" ({:.1} Hz, {:+.1}c)", p.freq, p.cents)),
        ]),
        None => Line::from("Detected: -- (Pluck a string)"),
    };
    f.render_widget(Paragraph::new(detected_line), rows[1]);

    f.render_widget(Paragraph::new(render_tuner_bar(app.display_cents)), rows[2]);

    let req_hold = app.required_hold();
    let hold_ratio = (app.hold_frames as f64 / req_hold as f64).clamp(0.0, 1.0);
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(Color::Cyan).bg(Color::DarkGray))
        .ratio(hold_ratio)
        .label(format!("Note Lock: {}/{}", app.hold_frames, req_hold));
    f.render_widget(gauge, rows[3]);

    // Right: Live Bass Spectrum Sparkline (30 Hz - 400 Hz)
    let spark_color = if app.flash_frames > 0 {
        Color::LightCyan
    } else if app.current_pitch.is_some() {
        Color::Green
    } else {
        Color::DarkGray
    };

    let sparkline = Sparkline::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Harmonics (30–400 Hz)"),
        )
        .data(&app.spectrum)
        .max(100)
        .style(Style::default().fg(spark_color));

    f.render_widget(sparkline, cols[1]);
}

fn render_tuner_bar(cents: Option<f32>) -> Line<'static> {
    let width = 41usize;
    let center = width / 2;

    let Some(c) = cents else {
        return Line::from("  -50c [────────────────────|────────────────────] +50c");
    };

    let clamped = c.clamp(-50.0, 50.0);
    let pos = ((clamped + 50.0) / 100.0 * (width - 1) as f32).round() as usize;
    let color = if clamped.abs() <= 6.0 {
        Color::Green
    } else if clamped.abs() <= 20.0 {
        Color::Yellow
    } else {
        Color::Red
    };

    let mut spans = vec![Span::raw("  -50c [")];
    for i in 0..width {
        if i == pos {
            spans.push(Span::styled(
                "◆",
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ));
        } else if i == center {
            spans.push(Span::styled("|", Style::default().fg(Color::DarkGray)));
        } else {
            spans.push(Span::raw("─"));
        }
    }
    spans.push(Span::raw("] +50c"));
    Line::from(spans)
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(72), Constraint::Percentage(28)])
        .split(area);

    // Left: Lesson Hint & Keybindings
    let step = &app.current_lesson().steps[app.step_idx];
    let hint_str = step.hint.as_deref().unwrap_or("Play the highlighted note.");
    let guide = Paragraph::new(vec![
        Line::from(format!("Hint: {}", hint_str)),
        Line::from("Controls: [f] Free-Play  [l] Lessons  [m] Metronome  [r] Restart  [c] Clear ✓  [n] Next  [q] Quit"),

    ])
    .block(Block::default().borders(Borders::ALL).title("Guide"));
    f.render_widget(guide, cols[0]);

    // Right: Author Credit + Reactive Streak Dog
    let (dog_art, mood_text, dog_color) = animate_dog(app);
    let streak_badge = if app.best_streak > 0 {
        format!("  [Best: {}]", app.best_streak)
    } else {
        String::new()
    };

    let credit = Paragraph::new(vec![
        Line::from(vec![
            Span::raw("Written by "),
            Span::styled(
                "Edward O'Callaghan and 🐶",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(streak_badge, Style::default().fg(Color::DarkGray)),
        ]),
        Line::from(vec![
            Span::styled(
                dog_art,
                Style::default().fg(dog_color).add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("  {}", mood_text)),
        ]),
    ])
    .block(Block::default().borders(Borders::ALL).title("Credits"));

    f.render_widget(credit, cols[1]);
}

fn animate_dog(app: &App) -> (String, String, Color) {
    let tail = if (app.frame_count / 5).is_multiple_of(2) {
        "/"
    } else {
        "\\"
    };
    let fast_tail = if (app.frame_count / 2).is_multiple_of(2) {
        "/"
    } else {
        "\\"
    };

    // 1. Lesson Complete Celebration Jump
    if app.completed {
        let jump = if (app.frame_count / 4).is_multiple_of(2) {
            "\\^o^/ ★"
        } else {
            "/^o^\\ ☆"
        };
        return (jump.into(), "WOOF! Done!".into(), Color::Green);
    }

    // 2. Snoozing after 15 seconds of silence
    if app.last_note_time.elapsed() > Duration::from_secs(15) && app.current_pitch.is_none() {
        let zzz = match (app.frame_count / 8) % 3 {
            0 => "z..",
            1 => "zZ.",
            _ => "zZz",
        };
        return (
            format!("(-.-) {}", zzz),
            "(snoozing)".into(),
            Color::DarkGray,
        );
    }

    // 3. 10+ Streak: Sunglasses Groove Mode
    if app.streak >= 10 {
        return (
            format!("{}^■_■^/", fast_tail),
            format!("{}x GROOVE!", app.streak),
            Color::LightCyan,
        );
    }

    // 4. 5+ Streak: Star-Eyed Hyped Mode
    if app.streak >= 5 {
        return (
            format!("{}^★.★^/", fast_tail),
            format!("{}x streak!", app.streak),
            Color::LightYellow,
        );
    }

    // 5. Active Note Detected: Perked Ears & Head Bob
    if app.current_pitch.is_some() {
        let ears = if (app.frame_count / 3).is_multiple_of(2) {
            format!("{}^o.o^/", fast_tail)
        } else {
            format!("{}-o.o-\\", fast_tail)
        };
        let label = if app.streak > 0 {
            format!("♪ {}x", app.streak)
        } else {
            "♪ listening".into()
        };
        return (ears, label, Color::Green);
    }

    // 6. Default Idle Wag
    (
        format!("{}^..^ /", tail),
        "study study study...".into(),
        Color::Yellow,
    )
}

fn draw_lesson_popup(f: &mut Frame, app: &App) {
    let area = centered_rect(65, 60, f.area());
    f.render_widget(Clear, area); // Clears fretboard/tuner behind the modal

    let items: Vec<ListItem> = app
        .lessons
        .iter()
        .enumerate()
        .map(|(i, lesson)| {
            let check = if app.progress.is_completed(&lesson.id) {
                "✓ "
            } else {
                "  "
            };
            let active_tag = if i == app.lesson_idx { " ●" } else { "" };

            let line = Line::from(vec![
                Span::styled(
                    check,
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{} ", lesson.title),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        "[{} | {} BPM | {} steps]",
                        lesson.difficulty,
                        lesson.tempo_bpm,
                        lesson.steps.len()
                    ),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(active_tag, Style::default().fg(Color::Yellow)),
            ]);
            ListItem::new(line)
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.menu_idx));

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan))
                .title("Select Lesson (↑/↓ Navigate, Enter Load, Esc Close)"),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(list, area, &mut state);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
