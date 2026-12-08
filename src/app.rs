//! Main window: menu, transport toolbar, browser, and window management.

use crate::edit::{self, FollowView, History, Selection, Snap};
use crate::engine::{self, Cmd, ToAudio};
use crate::glass;
use crate::glass::WindowExt as _;
use crate::look::{GlassLook, GlassPrefs};
use crate::model::*;
use crate::store;
use crate::widgets::{self, col};
use egui::{vec2, Align2, Color32, FontId, Key, RichText, Sense, Stroke};
use std::path::PathBuf;

/// Active editing tool in the piano roll.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PianoTool {
    Draw,
    Paint,
    Slice,
    Mute,
    Select,
}

/// Active editing tool in the playlist.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlaylistTool {
    Draw,
    Slice,
    Mute,
    Select,
}

/// A drag in the piano roll. `Move` carries the selected notes as they were when the
/// drag began, so the whole selection moves by one offset without drifting.
#[derive(Clone, PartialEq)]
pub enum NoteDrag {
    Move { anchor: usize, grab_ticks: f32, grab_key: i32, orig: Vec<(usize, Note)> },
    Resize { anchor: usize, orig: Vec<(usize, u32)> },
    Marquee { from: egui::Pos2 },
    Paint { last_slot: Option<(u32, u8)> },
    Slice { from: egui::Pos2 },
    MuteToggle { target_muted: bool, touched: Vec<usize> },
}

#[derive(Clone, PartialEq)]
pub enum ClipDrag {
    Move {
        anchor: usize,
        grab_ticks: f32,
        grab_track: i64,
        orig: Vec<(usize, Clip)>,
    },
    Resize {
        idx: usize,
    },
    Marquee {
        from: egui::Pos2,
    },
    Slice {
        from: egui::Pos2,
    },
    LoopSelect {
        from_tick: u32,
    },
    /// Moving automation clip `idx`, grabbed `grab_ticks` after its start and `grab_track` rows below its track.
    AutoMove {
        idx: usize,
        grab_ticks: f32,
        grab_track: i64,
    },
    /// Dragging the end of automation clip `idx`.
    AutoResize {
        idx: usize,
    },
}

/// Which editor the edit shortcuts (copy, paste, delete, arrows) act on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Piano,
    Playlist,
    Rack,
}

/// One edit-menu action, run on the focused editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    SelectNone,
    Nudge(i64),
    Transpose(i32),
    Track(i64),
}

/// The export window's choices: the loop range instead of the whole song, the sample rate and the bit depth.
#[derive(Clone, Copy)]
pub struct ExportPick {
    pub loop_only: bool,
    pub sample_rate: u32,
    pub bits: u16,
}

impl Default for ExportPick {
    fn default() -> Self {
        Self { loop_only: false, sample_rate: SAMPLE_RATE, bits: 16 }
    }
}

/// The MIDI windows (FILE, Export MIDI and Import MIDI); the browser build has neither.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone, Default)]
pub struct MidiUi {
    pub show_export: bool,
    /// Export the current pattern instead of the song.
    pub pattern_only: bool,
    pub show_import: bool,
    /// The file to import, typed or picked from the projects folder.
    pub import_path: String,
    /// Take the file's first tempo as the project tempo.
    pub use_tempo: bool,
}

/// A request to replace the current project, held while the unsaved-changes prompt is open.
#[derive(Clone)]
pub enum Switch {
    New,
    Demo,
    Saved(store::Saved),
}

