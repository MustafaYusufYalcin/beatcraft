//! Playlist: arrange pattern clips on tracks.

use crate::app::{App, ClipDrag, Focus, PlaylistTool};
use crate::edit::{self, Selection, Snap};
use crate::model::*;
use crate::piano::snap_box;
use crate::widgets::{self, col};
use egui::{pos2, vec2, Align2, Color32, FontId, PointerButton, Rect, RichText, Sense, Stroke, StrokeKind};

const TRACK_H: f32 = 44.0;
const HEADER_W: f32 = 136.0;
const RULER_H: f32 = 22.0;
pub const SHOWN_TRACKS: usize = 64;

impl App {
    pub fn playlist(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(col::BG)).show(ctx, |ui| {
            // toolbar
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            ui.painter().rect_filled(bar, 0.0, col::DARK);
            let mut tb = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            tb.spacing_mut().item_spacing.x = 4.0;
            tb.label(RichText::new("PLAYLIST").color(col::TEXT).strong());
            tb.add_space(4.0);
            for (tool, label, tip) in [
                (PlaylistTool::Draw, "Draw", "Place, move and resize clips (Alt bypasses snap)"),
                (PlaylistTool::Slice, "Slice", "Drag vertically across clips to slice them"),
                (PlaylistTool::Mute, "Mute", "Click clips to mute / unmute"),
                (PlaylistTool::Select, "Sel", "Drag to marquee-select clips"),
            ] {
                if widgets::flat_button(&mut tb, label, self.playlist_tool == tool, 38.0, 19.0, col::ACCENT).on_hover_text(tip).clicked() {
                    self.playlist_tool = tool;
                }
            }
            tb.add_space(6.0);
            // Active pattern brush chip (painted swatch, no missing glyphs)
            let pc = widgets::rgb(self.project.patterns[self.current_pattern].color);
            let (sw, _) = tb.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            tb.painter().rect_filled(sw, 2.0, pc);
            tb.label(RichText::new(&self.project.patterns[self.current_pattern].name).size(11.0).color(pc));
            tb.add_space(6.0);
            tb.label(RichText::new("Snap").size(10.5).color(col::DIM));
            snap_box(&mut tb, "pl_snap", &mut self.playlist_snap);
            tb.add_space(6.0);
            tb.label(RichText::new("Zoom").size(10.5).color(col::DIM));
            tb.add(egui::Slider::new(&mut self.bar_px, 24.0..=160.0).show_value(false));
            tb.add_space(6.0);
            let auto_col = Color32::from_rgb(0xb0, 0x8a, 0xe0);
            if widgets::flat_button(&mut tb, "Auto", self.show_automation, 40.0, 19.0, auto_col).on_hover_text("Toggle automation lane editor").clicked() {
                self.show_automation = !self.show_automation;
            }
            if let Some((ls, le)) = self.project.loop_range {
                tb.add_space(6.0);
                let b0 = ls / BAR_TICKS + 1;
                let b1 = le.div_ceil(BAR_TICKS);
                if widgets::flat_button(&mut tb, &format!("Loop {b0}-{b1} ×"), true, 76.0, 19.0, col::RED)
                    .on_hover_text("Click to clear loop region (or double-click ruler)")
                    .clicked()
                {
                    self.project.loop_range = None;
                    self.mark();
                }
            }
            tb.add_space(6.0);
            tb.label(
                RichText::new(format!("{} clips · {} bars · right-drag ruler for loop", self.project.clips.len(), self.project.song_length_ticks() / BAR_TICKS,))
                    .size(10.5)
                    .color(col::DIM),
            );

            let bar_ticks = BAR_TICKS as f32;
            let tick_px = self.bar_px / bar_ticks;
            let bars = (self.project.song_length_ticks() as f32 / bar_ticks) as usize + 16;
            let w = HEADER_W + bars as f32 * self.bar_px;
            let h = RULER_H + SHOWN_TRACKS as f32 * TRACK_H;
            let any_track_solo = self.project.track_solos.iter().any(|&s| s);
            let mut track_solo_toggle: Option<usize> = None;
            let mut make_unique_clip: Option<usize> = None;
            let mut toggle_mute_clip: Option<usize> = None;

            let auto_h = if self.show_automation { 104.0 } else { 0.0 };
            let scroll_max_h = (ui.available_height() - auto_h).max(120.0);
            let pl_out = egui::ScrollArea::both().id_salt("pl").max_height(scroll_max_h).auto_shrink([false, false]).show(ui, |ui| {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
                let p = ui.painter().clone();
                let grid = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top() + RULER_H), rect.max);

                // corner header
                let corner = Rect::from_min_max(rect.min, pos2(grid.left(), grid.top()));
                p.rect_filled(corner, 0.0, col::DARKER);
                p.text(corner.center(), Align2::CENTER_CENTER, "TRACKS", FontId::proportional(9.5), col::DIM);

                // ruler
                let ruler = Rect::from_min_max(pos2(grid.left(), rect.top()), pos2(rect.right(), rect.top() + RULER_H));
                p.rect_filled(ruler, 0.0, col::DARK);
                if let Some((ls, le)) = self.project.loop_range {
                    let x0 = grid.left() + ls as f32 * tick_px;
                    let x1 = grid.left() + le as f32 * tick_px;
                    p.rect_filled(Rect::from_min_max(pos2(x0, ruler.top()), pos2(x1, ruler.bottom())), 0.0, Color32::from_rgba_unmultiplied(0xe0, 0x58, 0x5c, 95));
                    p.rect_filled(Rect::from_min_max(pos2(x0, ruler.top()), pos2(x1, ruler.top() + 3.0)), 0.0, col::RED);
                }
                for b in 0..bars {
                    let x = grid.left() + b as f32 * self.bar_px;
                    p.line_segment([pos2(x, ruler.top() + 8.0), pos2(x, ruler.bottom())], Stroke::new(1.0_f32, col::DIM));
                    if self.bar_px >= 30.0 || b % 2 == 0 {
                        p.text(pos2(x + 3.0, ruler.top() + 3.0), Align2::LEFT_TOP, (b + 1).to_string(), FontId::proportional(10.0), col::TEXT);
                    }
                }
                // song end marker
                let end_x = grid.left() + self.project.song_length_ticks() as f32 * tick_px;
                p.line_segment([pos2(end_x, ruler.top()), pos2(end_x, ruler.bottom())], Stroke::new(2.0_f32, col::ACCENT));

                // tracks
                for t in 0..SHOWN_TRACKS {
                    let y = grid.top() + t as f32 * TRACK_H;
                    let muted = self.project.track_mutes.get(t).copied().unwrap_or(false);
                    let soloed = self.project.track_solos.get(t).copied().unwrap_or(false);
                    let audible = !muted && (!any_track_solo || soloed);
                    let row = Rect::from_min_size(pos2(grid.left(), y), vec2(grid.width(), TRACK_H));
                    let row_bg = if !audible {
                        Color32::from_rgb(0x23, 0x28, 0x2c)
                    } else if t % 2 == 0 {
                        Color32::from_rgb(0x30, 0x38, 0x3d)
                    } else {
                        Color32::from_rgb(0x2c, 0x34, 0x39)
                    };
                    p.rect_filled(row, 0.0, row_bg);
                    for b in 0..bars * 4 {
                        let x = grid.left() + b as f32 * self.bar_px / 4.0;
                        let c = if b % 4 == 0 { col::GRID_BAR } else { col::GRID };
                        if b % 4 == 0 || self.bar_px >= 48.0 {
                            p.line_segment([pos2(x, y), pos2(x, y + TRACK_H)], Stroke::new(1.0_f32, c));
                        }
                    }
                    p.line_segment([pos2(grid.left(), y + TRACK_H), pos2(grid.right(), y + TRACK_H)], Stroke::new(1.0_f32, col::DARKER));

                    // track header
                    let hr = Rect::from_min_size(pos2(rect.left(), y), vec2(HEADER_W - 2.0, TRACK_H - 1.0));
                    p.rect_filled(hr, 0.0, if audible { col::PANEL } else { col::DARK });
                    let bar_col = if soloed {
                        col::ACCENT
                    } else if audible {
                        widgets::shade(col::GREEN, 0.7)
                    } else {
                        col::GRID
                    };
                    p.rect_filled(Rect::from_min_size(hr.min, vec2(3.0, hr.height())), 0.0, bar_col);
                    // track name (or inline rename)
                    if self.renaming_track == Some(t) {
                        let edit_r = Rect::from_min_size(pos2(hr.left() + 6.0, hr.center().y - 10.0), vec2(HEADER_W - 34.0, 20.0));
                        let mut eui = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
                        let te = eui.add(egui::TextEdit::singleline(&mut self.project.track_names[t]).desired_width(HEADER_W - 36.0));
                        if std::mem::take(&mut self.focus_rename) {
                            te.request_focus();
                        }
                        if te.changed() {
                            self.dirty = true;
                        }
                        if te.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape)) {
                            self.renaming_track = None;
                        }
                    } else {
                        let name_r = Rect::from_min_size(pos2(hr.left() + 8.0, hr.top()), vec2(HEADER_W - 34.0, hr.height()));
                        p.with_clip_rect(name_r).text(
                            name_r.left_center(),
                            Align2::LEFT_CENTER,
                            &self.project.track_names[t],
                            FontId::proportional(11.5),
                            if audible { col::TEXT } else { col::DIM },
                        );
                        let nresp = ui.interact(name_r, ui.id().with(("pl_tname", t)), Sense::click());
                        if nresp.double_clicked() {
                            self.renaming_track = Some(t);
                            self.focus_rename = true;
                        }
                        nresp.on_hover_text("Double-click to rename track");
                    }
                    // track mute/solo LED
                    let led_r = Rect::from_center_size(pos2(hr.right() - 12.0, hr.center().y), vec2(14.0, 14.0));
                    let lresp = ui.interact(led_r, ui.id().with(("pl_tled", t)), Sense::click());
                    let led_col = if soloed { col::ACCENT } else { col::GREEN };
                    p.circle_filled(led_r.center(), 5.5, col::DARKER);
                    p.circle_filled(led_r.center(), 4.0, if audible { led_col } else { widgets::shade(led_col, 0.25) });
                    if lresp.clicked() {
                        if let Some(m) = self.project.track_mutes.get_mut(t) {
                            *m = !*m;
                            self.dirty = true;
                        }
                    }
                    if lresp.secondary_clicked() {
                        track_solo_toggle = Some(t);
                    }
                    lresp.on_hover_text("Click: mute track · Right-click: solo track");
                }

