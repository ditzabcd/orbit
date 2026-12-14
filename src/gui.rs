use crate::{
    Adb, Config,
    actions::{Action, execute},
    ui::{KEYS, Model, NAV, size},
};
use anyhow::{Result, ensure};
use eframe::egui::{self, Color32, Key, RichText, ScrollArea, Ui, vec2};
use std::time::Duration;

pub fn run(a: Adb, c: Config) -> Result<()> {
    ensure!(
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some(),
        "No display. Open a graphical session or use -tui"
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1032., 620.])
            .with_min_inner_size([440., 420.]),
        ..Default::default()
    };
    eframe::run_native(
        "ORBIT",
        options,
        Box::new(move |cc| {
            let mut fonts = egui::FontDefinitions::default();
            for path in [
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
            ] {
                if let Ok(bytes) = std::fs::read(path) {
                    fonts
                        .font_data
                        .insert("System".into(), egui::FontData::from_owned(bytes).into());
                    fonts
                        .families
                        .get_mut(&egui::FontFamily::Proportional)
                        .unwrap()
                        .insert(0, "System".into());
                    break;
                }
            }
            cc.egui_ctx.set_fonts(fonts);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.item_spacing = egui::vec2(8., 6.);
                s.spacing.button_padding = vec2(10., 6.);
                s.spacing.interact_size.y = 28.;
                s.animation_time = 0.1;
            });
            Ok(Box::new(Desktop(Model::new(a, c))))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Open desktop failed. Check display and OpenGL support. {e}"))
}
struct Desktop(Model);

const CORAL: Color32 = Color32::from_rgb(255, 116, 121);
const RUBY: Color32 = Color32::from_rgb(190, 32, 56);

fn visuals(light: bool) -> egui::Visuals {
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    let shade = |dark, pale| if light { pale } else { dark };
    let rgb = Color32::from_rgb;
    let accent = shade(CORAL, RUBY);
    let ink = shade(rgb(249, 242, 244), rgb(40, 28, 34));
    let line = shade(rgb(60, 48, 56), rgb(222, 210, 214));
    let hover = shade(rgb(79, 43, 55), rgb(255, 227, 230));
    v.panel_fill = shade(rgb(24, 21, 27), rgb(255, 251, 251));
    v.window_fill = v.panel_fill;
    v.faint_bg_color = shade(rgb(34, 29, 36), rgb(249, 241, 243));
    v.extreme_bg_color = shade(rgb(16, 14, 19), rgb(247, 240, 242));
    v.override_text_color = Some(ink);
    v.selection.bg_fill = shade(rgb(104, 34, 50), rgb(255, 214, 220));
    v.selection.stroke = egui::Stroke::new(1.5, accent);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1., line);
    v.widgets.noninteractive.fg_stroke.color = shade(rgb(197, 178, 188), rgb(98, 81, 93));
    let button = shade(rgb(48, 40, 49), rgb(241, 230, 233));
    for (widget, fill, edge) in [
        (&mut v.widgets.inactive, button, line),
        (&mut v.widgets.hovered, hover, accent),
        (&mut v.widgets.active, v.selection.bg_fill, accent),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = egui::Stroke::new(1., edge);
        widget.corner_radius = egui::CornerRadius::same(8);
        widget.fg_stroke.color = ink;
        widget.expansion = 0.;
    }
    v
}