pub struct App {
    pub project: Project,
    /// The UI's end of the link to the audio callback (a `RefCell` because `send` takes `&self`).
    link: std::cell::RefCell<engine::AudioLink>,
    /// The last transport state sent to the audio side.
    sent_transport: Option<(bool, bool, usize)>,
    _audio: engine::AudioOut,
    pub dirty: bool,
    /// Fingerprint of the project as last written to disk or browser storage (an explicit save or an
    /// autosave). The autosave tick compares against it, because `dirty` is cleared every frame.
    persisted_fp: u64,
    /// Seconds on the egui clock at which the next autosave check is due.
    next_autosave: f64,
    /// An autosave newer than the last save, waiting for the user to Recover or Discard it.
    pending_recovery: Option<Project>,
    /// The recovery window was closed with its X. The offer stays pending, so the autosave it came
    /// from is never overwritten; the window is just not drawn again until the next start.
    recovery_hidden: bool,
    /// Fingerprint at the last explicit save or open (not an autosave). Changes after it are unsaved.
    saved_fp: u64,
    /// A New, demo or Open request waiting for the user to answer the unsaved-changes prompt.
    pending_switch: Option<Switch>,
    // view state
    pub show_rack: bool,
    pub show_piano: bool,
    pub show_mixer: bool,
    pub show_browser: bool,
    pub show_channel: bool,
    /// The path typed in the channel settings window's "Load sample…" row, and whether the row is open.
    pub sample_path: String,
    pub sample_path_open: bool,
    pub show_help: bool,
    pub show_open: bool,
    pub show_export: bool,
    pub export_pick: ExportPick,
    pub midi: MidiUi,
    pub selected_channel: usize,
    pub selected_insert: usize,
    pub current_pattern: usize,
    pub song_mode: bool,
    pub playing: bool,
    /// Follow playhead: while playing, the playlist (song mode) and the piano roll (pattern mode)
    /// turn a page when the playhead reaches the right edge. A view preference, not project data.
    pub follow_playhead: bool,
    /// The user scrolled a following view by hand; following waits for the next play.
    pub follow_paused: bool,
    pub follow_playlist: FollowView,
    pub follow_piano: FollowView,
    /// The count-in length the CNT button turns back on with (1, 2 or 4 bars).
    pub count_in_pick: u8,
    pub recording: bool,
    /// The engine is in the count-in before playback (the playhead is held, so nothing is recorded).
    pub counting_in: bool,
    pub rec_held: Vec<(Key, u8, u32)>,
    pub renaming_pattern: bool,
    // read back from the engine
    pub pos_ticks: f64,
    pub meters: Vec<[f32; 2]>,
    pub peak_hold: Vec<[f32; 2]>,
    pub scope: Vec<f32>,
    pub load: f32,
    pub voices: usize,
    pub audio_ok: bool,
    pub device: String,
    // editors
    pub show_graph: bool,
    /// The per-step value the graph editor under the channel rack shows and draws.
    pub graph_param: StepParam,
    pub step_paint: Option<(usize, f32)>,
    pub piano_tool: PianoTool,
    pub piano_scale: edit::Scale,
    pub piano_root: u8,
    pub snap_to_scale: bool,
    pub chord_stamp: edit::ChordStamp,
    pub humanize_seed: u32,
    pub playlist_tool: PlaylistTool,
    pub renaming_track: Option<usize>,
    /// A rename field was just opened: it takes keyboard focus on this frame, so typing reaches it.
    pub focus_rename: bool,
    pub show_automation: bool,
    pub selected_auto: usize,
    pub auto_drag: Option<(usize, usize)>,
    /// The automation right-click menus of the controls: what was picked this frame, and which
    /// targets automation moves (refreshed each frame, so a control can show it).
    pub auto_create: crate::playlist::AutoMenu,
    /// The automation clip open in the curve editor.
    pub auto_edit: Option<usize>,
    /// The curve-editor point being dragged.
    pub auto_point_drag: Option<usize>,
    pub note_drag: Option<NoteDrag>,
    pub last_note_len: u32,
    pub piano_zoom: f32,
    pub clip_drag: Option<ClipDrag>,
    /// The playlist marker being renamed, by index.
    pub renaming_marker: Option<usize>,
    /// The playlist marker being dragged and the bar it would land on.
    pub marker_drag: Option<(usize, u32)>,
    pub bar_px: f32,
    pub hint: String,
    // editing
    pub history: History,
    pub focus: Focus,
    pub snap: Snap,
    pub playlist_snap: Snap,
    pub note_sel: Selection,
    pub note_sel_owner: (usize, usize),
    pub clip_sel: Selection,
    pub note_clipboard: Vec<Note>,
    pub clip_clipboard: Vec<Clip>,
    /// The channel-rack step rectangle, with the pattern it belongs to.
    pub rack_sel: Option<(usize, edit::StepRect)>,
    /// The cell where a rack selection drag started; set while the mouse is held.
    pub rack_drag: Option<(usize, usize)>,
    /// The last rack cell clicked (channel, step): where a paste lands when nothing is selected.
    pub rack_cursor: (usize, usize),
    pub rack_clipboard: edit::StepClip,
    pub piano_cursor: u32,
    pub playlist_cursor: (u32, usize),
    sel_shape: (usize, usize),
    clipboard_text: Option<String>,
    pub held_keys: Vec<(Key, u8)>,
    pub octave: i32,
    tap_times: Vec<f64>,
    /// The appearance settings. With `--glass` or `--screenshot` they are for this run only.
    pub glass: GlassPrefs,
    glass_forced: bool,
    glass_saved: GlassPrefs,
    glass_gl: std::sync::Arc<std::sync::Mutex<glass::GlassGl>>,
    glass_failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    glass_failed_seen: bool,
    /// The system's own glass, when this run uses it (macOS 26 and later).
    #[cfg(target_os = "macos")]
    native: Option<crate::glass_native::NativeGlass>,
    /// The panels with a gap around them, as of this frame (filled in once the panels have been shown).
    pub islands: Vec<(egui::Rect, egui::Margin)>,
    /// The first shape of the background layer, held back at the start of a frame and filled with the
    /// glass backdrop at its end, when this frame's panels are known.
    backdrop_slot: Option<egui::layers::ShapeIdx>,
    /// The window's title bar is under our top strip (macOS, with the system's glass).
    chrome: bool,
    style_glass: Option<(bool, bool)>,
    show_appearance: bool,
    /// Where the playlist grid was drawn this frame (the top-left of track 0 at tick 0, after
    /// scrolling) and its tick width, so the glass backdrop can continue it under the panels.
    pub pl_geom: Option<(egui::Pos2, f32)>,
    // screenshot
    frame: u64,
    screenshot: Option<PathBuf>,
    shot_requested: bool,
    first_frame: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, screenshot: Option<PathBuf>, open: Option<PathBuf>, glass_arg: Option<GlassPrefs>, native_wanted: bool) -> Self {
        #[cfg(not(target_os = "macos"))]
        let _ = cc;
        let (glass_prefs, glass_forced) = load_glass_prefs(glass_arg, screenshot.is_some());
        col::set_glass(glass_prefs.enabled);
        let project = Project::demo();
        let (audio, link) = engine::start_audio(&project, screenshot.is_none());
        let history = History::new(&project);
        let persisted_fp = project_fingerprint(&project);
        let mut app = Self {
            project,
            link: std::cell::RefCell::new(link),
            sent_transport: None,
            _audio: audio,
            dirty: false,
            persisted_fp,
            next_autosave: AUTOSAVE_INTERVAL_SECS,
            pending_recovery: None,
            recovery_hidden: false,
            saved_fp: persisted_fp,
            pending_switch: None,
            show_rack: true,
            show_piano: true,
            show_mixer: true,
            show_browser: true,
            show_channel: false,
            sample_path: String::new(),
            sample_path_open: false,
            show_help: false,
            show_open: false,
            show_export: false,
            export_pick: ExportPick::default(),
            midi: MidiUi::default(),
            selected_channel: 4,
            selected_insert: 5,
            current_pattern: 0,
            song_mode: true,
            playing: false,
            follow_playhead: true,
            follow_paused: false,
            follow_playlist: FollowView::default(),
            follow_piano: FollowView::default(),
            count_in_pick: 1,
            recording: false,
            counting_in: false,
            rec_held: Vec::new(),
            renaming_pattern: false,
            pos_ticks: 0.0,
            meters: vec![[0.0; 2]; MIXER_TRACKS],
            peak_hold: vec![[0.0; 2]; MIXER_TRACKS],
            scope: vec![0.0; 1024],
            load: 0.0,
            voices: 0,
            audio_ok: false,
            device: String::new(),
            show_graph: false,
            graph_param: StepParam::Velocity,
            step_paint: None,
            piano_tool: PianoTool::Draw,
            piano_scale: edit::Scale::Minor,
            piano_root: 9, // A minor matches the demo song
            snap_to_scale: false,
            chord_stamp: edit::ChordStamp::Single,
            humanize_seed: 2026,
            playlist_tool: PlaylistTool::Draw,
            renaming_track: None,
            focus_rename: false,
            show_automation: false,
            selected_auto: 0,
            auto_drag: None,
            auto_create: Default::default(),
            auto_edit: None,
            auto_point_drag: None,
            note_drag: None,
            last_note_len: STEP_TICKS * 2,
            piano_zoom: 1.0,
            clip_drag: None,
            renaming_marker: None,
            marker_drag: None,
            bar_px: 64.0,
            hint: "Welcome! Press Space to play the demo song.".into(),
            history,
            focus: Focus::Piano,
            snap: Snap::Step,
            playlist_snap: Snap::Bar,
            note_sel: Selection::default(),
            note_sel_owner: (0, 0),
            clip_sel: Selection::default(),
            note_clipboard: Vec::new(),
            clip_clipboard: Vec::new(),
            rack_sel: None,
            rack_drag: None,
            rack_cursor: (0, 0),
            rack_clipboard: edit::StepClip::default(),
            piano_cursor: 0,
            playlist_cursor: (0, 0),
            sel_shape: (0, 0),
            clipboard_text: None,
            held_keys: Vec::new(),
            octave: 5,
            tap_times: Vec::new(),
            glass: glass_prefs,
            glass_forced,
            glass_saved: glass_prefs,
            glass_gl: Default::default(),
            glass_failed: Default::default(),
            glass_failed_seen: false,
            #[cfg(target_os = "macos")]
            native: native_wanted.then(|| native_setup(cc)).flatten(),
            islands: Vec::new(),
            backdrop_slot: None,
            chrome: native_wanted && cfg!(target_os = "macos"),
            style_glass: None,
            show_appearance: false,
            pl_geom: None,
            frame: 0,
            shot_requested: false,
            first_frame: true,
            screenshot,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &open {
            app.load_file(path);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = open;
        app.history.reset(&app.project);
        if app.screenshot.is_none() {
            let autosave = store::autosave_read();
            app.pending_recovery = recovery_offer(autosave.as_ref().map(|(ms, text)| (*ms, text.as_str())), store::last_save_ms());
        }
        if app.screenshot.is_some() {
            // show something alive in the check picture
            app.playing = true;
            app.set_position((STEPS_PER_BAR * STEP_TICKS * 6) as f64);
        }
        app
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    /// Runs an edit-menu action on the focused editor.
    pub fn edit(&mut self, a: EditAction) {
        match a {
            EditAction::Undo | EditAction::Redo => {
                let p = if a == EditAction::Undo { self.history.undo(&self.project) } else { self.history.redo(&self.project) };
                match p {
                    Some(p) => {
                        self.project = p;
                        self.current_pattern = self.current_pattern.min(self.project.patterns.len().saturating_sub(1));
                        self.selected_channel = self.selected_channel.min(self.project.channels.len().saturating_sub(1));
                        self.note_sel.clear();
                        self.clip_sel.clear();
                        self.rack_sel = None;
                        self.rack_drag = None;
                        self.note_drag = None;
                        self.clip_drag = None;
                        self.renaming_marker = None;
                        self.marker_drag = None;
                        // the clip indexes may have changed under the curve editor
                        self.close_auto_editor();
                        self.send(Cmd::Panic);
                        self.mark();
                        self.hint = if a == EditAction::Undo { "Undo".into() } else { "Redo".into() };
                    }
                    None => self.hint = if a == EditAction::Undo { "Nothing to undo".into() } else { "Nothing to redo".into() },
                }
                return;
            }
            _ => {}
        }
        match self.focus {
            Focus::Piano => self.edit_notes(a),
            Focus::Playlist => self.edit_clips(a),
            Focus::Rack => self.edit_rack(a),
        }
        // the engine plays from its own copy; send it the edited project
        self.mark();
    }

    fn edit_notes(&mut self, a: EditAction) {
        let (pi, ci) = (self.current_pattern, self.selected_channel);
        if ci >= self.project.channels.len() {
            return;
        }
        if self.note_sel_owner != (pi, ci) {
            self.note_sel.clear();
            self.note_sel_owner = (pi, ci);
        }
        let snap = self.snap;
        let notes = &mut self.project.patterns[pi].data[ci].notes;
        self.note_sel.clamp(notes.len());
        let had = !self.note_sel.is_empty();
        match a {
            EditAction::Copy | EditAction::Cut => {
                if had {
                    self.note_clipboard = edit::copy_selected(notes, &self.note_sel);
                    self.clipboard_text = Some(format!("BeatCraft: {} notes", self.note_clipboard.len()));
                    if a == EditAction::Cut {
                        edit::remove_selected(notes, &self.note_sel);
                        self.note_sel.clear();
                    }
                    self.hint = format!("{} {} note(s)", if a == EditAction::Cut { "Cut" } else { "Copied" }, self.note_clipboard.len());
                }
            }
            EditAction::Paste => {
                if !self.note_clipboard.is_empty() {
                    self.note_sel = edit::paste_at(notes, &self.note_clipboard, self.piano_cursor);
                    self.hint = format!("Pasted {} note(s)", self.note_clipboard.len());
                }
            }
            EditAction::Duplicate if had => self.note_sel = edit::duplicate_selected(notes, &self.note_sel, if snap == Snap::Off { Snap::Step } else { snap }),
            EditAction::Delete if had => {
                edit::remove_selected(notes, &self.note_sel);
                self.note_sel.clear();
            }
            EditAction::SelectAll => self.note_sel = Selection::all(notes.len()),
            EditAction::SelectNone => self.note_sel.clear(),
            EditAction::Nudge(dir) if had => edit::nudge_selected(notes, &self.note_sel, dir * snap.ticks() as i64),
            EditAction::Transpose(semis) if had => {
                edit::transpose_selected(notes, &self.note_sel, semis, crate::piano::LOW_KEY, crate::piano::HIGH_KEY - 1);
            }
            _ => {}
        }
    }

    /// Copy, cut, paste, delete and select-all on the channel rack's step rectangle.
    fn edit_rack(&mut self, a: EditAction) {
        let pi = self.current_pattern;
        let pat = &mut self.project.patterns[pi];
        let (channels, steps) = (pat.data.len(), pat.steps);
        // a selection taken in another pattern, or one the pattern has shrunk away from, is dropped
        if let Some((owner, rect)) = self.rack_sel {
            if owner != pi || rect.clipped(channels, steps) != Some(rect) {
                self.rack_sel = None;
            }
        }
        let had = self.rack_sel.map(|(_, r)| r);
        match a {
            EditAction::Copy | EditAction::Cut => {
                if let Some(rect) = had {
                    self.rack_clipboard = edit::copy_steps(&pat.data, rect, steps);
                    let (rows, cols) = self.rack_clipboard.size();
                    self.clipboard_text = Some(format!("BeatCraft: {rows} x {cols} steps"));
                    if a == EditAction::Cut {
                        edit::clear_steps(&mut pat.data, rect, steps);
                        self.rack_sel = None;
                    }
                    self.hint = format!("{} {rows} x {cols} step(s)", if a == EditAction::Cut { "Cut" } else { "Copied" });
                } else {
                    self.hint = "Select steps first (Shift+drag on the channel rack)".into();
                }
            }
            EditAction::Paste => {
                if self.rack_clipboard.is_empty() {
                    self.hint = "Nothing copied".into();
                } else {
                    let at = had.map_or(self.rack_cursor, |r| r.origin());
                    if let Some(rect) = edit::paste_steps(&mut pat.data, &self.rack_clipboard, at, steps) {
                        self.rack_sel = Some((pi, rect));
                        self.hint = format!("Pasted {} x {} steps", rect.ch1 - rect.ch0 + 1, rect.s1 - rect.s0 + 1);
                    } else {
                        self.hint = "Paste is outside the pattern".into();
                    }
                }
            }
            EditAction::Delete => {
                if let Some(rect) = had {
                    edit::clear_steps(&mut pat.data, rect, steps);
                    self.rack_sel = None;
                }
            }
            EditAction::SelectAll => self.rack_sel = edit::StepRect::all(channels, steps).map(|r| (pi, r)),
            EditAction::SelectNone => self.rack_sel = None,
            // the rack has no notes to move, transpose or duplicate
            _ => {}
        }
    }

    fn edit_clips(&mut self, a: EditAction) {
        let snap = self.playlist_snap;
        let clips = &mut self.project.clips;
        self.clip_sel.clamp(clips.len());
        let had = !self.clip_sel.is_empty();
        match a {
            EditAction::Copy | EditAction::Cut => {
                if had {
                    // keep each clip's track: paste moves in time only
                    self.clip_clipboard = edit::copy_selected(clips, &self.clip_sel);
                    self.clipboard_text = Some(format!("BeatCraft: {} clips", self.clip_clipboard.len()));
                    if a == EditAction::Cut {
                        edit::remove_selected(clips, &self.clip_sel);
                        self.clip_sel.clear();
                    }
                    self.hint = format!("{} {} clip(s)", if a == EditAction::Cut { "Cut" } else { "Copied" }, self.clip_clipboard.len());
                }
            }
            EditAction::Paste => {
                if !self.clip_clipboard.is_empty() {
                    self.clip_sel = edit::paste_at(clips, &self.clip_clipboard, self.playlist_cursor.0);
                    self.hint = format!("Pasted {} clip(s)", self.clip_clipboard.len());
                }
            }
            EditAction::Duplicate if had => self.clip_sel = edit::duplicate_selected(clips, &self.clip_sel, if snap == Snap::Off { Snap::Beat } else { snap }),
            EditAction::Delete if had => {
                edit::remove_selected(clips, &self.clip_sel);
                self.clip_sel.clear();
            }
            EditAction::SelectAll => self.clip_sel = Selection::all(clips.len()),
            EditAction::SelectNone => self.clip_sel.clear(),
            EditAction::Nudge(dir) if had => edit::nudge_selected(clips, &self.clip_sel, dir * snap.ticks().max(STEP_TICKS) as i64),
            EditAction::Track(dir) if had => {
                let lo = self.clip_sel.indexes().iter().filter_map(|&i| clips.get(i)).map(|c| c.track as i64).min().unwrap_or(0);
                let hi = self.clip_sel.indexes().iter().filter_map(|&i| clips.get(i)).map(|c| c.track as i64).max().unwrap_or(0);
                // stay on the tracks the playlist shows
                let by = edit::bounded_shift(dir, lo, hi, 0, crate::playlist::SHOWN_TRACKS as i64 - 1);
                for &i in self.clip_sel.indexes() {
                    clips[i].track = (clips[i].track as i64 + by) as usize;
                }
            }
            _ => {}
        }
    }

    pub fn send(&self, cmd: Cmd) {
        self.link.borrow_mut().send(ToAudio::Cmd(cmd));
    }

    fn sync_from_engine(&mut self) {
        let mut link = self.link.borrow_mut();
        // old projects the audio side handed back are freed here, not in the callback
        link.collect();
        let st = link.status();
        if !link.seek_pending() {
            self.pos_ticks = st.pos_ticks();
        }
        self.counting_in = st.counting_in();
        st.read_meters(&mut self.meters);
        st.read_peak_hold(&mut self.peak_hold);
        st.read_scope(&mut self.scope);
        self.load = st.load();
        self.voices = st.voices();
        self.audio_ok = self._audio.ok;
        if self.device.is_empty() {
            self.device = self._audio.device_name.clone();
        }
    }

    /// Sends the edited project and a changed transport state to the audio side.
    fn push_to_engine(&mut self) {
        let mut link = self.link.borrow_mut();
        if self.dirty {
            link.send(ToAudio::Project(Box::new(self.project.clone())));
        }
        let t = (self.playing, self.song_mode, self.current_pattern);
        if self.sent_transport != Some(t) {
            link.send(ToAudio::Transport { playing: t.0, song_mode: t.1, current_pattern: t.2 });
            self.sent_transport = Some(t);
        }
        link.flush();
        self.dirty = false;
    }

    /// Sends the transport state to the audio side at once.
    fn send_transport(&mut self) {
        let t = (self.playing, self.song_mode, self.current_pattern);
        self.link.borrow_mut().send(ToAudio::Transport { playing: t.0, song_mode: t.1, current_pattern: t.2 });
        self.sent_transport = Some(t);
    }

    fn flush_recording_notes(&mut self) {
        if self.rec_held.is_empty() {
            return;
        }
        let now_tick = self.record_tick();
        let pi = self.current_pattern;
        let ci = self.selected_channel;
        if pi < self.project.patterns.len() && ci < self.project.channels.len() {
            let pat_len = self.project.patterns[pi].length_ticks();
            for (_, midi, start) in self.rec_held.drain(..) {
                let len = if now_tick > start { now_tick - start } else { pat_len.saturating_sub(start).max(STEP_TICKS) }.max(STEP_TICKS / 2);
                self.project.patterns[pi].data[ci].notes.push(Note { key: midi, start, len, vel: 0.85, muted: false });
            }
            self.mark();
        } else {
            self.rec_held.clear();
        }
    }

    fn record_tick(&self) -> u32 {
        let pat_len = self.project.patterns.get(self.current_pattern).map(|p| p.length_ticks()).unwrap_or(BAR_TICKS).max(1);
        let raw = (self.pos_ticks as u32) % pat_len;
        if self.snap == Snap::Off {
            raw
        } else {
            self.snap.round(raw as f32) % pat_len
        }
    }

    /// The MET button and ⌘M / Ctrl+M: the metronome click, saved with the project.
    fn toggle_metronome(&mut self) {
        self.project.metronome = !self.project.metronome;
        self.mark();
        self.hint = if self.project.metronome { "Metronome on".into() } else { "Metronome off".into() };
    }

    /// The count-in before playback. A length of 0 turns it off; the last length picked is kept
    /// for turning it on again.
    fn set_count_in(&mut self, bars: u8) {
        if bars > 0 {
            self.count_in_pick = bars;
        }
        self.project.count_in_bars = bars;
        self.mark();
        self.hint = match bars {
            0 => "Count-in off".into(),
            1 => "Count-in: 1 bar".into(),
            n => format!("Count-in: {n} bars"),
        };
    }

    /// The CNT button and ⌘P / Ctrl+P.
    fn toggle_count_in(&mut self) {
        let next = if self.project.count_in_bars == 0 { self.count_in_pick } else { 0 };
        self.set_count_in(next);
    }

    pub fn toggle_play(&mut self) {
        self._audio.resume();
        if self.playing {
            self.flush_recording_notes();
        }
        self.playing = !self.playing;
        if self.playing {
            // a hand scroll pauses following only until the next play
            self.follow_paused = false;
        }
        self.send_transport();
        self.hint = if self.playing {
            if self.recording {
                "Recording… play notes on the keyboard".into()
            } else {
                "Playing".into()
            }
        } else {
            "Paused".into()
        };
    }

    pub fn toggle_follow(&mut self) {
        self.follow_playhead = !self.follow_playhead;
        self.follow_paused = false;
        self.hint = if self.follow_playhead { "Follow playhead on".into() } else { "Follow playhead off".into() };
    }

    /// Whether the playlist (`song` true) or the piano roll follows the playhead this frame.
    pub fn following(&self, song: bool) -> bool {
        self.follow_playhead && !self.follow_paused && self.playing && self.song_mode == song
    }

    /// Records how a following view was drawn, and pauses following if it was scrolled by hand.
    pub fn follow_observe(&mut self, song: bool, asked: Option<f32>, scroll: f32, view_w: f32, content_w: f32) {
        let active = self.following(song);
        let view = if song { &mut self.follow_playlist } else { &mut self.follow_piano };
        if view.observe(active, asked, scroll, view_w, content_w) {
            self.follow_paused = true;
            self.hint = "Follow playhead paused until the next play".into();
        }
    }

    pub fn stop(&mut self) {
        self.flush_recording_notes();
        self.playing = false;
        self.send_transport();
        self.set_position(0.0);
        self.send(Cmd::Panic);
    }

    pub fn set_position(&mut self, ticks: f64) {
        self.pos_ticks = ticks.max(0.0);
        self.link.borrow_mut().seek(ticks);
    }

    fn save(&mut self) {
        let Ok(json) = serde_json::to_string_pretty(&self.project) else {
            self.hint = "Could not save the project".into();
            return;
        };
        match store::write(&sanitize(&self.project.name), &json) {
            Ok(place) => {
                let fp = project_fingerprint(&self.project);
                self.persisted_fp = fp;
                self.saved_fp = fp;
                self.hint = format!("Saved to {place}");
            }
            Err(_) => self.hint = "Could not save the project".into(),
        }
    }

    /// The autosave tick: writes the project when it differs from what is already persisted. While a
    /// recovery offer is open the autosave is left alone, so the offered copy is not overwritten.
    fn autosave_tick(&mut self) {
        if self.pending_recovery.is_some() {
            return;
        }
        let fp = project_fingerprint(&self.project);
        if fp == self.persisted_fp {
            return;
        }
        let Ok(json) = serde_json::to_string(&self.project) else {
            return;
        };
        match store::autosave_write(&json) {
            Ok(()) => self.persisted_fp = fp,
            Err(_) => self.hint = "Autosave failed: the project could not be written".into(),
        }
    }

    /// Shown at start when an autosave is newer than the last save. Recover loads it; Discard
    /// removes it; closing the window leaves it for the next start.
    fn recovery_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut choice = None;
        egui::Window::new("Recover autosaved project?").open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).glass(ctx).show(
            ctx,
            |ui| {
                glass::window_surface(ui, egui::Id::new("Recover autosaved project?"));
                ui.label("BeatCraft found work that was autosaved after your last save.");
                ui.horizontal(|ui| {
                    if ui.button("Recover").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Discard").clicked() {
                        choice = Some(false);
                    }
                });
            },
        );
        match choice {
            Some(true) => {
                if let Some(p) = self.pending_recovery.take() {
                    // the recovered work is not saved yet: the autosave already holds it, the last explicit save does not
                    self.replace_project(p);
                    self.persisted_fp = project_fingerprint(&self.project);
                    self.hint = "Recovered the autosaved project".into();
                }
            }
            Some(false) => {
                self.pending_recovery = None;
                store::autosave_discard();
                self.hint = "Autosave discarded".into();
            }
            None if !open => self.recovery_hidden = true,
            None => {}
        }
    }

    /// The unsaved-changes prompt: New, demo or Open would replace a project with changes that were
    /// never saved. Save writes the project first, Discard goes on without saving, Cancel keeps it.
    fn switch_window(&mut self, ctx: &egui::Context) {
        let mut choice = None;
        egui::Window::new("Unsaved changes").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("Unsaved changes"));
            ui.label("This project has changes that are not saved yet.");
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Discard").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                if let Some(next) = self.pending_switch.take() {
                    self.save();
                    // a failed save leaves the project as it was, so the switch does not go ahead
                    if !self.has_unsaved() {
                        self.apply_switch(next);
                    } else {
                        self.pending_switch = Some(next);
                    }
                }
            }
            Some(1) => {
                if let Some(next) = self.pending_switch.take() {
                    // the autosave holds this project's unsaved work, so it goes too, unless it is a
                    // recovery offer that has not been answered yet
                    if self.pending_recovery.is_none() {
                        store::autosave_discard();
                    }
                    self.apply_switch(next);
                }
            }
            Some(_) => self.pending_switch = None,
            None => {}
        }
    }

    /// True when the project differs from its last explicit save or open.
    fn has_unsaved(&self) -> bool {
        project_fingerprint(&self.project) != self.saved_fp
    }

    /// Replaces the project now, or asks first when the current one has unsaved changes.
    fn request_switch(&mut self, next: Switch) {
        if self.has_unsaved() {
            self.pending_switch = Some(next);
        } else {
            self.apply_switch(next);
        }
    }

    fn apply_switch(&mut self, next: Switch) {
        match next {
            Switch::New => {
                self.set_project(Project::empty());
                self.hint = "New project".into();
            }
            Switch::Demo => self.set_project(Project::demo()),
            Switch::Saved(saved) => self.open_saved(&saved),
        }
    }

    /// Opens a project file named on the command line. The browser build has no files to open.
    #[cfg(not(target_arch = "wasm32"))]
    fn load_file(&mut self, path: &std::path::Path) {
        match std::fs::read_to_string(path).ok().and_then(|t| Project::from_json(&t).ok()) {
            Some(p) => {
                self.set_project(p);
                self.hint = format!("Opened {}", path.display());
            }
            None => self.hint = "Could not open that file".into(),
        }
    }

    /// Opens a saved project (from the FILE menu, ⌘O, the browser or the Open window).
    fn open_saved(&mut self, saved: &store::Saved) {
        match store::read(&saved.key).and_then(|t| Project::from_json(&t).ok()) {
            Some(p) => {
                self.set_project(p);
                self.hint = format!("Opened {}", saved.name);
            }
            None => self.hint = "Could not open that file".into(),
        }
    }

    /// Makes `p` the open project as a new or opened one: it counts as saved, so only later edits are unsaved.
    pub fn set_project(&mut self, p: Project) {
        self.replace_project(p);
        let fp = project_fingerprint(&self.project);
        self.persisted_fp = fp;
        self.saved_fp = fp;
    }

    /// Swaps in another project and clears everything that was selected in the old one. The
    /// caller decides which fingerprint the new project starts with.
    fn replace_project(&mut self, p: Project) {
        self.stop();
        self.project = p;
        self.current_pattern = 0;
        self.selected_channel = 0;
        self.selected_insert = 1;
        // a different document: nothing to undo into, and old selections mean nothing here
        self.history.reset(&self.project);
        self.note_sel.clear();
        self.clip_sel.clear();
        self.note_drag = None;
        self.clip_drag = None;
        self.renaming_marker = None;
        self.marker_drag = None;
        self.close_auto_editor();
        self.rack_sel = None;
        self.rack_drag = None;
        self.mark();
    }

    /// Closes the automation curve editor. Called wherever automation clips may be removed or
    /// reordered (undo/redo, another project, removing a channel), since the editor holds a clip index
    /// that could otherwise point at a different clip.
    pub fn close_auto_editor(&mut self) {
        self.auto_edit = None;
        self.auto_point_drag = None;
    }

    /// Export (⌘R, or FILE, Export song to WAV): the export window's choices, written to the
    /// projects folder. Returns false, with the reason in the hint, when nothing was written.
    fn export_song(&mut self) -> bool {
        if self.project.clips.is_empty() {
            self.hint = "The playlist is empty: add clips first".into();
            return false;
        }
        let range = if self.export_pick.loop_only {
            match self.project.loop_range {
                Some(r) => Some(r),
                None => {
                    self.hint = "There is no loop range: right-drag on the playlist ruler to set one".into();
                    return false;
                }
            }
        } else {
            None
        };
        let opts = engine::ExportOptions { range, sample_rate: self.export_pick.sample_rate, bits: self.export_pick.bits };
        let suffix =
            format!("{}{}{}", if range.is_some() { "-loop" } else { "" }, if opts.sample_rate == 48000 { "-48k" } else { "" }, if opts.bits == 24 { "-24bit" } else { "" });
        let dir = store::projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{}{}.wav", sanitize(&self.project.name), suffix));
        match engine::export_wav_with(&self.project, &file, &opts) {
            Ok(info) => {
                let bpm = info.measured_bpm.map(|b| format!("{b:.0} BPM")).unwrap_or_else(|| "tempo not measured".into());
                self.hint = format!("Exported {:.1} s ({}) to {}", info.seconds, bpm, file.display());
                true
            }
            Err(e) => {
                self.hint = format!("Export failed: {e}");
                false
            }
        }
    }

    /// The export window: range (whole song or loop range), sample rate and bit depth. It stays open
    /// when the export cannot run, so the choice can be changed.
    fn export_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_export;
        let mut go = false;
        let has_loop = self.project.loop_range.is_some();
        egui::Window::new("Export song to WAV").open(&mut open).collapsible(false).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("Export song to WAV"));
            ui.label("Range");
            ui.radio_value(&mut self.export_pick.loop_only, false, "Whole song");
            ui.add_enabled_ui(has_loop, |ui| {
                ui.radio_value(&mut self.export_pick.loop_only, true, "Loop range");
            });
            ui.separator();
            ui.label("Sample rate");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.export_pick.sample_rate, 44100, "44.1 kHz");
                ui.radio_value(&mut self.export_pick.sample_rate, 48000, "48 kHz");
            });
            ui.label("Bit depth");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.export_pick.bits, 16, "16-bit");
                ui.radio_value(&mut self.export_pick.bits, 24, "24-bit");
            });
            ui.separator();
            go = ui.button("Export").clicked();
        });
        self.show_export = open;
        if go && self.export_song() {
            self.show_export = false;
        }
    }

    /// FILE, Export MIDI: the song or the current pattern as a Standard MIDI File in the projects
    /// folder. Returns false, with the reason in the hint, when nothing was written.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_midi(&mut self) -> bool {
        let pattern = self.midi.pattern_only.then_some(self.current_pattern);
        let bytes = match crate::midi::export_bytes(&self.project, pattern) {
            Ok(b) => b,
            Err(e) => {
                self.hint = format!("MIDI export failed: {e}");
                return false;
            }
        };
        let dir = store::projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let suffix = pattern.and_then(|i| self.project.patterns.get(i)).map(|pt| format!("-{}", sanitize(&pt.name))).unwrap_or_default();
        let file = dir.join(format!("{}{}.mid", sanitize(&self.project.name), suffix));
        match std::fs::write(&file, &bytes) {
            Ok(()) => {
                self.hint = format!("Exported MIDI to {}", file.display());
                true
            }
            Err(e) => {
                self.hint = format!("MIDI export failed: {e}");
                false
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn midi_export_window(&mut self, ctx: &egui::Context) {
        let mut open = self.midi.show_export;
        let mut go = false;
        let pattern_name = self.project.patterns.get(self.current_pattern).map(|p| p.name.clone()).unwrap_or_default();
        egui::Window::new("Export MIDI").open(&mut open).collapsible(false).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("Export MIDI"));
            ui.label("What to write");
            ui.radio_value(&mut self.midi.pattern_only, false, "Whole song (the playlist)");
            ui.radio_value(&mut self.midi.pattern_only, true, format!("Current pattern ({pattern_name})"));
            ui.label(RichText::new("One track per channel at 96 PPQ, with the tempo.").small().color(col::dim()));
            ui.separator();
            go = ui.button("Export").clicked();
        });
        self.midi.show_export = open;
        if go && self.export_midi() {
            self.midi.show_export = false;
        }
    }

    /// FILE, Import MIDI: reads the file into a new pattern with new channels. The change is one
    /// undo step, like any other edit.
    #[cfg(not(target_arch = "wasm32"))]
    fn import_midi(&mut self) -> bool {
        let path = std::path::PathBuf::from(self.midi.import_path.trim());
        let read = std::fs::metadata(&path).map_err(|e| e.to_string()).and_then(|m| {
            if m.len() > crate::midi::MAX_FILE_BYTES as u64 {
                Err("the file is too large".to_string())
            } else {
                std::fs::read(&path).map_err(|e| e.to_string())
            }
        });
        let result = read.and_then(|bytes| crate::midi::import_bytes(&mut self.project, &bytes, self.midi.use_tempo));
        match result {
            Ok(r) => {
                self.current_pattern = r.pattern;
                self.selected_channel = r.channels.first().copied().unwrap_or(self.selected_channel);
                self.song_mode = false;
                self.mark();
                let tempo = if r.tempo_set { format!(", tempo {:.0} BPM", self.project.tempo) } else { String::new() };
                self.hint = format!("Imported {} notes on {} channels into {}{}", r.notes, r.channels.len(), self.project.patterns[r.pattern].name, tempo);
                true
            }
            Err(e) => {
                self.hint = format!("MIDI import failed: {e}");
                false
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn midi_import_window(&mut self, ctx: &egui::Context) {
        let mut open = self.midi.show_import;
        let mut go = false;
        let found: Vec<std::path::PathBuf> = std::fs::read_dir(store::projects_dir())
            .map(|r| {
                let mut v: Vec<_> = r
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("mid") || x.eq_ignore_ascii_case("midi")))
                    .collect();
                v.sort();
                v
            })
            .unwrap_or_default();
        egui::Window::new("Import MIDI").open(&mut open).collapsible(false).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("Import MIDI"));
            ui.label("MIDI file (type 0 or 1)");
            ui.add(egui::TextEdit::singleline(&mut self.midi.import_path).hint_text("/path/to/song.mid").desired_width(320.0));
            if !found.is_empty() {
                ui.label(RichText::new(format!("In {}:", store::projects_dir().display())).small().color(col::dim()));
                egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                    for f in &found {
                        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if ui.selectable_label(self.midi.import_path == f.to_string_lossy(), name).clicked() {
                            self.midi.import_path = f.to_string_lossy().into_owned();
                        }
                    }
                });
            }
            ui.checkbox(&mut self.midi.use_tempo, "Use the file's tempo");
            ui.label(RichText::new("Notes go into a new pattern, one new channel per track.").small().color(col::dim()));
            ui.separator();
            go = ui.add_enabled(!self.midi.import_path.trim().is_empty(), egui::Button::new("Import")).clicked();
        });
        self.midi.show_import = open;
        if go && self.import_midi() {
            self.midi.show_import = false;
        }
    }

    fn tap_tempo(&mut self, now: f64) {
        self.tap_times.retain(|t| now - t < 2.5);
        self.tap_times.push(now);
        if self.tap_times.len() >= 3 {
            let n = self.tap_times.len();
            let avg = (self.tap_times[n - 1] - self.tap_times[0]) / (n - 1) as f64;
            let bpm = (60.0 / avg) as f32;
            if (TEMPO_MIN..=TEMPO_MAX).contains(&bpm) {
                self.project.tempo = bpm.round();
                self.mark();
                self.hint = format!("Tap tempo: {:.0} BPM", bpm);
            } else {
                self.hint = "Tap tempo is out of range".into();
            }
        } else {
            self.hint = "Keep tapping…".into();
        }
    }

    // ------------------------------------------------------------------ keyboard
    fn keyboard(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let events = ctx.input(|i| i.events.clone());
        // no edits mid-drag: a drag holds note and clip indexes that an edit would shift
        let held = ctx.input(|i| i.pointer.any_down()) || self.note_drag.is_some() || self.clip_drag.is_some();
        for e in events {
            if !typing && !held {
                match e {
                    egui::Event::Copy => self.edit(EditAction::Copy),
                    egui::Event::Cut => self.edit(EditAction::Cut),
                    egui::Event::Paste(_) => self.edit(EditAction::Paste),
                    _ => {}
                }
            }
            if let egui::Event::Key { key, pressed, repeat, modifiers, .. } = e {
                if pressed && !typing && !held {
                    // editing keys repeat while held
                    let fine = modifiers.shift;
                    let act = match key {
                        Key::ArrowLeft => Some(EditAction::Nudge(-1)),
                        Key::ArrowRight => Some(EditAction::Nudge(1)),
                        Key::ArrowUp if self.focus == Focus::Piano => Some(EditAction::Transpose(if fine { 12 } else { 1 })),
                        Key::ArrowDown if self.focus == Focus::Piano => Some(EditAction::Transpose(if fine { -12 } else { -1 })),
                        Key::ArrowUp => Some(EditAction::Track(-1)),
                        Key::ArrowDown => Some(EditAction::Track(1)),
                        Key::Z if modifiers.command && modifiers.shift => Some(EditAction::Redo),
                        Key::Z if modifiers.command => Some(EditAction::Undo),
                        Key::Y if modifiers.command => Some(EditAction::Redo),
                        _ => None,
                    };
                    if let Some(a) = act {
                        self.edit(a);
                        continue;
                    }
                }
                if repeat {
                    continue;
                }
                if pressed && modifiers.command {
                    match key {
                        // Save As (Shift+Cmd+S) has no file name prompt yet, so it does nothing here
                        Key::S if !modifiers.shift => self.save(),
                        Key::O if !typing && !held => self.show_open = true,
                        Key::R if FILE_ACCESS && !typing && !held => self.show_export = true,
                        Key::N if !typing && !held => self.request_switch(Switch::New),
                        Key::M if !typing => self.toggle_metronome(),
                        Key::P if !typing => self.toggle_count_in(),
                        Key::F if modifiers.shift && !typing => self.toggle_follow(),
                        Key::D if !typing && !held => self.edit(EditAction::Duplicate),
                        Key::A if !typing && !held => self.edit(EditAction::SelectAll),
                        _ => {}
                    }
                    continue;
                }
                if typing {
                    // a note held when a text field took focus still gets its release
                    if !pressed && qwerty_semitone(key).is_some() {
                        self.release_qwerty(key);
                    }
                    continue;
                }
                // Alt, Ctrl and ⌘ with a letter never play a note or fire a bare shortcut. Alt+letter
                // picks a piano-roll tool; the other combinations do nothing.
                if pressed && (modifiers.alt || modifiers.ctrl || modifiers.mac_cmd) {
                    if modifiers.alt && !modifiers.ctrl && !modifiers.mac_cmd {
                        if let Some(tool) = piano_tool_for_key(key) {
                            self.select_piano_tool(tool);
                        }
                    }
                    continue;
                }
                if pressed {
                    match key {
                        Key::Delete | Key::Backspace if !held => self.edit(EditAction::Delete),
                        Key::Escape if !held => self.edit(EditAction::SelectNone),
                        Key::Space if modifiers.shift => self.audition_selected(),
                        Key::Space => self.toggle_play(),
                        Key::F5 => {
                            let any_open = self.show_rack || self.show_piano;
                            self.show_rack = !any_open;
                            self.show_piano = !any_open;
                            self.focus = Focus::Playlist;
                        }
                        Key::F6 => self.show_rack = !self.show_rack,
                        Key::F7 => self.show_piano = !self.show_piano,
                        Key::F8 => self.show_browser = !self.show_browser,
                        Key::F9 => self.show_mixer = !self.show_mixer,
                        Key::L => {
                            self.song_mode = !self.song_mode;
                            self.set_position(0.0);
                        }
                        Key::Minus => self.octave = (self.octave - 1).max(1),
                        Key::Equals => self.octave = (self.octave + 1).min(8),
                        _ => {}
                    }
                }
                if let Some(semi) = qwerty_semitone(key) {
                    let k = (self.octave * 12 + semi).clamp(0, 127) as u8;
                    let ch = self.selected_channel;
                    // a note starts only from a plain key; releases always go through, so no note sticks
                    if pressed {
                        if plays_note(modifiers) && !self.held_keys.iter().any(|(hk, _)| *hk == key) {
                            self.held_keys.push((key, k));
                            self.send(Cmd::NoteOn { ch, key: k, vel: 0.85 });
                            // keys pressed during the count-in sound but are not recorded: the playhead is held there
                            if self.recording && self.playing && !self.counting_in {
                                let start = self.record_tick();
                                self.rec_held.push((key, k, start));
                            }
                        }
                    } else {
                        self.release_qwerty(key);
                    }
                }
            }
        }
    }

    /// A qwerty key let go: its note stops, and a live recording of it is written into the pattern.
    fn release_qwerty(&mut self, key: Key) {
        let ch = self.selected_channel;
        if let Some(i) = self.held_keys.iter().position(|(hk, _)| *hk == key) {
            let (_, k) = self.held_keys.remove(i);
            self.send(Cmd::NoteOff { ch, key: k });
        }
        if let Some(ri) = self.rec_held.iter().position(|(hk, _, _)| *hk == key) {
            let (_, midi, start) = self.rec_held.remove(ri);
            let now_tick = self.record_tick();
            let pi = self.current_pattern;
            if pi < self.project.patterns.len() && ch < self.project.channels.len() {
                let pat_len = self.project.patterns[pi].length_ticks();
                let len = if now_tick > start { now_tick - start } else { pat_len.saturating_sub(start).max(STEP_TICKS) }.max(STEP_TICKS / 2);
                self.project.patterns[pi].data[ch].notes.push(Note { key: midi, start, len, vel: 0.85, muted: false });
                self.mark();
            }
        }
    }

    // ------------------------------------------------------------------ top bar
    fn top_bar(&mut self, ctx: &egui::Context) {
        let menu_margin = egui::Margin::symmetric(6, 2);
        egui::TopBottomPanel::top("menu").exact_height(24.0).frame(glass::panel_frame(ctx, col::dark(), menu_margin, egui::Margin::ZERO)).show(ctx, |ui| {
            glass::panel_surface(ui, menu_margin, egui::Margin::ZERO, 0.0, false);
            let chrome = self.chrome;
            if chrome {
                // an empty part of the strip moves the window; a double click maximises it
                let drag = ui.interact(ui.max_rect(), ui.id().with("window_drag"), Sense::click_and_drag());
                // only a primary-button press that began on the strip itself, with no menu or popup open
                let menu_open = egui::Popup::is_any_open(ctx);
                if drag.drag_started_by(egui::PointerButton::Primary) && !menu_open {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked_by(egui::PointerButton::Primary) && !menu_open {
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
            }
            ui.horizontal_centered(|ui| {
                if chrome {
                    ui.add_space(CHROME_INSET);
                }
                let (dr, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                let c = dr.center();
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![egui::pos2(c.x, dr.top()), egui::pos2(dr.right(), c.y), egui::pos2(c.x, dr.bottom()), egui::pos2(dr.left(), c.y)],
                    col::ACCENT,
                    Stroke::NONE,
                ));
                ui.label(RichText::new("BeatCraft").color(col::ACCENT).strong());
                ui.add_space(8.0);
                ui.menu_button("FILE", |ui| {
                    if ui.button("New (basic drums)   ⌘N").clicked() {
                        self.request_switch(Switch::New);
                        ui.close();
                    }
                    if ui.button("Open demo song").clicked() {
                        self.request_switch(Switch::Demo);
                        ui.close();
                    }
                    // saves go to the projects folder, or to this browser's storage on the web
                    if ui.button("Save   ⌘S").clicked() {
                        self.save();
                        ui.close();
                    }
                    ui.menu_button("Open saved   ⌘O", |ui| {
                        let list = store::list();
                        if list.is_empty() {
                            ui.label("Nothing saved yet");
                        }
                        for s in list {
                            if ui.button(s.name.clone()).clicked() {
                                self.request_switch(Switch::Saved(s));
                                ui.close();
                            }
                        }
                    });
                    // exporting writes a WAV file, so the browser build has no export
                    if FILE_ACCESS {
                        ui.separator();
                        if ui.button("Export song to WAV...   ⌘R").clicked() {
                            self.show_export = true;
                            ui.close();
                        }
                        if ui.button("Export MIDI…").clicked() {
                            self.midi.show_export = true;
                            ui.close();
                        }
                        if ui.button("Import MIDI…").clicked() {
                            self.midi.show_import = true;
                            ui.close();
                        }
                    }
                });
                ui.menu_button("EDIT", |ui| {
                    let cmd = if ui.ctx().os() == egui::os::OperatingSystem::Mac { "⌘" } else { "Ctrl+" };
                    let items: [(&str, String, EditAction, bool); 9] = [
                        ("Undo", format!("{cmd}Z"), EditAction::Undo, self.history.can_undo() || self.dirty),
                        ("Redo", format!("{cmd}⇧Z"), EditAction::Redo, self.history.can_redo()),
                        ("Cut", format!("{cmd}X"), EditAction::Cut, true),
                        ("Copy", format!("{cmd}C"), EditAction::Copy, true),
                        ("Paste", format!("{cmd}V"), EditAction::Paste, true),
                        ("Duplicate", format!("{cmd}D"), EditAction::Duplicate, true),
                        ("Delete", "Del".into(), EditAction::Delete, true),
                        ("Select all", format!("{cmd}A"), EditAction::SelectAll, true),
                        ("Select none", "Esc".into(), EditAction::SelectNone, true),
                    ];
                    for (i, (label, keys, a, enabled)) in items.into_iter().enumerate() {
                        if i == 2 || i == 6 {
                            ui.separator();
                        }
                        if ui.add_enabled(enabled, egui::Button::new(label).shortcut_text(keys)).clicked() {
                            self.edit(a);
                            ui.close();
                        }
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(match self.focus {
                            Focus::Piano => "Acts on: piano roll",
                            Focus::Playlist => "Acts on: playlist",
                            Focus::Rack => "Acts on: channel rack",
                        })
                        .size(10.0)
                        .color(col::dim()),
                    );
                });
                ui.menu_button("ADD", |ui| {
                    for k in InstKind::offered(FILE_ACCESS) {
                        if ui.button(k.label()).clicked() {
                            self.add_channel(k);
                            ui.close();
                        }
                    }
                });
                ui.menu_button("PATTERNS", |ui| {
                    if ui.button("New pattern").clicked() {
                        self.current_pattern = self.project.add_pattern();
                        self.mark();
                        ui.close();
                    }
                    if ui.button("Rename current pattern").clicked() {
                        self.renaming_pattern = true;
                        self.focus_rename = true;
                        ui.close();
                    }
                    if ui.button("Clone current pattern").clicked() {
                        if let Some(np) = self.project.clone_pattern(self.current_pattern) {
                            self.current_pattern = np;
                            self.mark();
                        }
                        ui.close();
                    }
                    if ui.button("Clear current pattern").clicked() {
                        let n = self.project.channels.len();
                        let p = &mut self.project.patterns[self.current_pattern];
                        p.data.clear();
                        p.ensure_channels(n);
                        self.mark();
                        ui.close();
                    }
                    ui.separator();
                    if ui.add_enabled(self.project.patterns.len() > 1, egui::Button::new("Delete current pattern")).clicked() {
                        if self.project.remove_pattern(self.current_pattern) {
                            self.current_pattern = self.current_pattern.min(self.project.patterns.len() - 1);
                            self.clip_sel.clear();
                            self.mark();
                        }
                        ui.close();
                    }
                });
                ui.menu_button("VIEW", |ui| {
                    ui.checkbox(&mut self.show_rack, "Channel rack  (F6)");
                    ui.checkbox(&mut self.show_piano, "Piano roll  (F7)");
                    ui.checkbox(&mut self.show_browser, "Browser  (F8)");
                    ui.checkbox(&mut self.show_mixer, "Mixer  (F9)");
                    ui.checkbox(&mut self.show_channel, "Channel settings");
                    ui.separator();
                    if ui.button("Appearance…").clicked() {
                        self.show_appearance = true;
                        ui.close();
                    }
                });
                ui.menu_button("HELP", |ui| {
                    if ui.button("Shortcuts").clicked() {
                        self.show_help = true;
                        ui.close();
                    }
                });
                ui.add_space(16.0);
                let (r, _) = ui.allocate_exact_size(vec2(420.0, 18.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, col::darker());
                ui.painter().text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, &self.hint, FontId::proportional(11.5), col::dim());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(&self.project.name).color(col::text()));
                });
            });
        });

        let transport_margin = egui::Margin::symmetric(8, 6);
        let transport_gap = egui::Margin { left: 8, right: 8, top: 4, bottom: 4 };
        let transport_h = if glass::active(ctx) { 52.0 + 8.0 } else { 52.0 };
        egui::TopBottomPanel::top("transport").exact_height(transport_h).frame(glass::panel_frame(ctx, col::panel(), transport_margin, transport_gap)).show(ctx, |ui| {
            glass::panel_surface(ui, transport_margin, transport_gap, f32::from(glass::ISLAND_RADIUS), true);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // PAT / SONG
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if widgets::flat_button(ui, "PAT", !self.song_mode, 44.0, 18.0, col::ACCENT).on_hover_text("Pattern mode (L)").clicked() {
                        self.song_mode = false;
                        self.set_position(0.0);
                    }
                    if widgets::flat_button(ui, "SONG", self.song_mode, 44.0, 18.0, col::GREEN).on_hover_text("Song mode (L)").clicked() {
                        self.song_mode = true;
                        self.set_position(0.0);
                    }
                });
                if transport_icon(ui, if self.playing { TransportIcon::Pause } else { TransportIcon::Play }, self.playing, col::GREEN)
                    .on_hover_text("Play / pause (Space)")
                    .clicked()
                {
                    self.toggle_play();
                }
                if transport_icon(ui, TransportIcon::Stop, false, col::ACCENT).on_hover_text("Stop").clicked() {
                    self.stop();
                }
                if transport_icon(ui, TransportIcon::Record, self.recording, col::RED).on_hover_text("Record computer-keyboard notes live into the current pattern").clicked() {
                    self.recording = !self.recording;
                    if !self.recording {
                        self.flush_recording_notes();
                    }
                    self.hint = if self.recording { "Record armed — press Space and play keys".into() } else { "Record off".into() };
                }
                if widgets::flat_button(ui, "MET", self.project.metronome, 36.0, 34.0, col::ACCENT).on_hover_text("Metronome click (⌘M / Ctrl+M)").clicked() {
                    self.toggle_metronome();
                }
                let count_in = self.project.count_in_bars;
                let cnt_label = if count_in == 0 { "CNT".to_string() } else { format!("{count_in} BAR") };
                let cnt = widgets::flat_button(ui, &cnt_label, count_in > 0, 44.0, 34.0, col::ACCENT)
                    .on_hover_text("Count-in before playback (⌘P / Ctrl+P) · right-click to pick 1, 2 or 4 bars");
                if cnt.clicked() {
                    self.toggle_count_in();
                }
                cnt.context_menu(|ui| {
                    for (bars, label) in [(0u8, "Off"), (1, "1 bar"), (2, "2 bars"), (4, "4 bars")] {
                        if ui.selectable_label(count_in == bars, label).clicked() {
                            self.set_count_in(bars);
                            ui.close();
                        }
                    }
                });
                let follow_tip = if self.follow_paused && self.follow_playhead {
                    "Follow playhead (⌘⇧F / Ctrl+Shift+F) · paused by a hand scroll until the next play"
                } else {
                    "Follow playhead (⌘⇧F / Ctrl+Shift+F): while playing, the playlist and piano roll turn a page when the playhead reaches the right edge"
                };
                if widgets::flat_button(ui, "FOLLOW", self.follow_playhead, 52.0, 34.0, col::ACCENT).on_hover_text(follow_tip).clicked() {
                    self.toggle_follow();
                }
                ui.add_space(6.0);
                // tempo LCD
                let tresp = widgets::lcd(ui, &format!("{:7.3}", self.project.tempo), 92.0, 34.0, 18.0).on_hover_text("Tempo (BPM) – drag up/down, scroll, double-click for 140");
                if tresp.dragged() {
                    let fine = if ui.input(|i| i.modifiers.shift) { 0.05 } else { 0.5 };
                    self.project.tempo = (self.project.tempo - tresp.drag_delta().y * fine).clamp(TEMPO_MIN, TEMPO_MAX);
                    if !ui.input(|i| i.modifiers.shift) {
                        self.project.tempo = self.project.tempo.round();
                    }
                    self.mark();
                }
                if tresp.hovered() {
                    let s = ui.input(|i| i.raw_scroll_delta.y);
                    if s != 0.0 {
                        self.project.tempo = (self.project.tempo + s.signum()).clamp(TEMPO_MIN, TEMPO_MAX).round();
                        self.mark();
                    }
                }
                if tresp.double_clicked() {
                    self.project.tempo = DEFAULT_TEMPO;
                    self.mark();
                }
                crate::playlist::automation_menu(&tresp, AutomationTarget::Tempo, &mut self.auto_create);
                if widgets::flat_button(ui, "TAP", false, 34.0, 34.0, col::ACCENT).on_hover_text("Tap tempo").clicked() {
                    let now = ui.input(|i| i.time);
                    self.tap_tempo(now);
                }
                // time display
                let t = self.pos_ticks as u32;
                let bar = t / (STEPS_PER_BAR * STEP_TICKS) + 1;
                let beat = (t / PPQ) % BEATS_PER_BAR + 1;
                let step = (t / STEP_TICKS) % 4 + 1;
                let tr = widgets::lcd(ui, &format!("{:3}:{:02}:{:02}", bar, beat, step), 120.0, 34.0, 20.0).on_hover_text("Song position  bar:beat:step");
                if tr.clicked() {
                    self.set_position(0.0);
                }
                ui.add_space(6.0);
                // pattern selector
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new("PATTERN").size(9.0).color(col::dim()));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if widgets::flat_button(ui, "◀", false, 18.0, 20.0, col::ACCENT).clicked() && self.current_pattern > 0 {
                            self.current_pattern -= 1;
                        }
                        if self.renaming_pattern {
                            let te = ui.add(egui::TextEdit::singleline(&mut self.project.patterns[self.current_pattern].name).desired_width(116.0));
                            if std::mem::take(&mut self.focus_rename) {
                                te.request_focus();
                            }
                            if te.changed() {
                                self.dirty = true;
                            }
                            if te.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape)) {
                                self.renaming_pattern = false;
                            }
                        } else {
                            let name = self.project.patterns[self.current_pattern].name.clone();
                            let c = widgets::rgb(self.project.patterns[self.current_pattern].color);
                            egui::ComboBox::from_id_salt("pat_pick").width(118.0).selected_text(RichText::new(name).color(c)).show_ui(ui, |ui| {
                                for i in 0..self.project.patterns.len() {
                                    let pc = widgets::rgb(self.project.patterns[i].color);
                                    if ui.selectable_label(i == self.current_pattern, RichText::new(&self.project.patterns[i].name).color(pc)).clicked() {
                                        self.current_pattern = i;
                                    }
                                }
                                ui.separator();
                                if ui.button("Rename current…").clicked() {
                                    self.renaming_pattern = true;
                                    self.focus_rename = true;
                                    ui.close();
                                }
                                if ui.button("Clone current").clicked() {
                                    if let Some(np) = self.project.clone_pattern(self.current_pattern) {
                                        self.current_pattern = np;
                                        self.mark();
                                    }
                                    ui.close();
                                }
                            });
                        }
                        if widgets::flat_button(ui, "▶", false, 18.0, 20.0, col::ACCENT).clicked() && self.current_pattern + 1 < self.project.patterns.len() {
                            self.current_pattern += 1;
                        }
                        if widgets::flat_button(ui, "+", false, 20.0, 20.0, col::ACCENT).on_hover_text("New pattern").clicked() {
                            self.current_pattern = self.project.add_pattern();
                            self.mark();
                        }
                    });
                });
                ui.add_space(8.0);
                // master knobs
                for (label, v, min, max, def, c) in [
                    ("VOL", 0usize, 0.0f32, 1.0f32, FADER_UNITY, col::ACCENT),
                    ("PITCH", 1, -12.0, 12.0, 0.0, col::GREEN),
                    ("SWING", 2, 0.0, 1.0, 0.0, Color32::from_rgb(0x7a, 0xb8, 0xe8)),
                ] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let val = match v {
                            0 => &mut self.project.master_volume,
                            1 => &mut self.project.master_pitch,
                            _ => &mut self.project.swing,
                        };
                        let (changed, kresp) = widgets::knob_r(ui, val, min, max, def, 26.0, c, label);
                        if changed {
                            if v == 2 {
                                *val = snap_swing(*val);
                            }
                            self.dirty = true;
                        }
                        if v == 0 {
                            crate::playlist::automation_menu(&kresp, AutomationTarget::MasterVolume, &mut self.auto_create);
                        }
                        ui.label(RichText::new(label).size(9.0).color(col::dim()));
                    });
                }
                ui.add_space(8.0);
                // scope + master peak meter
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let (r, _) = ui.allocate_exact_size(vec2(126.0, 22.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(r, 3.0, col::LCD);
                    let n = self.scope.len();
                    let pts: Vec<_> = (0..126)
                        .map(|i| {
                            let v = self.scope[n - 504 + i * 4].clamp(-1.0, 1.0);
                            egui::pos2(r.left() + i as f32, r.center().y - v * 9.5)
                        })
                        .collect();
                    p.add(egui::Shape::line(pts, Stroke::new(1.2_f32, col::LCD_TEXT)));
                    let (mr, _) = ui.allocate_exact_size(vec2(126.0, 12.0), Sense::hover());
                    widgets::meter_horiz(ui, mr, self.meters.first().copied().unwrap_or([0.0; 2]), self.peak_hold.first().copied().unwrap_or([0.0; 2]));
                });
                // cpu / voices
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(format!("CPU {:>3.0}%", self.load * 100.0)).size(10.0).monospace().color(col::text()));
                    ui.label(RichText::new(format!("POLY {:>3}", self.voices)).size(10.0).monospace().color(col::text()));
                    ui.label(RichText::new(if self.audio_ok { "AUDIO ON" } else { "NO AUDIO" }).size(9.0).color(if self.audio_ok { col::GREEN } else { col::dim() }));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    for (txt, idx, tip) in [("MIX", 3, "Mixer (F9)"), ("PNO", 2, "Piano roll (F7)"), ("RACK", 1, "Channel rack (F6)"), ("BRWS", 0, "Browser (F8)")] {
                        let flag = match idx {
                            0 => &mut self.show_browser,
                            1 => &mut self.show_rack,
                            2 => &mut self.show_piano,
                            _ => &mut self.show_mixer,
                        };
                        if widgets::flat_button(ui, txt, *flag, 42.0, 30.0, col::ACCENT).on_hover_text(tip).clicked() {
                            *flag = !*flag;
                        }
                    }
                    let pl_clear = !self.show_rack && !self.show_piano;
                    if widgets::flat_button(ui, "PL", pl_clear, 32.0, 30.0, col::GREEN).on_hover_text("Focus playlist / toggle windows (F5)").clicked() {
                        self.show_rack = pl_clear;
                        self.show_piano = pl_clear;
                        self.focus = Focus::Playlist;
                    }
                });
            });
        });
    }

    pub fn add_channel(&mut self, k: InstKind) {
        self.selected_channel = self.project.add_channel(k);
        self.selected_insert = self.project.channels[self.selected_channel].insert;
        self.hint = format!("Added {}", k.label());
        self.mark();
    }

    // ------------------------------------------------------------------ browser
    fn browser(&mut self, ctx: &egui::Context) {
        let gap = egui::Margin { left: 8, right: 4, top: 8, bottom: 8 };
        egui::SidePanel::left("browser").default_width(190.0).resizable(true).frame(glass::panel_frame(ctx, col::panel(), egui::Margin::same(0), gap)).show(ctx, |ui| {
            glass::panel_surface(ui, egui::Margin::same(0), gap, f32::from(glass::ISLAND_RADIUS), true);
            widgets::panel_header(ui, "  BROWSER");
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(4.0);
                egui::CollapsingHeader::new(RichText::new("Current project").color(col::text()).strong()).default_open(true).show(ui, |ui| {
                    egui::CollapsingHeader::new(RichText::new("Patterns").color(col::dim())).default_open(true).show(ui, |ui| {
                        for i in 0..self.project.patterns.len() {
                            let p = &self.project.patterns[i];
                            let sel = i == self.current_pattern;
                            let pc = widgets::rgb(p.color);
                            ui.horizontal(|ui| {
                                let (sw, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                                ui.painter().rect_filled(sw, 1.5, pc);
                                let txt = RichText::new(&p.name).color(if sel { col::ACCENT } else { col::text() });
                                if ui.selectable_label(sel, txt).clicked() {
                                    self.current_pattern = i;
                                }
                            });
                        }
                    });
                    egui::CollapsingHeader::new(RichText::new("Channels").color(col::dim())).default_open(true).show(ui, |ui| {
                        for i in 0..self.project.channels.len() {
                            let c = &self.project.channels[i];
                            let sel = i == self.selected_channel;
                            if ui.selectable_label(sel, RichText::new(format!("♪ {}", c.name)).color(widgets::rgb(c.color))).clicked() {
                                self.selected_channel = i;
                                self.selected_insert = c.insert;
                            }
                        }
                    });
                });
                egui::CollapsingHeader::new(RichText::new("Instruments").color(col::text()).strong()).default_open(true).show(ui, |ui| {
                    for k in InstKind::offered(FILE_ACCESS) {
                        let sym = if k.is_drum() { "•" } else { "♫" };
                        let r = ui.selectable_label(false, RichText::new(format!("{sym} {}", k.label())).color(col::text()));
                        if r.on_hover_text("Click to add to the channel rack").clicked() {
                            self.add_channel(k);
                        }
                    }
                });
                egui::CollapsingHeader::new(RichText::new("Effects").color(col::text()).strong()).default_open(true).show(ui, |ui| {
                    for fx in FxKind::ALL {
                        let r = ui.selectable_label(false, RichText::new(format!("⚙ {}", fx.label())).color(col::text()));
                        if r.on_hover_text("Click to load into the selected mixer track").clicked() {
                            let ins = &mut self.project.mixer[self.selected_insert];
                            if let Some((s, slot)) = ins.slots.iter_mut().enumerate().find(|(_, s)| s.is_none()) {
                                *slot = Some(fx);
                                if let Some(en) = ins.slot_enabled.get_mut(s) {
                                    *en = true;
                                }
                                self.hint = format!("{} loaded on {}", fx.label(), ins.name);
                                self.mark();
                            }
                        }
                    }
                });
                egui::CollapsingHeader::new(RichText::new("Projects").color(col::text()).strong()).default_open(false).show(ui, |ui| {
                    if ui.selectable_label(false, "• Demo song").clicked() {
                        self.set_project(Project::demo());
                    }
                    for s in store::list() {
                        if ui.selectable_label(false, format!("• {}", s.name)).clicked() {
                            self.open_saved(&s);
                        }
                    }
                });
            });
        });
    }

    /// Switches the piano-roll tool (from its button or Alt+letter) and shows the piano roll.
    pub fn select_piano_tool(&mut self, tool: PianoTool) {
        self.piano_tool = tool;
        self.show_piano = true;
        let name = match tool {
            PianoTool::Draw => "Draw",
            PianoTool::Paint => "Paint",
            PianoTool::Slice => "Slice",
            PianoTool::Mute => "Mute",
            PianoTool::Select => "Select",
        };
        self.hint = format!("Piano roll tool: {name}");
    }

    /// Plays the selected piano-roll notes once (Shift+Space or the Sel button). Only the piano
    /// roll's own selection counts: a selection made on another channel or pattern is not used.
    pub fn audition_selected(&mut self) {
        let (pi, ci) = (self.current_pattern, self.selected_channel);
        if pi >= self.project.patterns.len() || ci >= self.project.channels.len() {
            return;
        }
        if self.note_sel_owner != (pi, ci) || self.note_sel.is_empty() {
            self.hint = "Select notes in the piano roll to audition them".into();
            return;
        }
        let len = self.project.patterns[pi].data[ci].notes.len();
        self.note_sel.clamp(len);
        let play = engine::audition_notes(&self.project.patterns[pi].data[ci].notes, self.note_sel.indexes());
        if play.is_empty() {
            self.hint = "The selected notes are muted, so there is nothing to play".into();
            return;
        }
        self.hint = format!("Auditioning {} note(s)", play.len());
        self.send(Cmd::Audition { ch: ci, notes: play });
    }

    /// Open (⌘O): the saved projects, the same list as FILE, Open saved.
    fn open_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_open;
        let mut chosen = None;
        egui::Window::new("Open saved project").open(&mut open).collapsible(false).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("Open saved project"));
            let list = store::list();
            if list.is_empty() {
                ui.label("Nothing saved yet");
            }
            for s in list {
                if ui.button(s.name.clone()).clicked() {
                    chosen = Some(s);
                }
            }
        });
        self.show_open = open;
        if let Some(s) = chosen {
            self.request_switch(Switch::Saved(s));
            self.show_open = false;
        }
    }

    fn help(&mut self, ctx: &egui::Context) {
        egui::Window::new("Shortcuts").open(&mut self.show_help).collapsible(false).resizable(false).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, egui::Id::new("Shortcuts"));
            let mut rows = vec![
                ("Space", "Play / pause"),
                ("⇧Space", "Audition the selected piano-roll notes once"),
                ("L", "Switch pattern / song mode"),
                ("⌘M / Ctrl+M", "Toggle metronome"),
                ("⌘P / Ctrl+P", "Toggle count-in (1, 2 or 4 bars of clicks before playback; right-click CNT to pick)"),
                ("⌘⇧F / Ctrl+Shift+F", "Follow playhead in the playlist and piano roll (a hand scroll pauses it until the next play)"),
                ("F5 / F6 / F7 / F8 / F9", "Playlist / channel rack / piano roll / browser / mixer"),
                ("Z S X D C … / Q 2 W 3 E …", "Play (or live-record when ● is armed) the selected channel"),
                ("- / =", "Keyboard octave down / up"),
                ("Alt+D P C T E", "Piano-roll tool: Draw / Paint / Slice / Mute / Select (Option on Mac)"),
            ];
            rows.extend([("⌘N", "New project"), ("⌘O", "Open a saved project"), ("⌘S", "Save")]);
            if FILE_ACCESS {
                rows.push(("⌘R", "Export the song to WAV (range, rate, bit depth)"));
            }
            rows.extend([
                ("⌘Z / ⌘⇧Z", "Undo / redo"),
                ("⌘X ⌘C ⌘V ⌘D", "Cut / copy / paste / duplicate the selection"),
                ("⌘A · Esc · Del", "Select all · select none · delete the selection"),
                ("← → / ↑ ↓", "Move the selection on the grid / transpose notes or move clips a track (⇧ = octave)"),
                ("Alt (hold)", "Bypass snap grid while placing, moving, resizing or slicing"),
                ("Shift+click a curve point", "Automation: cycle the segment after it between line, hold and smooth"),
                (
                    "Channel rack",
                    "Drag steps to paint · Shift+drag selects steps · right-drag clears · right-click LED to solo · drag a name to reorder · Graph for per-step velocity, pitch, pan and shift",
                ),
                ("Piano roll", "Draw / Paint / Slice / Mute / Select · chord stamp · scale highlight & lock · right-drag velocity ramp · Tools menu: glue, flam, velocity ±10%, select tools"),
                ("Playlist", "Draw / Slice / Mute / Select · right-drag ruler for loop region · double-click track to rename · ▾ make unique"),
                ("Mixer", "10 slot-ordered FX slots with per-slot bypass LED & mix knob · 3-band EQ, clipper, chorus, phaser, flanger, gate, comp, stereo sep, polarity invert"),
                ("Knobs", "Drag up/down · Shift = fine · double click = reset"),
            ]);
            for (k, v) in rows {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).color(col::ACCENT).monospace());
                    ui.label(v);
                });
            }
        });
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frame += 1;
        ctx.request_repaint();
        if self.frame >= 120 && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(img) = shot {
            let [w, h] = img.size;
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8) {
                Ok(()) => eprintln!("screenshot saved to {}", path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl App {
    /// Sets the palette and style for this frame's glass setting and hands the settings to the
    /// surfaces. With glass on, paints the playlist backdrop the panels blur.
    fn update_glass(&mut self, ctx: &egui::Context) {
        self.glass = self.glass.sanitized();
        let on = self.glass.enabled;
        let native = on && self.native_active();
        col::set_glass(on);
        if self.style_glass != Some((on, native)) {
            self.style_glass = Some((on, native));
            setup_style(ctx, on, native);
        }
        let state = glass::GlassCtx { on, native, look: GlassLook::at(self.glass.amount), gl: self.glass_gl.clone(), failed: self.glass_failed.clone() };
        glass::publish(ctx, &state);
        if on && self.glass_failed.load(std::sync::atomic::Ordering::Relaxed) && !self.glass_failed_seen {
            self.glass_failed_seen = true;
            ctx.request_repaint();
        }
        self.backdrop_slot = (on && !native).then(|| ctx.layer_painter(egui::LayerId::background()).add(egui::Shape::Noop));
    }

    /// Whether this run draws its glass with the system's own (a window set up for it).
    fn native_active(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.native.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// Hands this frame's glass surfaces and backdrop to the system's glass views (or hides them).
    #[cfg(target_os = "macos")]
    fn sync_native(&mut self, ctx: &egui::Context) {
        let on = self.glass.enabled;
        let mut surfaces = if on { glass::take_native_surfaces(ctx) } else { Vec::new() };
        if on && self.native.is_some() {
            surfaces.extend(glass::popup_surfaces(ctx));
        }
        let look = crate::look::native_look(self.glass);
        // the playlist copy is darkened under the system glass (but not the plain window colour)
        let backdrop: Vec<_> = if on {
            self.backdrop_rects(ctx.content_rect(), &self.islands)
                .into_iter()
                .map(|b| if b.color == col::BG { b } else { glass::NativeRect { color: widgets::shade(b.color, look.backdrop_shade), ..b } })
                .collect()
        } else {
            Vec::new()
        };
        if let Some(n) = self.native.as_mut() {
            n.sync(&surfaces, &backdrop, look, ctx.zoom_factor());
        }
    }

    /// Writes the appearance settings once they stop changing (not while a slider is held).
    fn save_glass_prefs(&mut self, ctx: &egui::Context) {
        if self.glass_forced || self.glass == self.glass_saved || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.glass_saved = self.glass;
        if let Ok(json) = serde_json::to_string_pretty(&serde_json::json!({ "glass": self.glass })) {
            let _ = store::prefs_write(&json);
        }
    }

    fn appearance_window(&mut self, ctx: &egui::Context) {
        const WIDTH: f32 = 288.0;
        let id = egui::Id::new("Appearance");
        let mut open = self.show_appearance;
        let native = self.native_active();
        let start = egui::pos2(ctx.content_rect().right() - WIDTH - 28.0, 100.0);
        egui::Window::new("Appearance").open(&mut open).collapsible(false).resizable(false).default_pos(start).glass(ctx).show(ctx, |ui| {
            glass::window_surface(ui, id);
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.checkbox(&mut self.glass.enabled, "Glass");
            ui.add_enabled_ui(self.glass.enabled, |ui| {
                ui.spacing_mut().slider_width = WIDTH;
                let mut amount = self.glass.amount;
                let slider = ui.add(egui::Slider::new(&mut amount, 0.0..=1.0).show_value(false));
                if slider.changed() {
                    self.glass.amount = amount;
                    self.glass.follow_system = false;
                }
                let (row, _) = ui.allocate_exact_size(vec2(WIDTH, 18.0), Sense::hover());
                let p = ui.painter();
                for t in [0.0, 0.5, 1.0] {
                    let x = egui::lerp((slider.rect.left() + 8.0)..=(slider.rect.right() - 8.0), t);
                    p.line_segment([egui::pos2(x, row.top() - 2.0), egui::pos2(x, row.top() + 4.0)], Stroke::new(1.0_f32, col::dim()));
                }
                p.text(row.left_top() + vec2(0.0, 6.0), Align2::LEFT_TOP, "Clear", FontId::proportional(10.0), col::dim());
                p.text(row.right_top() + vec2(0.0, 6.0), Align2::RIGHT_TOP, "Tinted", FontId::proportional(10.0), col::dim());
                if native {
                    ui.label(RichText::new("Using the system glass").size(10.0).color(col::dim()));
                }
            });
            #[cfg(target_os = "macos")]
            ui.add_enabled(self.glass.enabled, egui::Checkbox::new(&mut self.glass.follow_system, "Follow system setting"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui.button("Reset").clicked() {
                    self.glass = GlassPrefs::default();
                }
            });
        });
        self.show_appearance = open;
    }
}

/// The saved appearance settings, or the ones given on the command line. A run with `--glass` or
/// `--screenshot` ignores what is saved and never writes it.
/// Sets up the system's glass under the window, or `None` when it cannot be (no class, no AppKit
/// handle). `BEATCRAFT_DEBUG_WINDOW_ID=1` prints the window number, for `screencapture -l`.
#[cfg(target_os = "macos")]
fn native_setup(cc: &eframe::CreationContext) -> Option<crate::glass_native::NativeGlass> {
    use raw_window_handle::HasWindowHandle as _;
    let handle = cc.window_handle().ok()?.as_raw();
    let n = crate::glass_native::NativeGlass::new(handle)?;
    if std::env::var_os("BEATCRAFT_DEBUG_WINDOW_ID").is_some() {
        eprintln!("window id {}", n.window_number);
    }
    Some(n)
}

/// Room for the window's close, minimise and zoom buttons at the left of the top strip, in points.
const CHROME_INSET: f32 = 72.0;

fn load_glass_prefs(from_args: Option<GlassPrefs>, screenshot: bool) -> (GlassPrefs, bool) {
    if let Some(g) = from_args {
        return (g.sanitized(), true);
    }
    if screenshot {
        return (GlassPrefs::default(), true);
    }
    let saved = store::prefs_read()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("glass").cloned())
        .and_then(|g| serde_json::from_value::<GlassPrefs>(g).ok())
        .unwrap_or_default();
    #[allow(unused_mut)]
    let mut prefs = saved.sanitized();
    #[cfg(target_os = "macos")]
    if prefs.follow_system {
        if let Some(amount) = system_glass_amount() {
            prefs.amount = amount;
        }
    }
    (prefs, false)
}

/// The system's glass slider (0 clear to 1 tinted), or 1 with Reduce transparency on. `None` when
/// the system does not say.
#[cfg(target_os = "macos")]
fn system_glass_amount() -> Option<f32> {
    let read = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("defaults").args(args).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    crate::look::system_amount(read(&["read", "-g", "NSGlassTintAmount"]).as_deref(), read(&["read", "com.apple.universalaccess", "reduceTransparency"]).as_deref())
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.first_frame {
            self.first_frame = false;
            self.mark();
        }
        self.update_glass(ctx);
        self.sync_from_engine();
        self.auto_create.refresh(&self.project);
        if self.screenshot.is_none() {
            self.keyboard(ctx);
        } else {
            // the check picture always shows the song playing
            self.song_mode = true;
            self.playing = true;
        }
        self.top_bar(ctx);
        if self.show_browser {
            self.browser(ctx);
        }
        if self.show_mixer {
            self.mixer_panel(ctx);
        }
        self.playlist(ctx);
        if self.show_rack {
            self.channel_rack(ctx);
        }
        if self.show_piano {
            self.piano_roll(ctx);
        }
        if self.show_channel {
            self.channel_settings(ctx);
        }
        if let Some(target) = self.auto_create.picked.take() {
            self.create_automation_clip(target);
        }
        self.automation_clip_editor(ctx);
        if self.show_help {
            self.help(ctx);
        }
        if self.show_appearance {
            self.appearance_window(ctx);
        }
        if self.show_open {
            self.open_window(ctx);
        }
        if FILE_ACCESS && self.show_export {
            self.export_window(ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.midi.show_export {
                self.midi_export_window(ctx);
            }
            if self.midi.show_import {
                self.midi_import_window(ctx);
            }
        }
        if self.pending_recovery.is_some() && !self.recovery_hidden {
            self.recovery_window(ctx);
        }
        if self.pending_switch.is_some() {
            self.switch_window(ctx);
        }
        // keep pattern data sized to channels
        let n = self.project.channels.len();
        for p in &mut self.project.patterns {
            if p.data.len() != n || p.data.iter().any(|d| !d.is_sized(p.steps)) {
                p.ensure_channels(n);
                p.data.truncate(n);
                self.dirty = true;
            }
        }
        self.selected_channel = self.selected_channel.min(n.saturating_sub(1));
        self.current_pattern = self.current_pattern.min(self.project.patterns.len().saturating_sub(1));
        // one undo step per finished edit: wait while a button is held or a field is focused
        // selections hold indexes: forget them when channels or patterns are added or removed
        let shape = (self.project.channels.len(), self.project.patterns.len());
        if shape != self.sel_shape {
            self.sel_shape = shape;
            self.note_sel.clear();
            self.rack_sel = None;
        }
        if let Some(t) = self.clipboard_text.take() {
            // the paste shortcut only arrives when the system clipboard holds text
            ctx.copy_text(t);
        }
        let arrows = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];
        let busy = ctx.input(|i| i.pointer.any_down() || arrows.iter().any(|k| i.key_down(*k))) || ctx.memory(|m| m.focused().is_some());
        if !busy {
            self.history.settle(&self.project);
        }
        // autosave once a minute, when the project differs from what is already persisted
        let now = ctx.input(|i| i.time);
        if self.screenshot.is_none() && autosave_due(now, self.next_autosave) {
            self.next_autosave = now + AUTOSAVE_INTERVAL_SECS;
            self.autosave_tick();
        }
        self.push_to_engine();
        if self.playing || self.screenshot.is_some() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        self.islands = glass::take_islands(ctx);
        if let Some(slot) = self.backdrop_slot.take() {
            self.paint_backdrop(ctx, slot);
        }
        #[cfg(target_os = "macos")]
        self.sync_native(ctx);
        self.handle_screenshot(ctx);
        self.save_glass_prefs(ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // the system's glass needs a window that is clear everywhere the GL view is, with holes cut
        // where the glass is; with glass off the window is opaque as before
        if self.native_active() && self.glass.enabled {
            [0.0; 4]
        } else if self.chrome {
            // a window made transparent for the system's glass stays opaque whenever that glass is not drawing
            egui::Color32::from_rgb(12, 12, 12).to_normalized_gamma_f32()
        } else {
            egui::Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32()
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(gl), Ok(mut r)) = (gl, self.glass_gl.lock()) {
            r.destroy(gl);
        }
        #[cfg(target_os = "macos")]
        {
            self.native = None;
        }
    }
}

#[derive(Clone, Copy)]
enum TransportIcon {
    Play,
    Pause,
    Stop,
    Record,
}

fn transport_icon(ui: &mut egui::Ui, icon: TransportIcon, active: bool, c: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        4.0,
        if active {
            widgets::shade(c, 0.45)
        } else if resp.hovered() {
            col::panel_hi()
        } else {
            col::dark()
        },
    );
    p.rect_stroke(r, 4.0, Stroke::new(1.0_f32, if active { c } else { col::GRID }), egui::StrokeKind::Inside);
    let mid = r.center();
    match icon {
        TransportIcon::Play => {
            p.add(egui::Shape::convex_polygon(vec![egui::pos2(mid.x - 5.0, mid.y - 7.0), egui::pos2(mid.x + 7.0, mid.y), egui::pos2(mid.x - 5.0, mid.y + 7.0)], c, Stroke::NONE));
        }
        TransportIcon::Pause => {
            p.rect_filled(egui::Rect::from_center_size(egui::pos2(mid.x - 4.0, mid.y), vec2(4.0, 13.0)), 1.0, c);
            p.rect_filled(egui::Rect::from_center_size(egui::pos2(mid.x + 4.0, mid.y), vec2(4.0, 13.0)), 1.0, c);
        }
        TransportIcon::Stop => {
            p.rect_filled(egui::Rect::from_center_size(mid, vec2(12.0, 12.0)), 1.5, c);
        }
        TransportIcon::Record => {
            p.circle_filled(mid, 6.0, c);
        }
    }
    resp
}

/// Saving, opening and exporting use the file system, which only the desktop app has. The browser
/// build hides those actions and their shortcuts.
pub(crate) const FILE_ACCESS: bool = cfg!(not(target_arch = "wasm32"));

/// Whether a key press may start a note: no Alt, Ctrl or ⌘ (those keys are shortcuts).
fn plays_note(m: egui::Modifiers) -> bool {
    !(m.alt || m.ctrl || m.command || m.mac_cmd)
}

/// The piano-roll tool bound to Alt+letter. Bare letters are the computer-keyboard piano.
fn piano_tool_for_key(k: Key) -> Option<PianoTool> {
    Some(match k {
        Key::D => PianoTool::Draw,
        Key::P => PianoTool::Paint,
        Key::C => PianoTool::Slice,
        Key::T => PianoTool::Mute,
        Key::E => PianoTool::Select,
        _ => return None,
    })
}

fn qwerty_semitone(k: Key) -> Option<i32> {
    use Key::*;
    Some(match k {
        Z => 0,
        S => 1,
        X => 2,
        D => 3,
        C => 4,
        V => 5,
        G => 6,
        B => 7,
        H => 8,
        N => 9,
        J => 10,
        M => 11,
        Comma => 12,
        Q => 12,
        Num2 => 13,
        W => 14,
        Num3 => 15,
        E => 16,
        R => 17,
        Num5 => 18,
        T => 19,
        Num6 => 20,
        Y => 21,
        Num7 => 22,
        U => 23,
        I => 24,
        _ => return None,
    })
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect::<String>().trim().to_string()
}

fn setup_style(ctx: &egui::Context, glass_on: bool, native: bool) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = col::panel();
    v.window_fill = col::panel();
    v.extreme_bg_color = col::darker();
    v.faint_bg_color = col::dark();
    v.window_stroke = Stroke::new(1.0_f32, col::GRID_BAR);
    v.window_corner_radius = egui::CornerRadius::same(4);
    v.selection.bg_fill = widgets::shade(col::ACCENT, 0.45);
    v.selection.stroke = Stroke::new(1.0_f32, col::ACCENT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, col::text());
    v.widgets.inactive.bg_fill = col::dark();
    v.widgets.inactive.weak_bg_fill = col::dark();
    v.widgets.hovered.weak_bg_fill = col::panel_hi();
    v.override_text_color = Some(col::text());
    if glass_on {
        let [r, g, b] = crate::look::TINT;
        v.window_fill = Color32::from_rgba_unmultiplied(r, g, b, 240);
        v.window_corner_radius = egui::CornerRadius::same(glass::WINDOW_RADIUS);
        v.menu_corner_radius = egui::CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(30));
        if native {
            // the system's glass is the fill of popups and tooltips, so they get neither fill nor shadow
            v.window_fill = Color32::TRANSPARENT;
            v.popup_shadow = egui::Shadow::NONE;
            v.window_shadow = egui::Shadow::NONE;
        }
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = egui::CornerRadius::same(7);
        }
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(4.0, 3.0);
        s.spacing.window_margin = egui::Margin::same(6);
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(13.5));
    });
}
