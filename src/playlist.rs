//! Playlist: arrange pattern clips on tracks.

use crate::app::{App, ClipDrag, Focus, PlaylistTool};
use crate::edit::{self, Selection, Snap};
use crate::glass;
use crate::glass::NativeRect;
use crate::glass::WindowExt as _;
use crate::model::*;
use crate::piano::snap_box;
use crate::widgets::{self, col};
use egui::{pos2, vec2, Align2, Color32, FontId, PointerButton, Rect, RichText, Sense, Stroke, StrokeKind};

/// The colour of automation: the toolbar's Auto buttons and the dot on an automated control.
pub const AUTO_COL: Color32 = Color32::from_rgb(0xb0, 0x8a, 0xe0);

const TRACK_H: f32 = 44.0;
/// The colour of automation clips and their editor.
const AUTO_COLOR: Color32 = Color32::from_rgb(0xb0, 0x8a, 0xe0);
const HEADER_W: f32 = 136.0;
const RULER_H: f32 = 36.0;
/// The lower part of the ruler, where the time markers sit.
const MARKER_STRIP_H: f32 = 15.0;
const MARKER_COL: Color32 = Color32::from_rgb(0xf2, 0xc9, 0x6b);

/// What the user did to a time marker this frame; applied after the ruler is drawn.
enum MarkerAction {
    Jump(u32),
    Rename(usize),
    Remove(usize),
    LoopToNext(usize),
    DragTo(usize, u32),
    Drop(usize),
}
pub const SHOWN_TRACKS: usize = 64;

impl App {
    /// With glass on: a plain copy of the playlist (lane stripes and clips, no text; repeated sideways
    /// and downwards) under the whole window, so the glass panels blur it and the clips seem to
    /// continue under them. It goes into `slot`, the first shape of the background layer, which
    /// was reserved at the start of the frame; the real playlist is drawn opaque on top.
    pub fn paint_backdrop(&self, ctx: &egui::Context, slot: egui::layers::ShapeIdx) {
        let shapes = self.backdrop_rects(ctx.content_rect(), &self.islands).into_iter().map(|b| egui::Shape::rect_filled(b.rect, b.radius, b.color)).collect();
        ctx.layer_painter(egui::LayerId::background()).set(slot, egui::Shape::Vec(shapes));
    }

    /// The rectangles of the backdrop, bottom to top, from this frame's playlist geometry and islands.
    pub fn backdrop_rects(&self, screen: Rect, islands: &[(Rect, egui::Margin)]) -> Vec<NativeRect> {
        let Some((origin, tick_px)) = self.pl_geom else { return Vec::new() };
        let mut out = vec![NativeRect { rect: screen, color: col::BG, radius: 0.0 }];
        let first = ((screen.top() - origin.y) / TRACK_H).floor() as i64;
        let last = ((screen.bottom() - origin.y) / TRACK_H).ceil() as i64;
        for t in first..=last {
            let y = origin.y + t as f32 * TRACK_H;
            let color = if t.rem_euclid(2) == 0 { Color32::from_rgb(0x30, 0x38, 0x3d) } else { Color32::from_rgb(0x2c, 0x34, 0x39) };
            out.push(NativeRect { rect: Rect::from_min_max(pos2(screen.left(), y), pos2(screen.right(), y + TRACK_H)), color, radius: 0.0 });
        }
        // The song is repeated sideways (as it loops) and its used tracks downwards, so there is
        // something to blur under every panel, not only where the arrangement happens to be.
        let song_w = self.project.song_length_ticks().max(BAR_TICKS) as f32 * tick_px;
        let used_tracks = self.project.clips.iter().map(|c| c.track + 1).chain(self.project.auto_clips.iter().map(|c| c.track + 1)).max().unwrap_or(1).min(SHOWN_TRACKS);
        let (m_lo, m_hi) =
            (((screen.top() - origin.y) / (TRACK_H * used_tracks as f32)).floor() as i64 - 1, ((screen.bottom() - origin.y) / (TRACK_H * used_tracks as f32)).ceil() as i64);
        let (k_lo, k_hi) = (((screen.left() - origin.x) / song_w).floor() as i64 - 1, ((screen.right() - origin.x) / song_w).ceil() as i64);
        let mut block = |track: usize, start: u32, len: u32, c: Color32, muted: bool| {
            for m in m_lo..=m_hi {
                let y = origin.y + (track as i64 + m * used_tracks as i64) as f32 * TRACK_H + 1.0;
                for k in k_lo..=k_hi {
                    let x = origin.x + k as f32 * song_w + start as f32 * tick_px;
                    let r = Rect::from_min_size(pos2(x, y), vec2((len as f32 * tick_px - 1.0).max(4.0), TRACK_H - 3.0));
                    if r.intersects(screen) {
                        out.push(NativeRect { rect: r, color: widgets::shade(c, if muted { 0.4 } else { 0.85 }), radius: 3.0 });
                        out.push(NativeRect { rect: Rect::from_min_size(r.min, vec2(r.width(), 13.0)), color: widgets::shade(c, if muted { 0.55 } else { 1.0 }), radius: 3.0 });
                    }
                }
            }
        };
        for c in self.project.clips.iter().filter(|c| c.track < SHOWN_TRACKS) {
            if let Some(pat) = self.project.patterns.get(c.pattern) {
                block(c.track, c.start, c.len, if c.muted { Color32::from_rgb(0x80, 0x8d, 0x94) } else { widgets::rgb(pat.color) }, c.muted);
            }
        }
        for c in self.project.auto_clips.iter().filter(|c| c.track < SHOWN_TRACKS) {
            block(c.track, c.start, c.len, if c.muted { Color32::from_rgb(0x80, 0x8d, 0x94) } else { AUTO_COLOR }, c.muted);
        }
        // the gaps around the islands show the plain window colour, not the repeated song
        for (r, gap) in islands {
            let g = |v: i8| f32::from(v);
            let outer = Rect::from_min_max(r.min - vec2(g(gap.left), g(gap.top)), r.max + vec2(g(gap.right), g(gap.bottom)));
            for strip in [
                Rect::from_min_max(outer.min, pos2(outer.max.x, r.min.y)),
                Rect::from_min_max(pos2(outer.min.x, r.max.y), outer.max),
                Rect::from_min_max(pos2(outer.min.x, r.min.y), pos2(r.min.x, r.max.y)),
                Rect::from_min_max(pos2(r.max.x, r.min.y), pos2(outer.max.x, r.max.y)),
            ] {
                out.push(NativeRect { rect: strip, color: col::BG, radius: 0.0 });
            }
        }
        out
    }

