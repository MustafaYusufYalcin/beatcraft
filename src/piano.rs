//! Piano roll editor for the selected channel in the current pattern.

use crate::app::{App, Focus, NoteDrag, PianoTool};
use crate::edit::{self, ChordStamp, Scale, Selection, Snap};
use crate::engine::Cmd;
use crate::glass;
use crate::glass::WindowExt as _;
use crate::model::*;
use crate::widgets::{self, col};
use egui::{pos2, vec2, Align2, Color32, FontId, PointerButton, Rect, RichText, Sense, Stroke, StrokeKind};

const KEY_H: f32 = 11.0;
pub const LOW_KEY: u8 = 24;
pub const HIGH_KEY: u8 = 108;
const KEYB_W: f32 = 46.0;
const VEL_H: f32 = 56.0;
const ROOT_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

impl App {
    pub fn piano_roll(&mut self, ctx: &egui::Context) {
        let ci = self.selected_channel;
        if ci >= self.project.channels.len() {
            return;
        }
        let mut open = self.show_piano;
        let title = format!("Piano roll  ·  {}  ·  {}", self.project.channels[ci].name, self.project.patterns[self.current_pattern].name);
        egui::Window::new(title).id(egui::Id::new("piano")).open(&mut open).default_pos(pos2(920.0, 266.0)).default_size(vec2(660.0, 354.0)).resizable(true).glass(ctx).show(
            ctx,
            |ui| {
                glass::window_surface(ui, egui::Id::new("piano"));
                self.piano_contents(ui)
            },
        );
        self.show_piano = open;
    }