// Small pen paths in an 18-point square. Navigation and file rows share the same marks.
fn icon(ui: &Ui, center: egui::Pos2, kind: usize, color: Color32) {
    let start = center - vec2(9., 9.);
    let pen = egui::Stroke::new(1.5, color);
    let path = |points: &[(i8, i8)]| {
        let points = points
            .iter()
            .map(|&(x, y)| start + vec2(x as f32, y as f32))
            .collect();
        ui.painter().add(egui::Shape::line(points, pen));
    };
    let outline = |x, y, w, h| {
        ui.painter().rect_stroke(
            egui::Rect::from_min_size(start + vec2(x, y), vec2(w, h)),
            2,
            pen,
            egui::StrokeKind::Inside,
        );
    };
    match kind {
        0 => {
            path(&[
                (1, 14),
                (1, 4),
                (6, 4),
                (8, 6),
                (17, 6),
                (17, 15),
                (1, 15),
                (1, 14),
            ]);
            path(&[(2, 8), (16, 8)]);
        }
        1 => {
            for x in [2., 10.] {
                for y in [2., 10.] {
                    outline(x, y, 6., 6.);
                }
            }
        }
        2 => {
            outline(4., 1., 10., 16.);
            path(&[(8, 14), (10, 14)]);
        }
        3 => {
            outline(1., 4., 14., 10.);
            path(&[(17, 8), (17, 10)]);
            path(&[(5, 7), (5, 11)]);
        }
        4 => path(&[(1, 10), (5, 10), (8, 3), (11, 15), (14, 9), (17, 9)]),
        5 => {
            outline(1., 2., 16., 12.);
            path(&[(9, 14), (9, 16)]);
            path(&[(6, 16), (12, 16)]);
        }
        6 => {
            path(&[(1, 7), (5, 5), (9, 4), (13, 5), (17, 7)]);
            path(&[(4, 10), (9, 8), (14, 10)]);
            ui.painter()
                .circle_filled(center + vec2(0., 4.), 1.6, color);
        }
        7 => {
            outline(1., 4., 16., 12.);
            ui.painter().circle_stroke(center + vec2(0., 1.), 3., pen);
            path(&[(6, 2), (12, 2)]);
        }
        8 => {
            path(&[(2, 4), (7, 9), (2, 14)]);
            path(&[(9, 14), (16, 14)]);
        }
        9 => {
            for (y, x) in [(5, 6), (13, 12)] {
                path(&[(1, y), (x - 2, y)]);
                path(&[(x + 2, y), (17, y)]);
                ui.painter()
                    .circle_stroke(start + vec2(x as f32, y as f32), 2., pen);
            }
        }
        _ => {
            outline(3., 1., 12., 16.);
            path(&[(6, 6), (12, 6)]);
            path(&[(6, 10), (10, 10)]);
        }
    }
}

fn navigation(ui: &mut Ui, m: &mut Model) {
    let accent = ui.visuals().selection.stroke.color;
    let muted = ui.visuals().widgets.noninteractive.fg_stroke.color;
    for (i, name) in NAV.iter().enumerate() {
        if let Some(section) = match i {
            0 => Some("WORKSPACE"),
            2 => Some("MONITOR"),
            7 => Some("TOOLS"),
            _ => None,
        } {
            ui.add_space(8.);
            ui.label(
                RichText::new(format!("   {section}"))
                    .size(10.)
                    .color(muted),
            );
        }
        let selected = i == m.page;
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.), egui::Sense::click());
        let color = if selected { accent } else { muted };
        if selected || response.hovered() || response.has_focus() {
            let fill = if selected {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.bg_fill
            };
            ui.painter().rect_filled(rect, 9, fill);
        }
        if selected {
            ui.painter().rect_filled(
                egui::Rect::from_center_size(rect.left_center() + vec2(2., 0.), vec2(3., 16.)),
                2,
                accent,
            );
        }
        icon(ui, rect.left_center() + vec2(20., 0.), i, color);
        ui.painter().text(
            rect.left_center() + vec2(38., 0.),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(13.),
            ui.visuals().text_color(),
        );
        if response.clicked() {
            m.page(i)
        }
    }
}

