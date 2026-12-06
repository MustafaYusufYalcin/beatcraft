//! Channel rack (step sequencer) and channel settings window.

use crate::app::{App, Focus};
use crate::edit;
use crate::engine::Cmd;
use crate::model::*;
use crate::widgets::{self, col};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind};

impl App {
    pub fn channel_rack(&mut self, ctx: &egui::Context) {
        let mut open = self.show_rack;
        let pat_name = self.project.patterns[self.current_pattern].name.clone();
        egui::Window::new(format!("Channel rack  ·  {pat_name}"))
            .id(egui::Id::new("rack"))
            .open(&mut open)
            .default_pos(pos2(204.0, 266.0))
            .default_width(640.0)
            .resizable(false)
            .collapsible(true)
            .show(ctx, |ui| self.rack_contents(ui));
        self.show_rack = open;
    }

    fn rack_contents(&mut self, ui: &mut egui::Ui) {
        let pi = self.current_pattern;
        let steps = self.project.patterns[pi].steps;
        let pat_len = self.project.patterns[pi].length_ticks();
        let play_step = if self.playing && !self.song_mode { Some((self.pos_ticks as u32 % pat_len) / STEP_TICKS) } else { None };
        let mut new_steps: Option<usize> = None;
        // header: swing + steps + graph editor
        ui.horizontal(|ui| {
            ui.label(RichText::new("Swing").size(11.0).color(col::DIM));
            if widgets::knob(ui, &mut self.project.swing, 0.0, 1.0, 0.0, 20.0, Color32::from_rgb(0x7a, 0xb8, 0xe8), "Swing") {
                self.project.swing = snap_swing(self.project.swing);
                self.mark();
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Steps").size(11.0).color(col::DIM));
            for n in [16usize, 32, 64] {
                if widgets::flat_button(ui, &n.to_string(), steps == n, 26.0, 18.0, col::ACCENT).clicked() {
                    // Applied after the grid: the grid below is laid out for `steps` this frame.
                    new_steps = Some(n);
                }
            }
            ui.add_space(8.0);
            if widgets::flat_button(ui, "Graph", self.show_graph, 44.0, 18.0, col::GREEN).on_hover_text("Toggle velocity graph editor for the selected channel").clicked() {
                self.show_graph = !self.show_graph;
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Drag steps to paint · Shift+drag selects · right-drag clears · right-click LED to solo").size(10.0).color(col::DIM));
        });
        ui.add_space(2.0);
        let step_w = if steps > 32 {
            11.0
        } else if steps > 16 {
            15.0
        } else {
            22.0
        };
        let mut remove: Option<usize> = None;
        let mut clone_idx: Option<usize> = None;
        let mut move_op: Option<(usize, usize)> = None;
        let mut solo_toggle: Option<usize> = None;
        let mut unmute_all = false;
        let mut preview: Option<usize> = None;
        let any_solo = self.project.channels.iter().any(|c| c.solo);
        let pointer_down = ui.input(|i| i.pointer.primary_down() || i.pointer.secondary_down());
        if !pointer_down {
            self.step_paint = None;
            self.rack_drag = None;
        }
        let n_ch = self.project.channels.len();
        egui::ScrollArea::both().max_height(320.0).show(ui, |ui| {
            for ci in 0..n_ch {
                let sel = ci == self.selected_channel;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let ch = &mut self.project.channels[ci];
                    let active_audio = !ch.mute && (!any_solo || ch.solo);
                    // mute / solo LED
                    let led_col = if ch.solo { col::ACCENT } else { col::GREEN };
                    let led_resp = widgets::led(ui, active_audio, led_col, 14.0).on_hover_text("Click: mute / unmute · Right-click: solo");
                    if led_resp.clicked() {
                        ch.mute = !ch.mute;
                        self.dirty = true;
                    }
                    if led_resp.secondary_clicked() {
                        solo_toggle = Some(ci);
                    }
                    let c = widgets::rgb(ch.color);
                    if widgets::knob(ui, &mut ch.pan, -1.0, 1.0, 0.0, 18.0, c, "Pan") {
                        self.dirty = true;
                    }
                    if widgets::knob(ui, &mut ch.volume, 0.0, 1.0, CHANNEL_DEFAULT_VOLUME, 18.0, c, "Volume") {
                        self.dirty = true;
                    }
                    // mixer route
                    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::click_and_drag());
                    ui.painter().rect_filled(r, 2.0, col::LCD);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        if ch.insert == 0 { "M".to_string() } else { ch.insert.to_string() },
                        FontId::monospace(11.0),
                        col::LCD_TEXT,
                    );
                    if resp.dragged() {
                        let d = (-resp.drag_delta().y / 4.0).round() as i32;
                        ch.insert = (ch.insert as i32 + d).clamp(0, MIXER_INSERTS as i32) as usize;
                        self.dirty = true;
                    }
                    if resp.clicked() {
                        self.selected_insert = ch.insert;
                        self.show_mixer = true;
                    }
                    resp.on_hover_text("Mixer track (drag to change, click to show)");
                    // name
                    let (r, resp) = ui.allocate_exact_size(vec2(108.0, 22.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        3.0,
                        if sel {
                            widgets::shade(c, 0.55)
                        } else if resp.hovered() {
                            col::PANEL_HI
                        } else {
                            col::STEP_A
                        },
                    );
                    p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), 2.0, c);
                    if sel {
                        p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, c), StrokeKind::Inside);
                    }
                    p.text(r.left_center() + vec2(9.0, 0.0), Align2::LEFT_CENTER, &ch.name, FontId::proportional(12.0), if active_audio { Color32::WHITE } else { col::DIM });
                    if resp.clicked() {
                        self.selected_channel = ci;
                        self.selected_insert = self.project.channels[ci].insert;
                        self.focus = Focus::Rack;
                        self.send(Cmd::Preview { ch: ci, key: ROOT_KEY });
                    }
                    if resp.double_clicked() {
                        self.show_channel = true;
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Open in piano roll").clicked() {
                            self.selected_channel = ci;
                            self.show_piano = true;
                            ui.close();
                        }
                        if ui.button("Channel settings").clicked() {
                            self.selected_channel = ci;
                            self.show_channel = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(if self.project.channels[ci].solo { "Unsolo channel" } else { "Solo channel" }).clicked() {
                            solo_toggle = Some(ci);
                            ui.close();
                        }
                        if ui.button("Unmute all channels").clicked() {
                            unmute_all = true;
                            ui.close();
                        }
                        ui.separator();
                        for (label, every) in [("Fill every 2 steps", 2usize), ("Fill every 4 steps", 4), ("Fill every 8 steps", 8)] {
                            if ui.button(label).clicked() {
                                let p = &mut self.project.patterns[pi];
                                for (i, s) in p.data[ci].steps.iter_mut().enumerate() {
                                    *s = if i % every == 0 { 0.8 } else { 0.0 };
                                }
                                self.dirty = true;
                                ui.close();
                            }
                        }
                        if ui.button("Randomize steps").clicked() {
                            self.humanize_seed = self.humanize_seed.wrapping_mul(1664525).wrapping_add(1013904223);
                            let mut seed = self.humanize_seed ^ (ci as u32 * 7919);
                            let p = &mut self.project.patterns[pi];
                            for (i, s) in p.data[ci].steps.iter_mut().enumerate() {
                                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                                let r = (seed >> 16) as f32 / 65535.0;
                                let prob = if i % 4 == 0 {
                                    0.6
                                } else if i % 2 == 0 {
                                    0.38
                                } else {
                                    0.22
                                };
                                *s = if r < prob { (0.55 + (r / prob) * 0.45).clamp(0.4, 1.0) } else { 0.0 };
                            }
                            self.dirty = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Clone channel").clicked() {
                            clone_idx = Some(ci);
                            ui.close();
                        }
                        if ci > 0 && ui.button("Move up").clicked() {
                            move_op = Some((ci, ci - 1));
                            ui.close();
                        }
                        if ci + 1 < n_ch && ui.button("Move down").clicked() {
                            move_op = Some((ci, ci + 1));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Clear").clicked() {
                            let p = &mut self.project.patterns[pi];
                            p.data[ci].steps.iter_mut().for_each(|s| *s = 0.0);
                            p.data[ci].notes.clear();
                            self.dirty = true;
                            ui.close();
                        }
                        if ui.button("Delete channel").clicked() {
                            remove = Some(ci);
                            ui.close();
                        }
                    });
                    // steps or note preview
                    let has_notes = !self.project.patterns[pi].data[ci].notes.is_empty();
                    let w = step_w * steps as f32 + (steps / 4) as f32 * 2.0;
                    if has_notes {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, 3.0, col::DARK);
                        let d = &self.project.patterns[pi].data[ci];
                        let total = (steps as u32 * STEP_TICKS).max(1) as f32;
                        let (lo, hi) = d.notes.iter().fold((127u8, 0u8), |(a, b), n| (a.min(n.key), b.max(n.key)));
                        let span = (hi - lo).max(6) as f32;
                        for n in &d.notes {
                            let x0 = r.left() + n.start as f32 / total * r.width();
                            let x1 = r.left() + (n.start + n.len) as f32 / total * r.width();
                            let y = r.bottom() - 4.0 - (n.key - lo) as f32 / span * (r.height() - 8.0);
                            let nc = if n.muted { col::DIM } else { c };
                            p.rect_filled(Rect::from_min_max(pos2(x0, y - 1.5), pos2(x1.min(r.right()) - 1.0, y + 1.5)), 1.0, nc);
                        }
                        if let Some(s) = play_step {
                            let x = r.left() + (s as f32 + 0.5) / steps as f32 * r.width();
                            p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0_f32, col::ACCENT));
                        }
                        if resp.on_hover_text("This channel uses the piano roll — click to open it").clicked() {
                            self.selected_channel = ci;
                            self.show_piano = true;
                        }
                    } else {
                        for si in 0..steps {
                            if si > 0 && si % 4 == 0 {
                                ui.add_space(-1.0);
                            }
                            let (r, resp) = ui.allocate_exact_size(vec2(step_w - 2.0, 22.0), Sense::click_and_drag());
                            let vel = self.project.patterns[pi].data[ci].steps[si];
                            let base = if (si / 4) % 2 == 0 { col::STEP_A } else { col::STEP_B };
                            let p = ui.painter();
                            let fill = if vel > 0.0 {
                                widgets::shade(col::STEP_ON, 0.55 + 0.45 * vel)
                            } else if resp.hovered() {
                                widgets::shade(base, 1.25)
                            } else {
                                base
                            };
                            p.rect_filled(r, 2.0, fill);
                            if vel > 0.0 {
                                // top channel colour strip + proportional velocity bar inside the step
                                p.rect_filled(Rect::from_min_size(pos2(r.left() + 2.0, r.top() + 2.0), vec2(r.width() - 4.0, 2.5)), 0.0, c);
                                let vh = ((r.height() - 7.0) * vel).max(2.0);
                                p.rect_filled(
                                    Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 1.5 - vh), pos2(r.right() - 2.0, r.bottom() - 1.5)),
                                    1.0,
                                    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 70),
                                );
                            }
                            if self.rack_sel.is_some_and(|(owner, rect)| owner == pi && rect.contains(ci, si)) {
                                p.rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 38));
                                p.rect_stroke(r, 2.0, Stroke::new(1.0_f32, col::ACCENT), StrokeKind::Inside);
                            }
                            if play_step == Some(si as u32) {
                                p.rect_stroke(r, 2.0, Stroke::new(1.5_f32, col::ACCENT), StrokeKind::Inside);
                            }
                            let d = &mut self.project.patterns[pi].data[ci];
                            let (prim_down, prim_pressed, sec_pressed, range_mod) =
                                ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.pointer.secondary_pressed(), i.modifiers.shift || i.modifiers.command));
                            let hovered_ptr = resp.hovered() || ui.input(|i| i.pointer.interact_pos().is_some_and(|pos| r.contains(pos)));
                            if let Some(anchor) = self.rack_drag {
                                // a selection drag: the rectangle follows the pointer and nothing is painted
                                if hovered_ptr && prim_down {
                                    self.rack_sel = Some((pi, edit::StepRect::between(anchor, (ci, si))));
                                }
                            } else if hovered_ptr && prim_pressed && range_mod {
                                self.rack_drag = Some((ci, si));
                                self.rack_sel = Some((pi, edit::StepRect::between((ci, si), (ci, si))));
                                self.rack_cursor = (ci, si);
                                self.focus = Focus::Rack;
                                self.selected_channel = ci;
                            } else if hovered_ptr && prim_pressed {
                                let target = if vel > 0.0 { 0.0 } else { 0.8 };
                                d.steps[si] = target;
                                self.step_paint = Some((ci, target));
                                self.selected_channel = ci;
                                self.rack_sel = None;
                                self.rack_cursor = (ci, si);
                                self.focus = Focus::Rack;
                                if target > 0.0 && !self.playing {
                                    preview = Some(ci);
                                }
                                self.dirty = true;
                            } else if hovered_ptr && sec_pressed {
                                d.steps[si] = 0.0;
                                self.step_paint = Some((ci, 0.0));
                                self.rack_cursor = (ci, si);
                                self.focus = Focus::Rack;
                                self.dirty = true;
                            } else if hovered_ptr {
                                if let Some((pci, target)) = self.step_paint {
                                    if pci == ci && (d.steps[si] - target).abs() > 1e-4 {
                                        d.steps[si] = target;
                                        self.dirty = true;
                                    }
                                }
                            }
                            if resp.hovered() && vel > 0.0 {
                                let s = ui.input(|i| i.raw_scroll_delta.y);
                                if s != 0.0 {
                                    d.steps[si] = (vel + s.signum() * 0.05).clamp(0.05, 1.0);
                                    self.dirty = true;
                                }
                            }
                        }
                    }
                });
            }
        });
        // inline Graph Editor for selected channel step velocities
        if self.show_graph && self.selected_channel < self.project.channels.len() {
            let ci = self.selected_channel;
            let ch_name = self.project.channels[ci].name.clone();
            let c = widgets::rgb(self.project.channels[ci].color);
            ui.add_space(3.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("GRAPH EDITOR  ·  {ch_name} velocity")).size(10.0).color(col::ACCENT));
                ui.label(RichText::new("(drag bars to shape velocity, right-drag to mute step)").size(9.5).color(col::DIM));
            });
            let gh = 54.0;
            let gw = (step_w * steps as f32).max(240.0);
            let (gr, gresp) = ui.allocate_exact_size(vec2(gw, gh), Sense::click_and_drag());
            let p = ui.painter();
            p.rect_filled(gr, 3.0, col::DARKER);
            let bw = gr.width() / steps as f32;
            for (si, &vel) in self.project.patterns[pi].data[ci].steps.iter().enumerate().take(steps) {
                let x = gr.left() + si as f32 * bw;
                if si > 0 && si % 4 == 0 {
                    p.line_segment([pos2(x, gr.top()), pos2(x, gr.bottom())], Stroke::new(1.0_f32, col::GRID));
                }
                if vel > 0.0 {
                    let bh = (gh - 6.0) * vel;
                    let br = Rect::from_min_max(pos2(x + 1.5, gr.bottom() - 2.0 - bh), pos2(x + bw - 1.5, gr.bottom() - 2.0));
                    p.rect_filled(br, 1.5, widgets::shade(c, 0.65 + 0.35 * vel));
                    p.rect_filled(Rect::from_min_size(br.min, vec2(br.width(), 2.0)), 1.0, Color32::WHITE);
                }
                if play_step == Some(si as u32) {
                    p.rect_filled(Rect::from_min_max(pos2(x, gr.top()), pos2(x + bw, gr.top() + 2.0)), 0.0, col::ACCENT);
                }
            }
            if gresp.clicked() || gresp.dragged() {
                if let Some(pos) = gresp.interact_pointer_pos() {
                    let si = (((pos.x - gr.left()) / bw).floor() as isize).clamp(0, steps as isize - 1) as usize;
                    let sec = ui.input(|i| i.pointer.secondary_down());
                    let v = if sec { 0.0 } else { ((gr.bottom() - 2.0 - pos.y) / (gh - 6.0)).clamp(0.05, 1.0) };
                    self.project.patterns[pi].data[ci].steps[si] = v;
                    self.dirty = true;
                }
            }
        }
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.menu_button(RichText::new(" + Add channel ").color(col::ACCENT), |ui| {
                for k in InstKind::ALL {
                    if ui.button(k.label()).clicked() {
                        self.add_channel(k);
                        ui.close();
                    }
                }
            });
            ui.label(RichText::new(format!("{} channels · {} steps · keyboard octave {}", self.project.channels.len(), steps, self.octave)).size(10.0).color(col::DIM));
        });
        if let Some(ci) = preview {
            self.send(Cmd::Preview { ch: ci, key: ROOT_KEY });
        }
        if let Some(ci) = solo_toggle {
            let was = self.project.channels[ci].solo;
            for ch in &mut self.project.channels {
                ch.solo = false;
            }
            if !was {
                self.project.channels[ci].solo = true;
                self.project.channels[ci].mute = false;
            }
            self.mark();
        }
        if unmute_all {
            for ch in &mut self.project.channels {
                ch.mute = false;
                ch.solo = false;
            }
            self.mark();
        }
        if let Some(ci) = clone_idx {
            if let Some(new_i) = self.project.clone_channel(ci) {
                self.selected_channel = new_i;
                self.hint = format!("Cloned {}", self.project.channels[new_i].name);
                self.mark();
            }
        }
        if let Some((from, to)) = move_op {
            self.project.move_channel(from, to);
            if self.selected_channel == from {
                self.selected_channel = to;
            }
            self.mark();
        }
        if let Some(n) = new_steps {
            let nch = self.project.channels.len();
            self.project.patterns[pi].set_steps(n, nch);
            self.mark();
        }
        if let Some(ci) = remove {
            self.project.remove_channel(ci);
            self.selected_channel = self.selected_channel.min(self.project.channels.len() - 1);
            self.send(Cmd::Panic);
            self.mark();
        }
    }

    pub fn channel_settings(&mut self, ctx: &egui::Context) {
        let ci = self.selected_channel;
        if ci >= self.project.channels.len() {
            return;
        }
        let mut open = self.show_channel;
        let title = format!("Channel settings · {}", self.project.channels[ci].name);
        egui::Window::new(title).id(egui::Id::new("chset")).open(&mut open).default_pos(pos2(880.0, 140.0)).resizable(false).show(ctx, |ui| {
            let ch = &mut self.project.channels[ci];
            let c = widgets::rgb(ch.color);
            ui.horizontal(|ui| {
                ui.label("Name");
                if ui.text_edit_singleline(&mut ch.name).changed() {
                    self.dirty = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Instrument");
                egui::ComboBox::from_id_salt("kind").selected_text(ch.kind.label()).show_ui(ui, |ui| {
                    for k in InstKind::ALL {
                        if ui.selectable_label(ch.kind == k, k.label()).clicked() {
                            ch.kind = k;
                            ch.params = k.default_params();
                            self.dirty = true;
                        }
                    }
                });
            });
            ui.add_space(4.0);
            let drum = ch.kind.is_drum();
            ui.horizontal(|ui| {
                let mut knob = |ui: &mut egui::Ui, label: &str, v: &mut f32, min: f32, max: f32, def: f32| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if widgets::knob(ui, v, min, max, def, 34.0, c, label) {
                            self.dirty = true;
                        }
                        ui.label(RichText::new(label).size(10.0).color(col::DIM));
                    });
                };
                knob(ui, "VOL", &mut ch.volume, 0.0, 1.0, CHANNEL_DEFAULT_VOLUME);
                knob(ui, "PAN", &mut ch.pan, -1.0, 1.0, 0.0);
                knob(ui, "PITCH", &mut ch.pitch, -24.0, 24.0, 0.0);
                knob(ui, "TONE", &mut ch.params.tone, 0.0, 1.0, 0.5);
                if !drum {
                    knob(ui, "ATT", &mut ch.params.attack, 0.001, 2.0, 0.001);
                    knob(ui, "DEC", &mut ch.params.decay, 0.01, 3.0, 0.3);
                    knob(ui, "SUS", &mut ch.params.sustain, 0.0, 1.0, 0.0);
                    knob(ui, "REL", &mut ch.params.release, 0.01, 3.0, 0.1);
                    knob(ui, "CUT", &mut ch.params.cutoff, 0.0, 1.0, 1.0);
                    knob(ui, "RES", &mut ch.params.reso, 0.0, 0.95, 0.0);
                }
            });
            // little piano to audition
            ui.add_space(6.0);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(360.0), 40.0), Sense::click());
            let p = ui.painter();
            let keys = 24;
            let w = r.width() / keys as f32;
            for i in 0..keys {
                let k = 48 + i as u8;
                let black = matches!(k % 12, 1 | 3 | 6 | 8 | 10);
                let kr = Rect::from_min_size(pos2(r.left() + i as f32 * w, r.top()), vec2(w - 1.0, r.height()));
                p.rect_filled(kr, 2.0, if black { col::DARKER } else { Color32::from_rgb(0xd8, 0xdc, 0xde) });
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let i = ((pos.x - r.left()) / w) as u8;
                    self.send(Cmd::Preview { ch: ci, key: 48 + i });
                }
            }
        });
        self.show_channel = open;
    }
}