    fn piano_contents(&mut self, ui: &mut egui::Ui) {
        let ci = self.selected_channel;
        let pi = self.current_pattern;
        let ccol = widgets::rgb(self.project.channels[ci].color);
        // Row 1: tools, channel, snap, transforms
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (tool, label, tip) in [
                (PianoTool::Draw, "Draw", "Draw & edit notes, Alt+D (hold Alt to bypass snap)"),
                (PianoTool::Paint, "Paint", "Drag to paint repeated notes on the grid, Alt+P"),
                (PianoTool::Slice, "Slice", "Drag vertically across notes to cut them, Alt+C"),
                (PianoTool::Mute, "Mute", "Click or drag across notes to mute / unmute, Alt+T"),
                (PianoTool::Select, "Sel", "Drag to marquee-select notes, Alt+E"),
            ] {
                if widgets::flat_button(ui, label, self.piano_tool == tool, 38.0, 19.0, col::ACCENT).on_hover_text(tip).clicked() {
                    self.select_piano_tool(tool);
                }
            }
            ui.add_space(4.0);
            if widgets::flat_button(ui, "Play sel", false, 52.0, 19.0, col::GREEN).on_hover_text("Play the selected notes once, Shift+Space").clicked() {
                self.audition_selected();
            }
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("pr_ch").selected_text(self.project.channels[ci].name.clone()).width(96.0).show_ui(ui, |ui| {
                for (i, c) in self.project.channels.iter().enumerate() {
                    if ui.selectable_label(i == ci, &c.name).clicked() {
                        self.selected_channel = i;
                    }
                }
            });
            snap_box(ui, "pr_snap", &mut self.snap);
            ui.menu_button(RichText::new("Tools").size(11.0).color(col::ACCENT), |ui| {
                let grid = if self.snap == Snap::Off { Snap::Step } else { self.snap };
                if ui.button("Quantize (snap starts)").clicked() {
                    let sel = self.note_sel.clone();
                    for (i, n) in self.project.patterns[pi].data[ci].notes.iter_mut().enumerate() {
                        if sel.is_empty() || sel.contains(i) {
                            n.start = grid.round(n.start as f32);
                        }
                    }
                    self.hint = "Quantized notes".into();
                    self.mark();
                    ui.close();
                }
                if ui.button(format!("Chop ({})", grid.label())).clicked() {
                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                    self.note_sel = edit::chop_notes(notes, &self.note_sel, grid.ticks());
                    self.hint = format!("Chopped notes to {}", grid.label());
                    self.mark();
                    ui.close();
                }
                if ui.button("Legato (join gaps)").clicked() {
                    edit::legato_notes(&mut self.project.patterns[pi].data[ci].notes, &self.note_sel);
                    self.hint = "Applied legato".into();
                    self.mark();
                    ui.close();
                }
                if ui.button(format!("Arpeggiate ({})", grid.label())).clicked() {
                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                    self.note_sel = edit::arpeggiate_notes(notes, &self.note_sel, grid.ticks());
                    self.hint = "Arpeggiated chords".into();
                    self.mark();
                    ui.close();
                }
                if ui.button("Strum chords").clicked() {
                    edit::strum_notes(&mut self.project.patterns[pi].data[ci].notes, &self.note_sel, STEP_TICKS / 4);
                    self.hint = "Strummed chords".into();
                    self.mark();
                    ui.close();
                }
                if ui.button("Glue (join touching notes)").clicked() {
                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                    self.note_sel = edit::glue_notes(notes, &self.note_sel);
                    self.hint = "Glued touching notes".into();
                    self.mark();
                    ui.close();
                }
                if ui.button("Flam (grace notes)").clicked() {
                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                    self.note_sel = edit::flam_notes(notes, &self.note_sel, STEP_TICKS / 4);
                    self.hint = "Added grace notes".into();
                    self.mark();
                    ui.close();
                }
                ui.separator();
                if ui.button("Flip horizontal (reverse)").clicked() {
                    edit::flip_horizontal(&mut self.project.patterns[pi].data[ci].notes, &self.note_sel);
                    self.hint = "Flipped notes horizontally".into();
                    self.mark();
                    ui.close();
                }
                if ui.button("Flip vertical (invert pitch)").clicked() {
                    edit::flip_vertical(&mut self.project.patterns[pi].data[ci].notes, &self.note_sel, LOW_KEY, HIGH_KEY - 1);
                    self.hint = "Flipped notes vertically".into();
                    self.mark();
                    ui.close();
                }
                if ui.button("Humanize timing & velocity").clicked() {
                    self.humanize_seed = self.humanize_seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    edit::humanize_notes(&mut self.project.patterns[pi].data[ci].notes, &self.note_sel, self.humanize_seed);
                    self.hint = "Humanized notes".into();
                    self.mark();
                    ui.close();
                }
                for (label, factor) in [("Velocity +10%", 1.1), ("Velocity \u{2212}10%", 1.0 / 1.1)] {
                    if ui.button(label).clicked() {
                        edit::scale_velocity(&mut self.project.patterns[pi].data[ci].notes, &self.note_sel, factor);
                        self.hint = format!("{label} on the notes");
                        self.mark();
                        ui.close();
                    }
                }
                ui.menu_button("Select", |ui| {
                    let notes = &self.project.patterns[pi].data[ci].notes;
                    if ui.button("Invert selection").clicked() {
                        self.note_sel = edit::invert_selection(notes.len(), &self.note_sel);
                        self.hint = "Inverted the selection".into();
                        ui.close();
                    }
                    if ui.button("Select muted").clicked() {
                        self.note_sel = edit::select_muted(notes);
                        self.hint = "Selected muted notes".into();
                        ui.close();
                    }
                    if ui.button("Select same key").clicked() {
                        self.note_sel = edit::select_same_keys(notes, &self.note_sel);
                        self.hint = "Selected notes on the same keys".into();
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Unmute all notes").clicked() {
                    for n in &mut self.project.patterns[pi].data[ci].notes {
                        n.muted = false;
                    }
                    self.mark();
                    ui.close();
                }
                if ui.button("Clear all notes").clicked() {
                    self.project.patterns[pi].data[ci].notes.clear();
                    self.note_sel.clear();
                    self.mark();
                    ui.close();
                }
            });
        });
        // Row 2: chord stamp, scale highlighting/lock, zoom
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Stamp").size(10.5).color(col::dim()));
            egui::ComboBox::from_id_salt("pr_stamp").selected_text(self.chord_stamp.label()).width(60.0).show_ui(ui, |ui| {
                for cs in ChordStamp::ALL {
                    ui.selectable_value(&mut self.chord_stamp, cs, cs.label());
                }
            });
            ui.label(RichText::new("Scale").size(10.5).color(col::dim()));
            egui::ComboBox::from_id_salt("pr_root").selected_text(ROOT_NAMES[(self.piano_root % 12) as usize]).width(38.0).show_ui(ui, |ui| {
                for (i, name) in ROOT_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut self.piano_root, i as u8, *name);
                }
            });
            egui::ComboBox::from_id_salt("pr_scale").selected_text(self.piano_scale.label()).width(94.0).show_ui(ui, |ui| {
                for sc in Scale::ALL {
                    ui.selectable_value(&mut self.piano_scale, sc, sc.label());
                }
            });
            if self.piano_scale != Scale::Off
                && widgets::flat_button(ui, "Lock", self.snap_to_scale, 34.0, 18.0, col::GREEN).on_hover_text("Constrain drawn & moved notes to the selected scale").clicked()
            {
                self.snap_to_scale = !self.snap_to_scale;
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Zoom").size(10.5).color(col::dim()));
            ui.add(egui::Slider::new(&mut self.piano_zoom, 0.5..=2.5).show_value(false));
        });

        let step_px = 18.0 * self.piano_zoom;
        let tick_px = step_px / STEP_TICKS as f32;
        let pat = &self.project.patterns[pi];
        let pat_end = pat.length_ticks();
        let len_ticks = pat_end.max(pat.steps as u32 * STEP_TICKS) + STEPS_PER_BAR * STEP_TICKS;
        let grid_w = len_ticks as f32 * tick_px;
        let keys = (HIGH_KEY - LOW_KEY) as f32;
        let grid_h = keys * KEY_H;
        let avail_h = ui.available_height() - VEL_H - 6.0;
        let scroll = egui::ScrollArea::both().id_salt("pr_scroll").max_height(avail_h.max(120.0)).auto_shrink([false, false]);
        // centre the view on this channel's notes whenever the channel or pattern changes
        let init_id = egui::Id::new("pr_scroll_for");
        let want = (ci, pi);
        let seen = ui.ctx().data(|d| d.get_temp::<(usize, usize)>(init_id));
        let scroll = if seen != Some(want) {
            ui.ctx().data_mut(|d| d.insert_temp(init_id, want));
            let notes = &self.project.patterns[pi].data[ci].notes;
            let centre = if notes.is_empty() { 66.0 } else { notes.iter().map(|n| n.key as f32).sum::<f32>() / notes.len() as f32 };
            let y = (HIGH_KEY as f32 - 1.0 - centre) * KEY_H - avail_h.max(120.0) * 0.5;
            scroll.vertical_scroll_offset(y.max(0.0))
        } else {
            scroll
        };
        // follow playhead (pattern mode): turn a page when the playhead reaches the right edge
        let head_tick = self.pos_ticks as f32 % pat_end.max(1) as f32;
        let follow_ask = self.follow_piano.target(self.following(false), KEYB_W + head_tick * tick_px);
        let scroll = if let Some(x) = follow_ask { scroll.horizontal_scroll_offset(x) } else { scroll };
        let mut hscroll = 0.0;
        let out = scroll.show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(KEYB_W + grid_w, grid_h), Sense::click_and_drag());
            let p = ui.painter().clone();
            let grid = Rect::from_min_max(pos2(rect.left() + KEYB_W, rect.top()), rect.max);
            let key_y = |k: u8| rect.top() + (HIGH_KEY - 1 - k) as f32 * KEY_H;
            let hover_key = resp
                .hover_pos()
                .filter(|hp| rect.contains(*hp))
                .map(|hp| (HIGH_KEY as f32 - 1.0 - ((hp.y - rect.top()) / KEY_H).floor()).clamp(LOW_KEY as f32, HIGH_KEY as f32 - 1.0) as u8);
            // rows
            for k in LOW_KEY..HIGH_KEY {
                let y = key_y(k);
                let black = matches!(k % 12, 1 | 3 | 6 | 8 | 10);
                let hovered_row = hover_key == Some(k);
                let row = Rect::from_min_size(pos2(grid.left(), y), vec2(grid.width(), KEY_H));
                let row_col = if hovered_row {
                    Color32::from_rgb(0x3e, 0x48, 0x4f)
                } else if self.piano_scale != Scale::Off {
                    let is_root = k % 12 == self.piano_root % 12;
                    let in_sc = self.piano_scale.contains(self.piano_root, k);
                    if is_root {
                        Color32::from_rgb(0x3a, 0x42, 0x47)
                    } else if in_sc {
                        Color32::from_rgb(0x31, 0x3a, 0x40)
                    } else {
                        Color32::from_rgb(0x1f, 0x24, 0x28)
                    }
                } else if black {
                    col::dark()
                } else {
                    Color32::from_rgb(0x2f, 0x37, 0x3c)
                };
                p.rect_filled(row, 0.0, row_col);
                if k % 12 == 0 {
                    p.line_segment([pos2(grid.left(), y + KEY_H), pos2(grid.right(), y + KEY_H)], Stroke::new(1.0_f32, col::GRID_BAR));
                }
                // keyboard
                let kr = Rect::from_min_size(pos2(rect.left(), y), vec2(KEYB_W - 2.0, KEY_H - 0.5));
                let key_fill = if hovered_row {
                    col::ACCENT
                } else if black {
                    col::darker()
                } else {
                    Color32::from_rgb(0xcf, 0xd5, 0xd8)
                };
                p.rect_filled(kr, 1.0, key_fill);
                if self.piano_scale != Scale::Off && k % 12 == self.piano_root % 12 {
                    p.circle_filled(pos2(kr.left() + 5.0, kr.center().y), 2.5, if hovered_row { col::darker() } else { col::ACCENT });
                }
                if k % 12 == 0 || hovered_row {
                    p.text(kr.right_center() - vec2(3.0, 0.0), Align2::RIGHT_CENTER, key_name(k), FontId::proportional(8.5), col::darker());
                }
            }
            // columns
            let total_steps = len_ticks / STEP_TICKS;
            for s in 0..=total_steps {
                let x = grid.left() + s as f32 * step_px;
                let c = if s % STEPS_PER_BAR == 0 {
                    col::GRID_BAR
                } else if s % 4 == 0 {
                    Color32::from_rgb(0x44, 0x4e, 0x55)
                } else {
                    Color32::from_rgb(0x36, 0x3f, 0x45)
                };
                p.line_segment([pos2(x, grid.top()), pos2(x, grid.bottom())], Stroke::new(1.0_f32, c));
            }
            // pattern end marker
            let pend = grid.left() + pat_end as f32 * tick_px;
            p.rect_filled(Rect::from_min_max(pos2(pend, grid.top()), grid.max), 0.0, Color32::from_black_alpha(60));
            // ghost notes from other channels
            for (oc, d) in self.project.patterns[pi].data.iter().enumerate() {
                if oc == ci {
                    continue;
                }
                for n in &d.notes {
                    if n.muted || n.key < LOW_KEY || n.key >= HIGH_KEY {
                        continue;
                    }
                    let r = Rect::from_min_size(pos2(grid.left() + n.start as f32 * tick_px, key_y(n.key) + 1.0), vec2(n.len as f32 * tick_px - 1.0, KEY_H - 2.0));
                    p.rect_filled(r, 2.0, Color32::from_white_alpha(16));
                }
            }
            // notes
            if self.note_sel_owner != (pi, ci) {
                self.note_sel.clear();
                self.note_sel_owner = (pi, ci);
            }
            self.note_sel.clamp(self.project.patterns[pi].data[ci].notes.len());
            let notes = &self.project.patterns[pi].data[ci].notes;
            let note_rect =
                |n: &Note| Rect::from_min_size(pos2(grid.left() + n.start as f32 * tick_px, key_y(n.key) + 0.5), vec2((n.len as f32 * tick_px - 1.0).max(3.0), KEY_H - 1.0));
            for (i, n) in notes.iter().enumerate() {
                if n.key < LOW_KEY || n.key >= HIGH_KEY {
                    continue;
                }
                let r = note_rect(n);
                let sel = self.note_sel.contains(i);
                let fill = if n.muted {
                    Color32::from_rgb(0x46, 0x4d, 0x52)
                } else if sel {
                    Color32::from_rgb(0xf2, 0xc9, 0x6b)
                } else {
                    widgets::shade(ccol, 0.6 + 0.4 * n.vel)
                };
                p.rect_filled(r, 2.0, fill);
                p.rect_stroke(r, 2.0, Stroke::new(1.0_f32, if sel { Color32::WHITE } else { widgets::shade(ccol, 0.4) }), StrokeKind::Inside);
                if n.muted {
                    p.line_segment([pos2(r.left() + 2.0, r.center().y), pos2(r.right() - 2.0, r.center().y)], Stroke::new(1.0_f32, col::dim()));
                } else if r.width() > 26.0 {
                    p.text(r.left_center() + vec2(3.0, 0.0), Align2::LEFT_CENTER, key_name(n.key), FontId::proportional(8.5), col::darker());
                }
            }
            // playhead
            if self.playing && !self.song_mode {
                let x = grid.left() + (self.pos_ticks as f32 % self.project.patterns[pi].length_ticks() as f32) * tick_px;
                p.line_segment([pos2(x, grid.top()), pos2(x, grid.bottom())], Stroke::new(1.5_f32, col::ACCENT));
            }
            // interaction
            let hit = |notes: &[Note], pos: egui::Pos2| -> Option<(usize, bool)> {
                for (i, n) in notes.iter().enumerate().rev() {
                    let r = note_rect(n);
                    if r.contains(pos) {
                        return Some((i, pos.x > r.right() - 6.0));
                    }
                }
                None
            };
            let (snap_scale, p_scale, p_root) = (self.snap_to_scale, self.piano_scale, self.piano_root);
            let to_tick = |x: f32| ((x - grid.left()) / tick_px).max(0.0);
            let to_key = |y: f32| {
                let raw = (HIGH_KEY as f32 - 1.0 - ((y - rect.top()) / KEY_H).floor()).clamp(LOW_KEY as f32, HIGH_KEY as f32 - 1.0) as u8;
                if snap_scale && p_scale != Scale::Off {
                    p_scale.snap_key(p_root, raw, LOW_KEY, HIGH_KEY - 1)
                } else {
                    raw
                }
            };
            if let Some(hp) = resp.hover_pos() {
                if hp.x > grid.left() {
                    match self.piano_tool {
                        PianoTool::Slice => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
                        PianoTool::Mute => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
                        PianoTool::Select => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
                        PianoTool::Draw | PianoTool::Paint => {
                            if let Some((_, edge)) = hit(&self.project.patterns[pi].data[ci].notes, hp) {
                                ui.ctx().set_cursor_icon(if edge { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab });
                            }
                        }
                    }
                }
            }
            let (cmd_held, shift_held, alt_held) = ui.input(|i| (i.modifiers.command, i.modifiers.shift, i.modifiers.alt));
            let snap = if alt_held { Snap::Off } else { self.snap };
            let tool = self.piano_tool;
            if let Some(pos) = resp.interact_pointer_pos() {
                if pos.x < grid.left() {
                    if resp.clicked() {
                        self.send(Cmd::Preview { ch: ci, key: to_key(pos.y) });
                    }
                } else {
                    let start_drag = resp.drag_started_by(PointerButton::Primary);
                    if start_drag || resp.clicked() {
                        let pos = if start_drag { ui.input(|i| i.pointer.press_origin()).unwrap_or(pos) } else { pos };
                        self.focus = Focus::Piano;
                        self.piano_cursor = snap.floor(to_tick(pos.x));
                        match tool {
                            PianoTool::Slice => {
                                if start_drag {
                                    self.note_drag = Some(NoteDrag::Slice { from: pos });
                                } else {
                                    let tick = snap.round(to_tick(pos.x));
                                    let k = to_key(pos.y);
                                    if edit::slice_notes(&mut self.project.patterns[pi].data[ci].notes, tick, Some((k, k))) > 0 {
                                        self.mark();
                                    }
                                }
                            }
                            PianoTool::Mute => {
                                let notes = &mut self.project.patterns[pi].data[ci].notes;
                                if let Some((i, _)) = hit(notes, pos) {
                                    let target = !notes[i].muted;
                                    notes[i].muted = target;
                                    self.mark();
                                    if start_drag {
                                        self.note_drag = Some(NoteDrag::MuteToggle { target_muted: target, touched: vec![i] });
                                    }
                                } else if start_drag {
                                    self.note_drag = Some(NoteDrag::MuteToggle { target_muted: true, touched: Vec::new() });
                                }
                            }
                            PianoTool::Select => {
                                if !shift_held {
                                    self.note_sel.clear();
                                }
                                if start_drag {
                                    self.note_drag = Some(NoteDrag::Marquee { from: pos });
                                } else if let Some((i, _)) = hit(&self.project.patterns[pi].data[ci].notes, pos) {
                                    self.note_sel.toggle(i);
                                }
                            }
                            PianoTool::Paint => {
                                let key = to_key(pos.y);
                                let start = snap.floor(to_tick(pos.x));
                                let len = if snap == Snap::Off { self.last_note_len } else { snap.ticks() };
                                let added = place_stamp(&mut self.project.patterns[pi].data[ci].notes, self.chord_stamp, key, start, len, HIGH_KEY - 1);
                                self.note_sel = Selection::from(added);
                                self.send(Cmd::Preview { ch: ci, key });
                                self.mark();
                                if start_drag {
                                    self.note_drag = Some(NoteDrag::Paint { last_slot: Some((start, key)) });
                                }
                            }
                            PianoTool::Draw => {
                                let notes = &self.project.patterns[pi].data[ci].notes;
                                match hit(notes, pos) {
                                    Some((i, edge)) => {
                                        if shift_held {
                                            if !start_drag || !self.note_sel.contains(i) {
                                                self.note_sel.toggle(i);
                                            }
                                        } else if !self.note_sel.contains(i) {
                                            self.note_sel = Selection::from(vec![i]);
                                        }
                                        if start_drag {
                                            let n = notes[i];
                                            self.note_drag = Some(if edge {
                                                let orig = self.note_sel.indexes().iter().filter_map(|&j| notes.get(j).map(|m| (j, m.len))).collect();
                                                NoteDrag::Resize { anchor: i, orig }
                                            } else {
                                                let orig = self.note_sel.indexes().iter().filter_map(|&j| notes.get(j).map(|m| (j, *m))).collect();
                                                NoteDrag::Move { anchor: i, grab_ticks: to_tick(pos.x) - n.start as f32, grab_key: to_key(pos.y) as i32 - n.key as i32, orig }
                                            });
                                        }
                                    }
                                    None if cmd_held || shift_held => {
                                        if !shift_held {
                                            self.note_sel.clear();
                                        }
                                        if start_drag {
                                            self.note_drag = Some(NoteDrag::Marquee { from: pos });
                                        }
                                    }
                                    None => {
                                        let key = to_key(pos.y);
                                        let start = snap.floor(to_tick(pos.x));
                                        let notes = &mut self.project.patterns[pi].data[ci].notes;
                                        let added = place_stamp(notes, self.chord_stamp, key, start, self.last_note_len, HIGH_KEY - 1);
                                        self.note_sel = Selection::from(added.clone());
                                        if start_drag {
                                            if let Some(&anchor) = added.first() {
                                                let orig = added.iter().map(|&j| (j, notes[j])).collect();
                                                self.note_drag = Some(NoteDrag::Move { anchor, grab_ticks: to_tick(pos.x) - start as f32, grab_key: 0, orig });
                                            }
                                        }
                                        self.send(Cmd::Preview { ch: ci, key });
                                        self.mark();
                                    }
                                }
                            }
                        }
                    }
                    if resp.secondary_clicked() {
                        self.focus = Focus::Piano;
                        let notes = &mut self.project.patterns[pi].data[ci].notes;
                        if let Some((i, _)) = hit(notes, pos) {
                            if self.note_sel.contains(i) {
                                edit::remove_selected(notes, &self.note_sel);
                            } else {
                                notes.remove(i);
                            }
                            self.note_sel.clear();
                            self.mark();
                        }
                    }
                    if resp.dragged_by(PointerButton::Primary) {
                        match self.note_drag.clone() {
                            Some(NoteDrag::Move { anchor, grab_ticks, grab_key, orig }) => {
                                if let Some(&(_, a)) = orig.iter().find(|(j, _)| *j == anchor) {
                                    let target = snap.round(to_tick(pos.x) - grab_ticks) as i64;
                                    let first = orig.iter().map(|(_, n)| n.start as i64).min().unwrap_or(0);
                                    let last = orig.iter().map(|(_, n)| (n.start + n.len) as i64).max().unwrap_or(0);
                                    let dt = edit::bounded_shift(target - a.start as i64, first, last, 0, MAX_TICKS as i64);
                                    let lo = orig.iter().map(|(_, n)| n.key as i64).min().unwrap_or(0);
                                    let hi = orig.iter().map(|(_, n)| n.key as i64).max().unwrap_or(0);
                                    let want = (to_key(pos.y) as i32 - grab_key - a.key as i32) as i64;
                                    let dk = edit::bounded_shift(want, lo, hi, LOW_KEY as i64, HIGH_KEY as i64 - 1) as i32;
                                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                                    let old_key = notes.get(anchor).map(|n| n.key);
                                    for (j, n0) in &orig {
                                        if let Some(n) = notes.get_mut(*j) {
                                            n.start = (n0.start as i64 + dt) as u32;
                                            let raw_k = (n0.key as i32 + dk) as u8;
                                            n.key = if self.snap_to_scale && self.piano_scale != Scale::Off {
                                                self.piano_scale.snap_key(self.piano_root, raw_k, LOW_KEY, HIGH_KEY - 1)
                                            } else {
                                                raw_k
                                            };
                                        }
                                    }
                                    let new_key = notes.get(anchor).map(|n| n.key);
                                    if old_key.is_some() && old_key != new_key {
                                        if let Some(k) = new_key {
                                            self.send(Cmd::Preview { ch: ci, key: k });
                                        }
                                    }
                                    self.mark();
                                }
                            }
                            Some(NoteDrag::Resize { anchor, orig }) => {
                                if let Some(&(_, a_len)) = orig.iter().find(|(j, _)| *j == anchor) {
                                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                                    if let Some(an) = notes.get(anchor) {
                                        let end = snap.round(to_tick(pos.x));
                                        let min_len = snap.ticks().clamp(1, STEP_TICKS / 2);
                                        let new_anchor_len = end.saturating_sub(an.start).max(min_len);
                                        let delta = new_anchor_len as i64 - a_len as i64;
                                        for (j, l0) in &orig {
                                            if let Some(n) = notes.get_mut(*j) {
                                                n.len = edit::resized_len(*l0, delta, n.start, min_len);
                                            }
                                        }
                                        self.last_note_len = new_anchor_len;
                                        self.mark();
                                    }
                                }
                            }
                            Some(NoteDrag::Paint { last_slot }) => {
                                let key = to_key(pos.y);
                                let step = if snap == Snap::Off { STEP_TICKS } else { snap.ticks() };
                                let start = (to_tick(pos.x) / step as f32).floor() as u32 * step;
                                if last_slot != Some((start, key)) {
                                    let notes = &mut self.project.patterns[pi].data[ci].notes;
                                    if !notes.iter().any(|n| n.start == start && n.key == key) {
                                        place_stamp(notes, self.chord_stamp, key, start, step, HIGH_KEY - 1);
                                        self.send(Cmd::Preview { ch: ci, key });
                                        self.mark();
                                    }
                                    self.note_drag = Some(NoteDrag::Paint { last_slot: Some((start, key)) });
                                }
                            }
                            Some(NoteDrag::MuteToggle { target_muted, mut touched }) => {
                                let notes = &mut self.project.patterns[pi].data[ci].notes;
                                if let Some((i, _)) = hit(notes, pos) {
                                    if !touched.contains(&i) {
                                        notes[i].muted = target_muted;
                                        touched.push(i);
                                        self.mark();
                                    }
                                }
                                self.note_drag = Some(NoteDrag::MuteToggle { target_muted, touched });
                            }
                            Some(NoteDrag::Marquee { from }) => {
                                let (t0, t1) = (to_tick(from.x.min(pos.x)) as u32, to_tick(from.x.max(pos.x)) as u32 + 1);
                                let (k_hi, k_lo) = (to_key(from.y.min(pos.y)), to_key(from.y.max(pos.y)));
                                self.note_sel = edit::notes_in_rect(&self.project.patterns[pi].data[ci].notes, t0, t1, k_lo, k_hi);
                            }
                            Some(NoteDrag::Slice { .. }) | None => {}
                        }
                    }
                }
            }
            if let Some(NoteDrag::Marquee { from }) = &self.note_drag {
                if let Some(cur) = ui.input(|i| i.pointer.latest_pos()) {
                    let r = Rect::from_two_pos(*from, cur);
                    p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0xf2, 0xc9, 0x6b, 28));
                    p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(0xf2, 0xc9, 0x6b)), StrokeKind::Inside);
                }
            }
            if let Some(NoteDrag::Slice { from }) = &self.note_drag {
                if let Some(cur) = ui.input(|i| i.pointer.latest_pos()) {
                    let tick = snap.round(to_tick(cur.x));
                    let x = grid.left() + tick as f32 * tick_px;
                    p.line_segment([pos2(x, from.y.min(cur.y)), pos2(x, from.y.max(cur.y))], Stroke::new(2.0_f32, col::RED));
                }
            }
            if resp.drag_stopped() {
                if let Some(NoteDrag::Slice { from }) = self.note_drag.take() {
                    if let Some(cur) = ui.input(|i| i.pointer.latest_pos()) {
                        let tick = snap.round(to_tick(cur.x));
                        let k_hi = to_key(from.y.min(cur.y));
                        let k_lo = to_key(from.y.max(cur.y));
                        if edit::slice_notes(&mut self.project.patterns[pi].data[ci].notes, tick, Some((k_lo, k_hi))) > 0 {
                            self.note_sel.clear();
                            self.hint = "Sliced notes".into();
                            self.mark();
                        }
                    }
                } else {
                    self.note_drag = None;
                }
            }
        });
        hscroll += out.state.offset.x;
        self.follow_observe(false, follow_ask, out.state.offset.x, out.inner_rect.width(), out.content_size.x);
        // velocity lane, aligned with the grid (right-drag draws a linear ramp)
        let (vr, vresp) = ui.allocate_exact_size(vec2(ui.available_width(), VEL_H), Sense::click_and_drag());
        let p = ui.painter();
        p.rect_filled(vr, 2.0, col::darker());
        p.text(vr.left_top() + vec2(4.0, 3.0), Align2::LEFT_TOP, "VELOCITY", FontId::proportional(9.0), col::dim());
        let gx = vr.left() + KEYB_W - hscroll;
        let clip = p.with_clip_rect(Rect::from_min_max(pos2(vr.left() + KEYB_W, vr.top()), vr.max));
        for (i, n) in self.project.patterns[pi].data[ci].notes.iter().enumerate() {
            let x = gx + n.start as f32 * tick_px;
            let h = (VEL_H - 8.0) * n.vel;
            let col_v = if n.muted {
                col::dim()
            } else if self.note_sel.contains(i) {
                Color32::from_rgb(0xf2, 0xc9, 0x6b)
            } else {
                ccol
            };
            clip.line_segment([pos2(x + 1.0, vr.bottom() - 2.0), pos2(x + 1.0, vr.bottom() - 2.0 - h)], Stroke::new(2.0_f32, col_v));
            clip.circle_filled(pos2(x + 1.0, vr.bottom() - 2.0 - h), 2.5, col_v);
        }
        if vresp.dragged_by(PointerButton::Secondary) {
            if let (Some(from), Some(cur)) = (ui.input(|i| i.pointer.press_origin()), vresp.interact_pointer_pos()) {
                clip.line_segment([from, cur], Stroke::new(1.5_f32, col::ACCENT));
                let t0 = (from.x - gx) / tick_px;
                let t1 = (cur.x - gx) / tick_px;
                let v0 = ((vr.bottom() - 2.0 - from.y) / (VEL_H - 8.0)).clamp(0.05, 1.0);
                let v1 = ((vr.bottom() - 2.0 - cur.y) / (VEL_H - 8.0)).clamp(0.05, 1.0);
                let (lo_t, hi_t, lo_v, hi_v) = if t0 <= t1 { (t0, t1, v0, v1) } else { (t1, t0, v1, v0) };
                let span = (hi_t - lo_t).max(1.0);
                let has_sel = !self.note_sel.is_empty();
                for (i, n) in self.project.patterns[pi].data[ci].notes.iter_mut().enumerate() {
                    if has_sel && !self.note_sel.contains(i) {
                        continue;
                    }
                    let nt = n.start as f32;
                    if nt >= lo_t && nt <= hi_t {
                        let frac = ((nt - lo_t) / span).clamp(0.0, 1.0);
                        n.vel = (lo_v + (hi_v - lo_v) * frac).clamp(0.05, 1.0);
                        self.dirty = true;
                    }
                }
            }
        } else if vresp.dragged_by(PointerButton::Primary) || vresp.clicked() {
            if let Some(pos) = vresp.interact_pointer_pos() {
                let t = (pos.x - gx) / tick_px;
                let v = ((vr.bottom() - 2.0 - pos.y) / (VEL_H - 8.0)).clamp(0.05, 1.0);
                let has_sel = !self.note_sel.is_empty();
                for (i, n) in self.project.patterns[pi].data[ci].notes.iter_mut().enumerate() {
                    if has_sel && !self.note_sel.contains(i) {
                        continue;
                    }
                    if (n.start as f32 - t).abs() < STEP_TICKS as f32 * 0.5 {
                        n.vel = v;
                        self.dirty = true;
                    }
                }
            }
        }
    }
}

fn place_stamp(notes: &mut Vec<Note>, stamp: ChordStamp, root: u8, start: u32, len: u32, max_key: u8) -> Vec<usize> {
    let mut added = Vec::new();
    for &iv in stamp.intervals() {
        let k = root.saturating_add(iv);
        if k <= max_key {
            added.push(notes.len());
            notes.push(Note { key: k, start, len, vel: 0.8, muted: false });
        }
    }
    added
}

/// Snap grid picker shared by the piano roll and the playlist.
pub fn snap_box(ui: &mut egui::Ui, id: &str, snap: &mut Snap) {
    egui::ComboBox::from_id_salt(id).selected_text(snap.label()).width(84.0).show_ui(ui, |ui| {
        for s in Snap::ALL {
            ui.selectable_value(snap, s, s.label());
        }
    });
}