    pub fn playlist(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(col::BG)).show(ctx, |ui| {
            // toolbar
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            ui.painter().rect_filled(bar, 0.0, col::dark());
            let mut tb = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            tb.spacing_mut().item_spacing.x = 4.0;
            tb.label(RichText::new("PLAYLIST").color(col::text()).strong());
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
            tb.label(RichText::new("Snap").size(10.5).color(col::dim()));
            snap_box(&mut tb, "pl_snap", &mut self.playlist_snap);
            tb.add_space(6.0);
            tb.label(RichText::new("Zoom").size(10.5).color(col::dim()));
            tb.add(egui::Slider::new(&mut self.bar_px, 24.0..=160.0).show_value(false));
            tb.add_space(6.0);
            let auto_col = AUTO_COL;
            if widgets::flat_button(&mut tb, "Auto", self.show_automation, 40.0, 19.0, auto_col).on_hover_text("Toggle automation lane editor").clicked() {
                self.show_automation = !self.show_automation;
            }
            let sel_ch = self.selected_channel;
            let sel_ins = self.selected_insert;
            tb.menu_button(RichText::new("+ Auto clip").size(11.0).color(auto_col), |ui| {
                let mut targets = vec![AutomationTarget::MasterVolume, AutomationTarget::Tempo];
                if sel_ch < self.project.channels.len() {
                    targets.extend([AutomationTarget::ChannelVolume(sel_ch), AutomationTarget::ChannelPan(sel_ch), AutomationTarget::ChannelCutoff(sel_ch)]);
                }
                targets.push(AutomationTarget::MixerVolume(sel_ins));
                targets.retain(|t| t.can_add(&self.project));
                for t in targets {
                    if ui.button(t.label(&self.project)).clicked() {
                        let bar = self.playlist_cursor.0 / BAR_TICKS;
                        self.add_automation_clip(t, bar * BAR_TICKS);
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Place an automation clip at the playlist cursor (or right-click a knob or fader: Create automation clip)");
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
                RichText::new(
                    format!("{} clips · {} bars · right-click ruler: marker · right-drag: loop", self.project.clips.len(), self.project.song_length_ticks() / BAR_TICKS,),
                )
                .size(10.5)
                .color(col::dim()),
            );

            let bar_ticks = BAR_TICKS as f32;
            let tick_px = self.bar_px / bar_ticks;
            let bars = edit::playlist_bars(self.project.song_length_ticks(), &self.project.markers);
            let w = HEADER_W + bars as f32 * self.bar_px;
            let h = RULER_H + SHOWN_TRACKS as f32 * TRACK_H;
            let any_track_solo = self.project.track_solos.iter().any(|&s| s);
            let mut track_solo_toggle: Option<usize> = None;
            let mut make_unique_clip: Option<usize> = None;
            let mut toggle_mute_clip: Option<usize> = None;

            let auto_h = if self.show_automation { 104.0 } else { 0.0 };
            let scroll_max_h = (ui.available_height() - auto_h).max(120.0);
            // follow playhead: turn a page when the playhead reaches the right edge
            let follow_ask = self.follow_playlist.target(self.following(true), HEADER_W + self.pos_ticks as f32 * tick_px);
            let mut pl_scroll = egui::ScrollArea::both().id_salt("pl").max_height(scroll_max_h).auto_shrink([false, false]);
            if let Some(x) = follow_ask {
                pl_scroll = pl_scroll.horizontal_scroll_offset(x);
            }
            let pl_out = pl_scroll.show(ui, |ui| {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
                let p = ui.painter().clone();
                let grid = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top() + RULER_H), rect.max);
                self.pl_geom = Some((grid.min, tick_px));

                // corner header
                let corner = Rect::from_min_max(rect.min, pos2(grid.left(), grid.top()));
                p.rect_filled(corner, 0.0, col::darker());
                p.text(corner.center(), Align2::CENTER_CENTER, "TRACKS", FontId::proportional(9.5), col::dim());

                // ruler
                let ruler = Rect::from_min_max(pos2(grid.left(), rect.top()), pos2(rect.right(), rect.top() + RULER_H));
                p.rect_filled(ruler, 0.0, col::dark());
                if let Some((ls, le)) = self.project.loop_range {
                    let x0 = grid.left() + ls as f32 * tick_px;
                    let x1 = grid.left() + le as f32 * tick_px;
                    p.rect_filled(Rect::from_min_max(pos2(x0, ruler.top()), pos2(x1, ruler.bottom())), 0.0, Color32::from_rgba_unmultiplied(0xe0, 0x58, 0x5c, 95));
                    p.rect_filled(Rect::from_min_max(pos2(x0, ruler.top()), pos2(x1, ruler.top() + 3.0)), 0.0, col::RED);
                }
                for b in 0..bars {
                    let x = grid.left() + b as f32 * self.bar_px;
                    p.line_segment([pos2(x, ruler.top() + 8.0), pos2(x, ruler.bottom())], Stroke::new(1.0_f32, col::dim()));
                    if self.bar_px >= 30.0 || b % 2 == 0 {
                        p.text(pos2(x + 3.0, ruler.top() + 3.0), Align2::LEFT_TOP, (b + 1).to_string(), FontId::proportional(10.0), col::text());
                    }
                }
                // song end marker
                let end_x = grid.left() + self.project.song_length_ticks() as f32 * tick_px;
                p.line_segment([pos2(end_x, ruler.top()), pos2(end_x, ruler.bottom())], Stroke::new(2.0_f32, col::ACCENT));

                // time markers: a flag with the name in the lower strip of the ruler
                let mut marker_action: Option<MarkerAction> = None;
                let strip_top = ruler.bottom() - MARKER_STRIP_H;
                // a marker can be dropped anywhere the playlist is drawn (the drawn width grows with it)
                let last_bar = (bars as u32).min(MAX_SONG_BARS) - 1;
                let marker_bar_at = |x: f32| (((x - grid.left()) / self.bar_px).round().max(0.0) as u32).min(last_bar);
                let galleys: Vec<_> = self.project.markers.iter().map(|m| p.layout_no_wrap(m.name.clone(), FontId::proportional(10.0), col::darker())).collect();
                let marker_xs: Vec<f32> = (0..self.project.markers.len())
                    .map(|i| {
                        let bar_at = match self.marker_drag {
                            Some((d, b)) if d == i => b,
                            _ => self.project.markers[i].bar,
                        };
                        grid.left() + bar_at as f32 * self.bar_px
                    })
                    .collect();
                // flags of markers on the same bar sit side by side, so each can be reached
                let flag_lefts = edit::stack_flags(&marker_xs.iter().zip(&galleys).map(|(&x, g)| (x, g.size().x + 8.0)).collect::<Vec<_>>(), 2.0);
                for (i, (m, galley)) in self.project.markers.iter().zip(galleys).enumerate() {
                    let x = marker_xs[i];
                    let flag = Rect::from_min_size(pos2(flag_lefts[i], strip_top + 1.0), vec2(galley.size().x + 8.0, MARKER_STRIP_H - 2.0));
                    p.line_segment([pos2(x, strip_top - 4.0), pos2(x, ruler.bottom())], Stroke::new(1.5_f32, MARKER_COL));
                    if self.renaming_marker == Some(i) {
                        continue; // the rename field is drawn below
                    }
                    p.rect_filled(flag, egui::CornerRadius { nw: 0, ne: 3, sw: 0, se: 3 }, MARKER_COL);
                    p.galley(pos2(flag.left() + 4.0, flag.center().y - galley.size().y / 2.0), galley, col::darker());
                    let mresp = ui.interact(flag, ui.id().with(("pl_marker", i)), Sense::click_and_drag());
                    if mresp.double_clicked() {
                        marker_action = Some(MarkerAction::Rename(i));
                    } else if mresp.clicked() {
                        marker_action = Some(MarkerAction::Jump(m.bar));
                    }
                    if mresp.dragged_by(PointerButton::Primary) {
                        if let Some(pp) = mresp.interact_pointer_pos() {
                            marker_action = Some(MarkerAction::DragTo(i, marker_bar_at(pp.x)));
                        }
                    }
                    if mresp.drag_stopped() {
                        marker_action = Some(MarkerAction::Drop(i));
                    }
                    if mresp.hovered() && self.marker_drag.is_none() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    let has_loop = self.project.marker_loop(i).is_some();
                    mresp.context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            marker_action = Some(MarkerAction::Rename(i));
                            ui.close();
                        }
                        if ui.add_enabled(has_loop, egui::Button::new("Loop to next marker")).clicked() {
                            marker_action = Some(MarkerAction::LoopToNext(i));
                            ui.close();
                        }
                        if ui.button("Delete marker").clicked() {
                            marker_action = Some(MarkerAction::Remove(i));
                            ui.close();
                        }
                    });
                    mresp.on_hover_text(format!("{} (bar {})\nClick: jump here · Drag: move · Double-click: rename · Right-click: menu", m.name, m.bar + 1));
                }
                if let Some(i) = self.renaming_marker {
                    if let Some(bar_at) = self.project.markers.get(i).map(|m| m.bar) {
                        let x = grid.left() + bar_at as f32 * self.bar_px;
                        let edit_r = Rect::from_min_size(pos2(x, strip_top - 3.0), vec2(120.0, MARKER_STRIP_H + 3.0));
                        let mut eui = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
                        let te = eui
                            .add(egui::TextEdit::singleline(&mut self.project.markers[i].name).char_limit(MARKER_NAME_MAX).desired_width(116.0).font(FontId::proportional(10.0)));
                        if std::mem::take(&mut self.focus_rename) {
                            te.request_focus();
                        }
                        if te.changed() {
                            self.mark();
                        }
                        if te.lost_focus() || ui.input(|inp| inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Escape)) {
                            self.renaming_marker = None;
                            let m = &mut self.project.markers[i];
                            m.name = clean_marker_name(&m.name).unwrap_or_else(|| "Marker".into());
                            self.mark();
                        }
                    } else {
                        self.renaming_marker = None;
                    }
                }
                match marker_action {
                    Some(MarkerAction::Jump(b)) => {
                        self.song_mode = true;
                        self.set_position(f64::from(b * BAR_TICKS));
                    }
                    Some(MarkerAction::Rename(i)) => {
                        self.renaming_marker = Some(i);
                        self.focus_rename = true;
                    }
                    Some(MarkerAction::Remove(i)) => {
                        if i < self.project.markers.len() {
                            let m = self.project.markers.remove(i);
                            self.hint = format!("Deleted marker {}", m.name);
                            self.mark();
                        }
                    }
                    Some(MarkerAction::LoopToNext(i)) => {
                        if let Some(r) = self.project.marker_loop(i) {
                            self.project.loop_range = Some(r);
                            self.hint = format!("Loop: bars {}-{}", r.0 / BAR_TICKS + 1, r.1.div_ceil(BAR_TICKS));
                            self.mark();
                        }
                    }
                    Some(MarkerAction::DragTo(i, b)) => self.marker_drag = Some((i, b)),
                    Some(MarkerAction::Drop(i)) => {
                        if let Some((d, b)) = self.marker_drag.take() {
                            if d == i && self.project.markers.get(i).is_some_and(|m| m.bar != b) {
                                self.project.move_marker(i, b);
                                self.mark();
                            }
                        }
                    }
                    None => {}
                }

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
                    p.line_segment([pos2(grid.left(), y + TRACK_H), pos2(grid.right(), y + TRACK_H)], Stroke::new(1.0_f32, col::darker()));

                    // track header
                    let hr = Rect::from_min_size(pos2(rect.left(), y), vec2(HEADER_W - 2.0, TRACK_H - 1.0));
                    p.rect_filled(hr, 0.0, if audible { col::panel() } else { col::dark() });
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
                            if audible { col::text() } else { col::dim() },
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
                    p.circle_filled(led_r.center(), 5.5, col::darker());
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

                // time marker guides across the grid
                for (i, m) in self.project.markers.iter().enumerate() {
                    let bar_at = match self.marker_drag {
                        Some((d, b)) if d == i => b,
                        _ => m.bar,
                    };
                    let x = grid.left() + bar_at as f32 * self.bar_px;
                    p.line_segment([pos2(x, grid.top()), pos2(x, grid.bottom())], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xf2, 0xc9, 0x6b, 70)));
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
                    let pc = if c.muted { col::dim() } else { widgets::rgb(pat.color) };
                    let selected = self.clip_sel.contains(i) || matches!(self.clip_drag, Some(ClipDrag::Resize { idx }) if idx == i);
                    p.rect_filled(r, 3.0, widgets::shade(pc, if c.muted { 0.35 } else { 0.42 }));
                    let title = Rect::from_min_size(r.min, vec2(r.width(), 13.0));
                    p.rect_filled(title, 3.0, widgets::shade(pc, if c.muted { 0.5 } else { 0.8 }));
                    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, if selected { Color32::WHITE } else { widgets::shade(pc, 0.95) }), StrokeKind::Inside);
                    let clip_p = p.with_clip_rect(r.shrink(1.0));
                    clip_p.text(title.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, &pat.name, FontId::proportional(10.0), col::darker());
                    if c.muted {
                        clip_p.line_segment([pos2(title.left() + 2.0, title.center().y), pos2(title.right() - 2.0, title.center().y)], Stroke::new(1.0_f32, col::darker()));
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
                            col::darker(),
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

                // automation clips
                let span_rect = |track: usize, start: u32, len: u32| {
                    Rect::from_min_size(
                        pos2(grid.left() + start as f32 * tick_px, grid.top() + track as f32 * TRACK_H + 1.0),
                        vec2((len as f32 * tick_px - 1.0).max(4.0), TRACK_H - 3.0),
                    )
                };
                for (i, c) in self.project.auto_clips.iter().enumerate() {
                    if c.track >= SHOWN_TRACKS {
                        continue;
                    }
                    let r = span_rect(c.track, c.start, c.len);
                    let ac = if c.muted { col::dim() } else { AUTO_COLOR };
                    let open = self.auto_edit == Some(i);
                    p.rect_filled(r, 3.0, widgets::shade(ac, if c.muted { 0.25 } else { 0.3 }));
                    let title = Rect::from_min_size(r.min, vec2(r.width(), 13.0));
                    p.rect_filled(title, 3.0, widgets::shade(ac, if c.muted { 0.45 } else { 0.75 }));
                    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, if open { Color32::WHITE } else { ac }), StrokeKind::Inside);
                    let clip_p = p.with_clip_rect(r.shrink(1.0));
                    clip_p.text(title.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, c.target.label(&self.project), FontId::proportional(10.0), col::darker());
                    let body = Rect::from_min_max(pos2(r.left() + 1.0, title.bottom() + 2.0), pos2(r.right() - 1.0, r.bottom() - 3.0));
                    let y_of = |v: f32| body.bottom() - v * body.height();
                    let line = curve_line(&c.points, r.left(), r.right(), |t| r.left() + t as f32 * tick_px, y_of);
                    clip_p.add(egui::Shape::line(line, Stroke::new(1.5_f32, if c.muted { col::dim() } else { Color32::WHITE })));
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
                let auto_hit = |clips: &[AutomationClip], pos: egui::Pos2| -> Option<(usize, bool)> {
                    clips.iter().enumerate().rev().filter(|(_, c)| c.track < SHOWN_TRACKS).find_map(|(i, c)| {
                        let r = span_rect(c.track, c.start, c.len);
                        r.contains(pos).then_some((i, pos.x > r.right() - 7.0))
                    })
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
                        } else if resp.secondary_clicked() {
                            let name = self.project.next_marker_name();
                            let b = ((to_tick(pos.x) / bar_ticks).floor() as u32).min(MAX_SONG_BARS - 1);
                            if let Some(i) = self.project.add_marker(b, name) {
                                self.renaming_marker = Some(i);
                                self.focus_rename = true;
                                self.hint = format!("Added a marker at bar {}: type its name", b + 1);
                                self.mark();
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
                            let auto_here = auto_hit(&self.project.auto_clips, pos);
                            match self.playlist_tool {
                                tool if auto_here.is_some() => {
                                    if let Some((ai, edge)) = auto_here {
                                        if tool == PlaylistTool::Mute {
                                            self.project.auto_clips[ai].muted = !self.project.auto_clips[ai].muted;
                                            self.mark();
                                        } else if start_drag {
                                            let c = &self.project.auto_clips[ai];
                                            self.clip_drag = Some(if edge {
                                                ClipDrag::AutoResize { idx: ai }
                                            } else {
                                                ClipDrag::AutoMove { idx: ai, grab_ticks: to_tick(pos.x) - c.start as f32, grab_track: track as i64 - c.track as i64 }
                                            });
                                            self.auto_edit = Some(ai);
                                        } else {
                                            self.auto_edit = Some(ai);
                                        }
                                    }
                                }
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
                            if let Some((ai, _)) = auto_hit(&self.project.auto_clips, pos) {
                                self.project.auto_clips.remove(ai);
                                self.auto_edit = None;
                                self.auto_point_drag = None;
                                self.hint = "Removed automation clip".into();
                                self.mark();
                            } else if let Some((i, _)) = hit(&self.project.clips, pos) {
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
                                Some(ClipDrag::AutoMove { idx, grab_ticks, grab_track }) => {
                                    if let Some(c) = self.project.auto_clips.get_mut(idx) {
                                        let start = (snap.round(to_tick(pos.x) - grab_ticks)).min(MAX_TICKS.saturating_sub(c.len));
                                        let tr = (track as i64 - grab_track).clamp(0, SHOWN_TRACKS as i64 - 1) as usize;
                                        if c.start != start || c.track != tr {
                                            c.start = start;
                                            c.track = tr;
                                            self.dirty = true;
                                        }
                                    }
                                }
                                Some(ClipDrag::AutoResize { idx }) => {
                                    if let Some(c) = self.project.auto_clips.get_mut(idx) {
                                        let g = snap.ticks().max(STEP_TICKS);
                                        let end = ((to_tick(pos.x) / g as f32).round() as u32) * g;
                                        let len = end.saturating_sub(c.start).max(g).min(MAX_TICKS - c.start);
                                        if len != c.len {
                                            c.len = len;
                                            // points past the new end move onto it
                                            c.tidy();
                                            self.dirty = true;
                                        }
                                    }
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
            self.follow_observe(true, follow_ask, pl_out.state.offset.x, pl_out.inner_rect.width(), pl_out.content_size.x);
            if self.show_automation {
                self.automation_drawer(ui, pl_out.state.offset.x, tick_px, bars);
            }
        });
    }

    fn automation_drawer(&mut self, ui: &mut egui::Ui, hscroll: f32, tick_px: f32, bars: usize) {
        let total_w = ui.available_width();
        let (outer, _) = ui.allocate_exact_size(vec2(total_w, 98.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(outer, 0.0, col::darker());
        p.line_segment([outer.left_top(), outer.right_top()], Stroke::new(1.0_f32, col::ACCENT));

        // Left header for lane selector / add / mute / remove
        let hdr = Rect::from_min_size(outer.min, vec2(HEADER_W - 2.0, outer.height()));
        p.rect_filled(hdr, 0.0, col::panel());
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
                        points: vec![AutoPoint::new(0, def_val), AutoPoint::new(song_end, def_val)],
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
            hui.label(RichText::new("Click + to add").size(9.5).color(col::dim()));
            let canvas = Rect::from_min_max(pos2(outer.left() + HEADER_W, outer.top()), outer.max);
            p.text(
                canvas.center(),
                Align2::CENTER_CENTER,
                "No automation lanes yet — click + to add a volume, filter, delay or reverb curve",
                FontId::proportional(11.0),
                col::dim(),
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
            ui.label(RichText::new(if muted { "Muted" } else { "Active" }).size(9.5).color(col::dim()));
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

        let lane_col = if self.project.automations[li].muted { col::dim() } else { widgets::rgb(self.project.automations[li].color) };
        let tick_to_x = |t: u32| canvas.left() - hscroll + t as f32 * tick_px;
        let val_to_y = |v: f32| canvas.bottom() - 6.0 - v.clamp(0.0, 1.0) * (canvas.height() - 12.0);
        let x_to_tick = |x: f32| (((x - canvas.left() + hscroll) / tick_px).max(0.0) as u32).min(MAX_TICKS);
        let y_to_val = |y: f32| ((canvas.bottom() - 6.0 - y) / (canvas.height() - 12.0)).clamp(0.0, 1.0);

        // Draw envelope polyline
        let lane_points = &self.project.automations[li].points;
        if !lane_points.is_empty() {
            cp.add(egui::Shape::line(curve_line(lane_points, canvas.left(), canvas.right(), tick_to_x, val_to_y), Stroke::new(2.0_f32, lane_col)));
            for pt in lane_points {
                point_marker(&cp, pos2(tick_to_x(pt.tick), val_to_y(pt.value)), pt.shape, lane_col, Color32::WHITE);
            }
        }
        if self.song_mode {
            let px = canvas.left() - hscroll + self.pos_ticks as f32 * tick_px;
            cp.line_segment([pos2(px, canvas.top()), pos2(px, canvas.bottom())], Stroke::new(1.5_f32, col::ACCENT));
        }

        // Interaction: click adds point, drag moves nearest point, right-click removes point
        let snap = if ui.input(|i| i.modifiers.alt) { Snap::Off } else { self.playlist_snap };
        let shift = ui.input(|i| i.modifiers.shift);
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
            } else if shift {
                if resp.clicked() {
                    if let Some(pi) = hit_pt(&self.project.automations[li].points) {
                        let pt = &mut self.project.automations[li].points[pi];
                        pt.shape = pt.shape.next();
                        self.hint = format!("{}: {}", self.project.automations[li].name, self.project.automations[li].points[pi].shape.label());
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
                    self.project.automations[li].points.push(AutoPoint::new(tick, value));
                    self.project.automations[li].points.sort_by_key(|a| a.tick);
                    let pi = self.project.automations[li].points.iter().position(|a| a.tick == tick && (a.value - value).abs() < 1e-5).unwrap_or(0);
                    self.auto_drag = Some((li, pi));
                    self.mark();
                }
            } else if resp.clicked() {
                if hit_pt(&self.project.automations[li].points).is_none() {
                    let tick = snap.round(x_to_tick(pos.x) as f32).min(MAX_TICKS);
                    let value = y_to_val(pos.y);
                    self.project.automations[li].points.push(AutoPoint::new(tick, value));
                    self.project.automations[li].points.sort_by_key(|a| a.tick);
                    self.mark();
                }
            } else if resp.dragged_by(PointerButton::Primary) {
                if let Some((dli, dpi)) = self.auto_drag {
                    if dli == li && dpi < self.project.automations[li].points.len() {
                        let tick = snap.round(x_to_tick(pos.x) as f32).min(MAX_TICKS);
                        let value = y_to_val(pos.y);
                        let shape = self.project.automations[li].points[dpi].shape;
                        self.project.automations[li].points[dpi] = AutoPoint { tick, value, shape };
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

/// Sub-steps a smooth segment is drawn with.
const SMOOTH_STEPS: u32 = 12;

/// The screen polyline of a curve from `left` to `right`: flat before the first and after the last
/// point, a hold drawn as a step (horizontal, then vertical), a smooth segment sampled in
/// [`SMOOTH_STEPS`] sub-steps and a line straight.
fn curve_line(points: &[AutoPoint], left: f32, right: f32, x_of: impl Fn(u32) -> f32, y_of: impl Fn(f32) -> f32) -> Vec<egui::Pos2> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return Vec::new() };
    let mut line = Vec::with_capacity(points.len() + 2);
    line.push(pos2(left, y_of(first.value)));
    for (i, a) in points.iter().enumerate() {
        line.push(pos2(x_of(a.tick), y_of(a.value)));
        let Some(b) = points.get(i + 1) else { break };
        match a.shape {
            CurveShape::Linear => {}
            CurveShape::Hold => line.push(pos2(x_of(b.tick), y_of(a.value))),
            CurveShape::Smooth => {
                for k in 1..SMOOTH_STEPS {
                    let frac = k as f32 / SMOOTH_STEPS as f32;
                    let x = x_of(a.tick) + (x_of(b.tick) - x_of(a.tick)) * frac;
                    line.push(pos2(x, y_of(a.value + (b.value - a.value) * a.shape.ease(frac))));
                }
            }
        }
    }
    line.push(pos2(right, y_of(last.value)));
    line
}

/// A curve point's marker: a square for a hold, a larger ringed circle for a smooth segment and the
/// plain circle for a line.
fn point_marker(p: &egui::Painter, at: egui::Pos2, shape: CurveShape, fill: Color32, outline: Color32) {
    let stroke = Stroke::new(1.0_f32, outline);
    match shape {
        CurveShape::Linear => {
            p.circle_filled(at, 4.5, fill);
            p.circle_stroke(at, 4.5, stroke);
        }
        CurveShape::Hold => {
            let r = Rect::from_center_size(at, vec2(8.0, 8.0));
            p.rect_filled(r, 0.0, fill);
            p.rect_stroke(r, 0.0, stroke, StrokeKind::Inside);
        }
        CurveShape::Smooth => {
            p.circle_filled(at, 5.5, fill);
            p.circle_stroke(at, 5.5, stroke);
        }
    }
}

/// The controls' automation menus: the target picked this frame, and what moves each automated
/// target (from [`Project::automated_by`], refreshed once a frame so the controls can read it while
/// the project is borrowed for editing).
#[derive(Default)]
pub struct AutoMenu {
    pub picked: Option<AutomationTarget>,
    automated: Vec<(AutomationTarget, String)>,
}

impl AutoMenu {
    pub fn refresh(&mut self, p: &Project) {
        self.automated.clear();
        let targets = p.auto_clips.iter().map(|c| c.target).chain(p.automations.iter().map(|l| l.target));
        for t in targets {
            if !self.automated.iter().any(|(x, _)| *x == t) {
                if let Some(by) = p.automated_by(t) {
                    self.automated.push((t, by));
                }
            }
        }
    }
}

/// Adds "Create automation clip" to a control's right-click menu. Picking it asks for a clip of
/// `target`, which the app makes after the panels draw. When automation already moves the target in
/// song playback, the control gets a dot in the automation colour and says so on hover and in its
/// menu, since turning it then changes only the value used outside the automated range.
pub fn automation_menu(resp: &egui::Response, target: AutomationTarget, menu: &mut AutoMenu) {
    let by = menu.automated.iter().find(|(t, _)| *t == target).map(|(_, by)| by.clone());
    if let Some(by) = &by {
        let painter = resp.ctx.layer_painter(resp.layer_id);
        painter.circle_filled(resp.rect.right_top() + vec2(-3.0, 3.0), 3.0, AUTO_COL);
        resp.clone().on_hover_text(format!("Automated by {by}: in song playback the curve sets this value"));
    }
    resp.context_menu(|ui| {
        if let Some(by) = &by {
            ui.label(RichText::new(format!("Automated by {by}")).color(AUTO_COL).size(11.0));
        }
        if ui.button("Create automation clip").clicked() {
            menu.picked = Some(target);
            ui.close();
        }
    });
}

/// The first playlist track (of the shown ones) with no clip of either kind, or the last shown track.
fn free_track(p: &Project) -> usize {
    (0..SHOWN_TRACKS).find(|&t| !p.clips.iter().any(|c| c.track == t) && !p.auto_clips.iter().any(|c| c.track == t)).unwrap_or(SHOWN_TRACKS - 1)
}

impl App {
    /// A control's "Create automation clip": a clip over the whole song (at least 4 bars) on a free
    /// track, flat at the control's value, opened in the curve editor.
    pub fn create_automation_clip(&mut self, target: AutomationTarget) {
        self.add_automation_clip(target, 0);
    }

    /// Places an automation clip of `target` at `start` ticks on a free track and opens it.
    pub fn add_automation_clip(&mut self, target: AutomationTarget, start: u32) {
        if !target.can_add(&self.project) {
            return;
        }
        let start = start.min(MAX_TICKS - BAR_TICKS);
        let len = self.project.song_length_ticks().saturating_sub(start).max(4 * BAR_TICKS).min(MAX_TICKS - start);
        let track = free_track(&self.project);
        let value = target.current_unit(&self.project);
        self.project.auto_clips.push(AutomationClip::flat(track, start, len, target, value));
        self.auto_edit = Some(self.project.auto_clips.len() - 1);
        self.auto_point_drag = None;
        self.hint = format!("Automation clip for {} on {}", target.label(&self.project), self.project.track_names[track]);
        self.mark();
    }

    /// The curve editor of the open automation clip: click adds a point, dragging moves one,
    /// right-click deletes one (a curve keeps at least one point). Alt turns snapping off.
    pub fn automation_clip_editor(&mut self, ctx: &egui::Context) {
        let Some(ci) = self.auto_edit else { return };
        if ci >= self.project.auto_clips.len() {
            self.auto_edit = None;
            self.auto_point_drag = None;
            return;
        }
        let target = self.project.auto_clips[ci].target;
        let mut open = true;
        let mut remove = false;
        let tlabel = target.label(&self.project);
        let title = format!("Automation clip · {tlabel}");
        egui::Window::new(title).id(egui::Id::new("auto_clip_editor")).open(&mut open).default_pos(pos2(360.0, 220.0)).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("auto_clip_editor"));
            let (track, start, len, muted) = {
                let c = &self.project.auto_clips[ci];
                (c.track, c.start, c.len, c.muted)
            };
            ui.horizontal(|ui| {
                let bar = f64::from(BAR_TICKS);
                ui.label(
                    RichText::new(format!("{} · bar {} · {} bars", self.project.track_names[track], start / BAR_TICKS + 1, f64::from(len) / bar)).size(11.0).color(col::dim()),
                );
                if widgets::flat_button(ui, if muted { "Unmute" } else { "Mute" }, muted, 54.0, 18.0, col::RED).on_hover_text("A muted clip leaves its target alone").clicked() {
                    self.project.auto_clips[ci].muted = !muted;
                    self.mark();
                }
                if widgets::flat_button(ui, "Delete", false, 54.0, 18.0, col::RED).on_hover_text("Remove this automation clip").clicked() {
                    remove = true;
                }
            });
            let (rect, resp) = ui.allocate_exact_size(vec2(460.0, 170.0), Sense::click_and_drag());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 3.0, col::darker());
            let inner = rect.shrink2(vec2(8.0, 8.0));
            let tick_px = inner.width() / len.max(1) as f32;
            // beat lines, bar lines brighter
            let mut beat = 0;
            while beat * PPQ <= len {
                let x = inner.left() + (beat * PPQ) as f32 * tick_px;
                let c = if (beat * PPQ).is_multiple_of(BAR_TICKS) { col::GRID_BAR } else { col::GRID };
                if tick_px * PPQ as f32 >= 4.0 || (beat * PPQ).is_multiple_of(BAR_TICKS) {
                    p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0_f32, c));
                }
                beat += 1;
            }
            let x_of = |t: u32| inner.left() + t as f32 * tick_px;
            let y_of = |v: f32| inner.bottom() - v.clamp(0.0, 1.0) * inner.height();
            let tick_of = |x: f32| (((x - inner.left()) / tick_px).max(0.0) as u32).min(len);
            let val_of = |y: f32| ((inner.bottom() - y) / inner.height()).clamp(0.0, 1.0);
            // the target's own value, for reference
            let own = target.current_unit(&self.project);
            p.line_segment([pos2(inner.left(), y_of(own)), pos2(inner.right(), y_of(own))], Stroke::new(1.0_f32, widgets::shade(col::ACCENT, 0.5)));
            let ac = if muted { col::dim() } else { AUTO_COLOR };
            let pts: Vec<egui::Pos2> = self.project.auto_clips[ci].points.iter().map(|pt| pos2(x_of(pt.tick), y_of(pt.value))).collect();
            p.add(egui::Shape::line(curve_line(&self.project.auto_clips[ci].points, inner.left(), inner.right(), x_of, y_of), Stroke::new(2.0_f32, ac)));
            for (k, (pt, src)) in pts.iter().zip(&self.project.auto_clips[ci].points).enumerate() {
                point_marker(&p, *pt, src.shape, ac, if self.auto_point_drag == Some(k) { col::ACCENT } else { Color32::WHITE });
            }
            // the playhead, when it is inside the clip
            if self.song_mode && self.pos_ticks >= f64::from(start) && self.pos_ticks < f64::from(start + len) {
                let x = inner.left() + (self.pos_ticks as f32 - start as f32) * tick_px;
                p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.5_f32, col::ACCENT));
            }

            let snap_off = ui.input(|i| i.modifiers.alt);
            let snap = |t: u32| if snap_off { t } else { ((t + STEP_TICKS / 2) / STEP_TICKS * STEP_TICKS).min(len) };
            let near = |pos: egui::Pos2| pts.iter().enumerate().map(|(k, q)| (k, q.distance(pos))).filter(|(_, d)| *d <= 8.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k);
            if let Some(hp) = resp.hover_pos() {
                let hovered = near(hp).map(|k| self.project.auto_clips[ci].points[k]);
                let mut text = target.describe(hovered.map_or(val_of(hp.y), |pt| pt.value));
                if let Some(pt) = hovered.filter(|pt| !pt.shape.is_linear()) {
                    text = format!("{text} · {}", pt.shape.label());
                }
                p.text(rect.right_top() + vec2(-6.0, 4.0), Align2::RIGHT_TOP, text, FontId::proportional(10.5), col::text());
            }
            let shift = ui.input(|i| i.modifiers.shift);
            if let Some(pos) = resp.interact_pointer_pos() {
                let points = &mut self.project.auto_clips[ci].points;
                if shift {
                    if let Some(k) = near(pos).filter(|_| resp.clicked()) {
                        points[k].shape = points[k].shape.next();
                        self.hint = format!("{tlabel}: {}", points[k].shape.label());
                        self.dirty = true;
                    }
                } else if resp.secondary_clicked() {
                    if let Some(k) = near(pos) {
                        if points.len() > 1 {
                            points.remove(k);
                            self.auto_point_drag = None;
                            self.dirty = true;
                        }
                    }
                } else if resp.drag_started_by(PointerButton::Primary) || resp.clicked() {
                    let origin = if resp.clicked() { pos } else { ui.input(|i| i.pointer.press_origin()).unwrap_or(pos) };
                    match near(origin) {
                        Some(k) => self.auto_point_drag = Some(k),
                        None if points.len() < MAX_AUTO_POINTS => {
                            let pt = AutoPoint::new(snap(tick_of(origin.x)), val_of(origin.y));
                            let k = points.partition_point(|q| q.tick <= pt.tick);
                            points.insert(k, pt);
                            self.auto_point_drag = Some(k);
                            self.dirty = true;
                        }
                        None => {}
                    }
                } else if resp.dragged_by(PointerButton::Primary) {
                    if let Some(k) = self.auto_point_drag.filter(|&k| k < points.len()) {
                        // a point moves between its neighbours, so the curve keeps its order
                        let lo = if k > 0 { points[k - 1].tick } else { 0 };
                        let hi = points.get(k + 1).map_or(len, |q| q.tick);
                        let pt = AutoPoint { tick: snap(tick_of(pos.x)).clamp(lo, hi), value: val_of(pos.y), shape: points[k].shape };
                        if points[k] != pt {
                            points[k] = pt;
                            self.hint = format!("{tlabel}: {}", target.describe(pt.value));
                            self.dirty = true;
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                self.auto_point_drag = None;
            }
            ui.label(RichText::new("Click: add point · Drag: move · Right-click: delete · Shift+click: line / hold / smooth · Alt: no snap").size(10.0).color(col::dim()));
        });
        if remove {
            self.project.auto_clips.remove(ci);
            self.mark();
            open = false;
        }
        if !open {
            self.auto_edit = None;
            self.auto_point_drag = None;
        }
    }
}