fn pane(ui: &mut Ui, m: &mut Model, i: usize, narrow: bool) {
    let p = &mut m.panes[i];
    let mut open = false;
    let mut up = false;
    let mut path = false;
    let accent = ui.visuals().selection.stroke.color;
    let muted = ui.visuals().widgets.noninteractive.fg_stroke.color;
    if !narrow {
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(20., 28.), egui::Sense::hover());
            icon(
                ui,
                rect.center(),
                [5, 2][i],
                if i == m.side { accent } else { muted },
            );
            if ui
                .selectable_label(
                    i == m.side,
                    RichText::new(["Computer", "Android"][i]).size(16.).strong(),
                )
                .clicked()
            {
                m.side = i
            }
            let count = if p.selected.is_empty() {
                format!("{} items", p.rows.len())
            } else {
                format!("{} marked", p.selected.len())
            };
            ui.colored_label(muted, count);
        });
    }
    ui.horizontal(|ui| {
        up = ui.button("↑").on_hover_text("Parent directory").clicked();
        let label = RichText::new(&p.dir).color(if i == m.side { accent } else { muted });
        path = ui
            .add(egui::Button::new(label).truncate().frame(false))
            .on_hover_text(&p.dir)
            .clicked();
    });
    if ui
        .add(
            egui::TextEdit::singleline(&mut p.filter)
                .hint_text("Filter by name")
                .margin(egui::Margin::symmetric(10, 7))
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        p.index = 0;
        m.side = i;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new(if p.by_size { "Name" } else { "Name  ↑" }).color(muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button(if p.by_size {
                    "Size  ↓"
                } else {
                    "Sort by size"
                })
                .on_hover_text("Toggle name / size order")
                .clicked()
            {
                p.by_size = !p.by_size;
                p.sort();
                p.index = 0;
                m.side = i;
            }
        });
    });
    let mut clicked = None;
    let rows = p.visible();
    if rows.is_empty() {
        ui.add_space(24.);
        ui.vertical_centered(|ui| {
            ui.colored_label(
                muted,
                if !p.filter.is_empty() {
                    "No matching files"
                } else if m.error {
                    "No files to display"
                } else {
                    "Empty folder"
                },
            );
        });
    }
    ScrollArea::vertical()
        .id_salt(i)
        .show_rows(ui, 28., rows.len(), |ui, range| {
            for j in range {
                let e = rows[j];
                ui.horizontal(|ui| {
                    let mut marked = p.selected.contains(&e.name);
                    if ui.checkbox(&mut marked, "").changed() {
                        clicked = Some((j, true));
                    }
                    let (icon_rect, _) =
                        ui.allocate_exact_size(vec2(18., 28.), egui::Sense::hover());
                    icon(
                        ui,
                        icon_rect.center(),
                        if e.dir { 0 } else { 10 },
                        if e.dir { accent } else { muted },
                    );
                    let width = (ui.available_width() - 84.).max(24.);
                    let active = j == p.index && i == m.side;
                    let name = if active {
                        format!("›  {}", e.name)
                    } else {
                        e.name.clone()
                    };
                    let label = egui::SelectableLabel::new(active || marked, name);
                    let response = ui
                        .allocate_ui_with_layout(
                            vec2(width, 28.),
                            egui::Layout::top_down_justified(egui::Align::Min),
                            |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                ui.add(label)
                            },
                        )
                        .inner
                        .on_hover_text(&e.name);
                    if response.clicked() {
                        clicked = Some((j, ui.input(|x| x.modifiers.command)));
                    }
                    if response.double_clicked() {
                        open = true;
                        clicked = Some((j, false));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(size(e.size)).color(muted).monospace())
                    });
                });
            }
        });
    if let Some((j, mark)) = clicked {
        m.side = i;
        p.index = j;
        if mark {
            p.mark();
        }
    }
    if path {
        m.side = i;
        let dir = p.dir.clone();
        m.ask("Path", &dir);
    } else if up {
        m.side = i;
        m.up()
    } else if open {
        m.open()
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let m = &mut self.0;
        m.tick();
        let light = m.cfg.theme == "light";
        let v = visuals(light);
        let accent = v.selection.stroke.color;
        let surface = v.faint_bg_color;
        let bar = egui::Frame::new().inner_margin(12).fill(surface);
        if ctx.style().visuals != v {
            ctx.set_visuals(v);
        }
        if ctx.input(|x| x.key_pressed(Key::Escape)) {
            m.escape()
        }
        if m.prompt.is_empty() && !m.busy() {
            if ctx.input(|x| x.modifiers.command && x.key_pressed(Key::K)) {
                m.ask("Command", "")
            } else if !m.picker && !m.help && m.report.is_empty() && m.page == 0 {
                if ctx.input(|x| x.key_pressed(Key::F5)) {
                    m.copy(false, None)
                }
                let files = ctx.input(|x| {
                    x.raw
                        .dropped_files
                        .iter()
                        .filter_map(|x| x.path.as_ref().map(|p| p.display().to_string()))
                        .collect::<Vec<_>>()
                });
                if !files.is_empty() {
                    m.copy(false, Some(files));
                }
            }
        }
        let narrow = ctx.screen_rect().width() < 780.;
        egui::TopBottomPanel::top("header")
            .frame(bar)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(30., 32.), egui::Sense::hover());
                    ui.painter().circle_stroke(rect.center(), 11., (2., accent));
                    ui.painter().circle_filled(rect.center(), 4., accent);
                    ui.painter()
                        .circle_filled(rect.center() + vec2(9., -7.), 4., accent);
                    ui.label(
                        RichText::new("ORBIT")
                            .strong()
                            .extra_letter_spacing(2.)
                            .size(18.),
                    );
                    ui.add_space(if narrow { 0. } else { 32. });
                    let device = if m.picker { "Devices" } else { &m.label };
                    if ui
                        .add(egui::Button::new(device).truncate())
                        .on_hover_text(device)
                        .clicked()
                    {
                        m.escape();
                        m.discover(false)
                    }
                    if ui.button("Refresh").clicked() {
                        m.refresh()
                    }
                    if ui
                        .button(
                            RichText::new(if narrow { "Ctrl K" } else { "Command   Ctrl K" })
                                .color(accent),
                        )
                        .on_hover_text("Run an ORBIT command")
                        .clicked()
                    {
                        m.ask("Command", "")
                    }
                    if ui.button("Keys").clicked() {
                        m.help = !m.help
                    }
                });
            });
        egui::TopBottomPanel::bottom("status")
            .frame(bar)
            .show(ctx, |ui| {
                if !m.prompt.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&m.prompt);
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut m.input)
                                .password(m.prompt == "Pairing code")
                                .desired_width(300.),
                        );
                        r.request_focus();
                        if ui.button("Run").clicked() || ui.input(|x| x.key_pressed(Key::Enter)) {
                            m.submit()
                        }
                        if ui.button("Cancel").clicked() {
                            m.escape()
                        }
                    });
                } else if m.busy() || m.sampling.is_some() {
                    ui.horizontal(|ui| {
                        ui.label(m.status());
                        if ui.button("Cancel / Stop").clicked() {
                            m.cancel()
                        }
                    });
                } else if !m.picker && !m.help && m.page == 0 && m.report.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if m.side == 0 {
                                        "Copy to Android  →"
                                    } else {
                                        "←  Copy to computer"
                                    })
                                    .strong()
                                    .color(Color32::WHITE),
                                )
                                .fill(RUBY)
                                .min_size(vec2(155., 34.)),
                            )
                            .clicked()
                        {
                            m.copy(false, None)
                        }
                        if ui.button("Move").clicked() {
                            m.copy(true, None)
                        }
                        if ui.button("New folder").clicked() {
                            m.ask("New folder", "")
                        }
                        if ui.button("Rename").clicked() {
                            m.ask("Rename", "")
                        }
                        if ui.button(RichText::new("Delete").color(accent)).clicked() {
                            m.delete()
                        }
                        let mut folders = |ui: &mut Ui| {
                            if ui.button("Back").clicked() {
                                m.history(true)
                            }
                            if ui.button("Forward").clicked() {
                                m.history(false)
                            }
                            if ui.button("Bookmark").clicked() {
                                m.bookmark(false)
                            }
                            if ui.button("Saved").clicked() {
                                m.bookmark(true)
                            }
                        };
                        if narrow {
                            ui.menu_button("Folders  ▾", folders);
                        } else {
                            folders(ui);
                        }
                    });
                }
                if !m.message.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if m.error && ui.button("Retry").clicked() {
                            m.retry()
                        }
                        ui.colored_label(
                            if m.error {
                                if light {
                                    RUBY
                                } else {
                                    Color32::from_rgb(255, 194, 129)
                                }
                            } else {
                                accent
                            },
                            &m.message,
                        );
                    });
                }
            });
        if !m.picker && !narrow {
            egui::SidePanel::left("nav")
                .exact_width(160.)
                .frame(egui::Frame::new().fill(surface).inner_margin(8))
                .resizable(false)
                .show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| navigation(ui, m));
                });
        }
        let content = egui::Frame::new()
            .inner_margin(14)
            .fill(ctx.style().visuals.panel_fill);
        if !m.picker && !narrow && !m.help && m.report.is_empty() {
            egui::SidePanel::left("left")
                .frame(content)
                .default_width(ctx.available_rect().width() / 2.)
                .width_range(280. ..=ctx.available_rect().width() - 280.)
                .show(ctx, |ui| pane(ui, m, 0, false));
        }
        egui::CentralPanel::default()
            .frame(content)
            .show(ctx, |ui| {
                if !m.picker && narrow {
                    ui.horizontal(|ui| {
                        ui.menu_button(format!("{}  ▾", NAV[m.page]), |ui| {
                            for (i, name) in NAV.iter().enumerate() {
                                if ui.button(*name).clicked() {
                                    m.page(i);
                                    ui.close_menu();
                                }
                            }
                        });
                        if !m.help && m.report.is_empty() {
                            ui.selectable_value(&mut m.side, 0, "Computer");
                            ui.selectable_value(&mut m.side, 1, "Android");
                            let p = &m.panes[m.side];
                            if !p.selected.is_empty() {
                                ui.colored_label(accent, format!("{} marked", p.selected.len()));
                            }
                        }
                    });
                }
                if m.help || !m.report.is_empty() {
                    ui.horizontal(|ui| {
                        ui.heading(if m.help {
                            "Shortcuts"
                        } else if m.confirm.is_some() {
                            "Review changes"
                        } else if m.page == 0 {
                            "Result"
                        } else {
                            NAV[m.page]
                        });
                        if ui.button("Back to files").clicked() {
                            m.escape()
                        }
                        if m.page == 4
                            && ui
                                .button(if m.sampling.is_none() {
                                    "Start (3s)"
                                } else {
                                    "Stop"
                                })
                                .clicked()
                        {
                            m.sample()
                        }
                    });
                    ui.separator();
                    ScrollArea::both().show(ui, |ui| {
                        ui.monospace(if m.help { KEYS } else { &m.report });
                    });
                } else if m.picker {
                    ui.add_space(12.);
                    ui.heading(RichText::new("Choose a device").color(accent));
                    ui.label("Enable USB debugging and approve this computer on your phone.");
                    ui.horizontal_wrapped(|ui| {
                        for (label, command) in [
                            ("Pair", "pair "),
                            ("Connect", "connect "),
                            ("Disconnect", "disconnect "),
                            ("Doctor", "doctor"),
                        ] {
                            if ui.button(label).clicked() {
                                m.ask("Command", command)
                            }
                        }
                    });
                    ui.separator();
                    ScrollArea::vertical().show(ui, |ui| {
                        if m.devices.is_empty() {
                            ui.label("No devices found. Connect a phone and select Refresh.");
                        }
                        for d in m.devices.clone() {
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(24., 36.), egui::Sense::hover());
                                icon(ui, rect.center(), 2, accent);
                                if ui
                                    .add_enabled(
                                        d.state == "device",
                                        egui::Button::new(d.label()).wrap(),
                                    )
                                    .clicked()
                                {
                                    m.select(d)
                                }
                            });
                        }
                    });
                } else if narrow {
                    pane(ui, m, m.side, true)
                } else {
                    pane(ui, m, 1, false)
                }
            });
        if m.shell {
            m.shell = false;
            if let Err(e) = execute(&mut m.adb, &mut m.cfg, &Action::Shell, false, false, None) {
                m.failure(e)
            }
        }
        if m.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(next) = m.sampling {
            ctx.request_repaint_after(next.saturating_duration_since(std::time::Instant::now()));
        }
    }
}
