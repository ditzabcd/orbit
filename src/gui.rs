use crate::{
    Adb, Config,
    actions::{Action, execute},
    ui::{KEYS, Model, NAV, size},
};
use anyhow::{Result, ensure};
use eframe::egui::{self, Color32, Key, RichText, ScrollArea, Ui};
use std::time::Duration;

pub fn run(a: Adb, c: Config) -> Result<()> {
    ensure!(
        !cfg!(target_os = "linux")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some(),
        "No display. Open a graphical session or use -tui"
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1032., 620.])
            .with_min_inner_size([440., 320.]),
        ..Default::default()
    };
    eframe::run_native(
        "ORBIT",
        options,
        Box::new(move |cc| {
            let mut fonts = egui::FontDefinitions::default();
            for path in [
                r"C:\Windows\Fonts\segoeui.ttf",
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
                s.spacing.button_padding = egui::vec2(8., 4.);
                s.spacing.interact_size.y = 24.;
                s.animation_time = 0.;
            });
            Ok(Box::new(Desktop(Model::new(a, c))))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Open desktop failed. Check display and OpenGL support. {e}"))
}
struct Desktop(Model);
fn pane(ui: &mut Ui, m: &mut Model, i: usize) {
    let p = &mut m.panes[i];
    let mut open = false;
    let mut up = false;
    let mut path = false;
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(i == m.side, ["COMPUTER", "ANDROID"][i])
            .clicked()
        {
            m.side = i
        }
        if ui.small_button("Up").clicked() {
            up = true
        }
        if ui.small_button("Sort").clicked() {
            p.by_size = !p.by_size;
            p.sort();
        }
        ui.label(format!("{} marked", p.selected.len()));
    });
    if ui
        .add(egui::Button::new(&p.dir).truncate())
        .on_hover_text(&p.dir)
        .clicked()
    {
        path = true
    }
    if ui
        .add(
            egui::TextEdit::singleline(&mut p.filter)
                .hint_text("Filter")
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        p.index = 0;
        m.side = i;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label("Size")
        });
    });
    let mut clicked = None;
    let rows = p.visible();
    ScrollArea::vertical()
        .id_salt(i)
        .show_rows(ui, 24., rows.len(), |ui, range| {
            for j in range {
                let e = rows[j];
                ui.horizontal(|ui| {
                    let mut marked = p.selected.contains(&e.name);
                    if ui.checkbox(&mut marked, "").changed() {
                        clicked = Some((j, true));
                    }
                    let width = (ui.available_width() - 90.).max(24.);
                    let active = j == p.index && i == m.side;
                    let prefix = if active { "> " } else { "  " };
                    let suffix = if e.dir { "/" } else { "" };
                    let name = format!("{prefix}{}{suffix}", e.name);
                    let label = egui::SelectableLabel::new(active || marked, name);
                    let response = ui
                        .allocate_ui_with_layout(
                            egui::vec2(width, 24.),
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
                        ui.monospace(size(e.size))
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
        let accent = if light {
            Color32::from_rgb(9, 91, 76)
        } else {
            Color32::from_rgb(121, 214, 189)
        };
        let mut v = if light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        if !light {
            v.panel_fill = Color32::from_rgb(18, 21, 24);
            v.extreme_bg_color = Color32::from_rgb(26, 30, 34);
            v.override_text_color = Some(Color32::from_rgb(232, 235, 237));
        }
        v.selection.bg_fill = Color32::from_rgb(36, 85, 76);
        if ctx.style().visuals != v {
            ctx.set_visuals(v);
        }
        if m.busy() || m.sampling.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if ctx.input(|x| x.key_pressed(Key::Escape)) {
            m.escape()
        }
        if m.prompt.is_empty() && !m.busy() {
            if ctx.input(|x| x.modifiers.command && x.key_pressed(Key::K)) {
                m.ask("Command", "")
            }
            if !m.picker {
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
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(24., 24.), egui::Sense::hover());
                ui.painter().circle_stroke(rect.center(), 8., (1.5, accent));
                ui.painter()
                    .circle_filled(rect.center() + egui::vec2(6., -5.), 3., accent);
                ui.label(RichText::new("ORBIT").strong().color(accent).size(18.));
                ui.separator();
                if ui
                    .button(if m.picker { "Devices" } else { &m.label })
                    .clicked()
                {
                    m.escape();
                    m.discover(false)
                }
                if ui.button("Refresh").clicked() {
                    m.refresh()
                }
                if ui.button("Command   Ctrl K").clicked() {
                    m.ask("Command", "")
                }
                if ui.button("Keys").clicked() {
                    m.help = !m.help
                }
            });
            ui.add_space(8.);
        });
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.add_space(6.);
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
            } else if !m.picker && m.page == 0 && m.report.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(
                            RichText::new(if m.side == 0 {
                                "Copy to Android  →"
                            } else {
                                "←  Copy to computer"
                            })
                            .color(accent),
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
                    if ui.button("Delete").clicked() {
                        m.delete()
                    }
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
                });
            }
            if !m.message.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if m.error && ui.button("Retry").clicked() {
                        m.retry()
                    }
                    ui.colored_label(
                        if m.error {
                            Color32::from_rgb(241, 142, 119)
                        } else {
                            accent
                        },
                        &m.message,
                    );
                });
            }
            ui.add_space(6.);
        });
        if !m.picker {
            egui::SidePanel::left("nav")
                .width_range(120. ..=200.)
                .default_width(136.)
                .resizable(true)
                .show(ctx, |ui| {
                    ui.add_space(8.);
                    for (i, s) in NAV.iter().enumerate() {
                        if ui.selectable_label(m.page == i, *s).clicked() {
                            m.page(i)
                        }
                        ui.add_space(6.);
                    }
                });
        }
        if !m.picker && !narrow && !m.help && m.report.is_empty() {
            egui::SidePanel::left("left")
                .default_width(425.)
                .width_range(260. ..=ctx.available_rect().width() - 260.)
                .show(ctx, |ui| {
                    ui.add_space(6.);
                    pane(ui, m, 0)
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            if m.help || !m.report.is_empty() {
                ui.horizontal(|ui| {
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
                ScrollArea::both().show(ui, |ui| {
                    ui.monospace(if m.help { KEYS } else { &m.report });
                });
            } else if m.picker {
                ui.heading("Choose a device");
                ui.label("Enable USB debugging and approve this computer on your phone.");
                for d in m.devices.clone() {
                    if ui.button(d.label()).clicked() {
                        m.select(d)
                    }
                }
                for s in ["pair ", "connect ", "disconnect ", "doctor"] {
                    if ui.button(s).clicked() {
                        m.ask("Command", s)
                    }
                }
            } else if narrow {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut m.side, 0, "Computer");
                    ui.selectable_value(&mut m.side, 1, "Android");
                });
                pane(ui, m, m.side)
            } else {
                pane(ui, m, 1)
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
        }
    }
}
