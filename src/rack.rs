//! Channel rack (step sequencer) and channel settings window.

use crate::app::{App, Focus, FILE_ACCESS};
use crate::edit;
use crate::engine::Cmd;
use crate::glass;
use crate::glass::WindowExt as _;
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
            .glass(ctx)
            .show(ctx, |ui| {
                glass::window_surface(ui, egui::Id::new("rack"));
                self.rack_contents(ui)
            });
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
            ui.label(RichText::new("Swing").size(11.0).color(col::dim()));
            if widgets::knob(ui, &mut self.project.swing, 0.0, 1.0, 0.0, 20.0, Color32::from_rgb(0x7a, 0xb8, 0xe8), "Swing") {
                self.project.swing = snap_swing(self.project.swing);
                self.mark();
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Steps").size(11.0).color(col::dim()));
            for n in [16usize, 32, 64] {
                if widgets::flat_button(ui, &n.to_string(), steps == n, 26.0, 18.0, col::ACCENT).clicked() {
                    // Applied after the grid: the grid below is laid out for `steps` this frame.
                    new_steps = Some(n);
                }
            }
            ui.add_space(8.0);
            if widgets::flat_button(ui, "Graph", self.show_graph, 44.0, 18.0, col::GREEN)
                .on_hover_text("Show or hide the graph editor: velocity, pitch, pan and shift of the selected channel's steps")
                .clicked()
            {
                self.show_graph = !self.show_graph;
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Drag steps to paint · Shift+drag selects · right-drag clears · right-click LED to solo").size(10.0).color(col::dim()));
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
        // the x range of every step cell, from the first row that shows steps: the graph editor lines up with it
        let mut step_cols: Vec<(f32, f32)> = Vec::new();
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
                    let (changed, kresp) = widgets::knob_r(ui, &mut ch.pan, -1.0, 1.0, 0.0, 18.0, c, "Pan");
                    if changed {
                        self.dirty = true;
                    }
                    crate::playlist::automation_menu(&kresp, AutomationTarget::ChannelPan(ci), &mut self.auto_create);
                    let (changed, kresp) = widgets::knob_r(ui, &mut ch.volume, 0.0, 1.0, CHANNEL_DEFAULT_VOLUME, 18.0, c, "Volume");
                    if changed {
                        self.dirty = true;
                    }
                    crate::playlist::automation_menu(&kresp, AutomationTarget::ChannelVolume(ci), &mut self.auto_create);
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
                    let (r, resp) = ui.allocate_exact_size(vec2(108.0, 22.0), Sense::click_and_drag());
                    let resp = resp.on_hover_text("Click: select and preview · Double-click: settings · Drag up or down: move · Right-click: menu");
                    // Dragging the name up or down moves the channel by whole rows.
                    let row_h = r.height() + ui.spacing().item_spacing.y;
                    if resp.dragged() {
                        if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                            let to = (ci as f32 + ((pos.y - r.center().y) / row_h).round()).clamp(0.0, (n_ch - 1) as f32);
                            let y = r.center().y + (to - ci as f32) * row_h;
                            ui.painter().hline(r.left()..=r.right() + 200.0, y, Stroke::new(2.0_f32, col::ACCENT));
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                            let to = (ci as f32 + ((pos.y - r.center().y) / row_h).round()).clamp(0.0, (n_ch - 1) as f32) as usize;
                            if to != ci {
                                move_op = Some((ci, to));
                            }
                        }
                    }
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        3.0,
                        if sel {
                            widgets::shade(c, 0.55)
                        } else if resp.hovered() {
                            col::panel_hi()
                        } else {
                            col::step_a()
                        },
                    );
                    p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), 2.0, c);
                    if sel {
                        p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, c), StrokeKind::Inside);
                    }
                    p.text(r.left_center() + vec2(9.0, 0.0), Align2::LEFT_CENTER, &ch.name, FontId::proportional(12.0), if active_audio { Color32::WHITE } else { col::dim() });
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
                            p.data[ci].reset_step_params(0, usize::MAX);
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
                        p.rect_filled(r, 3.0, col::dark());
                        let d = &self.project.patterns[pi].data[ci];
                        let total = (steps as u32 * STEP_TICKS).max(1) as f32;
                        let (lo, hi) = d.notes.iter().fold((127u8, 0u8), |(a, b), n| (a.min(n.key), b.max(n.key)));
                        let span = (hi - lo).max(6) as f32;
                        for n in &d.notes {
                            let x0 = r.left() + n.start as f32 / total * r.width();
                            let x1 = r.left() + (n.start + n.len) as f32 / total * r.width();
                            let y = r.bottom() - 4.0 - (n.key - lo) as f32 / span * (r.height() - 8.0);
                            let nc = if n.muted { col::dim() } else { c };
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
                            if step_cols.len() == si {
                                step_cols.push((r.left(), r.right()));
                            }
                            let vel = self.project.patterns[pi].data[ci].steps[si];
                            let base = if (si / 4) % 2 == 0 { col::step_a() } else { col::step_b() };
                            let p = ui.painter();
                            let fill = if vel > 0.0 {
                                widgets::shade(col::STEP_ON, 0.55 + 0.45 * vel)
                            } else if resp.hovered() {
                                if col::glass() {
                                    Color32::from_white_alpha(52)
                                } else {
                                    widgets::shade(base, 1.25)
                                }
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
        // inline graph editor: one per-step value of the selected channel, drawn as bars
        if self.show_graph && self.selected_channel < self.project.channels.len() && steps > 0 {
            self.graph_editor(ui, pi, steps, &step_cols, play_step);
        }
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.menu_button(RichText::new(" + Add channel ").color(col::ACCENT), |ui| {
                for k in InstKind::offered(FILE_ACCESS) {
                    if ui.button(k.label()).clicked() {
                        self.add_channel(k);
                        ui.close();
                    }
                }
            });
            ui.label(RichText::new(format!("{} channels · {} steps · keyboard octave {}", self.project.channels.len(), steps, self.octave)).size(10.0).color(col::dim()));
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
                self.rack_sel = None;
                self.hint = format!("Cloned {}", self.project.channels[new_i].name);
                self.mark();
            }
        }
        if let Some((from, to)) = move_op {
            if self.project.move_channel(from, to) {
                self.selected_channel = moved_index(self.selected_channel, from, to);
                self.rack_sel = None;
                // Sounding voices remember their channel by index; stop them so none plays through the wrong channel.
                self.send(Cmd::Panic);
                self.mark();
            }
        }
        if let Some(n) = new_steps {
            let nch = self.project.channels.len();
            self.project.patterns[pi].set_steps(n, nch);
            self.mark();
        }
        if let Some(ci) = remove {
            self.project.remove_channel(ci);
            // removing a channel drops the automation clips aimed at it
            self.close_auto_editor();
            self.selected_channel = self.selected_channel.min(self.project.channels.len() - 1);
            self.send(Cmd::Panic);
            self.mark();
        }
    }

    /// The graph editor under the rack: the selected channel's steps as bars of one value
    /// (`graph_param`). Dragging draws values; for velocity a right-drag turns steps off, for the
    /// other values a right-click or right-drag puts the bar back to neutral.
    fn graph_editor(&mut self, ui: &mut egui::Ui, pi: usize, steps: usize, cols: &[(f32, f32)], play_step: Option<u32>) {
        let ci = self.selected_channel;
        let ch_name = self.project.channels[ci].name.clone();
        let c = widgets::rgb(self.project.channels[ci].color);
        let which = self.graph_param;
        ui.add_space(3.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("GRAPH EDITOR  ·  {ch_name}")).size(10.0).color(col::ACCENT));
            for w in StepParam::ALL {
                if widgets::flat_button(ui, w.label(), which == w, 58.0, 16.0, col::GREEN).clicked() {
                    self.graph_param = w;
                }
            }
            let hint = if which == StepParam::Velocity { "drag to draw · right-drag turns steps off" } else { "drag to draw · right-click resets a bar" };
            ui.label(RichText::new(hint).size(9.5).color(col::dim()));
        });
        let which = self.graph_param;
        let (lo, hi, neutral) = which.range();
        let bipolar = lo < 0.0;
        let gh = 54.0;
        // The bars line up with the step buttons above (`cols`, their x ranges). When no row shows
        // step buttons (every channel uses the piano roll) they are spread evenly instead.
        let left = ui.cursor().left();
        let (row, _) = ui.allocate_exact_size(vec2(cols.last().map_or(0.0, |c| c.1 - left).max(240.0), gh), Sense::hover());
        let cols: Vec<(f32, f32)> = if cols.len() == steps {
            cols.to_vec()
        } else {
            let bw = row.width() / steps as f32;
            (0..steps).map(|i| (row.left() + i as f32 * bw + 1.0, row.left() + (i + 1) as f32 * bw - 1.0)).collect()
        };
        let (x0, x1) = (cols[0].0.max(row.left()) - 2.0, cols[steps - 1].1 + 2.0);
        let gr = Rect::from_min_max(pos2(x0, row.top()), pos2(x1.max(x0 + 40.0), row.bottom()));
        let gresp = ui.interact(gr, ui.id().with("step_graph"), Sense::click_and_drag());
        let (top, bottom) = (gr.top() + 3.0, gr.bottom() - 2.0);
        let y_of = |v: f32| bottom - (v - lo) / (hi - lo) * (bottom - top);
        let base_y = if bipolar { y_of(0.0) } else { bottom };
        let p = ui.painter();
        p.rect_filled(gr, 3.0, col::darker());
        if bipolar {
            p.line_segment([pos2(gr.left(), base_y), pos2(gr.right(), base_y)], Stroke::new(1.0_f32, col::GRID_BAR));
        }
        let d = &self.project.patterns[pi].data[ci];
        for (si, &(cl, cr)) in cols.iter().enumerate() {
            if si > 0 && si % 4 == 0 {
                let x = (cols[si - 1].1 + cl) * 0.5;
                p.line_segment([pos2(x, gr.top()), pos2(x, gr.bottom())], Stroke::new(1.0_f32, col::GRID));
            }
            let lit = d.steps.get(si).is_some_and(|v| *v > 0.0);
            let v = d.get(which, si);
            if which != StepParam::Velocity || lit {
                let y = y_of(v);
                let (y0, y1) = if y < base_y { (y, base_y) } else { (base_y, y) };
                let br = Rect::from_min_max(pos2(cl + 0.5, y0), pos2(cr - 0.5, y1.max(y0 + 1.0)));
                let strength = if which == StepParam::Velocity { 0.65 + 0.35 * v } else { 0.85 };
                p.rect_filled(br, 1.5, widgets::shade(c, if lit { strength } else { 0.4 }));
                let cap = Rect::from_min_max(pos2(br.left(), y - 1.0), pos2(br.right(), y + 1.0));
                p.rect_filled(cap, 1.0, if lit { Color32::WHITE } else { col::dim() });
            }
            if play_step == Some(si as u32) {
                p.rect_filled(Rect::from_min_max(pos2(cl, gr.top()), pos2(cr, gr.top() + 2.0)), 0.0, col::ACCENT);
            }
        }
        let pointer = gresp.interact_pointer_pos().or(gresp.hover_pos());
        let step_at = |pos: egui::Pos2| cols.iter().position(|&(_, cr)| pos.x <= cr + 1.5).unwrap_or(steps - 1);
        if gresp.clicked() || gresp.dragged() || gresp.secondary_clicked() {
            if let Some(pos) = pointer {
                let si = step_at(pos);
                let right = gresp.secondary_clicked() || ui.input(|i| i.pointer.secondary_down());
                let frac = ((bottom - pos.y) / (bottom - top)).clamp(0.0, 1.0);
                let v = match (which, right) {
                    (StepParam::Velocity, true) => 0.0,
                    (StepParam::Velocity, false) => frac.max(0.05),
                    (_, true) => neutral,
                    // pan snaps to the centre near it; pitch is rounded by `set`
                    (StepParam::Pan, false) if (lo + frac * (hi - lo)).abs() < 0.04 => 0.0,
                    (_, false) => lo + frac * (hi - lo),
                };
                let d = &mut self.project.patterns[pi].data[ci];
                let before = d.get(which, si);
                d.set(which, si, v);
                if d.get(which, si) != before {
                    self.dirty = true;
                }
            }
        }
        if let Some(pos) = gresp.hover_pos() {
            let si = step_at(pos);
            let v = self.project.patterns[pi].data[ci].get(which, si);
            let text = match which {
                StepParam::Velocity => format!("Step {} · velocity {:.0}%", si + 1, v * 100.0),
                StepParam::Pitch => format!("Step {} · pitch {:+} semitones", si + 1, v as i32),
                StepParam::Pan if v.abs() < 0.005 => format!("Step {} · pan centre", si + 1),
                StepParam::Pan => format!("Step {} · pan {:.0}% {}", si + 1, v.abs() * 100.0, if v < 0.0 { "left" } else { "right" }),
                StepParam::Shift => format!("Step {} · starts {:.0}% of a step late", si + 1, v * 100.0),
            };
            gresp.on_hover_text_at_pointer(text);
        }
    }

    pub fn channel_settings(&mut self, ctx: &egui::Context) {
        let ci = self.selected_channel;
        if ci >= self.project.channels.len() {
            return;
        }
        let mut open = self.show_channel;
        // a WAV file dropped on the window while this is open loads into the channel
        if FILE_ACCESS && open {
            let dropped: Option<String> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.as_ref())
                    .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
                    .map(|p| p.to_string_lossy().into_owned())
            });
            if let Some(path) = dropped {
                self.load_sample_into(ci, &path);
            }
        }
        let mut load_now = false;
        let title = format!("Channel settings · {}", self.project.channels[ci].name);
        egui::Window::new(title).id(egui::Id::new("chset")).open(&mut open).default_pos(pos2(880.0, 140.0)).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("chset"));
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
                    for k in InstKind::offered(FILE_ACCESS) {
                        if ui.selectable_label(ch.kind == k, k.label()).clicked() {
                            let old = ch.params;
                            ch.kind = k;
                            ch.params = k.default_params();
                            // the LFO belongs to the channel, not the instrument
                            (ch.params.lfo_rate, ch.params.lfo_amount, ch.params.lfo_target) = (old.lfo_rate, old.lfo_amount, old.lfo_target);
                            self.dirty = true;
                        }
                    }
                });
            });
            // the sample a Sampler plays: file, state and root key
            ui.horizontal(|ui| {
                ui.label("Sample");
                match &ch.sample {
                    None => {
                        ui.label(RichText::new(if ch.kind == InstKind::Sampler { "none loaded: the channel is silent" } else { "none" }).color(col::dim()));
                    }
                    Some(s) => {
                        ui.label(RichText::new(s.file_name()).color(col::text())).on_hover_text(&s.path);
                        if let Some(e) = &s.error {
                            ui.label(RichText::new("not loaded").color(col::RED)).on_hover_text(e);
                        } else if let Some(a) = &s.audio {
                            ui.label(RichText::new(format!("{:.2} s · {} Hz · {}", a.seconds(), a.rate, if a.stereo { "stereo" } else { "mono" })).size(11.0).color(col::dim()));
                        }
                    }
                }
                if FILE_ACCESS && ui.button("Load sample…").on_hover_text("Load a WAV file into this channel (or drop one on the window)").clicked() {
                    self.sample_path_open = !self.sample_path_open;
                    if self.sample_path.is_empty() {
                        if let Some(s) = &ch.sample {
                            self.sample_path = s.path.clone();
                        }
                    }
                }
            });
            if let Some(e) = ch.sample.as_ref().and_then(|s| s.error.as_ref()) {
                ui.label(RichText::new(e).size(11.0).color(col::RED));
            }
            if FILE_ACCESS && self.sample_path_open {
                ui.horizontal(|ui| {
                    let field = ui.add(egui::TextEdit::singleline(&mut self.sample_path).hint_text("Path to a .wav file").desired_width(300.0));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Load").clicked() || enter {
                        load_now = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.sample_path_open = false;
                    }
                });
            }
            if let Some(s) = ch.sample.as_mut() {
                ui.horizontal(|ui| {
                    ui.label("Root key");
                    let mut k = u32::from(s.root_key);
                    let resp = ui.add(egui::DragValue::new(&mut k).range(0..=127).speed(0.2).custom_formatter(|v, _| key_name(v.round().clamp(0.0, 127.0) as u8)));
                    if resp.changed() {
                        s.root_key = k.min(127) as u8;
                        self.dirty = true;
                    }
                    ui.label(RichText::new("plays the file at its own pitch").size(11.0).color(col::dim()));
                });
            }
            ui.add_space(4.0);
            let drum = ch.kind.is_drum();
            let sampler = ch.kind == InstKind::Sampler;
            ui.horizontal(|ui| {
                let mut knob = |ui: &mut egui::Ui, label: &str, v: &mut f32, min: f32, max: f32, def: f32| {
                    let target = match label {
                        "VOL" => Some(AutomationTarget::ChannelVolume(ci)),
                        "PAN" => Some(AutomationTarget::ChannelPan(ci)),
                        "CUT" => Some(AutomationTarget::ChannelCutoff(ci)),
                        _ => None,
                    };
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let (changed, kresp) = widgets::knob_r(ui, v, min, max, def, 34.0, c, label);
                        if changed {
                            self.dirty = true;
                        }
                        if let Some(t) = target {
                            crate::playlist::automation_menu(&kresp, t, &mut self.auto_create);
                        }
                        ui.label(RichText::new(label).size(10.0).color(col::dim()));
                    });
                };
                knob(ui, "VOL", &mut ch.volume, 0.0, 1.0, CHANNEL_DEFAULT_VOLUME);
                knob(ui, "PAN", &mut ch.pan, -1.0, 1.0, 0.0);
                knob(ui, "PITCH", &mut ch.pitch, -24.0, 24.0, 0.0);
                if !sampler {
                    knob(ui, "TONE", &mut ch.params.tone, 0.0, 1.0, 0.5);
                }
                if !drum {
                    knob(ui, "ATT", &mut ch.params.attack, 0.001, 2.0, 0.001);
                    knob(ui, "DEC", &mut ch.params.decay, 0.01, 3.0, 0.3);
                    knob(ui, "SUS", &mut ch.params.sustain, 0.0, 1.0, 0.0);
                    knob(ui, "REL", &mut ch.params.release, 0.01, 3.0, 0.1);
                    knob(ui, "CUT", &mut ch.params.cutoff, 0.0, 1.0, 1.0);
                    knob(ui, "RES", &mut ch.params.reso, 0.0, 0.95, 0.0);
                }
            });
            // the LFO: off while its amount is 0
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // the knob adds the value to the tip itself
                    if widgets::knob(ui, &mut ch.params.lfo_rate, LFO_RATE_MIN, LFO_RATE_MAX, LFO_RATE_DEFAULT, 34.0, c, "LFO rate (Hz)") {
                        self.dirty = true;
                    }
                    ui.label(RichText::new("LFO RATE").size(10.0).color(col::dim()));
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if widgets::knob(ui, &mut ch.params.lfo_amount, 0.0, 1.0, 0.0, 34.0, c, "LFO amount (0 = off)") {
                        self.dirty = true;
                    }
                    ui.label(RichText::new("LFO AMT").size(10.0).color(col::dim()));
                });
                ui.vertical(|ui| {
                    ui.label(RichText::new("LFO TARGET").size(10.0).color(col::dim()));
                    ui.horizontal(|ui| {
                        for t in LfoTarget::ALL {
                            if ui.selectable_label(ch.params.lfo_target == t, t.label()).clicked() && ch.params.lfo_target != t {
                                ch.params.lfo_target = t;
                                self.dirty = true;
                            }
                        }
                    });
                    let state = if ch.params.lfo_amount <= 0.0 { "off".to_string() } else { format!("{:.2} Hz, {:.0}%", ch.params.lfo_rate, ch.params.lfo_amount * 100.0) };
                    ui.label(RichText::new(state).size(11.0).color(col::dim()));
                });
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
                p.rect_filled(kr, 2.0, if black { col::darker() } else { Color32::from_rgb(0xd8, 0xdc, 0xde) });
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let i = ((pos.x - r.left()) / w) as u8;
                    self.send(Cmd::Preview { ch: ci, key: 48 + i });
                }
            }
        });
        self.show_channel = open;
        if load_now {
            let path = self.sample_path.trim().to_string();
            self.load_sample_into(ci, &path);
        }
    }

    /// Loads a WAV file into channel `ci`, making it a Sampler. The root key of a sample it
    /// already holds is kept. On failure the channel is left as it was and the hint says why.
    fn load_sample_into(&mut self, ci: usize, path: &str) {
        if path.is_empty() || ci >= self.project.channels.len() {
            return;
        }
        let full = std::fs::canonicalize(path).map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|_| path.to_string());
        let root = self.project.channels[ci].sample.as_ref().map_or(ROOT_KEY, |s| s.root_key);
        match SampleSlot::load(&full, root) {
            Ok(slot) => {
                self.hint = format!("Loaded {} into {}", slot.file_name(), self.project.channels[ci].name);
                self.project.channels[ci].make_sampler(slot);
                self.sample_path = full;
                self.sample_path_open = false;
                self.mark();
            }
            Err(e) => self.hint = format!("Could not load the sample: {e}"),
        }
    }
}