                // loop region vertical guides across grid
                if let Some((ls, le)) = self.project.loop_range {
                    let x0 = grid.left() + ls as f32 * tick_px;
                    let x1 = grid.left() + le as f32 * tick_px;
                    p.line_segment([pos2(x0, grid.top()), pos2(x0, grid.bottom())], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xe0, 0x58, 0x5c, 120)));
                    p.line_segment([pos2(x1, grid.top()), pos2(x1, grid.bottom())], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xe0, 0x58, 0x5c, 120)));
                }

                // clips
                let clip_rect = |c: &Clip| {
                    Rect::from_min_size(
                        pos2(grid.left() + c.start as f32 * tick_px, grid.top() + c.track as f32 * TRACK_H + 1.0),
                        vec2((c.len as f32 * tick_px - 1.0).max(4.0), TRACK_H - 3.0),
                    )
                };
                self.clip_sel.clamp(self.project.clips.len());
                for (i, c) in self.project.clips.iter().enumerate() {
                    if c.track >= SHOWN_TRACKS {
                        continue;
                    }
                    let Some(pat) = self.project.patterns.get(c.pattern) else { continue };
                    let r = clip_rect(c);
                    let pc = if c.muted { col::DIM } else { widgets::rgb(pat.color) };
                    let selected = self.clip_sel.contains(i) || matches!(self.clip_drag, Some(ClipDrag::Resize { idx }) if idx == i);
                    p.rect_filled(r, 3.0, widgets::shade(pc, if c.muted { 0.35 } else { 0.42 }));
                    let title = Rect::from_min_size(r.min, vec2(r.width(), 13.0));
                    p.rect_filled(title, 3.0, widgets::shade(pc, if c.muted { 0.5 } else { 0.8 }));
                    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, if selected { Color32::WHITE } else { widgets::shade(pc, 0.95) }), StrokeKind::Inside);
                    let clip_p = p.with_clip_rect(r.shrink(1.0));
                    clip_p.text(title.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, &pat.name, FontId::proportional(10.0), col::DARKER);
                    if c.muted {
                        clip_p.line_segment([pos2(title.left() + 2.0, title.center().y), pos2(title.right() - 2.0, title.center().y)], Stroke::new(1.0_f32, col::DARKER));
                    }
                    // mini preview respecting clip.offset
                    let body = Rect::from_min_max(pos2(r.left() + 2.0, title.bottom() + 2.0), pos2(r.right() - 2.0, r.bottom() - 2.0));
                    let plen = pat.length_ticks().max(1);
                    let (lo, hi) = pat.data.iter().flat_map(|d| d.notes.iter()).fold((127u8, 0u8), |(a, b), n| (a.min(n.key), b.max(n.key)));
                    let span = (hi.saturating_sub(lo)).max(8) as f32;
                    let nch = pat.data.len().max(1) as f32;
                    let mut clip_pos = 0u32;
                    let mut pat_off = c.offset % plen;
                    let alpha = if c.muted { 55 } else { 140 };
                    while clip_pos < c.len {
                        let slice_len = (plen - pat_off).min(c.len - clip_pos);
                        for (chi, d) in pat.data.iter().enumerate() {
                            for (si, v) in d.steps.iter().enumerate() {
                                if *v > 0.0 {
                                    let st = si as u32 * STEP_TICKS;
                                    if st < pat_off || st >= pat_off + slice_len {
                                        continue;
                                    }
                                    let t_in_clip = clip_pos + (st - pat_off);
                                    let x = r.left() + t_in_clip as f32 * tick_px;
                                    let y = body.top() + chi as f32 / nch * body.height();
                                    clip_p.rect_filled(
                                        Rect::from_min_size(pos2(x + 1.0, y), vec2((STEP_TICKS as f32 * tick_px - 1.0).max(1.0), (body.height() / nch - 1.0).max(1.0))),
                                        0.0,
                                        Color32::from_white_alpha(alpha),
                                    );
                                }
                            }
                            for n in &d.notes {
                                if n.muted || n.start < pat_off || n.start >= pat_off + slice_len {
                                    continue;
                                }
                                let t_in_clip = clip_pos + (n.start - pat_off);
                                let x = r.left() + t_in_clip as f32 * tick_px;
                                let y = body.bottom() - (n.key.saturating_sub(lo)) as f32 / span * body.height();
                                clip_p.line_segment([pos2(x, y), pos2(x + n.len as f32 * tick_px - 1.0, y)], Stroke::new(2.0_f32, Color32::from_white_alpha(alpha)));
                            }
                        }
                        clip_pos += slice_len;
                        pat_off = 0;
                    }
                    // clip corner menu button ("Make unique" / "Mute")
                    if r.width() >= 28.0 {
                        let mr = Rect::from_min_size(pos2(r.right() - 14.0, r.top() + 1.0), vec2(13.0, 12.0));
                        let mc = mr.center();
                        clip_p.add(egui::Shape::convex_polygon(
                            vec![pos2(mc.x - 3.5, mc.y - 2.0), pos2(mc.x + 3.5, mc.y - 2.0), pos2(mc.x, mc.y + 2.5)],
                            col::DARKER,
                            Stroke::NONE,
                        ));
                        let mresp = ui.interact(mr, ui.id().with(("clip_menu", i)), Sense::click());
                        mresp.context_menu(|ui| {
                            if ui.button("Make unique").clicked() {
                                make_unique_clip = Some(i);
                                ui.close();
                            }
                            if ui.button(if c.muted { "Unmute clip" } else { "Mute clip" }).clicked() {
                                toggle_mute_clip = Some(i);
                                ui.close();
                            }
                        });
                        if mresp.clicked() {
                            // Left-clicking the tiny corner arrow opens "Make unique" immediately or shows hint
                            make_unique_clip = Some(i);
                        }
                        mresp.on_hover_text("Click: make pattern unique · Right-click: clip options");
                    }
                }

                // playhead
                if self.song_mode {
                    let x = grid.left() + self.pos_ticks as f32 * tick_px;
                    p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.5_f32, col::ACCENT));
                    p.add(egui::Shape::convex_polygon(vec![pos2(x - 5.0, rect.top()), pos2(x + 5.0, rect.top()), pos2(x, rect.top() + 7.0)], col::ACCENT, Stroke::NONE));
                }

                // interaction
                let hit = |clips: &[Clip], pos: egui::Pos2| -> Option<(usize, bool)> {
                    for (i, c) in clips.iter().enumerate().rev() {
                        let r = clip_rect(c);
                        if r.contains(pos) {
                            return Some((i, pos.x > r.right() - 7.0));
                        }
                    }
                    None
                };
                let to_tick = |x: f32| ((x - grid.left()) / tick_px).max(0.0);
                let (cmd_held, shift_held, alt_held) = ui.input(|i| (i.modifiers.command, i.modifiers.shift, i.modifiers.alt));
                let snap = if alt_held { Snap::Off } else { self.playlist_snap };
                let snap_bar = |t: f32| if alt_held { t.round() as u32 } else { ((t / bar_ticks).floor() as u32) * BAR_TICKS };

                if let Some(hp) = resp.hover_pos() {
                    if hp.x > grid.left() && hp.y > grid.top() {
                        match self.playlist_tool {
                            PlaylistTool::Slice | PlaylistTool::Select => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
                            PlaylistTool::Mute => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
                            PlaylistTool::Draw => {
                                if let Some((_, edge)) = hit(&self.project.clips, hp) {
                                    ui.ctx().set_cursor_icon(if edge { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab });
                                }
                            }
                        }
                    }
                }

                if let Some(pos) = resp.interact_pointer_pos() {
                    if pos.y < grid.top() && pos.x > grid.left() {
                        // Ruler interaction: left click = jump playhead; right-drag or Cmd-drag = loop region; double-click = clear loop
                        if resp.double_clicked() {
                            self.project.loop_range = None;
                            self.hint = "Cleared loop region".into();
                            self.mark();
                        } else if resp.drag_started_by(PointerButton::Secondary) || (cmd_held && resp.drag_started_by(PointerButton::Primary)) {
                            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                            self.clip_drag = Some(ClipDrag::LoopSelect { from_tick: snap_bar(to_tick(origin.x)) });
                        } else if resp.dragged_by(PointerButton::Secondary) || (cmd_held && resp.dragged_by(PointerButton::Primary)) {
                            if let Some(ClipDrag::LoopSelect { from_tick }) = self.clip_drag {
                                let cur_tick = snap_bar(to_tick(pos.x) + bar_ticks * 0.5);
                                let (a, b) = if from_tick <= cur_tick { (from_tick, cur_tick) } else { (cur_tick, from_tick) };
                                if b > a {
                                    self.project.loop_range = Some((a, b.min(MAX_TICKS)));
                                    self.mark();
                                }
                            }
                        } else if resp.clicked() || resp.dragged_by(PointerButton::Primary) {
                            self.song_mode = true;
                            self.set_position(snap_bar(to_tick(pos.x)) as f64);
                        }
                    } else if pos.x >= grid.left() && pos.y >= grid.top() {
                        let track = (((pos.y - grid.top()) / TRACK_H).floor() as usize).min(SHOWN_TRACKS - 1);
                        let start_drag = resp.drag_started_by(PointerButton::Primary);
                        if start_drag || resp.clicked() {
                            let pos = if start_drag { ui.input(|i| i.pointer.press_origin()).unwrap_or(pos) } else { pos };
                            let track = (((pos.y - grid.top()) / TRACK_H).floor().max(0.0) as usize).min(SHOWN_TRACKS - 1);
                            self.focus = Focus::Playlist;
                            self.playlist_cursor = (snap.floor(to_tick(pos.x)), track);
                            match self.playlist_tool {
                                PlaylistTool::Slice => {
                                    if start_drag {
                                        self.clip_drag = Some(ClipDrag::Slice { from: pos });
                                    } else {
                                        let tick = snap.round(to_tick(pos.x));
                                        if edit::slice_clips(&mut self.project.clips, &self.project.patterns, tick, Some((track, track))) > 0 {
                                            self.clip_sel.clear();
                                            self.hint = "Sliced clip".into();
                                            self.mark();
                                        }
                                    }
                                }
                                PlaylistTool::Mute => {
                                    if let Some((i, _)) = hit(&self.project.clips, pos) {
                                        self.project.clips[i].muted = !self.project.clips[i].muted;
                                        self.mark();
                                    }
                                }
                                PlaylistTool::Select => {
                                    if !shift_held {
                                        self.clip_sel.clear();
                                    }
                                    if start_drag {
                                        self.clip_drag = Some(ClipDrag::Marquee { from: pos });
                                    } else if let Some((i, _)) = hit(&self.project.clips, pos) {
                                        self.clip_sel.toggle(i);
                                    }
                                }
                                PlaylistTool::Draw => match hit(&self.project.clips, pos) {
                                    Some((i, edge)) => {
                                        if shift_held {
                                            if !start_drag || !self.clip_sel.contains(i) {
                                                self.clip_sel.toggle(i);
                                            }
                                        } else if !self.clip_sel.contains(i) {
                                            self.clip_sel = Selection::from(vec![i]);
                                        }
                                        let c = self.project.clips[i];
                                        if start_drag {
                                            self.clip_drag = Some(if edge {
                                                ClipDrag::Resize { idx: i }
                                            } else {
                                                let orig = self.clip_sel.indexes().iter().filter_map(|&j| self.project.clips.get(j).map(|m| (j, *m))).collect();
                                                ClipDrag::Move { anchor: i, grab_ticks: to_tick(pos.x) - c.start as f32, grab_track: track as i64 - c.track as i64, orig }
                                            });
                                        } else {
                                            self.current_pattern = c.pattern;
                                        }
                                    }
                                    None if cmd_held || shift_held => {
                                        if !shift_held {
                                            self.clip_sel.clear();
                                        }
                                        if start_drag {
                                            self.clip_drag = Some(ClipDrag::Marquee { from: pos });
                                        }
                                    }
                                    None => {
                                        let pat = self.current_pattern;
                                        let len = self.project.patterns[pat].length_ticks();
                                        let start = snap.floor(to_tick(pos.x));
                                        let clip = Clip { track, pattern: pat, start, len, offset: 0, muted: false };
                                        self.project.clips.push(clip);
                                        let i = self.project.clips.len() - 1;
                                        self.clip_sel = Selection::from(vec![i]);
                                        if start_drag {
                                            self.clip_drag = Some(ClipDrag::Move { anchor: i, grab_ticks: to_tick(pos.x) - start as f32, grab_track: 0, orig: vec![(i, clip)] });
                                        }
                                        self.mark();
                                    }
                                },
                            }
                        }
                        if resp.secondary_clicked() {
                            self.focus = Focus::Playlist;
                            if let Some((i, _)) = hit(&self.project.clips, pos) {
                                if self.clip_sel.contains(i) {
                                    edit::remove_selected(&mut self.project.clips, &self.clip_sel);
                                } else {
                                    self.project.clips.remove(i);
                                }
                                self.clip_sel.clear();
                                self.mark();
                            }
                        }
                        if resp.dragged_by(PointerButton::Primary) {
                            match self.clip_drag.clone() {
                                Some(ClipDrag::Move { anchor, grab_ticks, grab_track, orig }) => {
                                    if let Some(&(_, a)) = orig.iter().find(|(j, _)| *j == anchor) {
                                        let target = snap.round(to_tick(pos.x) - grab_ticks) as i64;
                                        let first = orig.iter().map(|(_, c)| c.start as i64).min().unwrap_or(0);
                                        let last = orig.iter().map(|(_, c)| (c.start + c.len) as i64).max().unwrap_or(0);
                                        let dt = edit::bounded_shift(target - a.start as i64, first, last, 0, MAX_TICKS as i64);
                                        let lo = orig.iter().map(|(_, c)| c.track as i64).min().unwrap_or(0);
                                        let hi = orig.iter().map(|(_, c)| c.track as i64).max().unwrap_or(0);
                                        let dtr = edit::bounded_shift(track as i64 - grab_track - a.track as i64, lo, hi, 0, SHOWN_TRACKS as i64 - 1);
                                        for (j, c0) in &orig {
                                            if let Some(c) = self.project.clips.get_mut(*j) {
                                                let (start, tr) = ((c0.start as i64 + dt) as u32, (c0.track as i64 + dtr) as usize);
                                                if c.start != start || c.track != tr {
                                                    c.start = start;
                                                    c.track = tr;
                                                    self.dirty = true;
                                                }
                                            }
                                        }
                                    }
                                }
                                Some(ClipDrag::Resize { idx }) => {
                                    if let Some(c) = self.project.clips.get_mut(idx) {
                                        let g = snap.ticks().max(STEP_TICKS);
                                        let end = ((to_tick(pos.x) / g as f32).round() as u32) * g;
                                        let len = end.saturating_sub(c.start).max(g);
                                        if len != c.len {
                                            c.len = len;
                                            self.dirty = true;
                                        }
                                    }
                                }
                                Some(ClipDrag::Marquee { from }) => {
                                    let (t0, t1) = (to_tick(from.x.min(pos.x)) as u32, to_tick(from.x.max(pos.x)) as u32 + 1);
                                    let tr = |y: f32| (((y - grid.top()) / TRACK_H).floor().max(0.0) as usize).min(SHOWN_TRACKS - 1);
                                    self.clip_sel = edit::clips_in_rect(&self.project.clips, t0, t1, tr(from.y.min(pos.y)), tr(from.y.max(pos.y)));
                                }
                                Some(ClipDrag::Slice { .. }) | Some(ClipDrag::LoopSelect { .. }) | None => {}
                            }
                        }
                    }
                }

                // drag overlays
                if let Some(ClipDrag::Marquee { from }) = &self.clip_drag {
                    if let Some(cur) = ui.input(|i| i.pointer.latest_pos()) {
                        let r = egui::Rect::from_two_pos(*from, cur);
                        p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0xf2, 0xc9, 0x6b, 28));
                        p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(0xf2, 0xc9, 0x6b)), StrokeKind::Inside);
                    }
                }
                if let Some(ClipDrag::Slice { from }) = &self.clip_drag {
                    if let Some(cur) = ui.input(|i| i.pointer.latest_pos()) {
                        let tick = snap.round(to_tick(cur.x));
                        let x = grid.left() + tick as f32 * tick_px;
                        p.line_segment([pos2(x, from.y.min(cur.y)), pos2(x, from.y.max(cur.y))], Stroke::new(2.0_f32, col::RED));
                    }
                }
                if resp.drag_stopped() {
                    if let Some(ClipDrag::Slice { from }) = self.clip_drag.take() {
                        if let Some(cur) = ui.input(|i| i.pointer.latest_pos()) {
                            let tick = snap.round(to_tick(cur.x));
                            let tr = |y: f32| (((y - grid.top()) / TRACK_H).floor().max(0.0) as usize).min(SHOWN_TRACKS - 1);
                            let (t0, t1) = (tr(from.y.min(cur.y)), tr(from.y.max(cur.y)));
                            if edit::slice_clips(&mut self.project.clips, &self.project.patterns, tick, Some((t0, t1))) > 0 {
                                self.clip_sel.clear();
                                self.hint = "Sliced clips".into();
                                self.mark();
                            }
                        }
                    } else {
                        self.clip_drag = None;
                    }
                }
            });

            if let Some(t) = track_solo_toggle {
                let was = self.project.track_solos.get(t).copied().unwrap_or(false);
                self.project.track_solos.fill(false);
                if !was {
                    if let Some(s) = self.project.track_solos.get_mut(t) {
                        *s = true;
                    }
                    if let Some(m) = self.project.track_mutes.get_mut(t) {
                        *m = false;
                    }
                }
                self.mark();
            }
            if let Some(ci) = make_unique_clip {
                if let Some(new_pat) = self.project.make_clip_unique(ci) {
                    self.current_pattern = new_pat;
                    self.hint = format!("Made unique: {}", self.project.patterns[new_pat].name);
                    self.mark();
                }
            }
            if let Some(ci) = toggle_mute_clip {
                if let Some(c) = self.project.clips.get_mut(ci) {
                    c.muted = !c.muted;
                    self.mark();
                }
            }
            if self.show_automation {
                self.automation_drawer(ui, pl_out.state.offset.x, tick_px, bars);
            }
        });
    }

    fn automation_drawer(&mut self, ui: &mut egui::Ui, hscroll: f32, tick_px: f32, bars: usize) {
        let total_w = ui.available_width();
        let (outer, _) = ui.allocate_exact_size(vec2(total_w, 98.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(outer, 0.0, col::DARKER);
        p.line_segment([outer.left_top(), outer.right_top()], Stroke::new(1.0_f32, col::ACCENT));

        // Left header for lane selector / add / mute / remove
        let hdr = Rect::from_min_size(outer.min, vec2(HEADER_W - 2.0, outer.height()));
        p.rect_filled(hdr, 0.0, col::PANEL);
        let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(hdr.shrink(4.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        hui.horizontal(|ui| {
            ui.label(RichText::new("AUTOMATION").size(9.5).color(Color32::from_rgb(0xb0, 0x8a, 0xe0)).strong());
            let sel_ins = self.selected_insert;
            let sel_ch = self.selected_channel;
            let ins_name = self.project.mixer[sel_ins].name.clone();
            let ch_name = self.project.channels.get(sel_ch).map(|c| c.name.clone()).unwrap_or_else(|| "Ch".into());
            ui.menu_button(RichText::new("+").size(11.0).color(col::ACCENT), |ui| {
                let song_end = self.project.song_length_ticks().max(4 * BAR_TICKS);
                let (m_vol, i_vol, i_cut, i_dly, i_rev) = (
                    self.project.master_volume,
                    self.project.mixer[sel_ins].volume,
                    self.project.mixer[sel_ins].lowpass,
                    self.project.mixer[sel_ins].delay,
                    self.project.mixer[sel_ins].reverb,
                );
                let c_vol = self.project.channels.get(sel_ch).map(|c| c.volume).unwrap_or(CHANNEL_DEFAULT_VOLUME);
                let mut add_lane = |target: AutomationTarget, def_val: f32, color: [u8; 3]| {
                    let name = target.label(&self.project);
                    self.project.automations.push(AutomationLane {
                        name,
                        target,
                        color,
                        points: vec![AutoPoint { tick: 0, value: def_val }, AutoPoint { tick: song_end, value: def_val }],
                        muted: false,
                    });
                    self.selected_auto = self.project.automations.len() - 1;
                    self.mark();
                };
                if ui.button("Master volume").clicked() {
                    add_lane(AutomationTarget::MasterVolume, m_vol, [242, 155, 62]);
                    ui.close();
                }
                if ui.button(format!("{ins_name} volume")).clicked() {
                    add_lane(AutomationTarget::MixerVolume(sel_ins), i_vol, [134, 200, 85]);
                    ui.close();
                }
                if ui.button(format!("{ins_name} filter")).clicked() {
                    add_lane(AutomationTarget::MixerCutoff(sel_ins), i_cut, [122, 184, 232]);
                    ui.close();
                }
                if ui.button(format!("{ins_name} delay")).clicked() {
                    add_lane(AutomationTarget::MixerDelay(sel_ins), i_dly, [108, 200, 196]);
                    ui.close();
                }
                if ui.button(format!("{ins_name} reverb")).clicked() {
                    add_lane(AutomationTarget::MixerReverb(sel_ins), i_rev, [176, 138, 224]);
                    ui.close();
                }
                if ui.button(format!("{ch_name} level")).clicked() {
                    add_lane(AutomationTarget::ChannelVolume(sel_ch), c_vol, [235, 170, 80]);
                    ui.close();
                }
            });
        });

        if self.project.automations.is_empty() {
            hui.label(RichText::new("Click + to add").size(9.5).color(col::DIM));
            let canvas = Rect::from_min_max(pos2(outer.left() + HEADER_W, outer.top()), outer.max);
            p.text(
                canvas.center(),
                Align2::CENTER_CENTER,
                "No automation lanes yet — click + to add a volume, filter, delay or reverb curve",
                FontId::proportional(11.0),
                col::DIM,
            );
            return;
        }
        self.selected_auto = self.selected_auto.min(self.project.automations.len() - 1);
        let li = self.selected_auto;
        let cur_name = self.project.automations[li].name.clone();
        egui::ComboBox::from_id_salt("auto_pick").width(120.0).selected_text(RichText::new(cur_name).size(10.0)).show_ui(&mut hui, |ui| {
            for (i, l) in self.project.automations.iter().enumerate() {
                if ui.selectable_label(i == li, &l.name).clicked() {
                    self.selected_auto = i;
                }
            }
        });
        let mut del_lane = false;
        hui.horizontal(|ui| {
            let muted = self.project.automations[li].muted;
            if widgets::led(ui, !muted, col::GREEN, 13.0).on_hover_text("Enable / mute automation lane").clicked() {
                self.project.automations[li].muted = !muted;
                self.mark();
            }
            ui.label(RichText::new(if muted { "Muted" } else { "Active" }).size(9.5).color(col::DIM));
            if widgets::flat_button(ui, "×", false, 18.0, 16.0, col::RED).on_hover_text("Delete lane").clicked() {
                del_lane = true;
            }
        });
        if del_lane {
            self.project.automations.remove(li);
            self.auto_drag = None;
            self.mark();
            return;
        }

        // Right envelope canvas aligned to playlist hscroll and tick_px
        let canvas = Rect::from_min_max(pos2(outer.left() + HEADER_W, outer.top() + 2.0), pos2(outer.right(), outer.bottom() - 2.0));
        let resp = ui.interact(canvas, ui.id().with("auto_canvas"), Sense::click_and_drag());
        let cp = p.with_clip_rect(canvas);
        // Bar grid lines
        for b in 0..bars {
            let x = canvas.left() - hscroll + b as f32 * self.bar_px;
            if x >= canvas.left() && x <= canvas.right() {
                cp.line_segment([pos2(x, canvas.top()), pos2(x, canvas.bottom())], Stroke::new(1.0_f32, col::GRID));
            }
        }
        cp.line_segment([pos2(canvas.left(), canvas.center().y), pos2(canvas.right(), canvas.center().y)], Stroke::new(1.0_f32, Color32::from_rgb(0x28, 0x30, 0x36)));

        let lane_col = if self.project.automations[li].muted { col::DIM } else { widgets::rgb(self.project.automations[li].color) };
        let tick_to_x = |t: u32| canvas.left() - hscroll + t as f32 * tick_px;
        let val_to_y = |v: f32| canvas.bottom() - 6.0 - v.clamp(0.0, 1.0) * (canvas.height() - 12.0);
        let x_to_tick = |x: f32| (((x - canvas.left() + hscroll) / tick_px).max(0.0) as u32).min(MAX_TICKS);
        let y_to_val = |y: f32| ((canvas.bottom() - 6.0 - y) / (canvas.height() - 12.0)).clamp(0.0, 1.0);

        // Draw envelope polyline
        let pts_screen: Vec<egui::Pos2> = self.project.automations[li].points.iter().map(|pt| pos2(tick_to_x(pt.tick), val_to_y(pt.value))).collect();
        if !pts_screen.is_empty() {
            let mut full = Vec::with_capacity(pts_screen.len() + 2);
            full.push(pos2(canvas.left(), pts_screen[0].y));
            full.extend_from_slice(&pts_screen);
            full.push(pos2(canvas.right(), pts_screen[pts_screen.len() - 1].y));
            cp.add(egui::Shape::line(full, Stroke::new(2.0_f32, lane_col)));
            for &pt in &pts_screen {
                cp.circle_filled(pt, 4.5, lane_col);
                cp.circle_stroke(pt, 4.5, Stroke::new(1.0_f32, Color32::WHITE));
            }
        }
        if self.song_mode {
            let px = canvas.left() - hscroll + self.pos_ticks as f32 * tick_px;
            cp.line_segment([pos2(px, canvas.top()), pos2(px, canvas.bottom())], Stroke::new(1.5_f32, col::ACCENT));
        }

        // Interaction: click adds point, drag moves nearest point, right-click removes point
        let snap = if ui.input(|i| i.modifiers.alt) { Snap::Off } else { self.playlist_snap };
        if let Some(pos) = resp.interact_pointer_pos() {
            let hit_pt = |pts: &[AutoPoint]| -> Option<usize> {
                pts.iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        let da = pos2(tick_to_x(a.tick), val_to_y(a.value)).distance(pos);
                        let db = pos2(tick_to_x(b.tick), val_to_y(b.value)).distance(pos);
                        da.total_cmp(&db)
                    })
                    .filter(|(_, a)| pos2(tick_to_x(a.tick), val_to_y(a.value)).distance(pos) <= 10.0)
                    .map(|(idx, _)| idx)
            };
            if resp.secondary_clicked() {
                if let Some(pi) = hit_pt(&self.project.automations[li].points) {
                    if self.project.automations[li].points.len() > 1 {
                        self.project.automations[li].points.remove(pi);
                        self.mark();
                    }
                }
            } else if resp.drag_started_by(PointerButton::Primary) {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                let found =
                    self.project.automations[li].points.iter().enumerate().find(|(_, a)| pos2(tick_to_x(a.tick), val_to_y(a.value)).distance(origin) <= 10.0).map(|(idx, _)| idx);
                if let Some(pi) = found {
                    self.auto_drag = Some((li, pi));
                } else {
                    let tick = snap.round(x_to_tick(origin.x) as f32).min(MAX_TICKS);
                    let value = y_to_val(origin.y);
                    self.project.automations[li].points.push(AutoPoint { tick, value });
                    self.project.automations[li].points.sort_by_key(|a| a.tick);
                    let pi = self.project.automations[li].points.iter().position(|a| a.tick == tick && (a.value - value).abs() < 1e-5).unwrap_or(0);
                    self.auto_drag = Some((li, pi));
                    self.mark();
                }
            } else if resp.clicked() {
                if hit_pt(&self.project.automations[li].points).is_none() {
                    let tick = snap.round(x_to_tick(pos.x) as f32).min(MAX_TICKS);
                    let value = y_to_val(pos.y);
                    self.project.automations[li].points.push(AutoPoint { tick, value });
                    self.project.automations[li].points.sort_by_key(|a| a.tick);
                    self.mark();
                }
            } else if resp.dragged_by(PointerButton::Primary) {
                if let Some((dli, dpi)) = self.auto_drag {
                    if dli == li && dpi < self.project.automations[li].points.len() {
                        let tick = snap.round(x_to_tick(pos.x) as f32).min(MAX_TICKS);
                        let value = y_to_val(pos.y);
                        self.project.automations[li].points[dpi] = AutoPoint { tick, value };
                        // keep points ordered while preserving drag index
                        let mut cur = dpi;
                        while cur > 0 && self.project.automations[li].points[cur].tick < self.project.automations[li].points[cur - 1].tick {
                            self.project.automations[li].points.swap(cur, cur - 1);
                            cur -= 1;
                        }
                        while cur + 1 < self.project.automations[li].points.len()
                            && self.project.automations[li].points[cur].tick > self.project.automations[li].points[cur + 1].tick
                        {
                            self.project.automations[li].points.swap(cur, cur + 1);
                            cur += 1;
                        }
                        self.auto_drag = Some((li, cur));
                        self.hint = format!("{}: {:.0}%", self.project.automations[li].name, value * 100.0);
                        self.mark();
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.auto_drag = None;
        }
    }
}
