//! Editing building blocks shared by the editors: undo history, snap grid, and the
//! selection, clipboard and transform operations on notes and clips.
//!
//! Everything here is plain data and functions, so it is tested without a window.

use crate::model::*;

/// Undo and redo for the whole project.
///
/// The app calls [`History::settle`] once per frame while no edit is in progress (no
/// mouse button held, no text field focused). Whatever changed since the last settle
/// becomes one undo step, so every edit is recorded, whichever editor made it, and a
/// drag or a typed name is one step rather than one per frame.
pub struct History {
    base: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    limit: usize,
}

impl History {
    pub const DEFAULT_LIMIT: usize = 200;

    pub fn new(project: &Project) -> Self {
        Self { base: project.clone(), undo: Vec::new(), redo: Vec::new(), limit: Self::DEFAULT_LIMIT }
    }

    /// Records the change since the last settle as one step. Returns true if it recorded one.
    /// A change to the transport settings alone (metronome, count-in) is not an edit: it is taken
    /// into the base without a step.
    pub fn settle(&mut self, now: &Project) -> bool {
        if *now == self.base {
            return false;
        }
        let mut same_edit = self.base.clone();
        same_edit.set_transport(now.transport());
        if same_edit == *now {
            self.base = same_edit;
            return false;
        }
        let prev = std::mem::replace(&mut self.base, now.clone());
        self.undo.push(prev);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Steps back. `now` is settled first, so an unsettled change is undone rather than lost.
    pub fn undo(&mut self, now: &Project) -> Option<Project> {
        self.settle(now);
        let mut prev = self.undo.pop()?;
        prev.set_transport(now.transport());
        let cur = std::mem::replace(&mut self.base, prev.clone());
        self.redo.push(cur);
        Some(prev)
    }

    pub fn redo(&mut self, now: &Project) -> Option<Project> {
        if self.settle(now) {
            // a new edit since the last undo ends the redo chain
            return None;
        }
        let mut next = self.redo.pop()?;
        next.set_transport(now.transport());
        let cur = std::mem::replace(&mut self.base, next.clone());
        self.undo.push(cur);
        Some(next)
    }

    /// Starts over from `project` (a new or opened project): nothing to undo.
    pub fn reset(&mut self, project: &Project) {
        self.base = project.clone();
        self.undo.clear();
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// Grid that note and clip edits snap to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Off,
    Bar,
    Beat,
    Eighth,
    Step,
    StepTriplet,
    HalfStep,
}

impl Snap {
    pub const ALL: [Snap; 7] = [Snap::Bar, Snap::Beat, Snap::Eighth, Snap::Step, Snap::StepTriplet, Snap::HalfStep, Snap::Off];

    pub fn label(self) -> &'static str {
        match self {
            Snap::Off => "None",
            Snap::Bar => "Bar",
            Snap::Beat => "Beat",
            Snap::Eighth => "1/8",
            Snap::Step => "1/16 (step)",
            Snap::StepTriplet => "1/16 triplet",
            Snap::HalfStep => "1/32",
        }
    }

    /// Grid size in ticks; 1 when snapping is off.
    pub fn ticks(self) -> u32 {
        match self {
            Snap::Off => 1,
            Snap::Bar => BAR_TICKS,
            Snap::Beat => PPQ,
            Snap::Eighth => PPQ / 2,
            Snap::Step => STEP_TICKS,
            Snap::StepTriplet => STEP_TICKS * 2 / 3,
            Snap::HalfStep => STEP_TICKS / 2,
        }
    }

    pub fn floor(self, t: f32) -> u32 {
        let g = self.ticks() as f32;
        ((t.max(0.0) / g).floor() * g) as u32
    }

    pub fn round(self, t: f32) -> u32 {
        let g = self.ticks() as f32;
        ((t.max(0.0) / g).round() * g) as u32
    }
}

/// Indexes into a list, kept sorted and unique.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection(Vec<usize>);

impl Selection {
    pub fn from(mut v: Vec<usize>) -> Self {
        v.sort_unstable();
        v.dedup();
        Self(v)
    }
    pub fn all(len: usize) -> Self {
        Self((0..len).collect())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn contains(&self, i: usize) -> bool {
        self.0.binary_search(&i).is_ok()
    }
    pub fn indexes(&self) -> &[usize] {
        &self.0
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn toggle(&mut self, i: usize) {
        match self.0.binary_search(&i) {
            Ok(p) => {
                self.0.remove(p);
            }
            Err(p) => self.0.insert(p, i),
        }
    }
    /// Drops indexes that no longer exist in a list of `len` items.
    pub fn clamp(&mut self, len: usize) {
        self.0.retain(|&i| i < len);
    }
}

/// Removes the selected items; returns how many went.
pub fn remove_selected<T>(items: &mut Vec<T>, sel: &Selection) -> usize {
    for &i in sel.indexes().iter().rev() {
        if i < items.len() {
            items.remove(i);
        }
    }
    sel.len()
}

/// Something that sits on a timeline.
pub trait Timed: Copy {
    fn start(&self) -> u32;
    fn end(&self) -> u32;
    fn shifted(self, by: i64) -> Self;
}

impl Timed for Note {
    fn start(&self) -> u32 {
        self.start
    }
    fn end(&self) -> u32 {
        self.start + self.len
    }
    fn shifted(mut self, by: i64) -> Self {
        self.start = (self.start as i64 + by).clamp(0, MAX_TICKS as i64) as u32;
        self
    }
}

impl Timed for Clip {
    fn start(&self) -> u32 {
        self.start
    }
    fn end(&self) -> u32 {
        self.start + self.len
    }
    fn shifted(mut self, by: i64) -> Self {
        self.start = (self.start as i64 + by).clamp(0, MAX_TICKS as i64) as u32;
        self
    }
}

/// Copies the selected items with their start moved so the earliest starts at 0.
pub fn copy_selected<T: Timed>(items: &[T], sel: &Selection) -> Vec<T> {
    let picked: Vec<T> = sel.indexes().iter().filter_map(|&i| items.get(i).copied()).collect();
    let first = picked.iter().map(|x| x.start()).min().unwrap_or(0);
    picked.into_iter().map(|x| x.shifted(-(first as i64))).collect()
}

/// Appends `clip` items starting at tick `at`; returns the selection of the new items.
pub fn paste_at<T: Timed>(items: &mut Vec<T>, clip: &[T], at: u32) -> Selection {
    let from = items.len();
    items.extend(clip.iter().map(|x| x.shifted(at as i64)));
    Selection::from((from..items.len()).collect())
}

/// Duplicates the selection right after itself, the gap rounded up to the snap grid,
/// and selects the copies.
pub fn duplicate_selected<T: Timed>(items: &mut Vec<T>, sel: &Selection, snap: Snap) -> Selection {
    let picked: Vec<T> = sel.indexes().iter().filter_map(|&i| items.get(i).copied()).collect();
    let (Some(first), Some(last)) = (picked.iter().map(|x| x.start()).min(), picked.iter().map(|x| x.end()).max()) else {
        return Selection::default();
    };
    let g = snap.ticks().max(1);
    let span = (last - first).div_ceil(g) * g;
    if last as u64 + span as u64 > MAX_TICKS as u64 {
        // the copies would not fit before the end of the song
        return Selection::default();
    }
    let from = items.len();
    items.extend(picked.into_iter().map(|x| x.shifted(span as i64)));
    Selection::from((from..items.len()).collect())
}

/// The length of a note resized by `delta` ticks. It never drops below `min_len` and never runs
/// past the end of the song. A note that starts near the end still gets `min_len`, so the clamp
/// bounds never cross.
pub fn resized_len(len: u32, delta: i64, start: u32, min_len: u32) -> u32 {
    let max_len = MAX_TICKS.saturating_sub(start).max(min_len);
    (len as i64 + delta).clamp(min_len as i64, max_len as i64) as u32
}

/// Limits a shift of `by` so items spanning `lo..=hi` stay within `min..=max`. The whole
/// group stops together, so relative positions are kept; a group already outside the range
/// is never pushed further out, and the bounds can never cross.
pub fn bounded_shift(by: i64, lo: i64, hi: i64, min: i64, max: i64) -> i64 {
    by.clamp((min - lo).min(0), (max - hi).max(0))
}

/// Moves the selection in time by `by` ticks, kept within the song (the whole selection
/// stops together, so relative timing is kept).
pub fn nudge_selected<T: Timed>(items: &mut [T], sel: &Selection, by: i64) {
    let picked = || sel.indexes().iter().filter_map(|&i| items.get(i));
    let first = picked().map(|x| x.start() as i64).min().unwrap_or(0);
    let last = picked().map(|x| x.end() as i64).max().unwrap_or(0);
    let by = bounded_shift(by, first, last, 0, MAX_TICKS as i64);
    for &i in sel.indexes() {
        if let Some(x) = items.get_mut(i) {
            *x = x.shifted(by);
        }
    }
}

/// Transposes the selected notes by `semis` within `min_key..=max_key`; the whole selection
/// stops at the edge together, so chords keep their shape. Returns the shift applied.
pub fn transpose_selected(notes: &mut [Note], sel: &Selection, semis: i32, min_key: u8, max_key: u8) -> i32 {
    let keys: Vec<i64> = sel.indexes().iter().filter_map(|&i| notes.get(i)).map(|n| n.key as i64).collect();
    let (Some(&lo), Some(&hi)) = (keys.iter().min(), keys.iter().max()) else { return 0 };
    let by = bounded_shift(semis as i64, lo, hi, min_key as i64, max_key as i64) as i32;
    for &i in sel.indexes() {
        if let Some(n) = notes.get_mut(i) {
            n.key = (n.key as i32 + by) as u8;
        }
    }
    by
}

/// Notes that overlap the tick range `t0..t1` and key range `k0..=k1`.
pub fn notes_in_rect(notes: &[Note], t0: u32, t1: u32, k0: u8, k1: u8) -> Selection {
    Selection::from(notes.iter().enumerate().filter(|(_, n)| n.start < t1 && n.start + n.len > t0 && n.key >= k0 && n.key <= k1).map(|(i, _)| i).collect())
}

/// Clips that overlap the tick range `t0..t1` on tracks `tr0..=tr1`.
pub fn clips_in_rect(clips: &[Clip], t0: u32, t1: u32, tr0: usize, tr1: usize) -> Selection {
    Selection::from(clips.iter().enumerate().filter(|(_, c)| c.start < t1 && c.start + c.len > t0 && c.track >= tr0 && c.track <= tr1).map(|(i, _)| i).collect())
}

/// Musical scales for piano-roll highlighting and snap-to-scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Off,
    Major,
    Minor,
    HarmonicMinor,
    Dorian,
    PentatonicMinor,
    Blues,
}

impl Scale {
    pub const ALL: [Scale; 7] = [Scale::Off, Scale::Major, Scale::Minor, Scale::HarmonicMinor, Scale::Dorian, Scale::PentatonicMinor, Scale::Blues];

    pub fn label(self) -> &'static str {
        match self {
            Scale::Off => "Off",
            Scale::Major => "Major",
            Scale::Minor => "Minor",
            Scale::HarmonicMinor => "Harmonic minor",
            Scale::Dorian => "Dorian",
            Scale::PentatonicMinor => "Pentatonic min",
            Scale::Blues => "Blues",
        }
    }

    pub fn intervals(self) -> &'static [u8] {
        match self {
            Scale::Off => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::PentatonicMinor => &[0, 3, 5, 7, 10],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    pub fn contains(self, root: u8, key: u8) -> bool {
        if self == Scale::Off {
            return true;
        }
        let pc = (key + 12 - (root % 12)) % 12;
        self.intervals().contains(&pc)
    }

    pub fn snap_key(self, root: u8, key: u8, min_key: u8, max_key: u8) -> u8 {
        if self == Scale::Off || self.contains(root, key) {
            return key.clamp(min_key, max_key);
        }
        for d in 1..=6u8 {
            if key + d <= max_key && self.contains(root, key + d) {
                return key + d;
            }
            if key >= min_key + d && self.contains(root, key - d) {
                return key - d;
            }
        }
        key.clamp(min_key, max_key)
    }
}

/// Chord stamp intervals relative to the clicked root key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordStamp {
    Single,
    Major,
    Minor,
    Maj7,
    Min7,
    Dom7,
    Sus4,
    Power,
}

impl ChordStamp {
    pub const ALL: [ChordStamp; 8] =
        [ChordStamp::Single, ChordStamp::Major, ChordStamp::Minor, ChordStamp::Maj7, ChordStamp::Min7, ChordStamp::Dom7, ChordStamp::Sus4, ChordStamp::Power];

    pub fn label(self) -> &'static str {
        match self {
            ChordStamp::Single => "Note",
            ChordStamp::Major => "Major",
            ChordStamp::Minor => "Minor",
            ChordStamp::Maj7 => "Maj7",
            ChordStamp::Min7 => "Min7",
            ChordStamp::Dom7 => "Dom7",
            ChordStamp::Sus4 => "Sus4",
            ChordStamp::Power => "5th",
        }
    }

    pub fn intervals(self) -> &'static [u8] {
        match self {
            ChordStamp::Single => &[0],
            ChordStamp::Major => &[0, 4, 7],
            ChordStamp::Minor => &[0, 3, 7],
            ChordStamp::Maj7 => &[0, 4, 7, 11],
            ChordStamp::Min7 => &[0, 3, 7, 10],
            ChordStamp::Dom7 => &[0, 4, 7, 10],
            ChordStamp::Sus4 => &[0, 5, 7],
            ChordStamp::Power => &[0, 7],
        }
    }
}

fn target_indices(len: usize, sel: &Selection) -> Vec<usize> {
    if sel.is_empty() {
        (0..len).collect()
    } else {
        sel.indexes().iter().copied().filter(|&i| i < len).collect()
    }
}

/// Slices any note that strictly spans across `tick` (and optionally matches `key_range`).
/// Returns the number of splits made.
pub fn slice_notes(notes: &mut Vec<Note>, tick: u32, key_range: Option<(u8, u8)>) -> usize {
    let mut added = Vec::new();
    for n in notes.iter_mut() {
        if let Some((lo, hi)) = key_range {
            if n.key < lo || n.key > hi {
                continue;
            }
        }
        if tick > n.start && tick < n.start + n.len {
            let right_len = (n.start + n.len) - tick;
            n.len = tick - n.start;
            added.push(Note { key: n.key, start: tick, len: right_len, vel: n.vel, muted: n.muted });
        }
    }
    let count = added.len();
    notes.extend(added);
    count
}

/// Splits targeted notes into equal chunks of `step_ticks` (at least 1).
pub fn chop_notes(notes: &mut Vec<Note>, sel: &Selection, step_ticks: u32) -> Selection {
    let step = step_ticks.max(1);
    let targets = target_indices(notes.len(), sel);
    let mut out = Vec::new();
    let mut new_sel = Vec::new();
    for (i, n) in notes.iter().copied().enumerate() {
        if targets.binary_search(&i).is_ok() && n.len > step {
            let mut pos = n.start;
            let end = n.start + n.len;
            while pos < end {
                let len = (end - pos).min(step);
                new_sel.push(out.len());
                out.push(Note { start: pos, len, ..n });
                pos += len;
            }
        } else {
            if targets.binary_search(&i).is_ok() {
                new_sel.push(out.len());
            }
            out.push(n);
        }
    }
    *notes = out;
    if sel.is_empty() {
        Selection::default()
    } else {
        Selection::from(new_sel)
    }
}

/// Extends each targeted note so it reaches the start of the next later targeted note.
pub fn legato_notes(notes: &mut [Note], sel: &Selection) {
    let mut targets = target_indices(notes.len(), sel);
    targets.sort_by_key(|&i| notes[i].start);
    let starts: Vec<u32> = targets.iter().map(|&i| notes[i].start).collect();
    for (pos, &i) in targets.iter().enumerate() {
        let cur = notes[i].start;
        if let Some(&next) = starts[pos + 1..].iter().find(|&&s| s > cur) {
            notes[i].len = (next - cur).max(1);
        }
    }
}

/// Joins runs of targeted notes on one key that touch or overlap into a single note from the run's
/// first start to its furthest end, keeping the first note's velocity and muted flag. Other notes
/// stay as they are.
pub fn glue_notes(notes: &mut Vec<Note>, sel: &Selection) -> Selection {
    let targets = target_indices(notes.len(), sel);
    let mut order = targets.clone();
    order.sort_by_key(|&i| (notes[i].key, notes[i].start, i));
    let mut merged: Vec<Option<Note>> = notes.iter().copied().map(Some).collect();
    let mut head: Option<usize> = None;
    for &i in &order {
        let n = notes[i];
        match head.and_then(|h| merged[h].map(|m| (h, m))).filter(|(_, m)| m.key == n.key && n.start <= m.start + m.len) {
            Some((h, m)) => {
                let end = (m.start + m.len).max(n.start + n.len);
                merged[h] = Some(Note { len: end - m.start, ..m });
                merged[i] = None;
            }
            None => head = Some(i),
        }
    }
    let mut out = Vec::with_capacity(notes.len());
    let mut new_sel = Vec::new();
    for (i, n) in merged.into_iter().enumerate() {
        if let Some(n) = n {
            if targets.binary_search(&i).is_ok() {
                new_sel.push(out.len());
            }
            out.push(n);
        }
    }
    *notes = out;
    if sel.is_empty() {
        Selection::default()
    } else {
        Selection::from(new_sel)
    }
}

/// Adds a grace note `offset` ticks long just before each targeted note that starts at or after
/// `offset`: same key and muted flag, at 0.6 times the velocity. The selection afterwards holds the
/// original notes, not the grace notes.
pub fn flam_notes(notes: &mut Vec<Note>, sel: &Selection, offset: u32) -> Selection {
    let targets = target_indices(notes.len(), sel);
    let mut out = Vec::with_capacity(notes.len() * 2);
    let mut new_sel = Vec::new();
    for (i, n) in notes.iter().copied().enumerate() {
        let targeted = targets.binary_search(&i).is_ok();
        if targeted && offset > 0 && n.start >= offset {
            out.push(Note { start: n.start - offset, len: offset, vel: n.vel * 0.6, ..n });
        }
        if targeted {
            new_sel.push(out.len());
        }
        out.push(n);
    }
    *notes = out;
    if sel.is_empty() {
        Selection::default()
    } else {
        Selection::from(new_sel)
    }
}

/// Multiplies the velocity of targeted notes by `factor`, keeping it within 0.05..=1.0.
pub fn scale_velocity(notes: &mut [Note], sel: &Selection, factor: f32) {
    for i in target_indices(notes.len(), sel) {
        notes[i].vel = (notes[i].vel * factor).clamp(0.05, 1.0);
    }
}

/// Every note that is not in `sel`.
pub fn invert_selection(len: usize, sel: &Selection) -> Selection {
    Selection::from((0..len).filter(|&i| !sel.contains(i)).collect())
}

/// Every muted note.
pub fn select_muted(notes: &[Note]) -> Selection {
    Selection::from(notes.iter().enumerate().filter(|(_, n)| n.muted).map(|(i, _)| i).collect())
}

/// Every note on a key that a selected note is on. An empty selection gives an empty one.
pub fn select_same_keys(notes: &[Note], sel: &Selection) -> Selection {
    let keys: Vec<u8> = sel.indexes().iter().filter_map(|&i| notes.get(i)).map(|n| n.key).collect();
    Selection::from(notes.iter().enumerate().filter(|(_, n)| keys.contains(&n.key)).map(|(i, _)| i).collect())
}

/// Reverses targeted notes in time within their bounding span.
pub fn flip_horizontal(notes: &mut [Note], sel: &Selection) {
    let targets = target_indices(notes.len(), sel);
    let (Some(lo), Some(hi)) = (targets.iter().map(|&i| notes[i].start).min(), targets.iter().map(|&i| notes[i].start + notes[i].len).max()) else {
        return;
    };
    for i in targets {
        let n = &mut notes[i];
        n.start = lo + hi.saturating_sub(n.start + n.len);
    }
}

/// Inverts targeted note pitches around their own midpoint, clamped to `min_key..=max_key`.
pub fn flip_vertical(notes: &mut [Note], sel: &Selection, min_key: u8, max_key: u8) {
    let targets = target_indices(notes.len(), sel);
    let (Some(lo), Some(hi)) = (targets.iter().map(|&i| notes[i].key as i32).min(), targets.iter().map(|&i| notes[i].key as i32).max()) else {
        return;
    };
    for i in targets {
        let k = lo + hi - notes[i].key as i32;
        notes[i].key = k.clamp(min_key as i32, max_key as i32) as u8;
    }
}

/// Turns chords (notes starting at the same tick) into ascending arpeggiated steps.
pub fn arpeggiate_notes(notes: &mut Vec<Note>, sel: &Selection, step_ticks: u32) -> Selection {
    let step = step_ticks.max(1);
    let targets = target_indices(notes.len(), sel);
    if targets.is_empty() {
        return Selection::default();
    }
    // Group targeted notes by start tick.
    let mut by_start: std::collections::BTreeMap<u32, Vec<usize>> = std::collections::BTreeMap::new();
    for &i in &targets {
        by_start.entry(notes[i].start).or_default().push(i);
    }
    let mut untouched = Vec::new();
    for (i, n) in notes.iter().copied().enumerate() {
        if targets.binary_search(&i).is_err() {
            untouched.push(n);
        }
    }
    let mut new_sel = Vec::new();
    for (start, mut group) in by_start {
        group.sort_by_key(|&i| notes[i].key);
        let span = group.iter().map(|&i| notes[i].len).max().unwrap_or(step);
        let count = group.len();
        let mut pos = 0u32;
        let mut idx = 0usize;
        while pos < span {
            let n0 = notes[group[idx % count]];
            let len = (span - pos).min(step);
            new_sel.push(untouched.len());
            untouched.push(Note { start: (start + pos).min(MAX_TICKS - 1), len, ..n0 });
            pos += step;
            idx += 1;
        }
    }
    *notes = untouched;
    if sel.is_empty() {
        Selection::default()
    } else {
        Selection::from(new_sel)
    }
}

/// Staggers simultaneous chord notes by `offset_ticks` each (low to high).
pub fn strum_notes(notes: &mut [Note], sel: &Selection, offset_ticks: u32) {
    let targets = target_indices(notes.len(), sel);
    let mut by_start: std::collections::BTreeMap<u32, Vec<usize>> = std::collections::BTreeMap::new();
    for &i in &targets {
        by_start.entry(notes[i].start).or_default().push(i);
    }
    for (_, mut group) in by_start {
        if group.len() < 2 {
            continue;
        }
        group.sort_by_key(|&i| notes[i].key);
        for (rank, i) in group.into_iter().enumerate() {
            let shift = rank as u32 * offset_ticks;
            let n = &mut notes[i];
            if shift < n.len && n.start + shift < MAX_TICKS {
                n.start += shift;
                n.len = (n.len - shift).max(1);
            }
        }
    }
}

/// Adds gentle deterministic velocity and micro-timing variation to targeted notes.
pub fn humanize_notes(notes: &mut [Note], sel: &Selection, mut seed: u32) {
    let targets = target_indices(notes.len(), sel);
    let mut next_f = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 16) as f32 / 65535.0) * 2.0 - 1.0
    };
    for i in targets {
        let n = &mut notes[i];
        let dv = next_f() * 0.12;
        let dt = (next_f() * 3.0).round() as i64;
        n.vel = (n.vel + dv).clamp(0.1, 1.0);
        n.start = (n.start as i64 + dt).clamp(0, (MAX_TICKS - n.len) as i64) as u32;
    }
}

/// Slices any clip spanning strictly across `tick` (on matching tracks, if given), setting
/// the right piece's `offset` so the pattern continues cleanly from the cut point.
pub fn slice_clips(clips: &mut Vec<Clip>, patterns: &[Pattern], tick: u32, track_range: Option<(usize, usize)>) -> usize {
    let mut added = Vec::new();
    for c in clips.iter_mut() {
        if let Some((lo, hi)) = track_range {
            if c.track < lo || c.track > hi {
                continue;
            }
        }
        if tick > c.start && tick < c.start + c.len {
            let left_len = tick - c.start;
            let right_len = (c.start + c.len) - tick;
            let plen = patterns.get(c.pattern).map(|p| p.length_ticks().max(1)).unwrap_or(BAR_TICKS);
            let right_offset = (c.offset + left_len) % plen;
            c.len = left_len;
            added.push(Clip { track: c.track, pattern: c.pattern, start: tick, len: right_len, offset: right_offset, muted: c.muted });
        }
    }
    let count = added.len();
    clips.extend(added);
    count
}

/// A rectangle of channel-rack steps, inclusive at both ends: channels `ch0..=ch1`, steps `s0..=s1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepRect {
    pub ch0: usize,
    pub ch1: usize,
    pub s0: usize,
    pub s1: usize,
}

impl StepRect {
    /// The rectangle spanned by two corner cells given as (channel, step), in either order.
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Self {
        Self { ch0: a.0.min(b.0), ch1: a.0.max(b.0), s0: a.1.min(b.1), s1: a.1.max(b.1) }
    }

    /// Every step of every channel in a pattern with `channels` channels and `steps` steps.
    pub fn all(channels: usize, steps: usize) -> Option<Self> {
        (channels > 0 && steps > 0).then(|| Self { ch0: 0, ch1: channels - 1, s0: 0, s1: steps - 1 })
    }

    pub fn contains(&self, ch: usize, step: usize) -> bool {
        (self.ch0..=self.ch1).contains(&ch) && (self.s0..=self.s1).contains(&step)
    }

    /// The top-left cell, where a paste lands.
    pub fn origin(&self) -> (usize, usize) {
        (self.ch0, self.s0)
    }

    /// The part of the rectangle inside a pattern of `channels` channels and `steps` steps;
    /// None when no cell is inside.
    pub fn clipped(&self, channels: usize, steps: usize) -> Option<Self> {
        if channels == 0 || steps == 0 || self.ch0 >= channels || self.s0 >= steps {
            return None;
        }
        Some(Self { ch0: self.ch0, ch1: self.ch1.min(channels - 1), s0: self.s0, s1: self.s1.min(steps - 1) })
    }
}

/// Step velocities copied from the channel rack: one row per channel (from the top), one column per step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepClip {
    pub rows: Vec<Vec<f32>>,
    /// The per-step pitch, pan and shift of the same cells. A cell missing here pastes as neutral.
    pub params: Vec<Vec<StepParams>>,
}

impl StepClip {
    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(Vec::is_empty)
    }

    /// Number of channels and of steps the clip covers.
    pub fn size(&self) -> (usize, usize) {
        (self.rows.len(), self.rows.iter().map(Vec::len).max().unwrap_or(0))
    }
}

/// Copies the velocities inside `rect` (clipped to the pattern). Off steps are copied too, so a
/// paste over a filled area clears the cells that were empty in the copy.
pub fn copy_steps(data: &[ChannelPattern], rect: StepRect, steps: usize) -> StepClip {
    let Some(r) = rect.clipped(data.len(), steps) else { return StepClip::default() };
    let rows = (r.ch0..=r.ch1).map(|ch| (r.s0..=r.s1).map(|s| data[ch].steps.get(s).copied().unwrap_or(0.0)).collect()).collect();
    let params = (r.ch0..=r.ch1).map(|ch| (r.s0..=r.s1).map(|s| data[ch].params(s)).collect()).collect();
    StepClip { rows, params }
}

/// Writes `clip` with its top-left cell at `at` (channel, step). Cells that fall outside the
/// pattern are dropped. Returns the rectangle written, or None when nothing landed inside.
pub fn paste_steps(data: &mut [ChannelPattern], clip: &StepClip, at: (usize, usize), steps: usize) -> Option<StepRect> {
    let (ch0, s0) = at;
    let (rows, width) = clip.size();
    if rows == 0 || width == 0 {
        return None;
    }
    let whole = StepRect { ch0, ch1: ch0.saturating_add(rows - 1), s0, s1: s0.saturating_add(width - 1) };
    let r = whole.clipped(data.len(), steps)?;
    for ch in r.ch0..=r.ch1 {
        let row = &clip.rows[ch - ch0];
        let prow = clip.params.get(ch - ch0);
        let d = &mut data[ch];
        for s in r.s0..=r.s1 {
            d.set(StepParam::Velocity, s, row.get(s - s0).copied().unwrap_or(0.0));
            let p = prow.and_then(|p| p.get(s - s0)).copied().unwrap_or_default();
            d.set(StepParam::Pitch, s, p.pitch);
            d.set(StepParam::Pan, s, p.pan);
            d.set(StepParam::Shift, s, p.shift);
        }
    }
    Some(r)
}

/// Turns off every step inside `rect` (clipped to the pattern) and puts its per-step values back
/// to neutral.
pub fn clear_steps(data: &mut [ChannelPattern], rect: StepRect, steps: usize) {
    let Some(r) = rect.clipped(data.len(), steps) else { return };
    for d in &mut data[r.ch0..=r.ch1] {
        for v in d.steps.iter_mut().take(r.s1 + 1).skip(r.s0) {
            *v = 0.0;
        }
        d.reset_step_params(r.s0, r.s1);
    }
}

/// Where a page turn puts the playhead: this share of the view width in from the left edge.
pub const FOLLOW_LEAD: f32 = 0.05;

/// Follow playhead: the horizontal scroll that keeps the playhead in view.
///
/// `scroll` is the current scroll offset, `view_w` the visible width and `head_x` the playhead's
/// position, all in content pixels. While the playhead is inside the view the scroll is kept, so
/// the view does not creep every frame. When it reaches the right edge, or is left of the view
/// (the song looped or the position jumped back), the view turns a page: the playhead lands
/// [`FOLLOW_LEAD`] of the width in from the left edge. The result is never negative; a view with
/// no width or a value that is not finite keeps the scroll.
pub fn follow_scroll(scroll: f32, view_w: f32, head_x: f32) -> f32 {
    let scroll = if scroll.is_finite() { scroll.max(0.0) } else { 0.0 };
    if !view_w.is_finite() || !head_x.is_finite() || view_w <= 0.0 {
        return scroll;
    }
    if head_x >= scroll && head_x < scroll + view_w {
        return scroll;
    }
    (head_x - view_w * FOLLOW_LEAD).max(0.0)
}

/// What a view that follows the playhead (the playlist or the piano roll) looked like when it was
/// last drawn: its horizontal scroll, visible width and content width. The next frame pages from
/// it, and a scroll that moved without the app asking means the user scrolled by hand.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct FollowView {
    seen: Option<(f32, f32, f32)>,
}

impl FollowView {
    /// The scroll to ask for this frame, or None to leave the view alone. `head_x` is the
    /// playhead in content pixels. The page never goes past the end of the content, so the scroll
    /// area never has to clamp it (a clamp would look like a hand scroll).
    pub fn target(&self, active: bool, head_x: f32) -> Option<f32> {
        let (scroll, view_w, content_w) = self.seen.filter(|_| active)?;
        let next = follow_scroll(scroll, view_w, head_x).min((content_w - view_w).max(0.0));
        ((next - scroll).abs() > 0.5).then_some(next)
    }

    /// Records the view as drawn. Returns true when it was scrolled by hand while following: the
    /// scroll differs from what was asked for (or kept) and the view kept its size.
    pub fn observe(&mut self, active: bool, asked: Option<f32>, scroll: f32, view_w: f32, content_w: f32) -> bool {
        let by_hand = match self.seen {
            Some((prev, w, cw)) if active && w == view_w && cw == content_w => (scroll - asked.unwrap_or(prev)).abs() > 0.5,
            _ => false,
        };
        self.seen = Some((scroll, view_w, content_w));
        by_hand
    }
}

/// Free bars the playlist draws past the end of the song (or of the last marker).
pub const PLAYLIST_TAIL_BARS: usize = 16;

/// How many bars the playlist draws: the song and every marker, plus [`PLAYLIST_TAIL_BARS`] to grow
/// into. A marker past the song's end still gets a flag that can be reached.
pub fn playlist_bars(song_len_ticks: u32, markers: &[Marker]) -> usize {
    let song = song_len_ticks.div_ceil(BAR_TICKS) as usize;
    let last_marker = markers.iter().map(|m| m.bar as usize + 1).max().unwrap_or(0);
    song.max(last_marker) + PLAYLIST_TAIL_BARS
}

/// Where to draw flags that would overlap: `flags` are (left x, width) in drawing order, and each
/// flag moves right past every flag drawn before it that it would cover, `gap` apart. Two markers on
/// the same bar so sit side by side, and each can still be clicked.
pub fn stack_flags(flags: &[(f32, f32)], gap: f32) -> Vec<f32> {
    let mut placed: Vec<(f32, f32)> = Vec::with_capacity(flags.len());
    for &(x, w) in flags {
        let mut left = x;
        while let Some(&(l, r)) = placed.iter().find(|&&(l, r)| left < r + gap && left + w + gap > l) {
            debug_assert!(r >= l);
            left = r + gap;
        }
        placed.push((left, left + w));
    }
    placed.into_iter().map(|(l, _)| l).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_on_the_same_bar_sit_side_by_side() {
        // two flags at x 100, one at 300 and one at 120 (covered by the first two)
        let lefts = stack_flags(&[(100.0, 50.0), (100.0, 40.0), (300.0, 30.0), (120.0, 20.0)], 2.0);
        assert_eq!(lefts, [100.0, 152.0, 300.0, 194.0]);
        // flags that don't touch stay where they are
        assert_eq!(stack_flags(&[(0.0, 10.0), (20.0, 10.0)], 2.0), [0.0, 20.0]);
    }

    #[test]
    fn the_playlist_is_drawn_past_its_last_marker() {
        let m = |bar| Marker { bar, name: "M".into() };
        assert_eq!(playlist_bars(16 * BAR_TICKS, &[]), 16 + PLAYLIST_TAIL_BARS);
        assert_eq!(playlist_bars(16 * BAR_TICKS, &[m(3)]), 16 + PLAYLIST_TAIL_BARS);
        assert_eq!(playlist_bars(16 * BAR_TICKS, &[m(3), m(100)]), 101 + PLAYLIST_TAIL_BARS);
    }

    #[test]
    fn follow_keeps_the_scroll_while_the_playhead_is_in_view() {
        assert_eq!(follow_scroll(0.0, 800.0, 0.0), 0.0, "the start of the song is in view");
        assert_eq!(follow_scroll(0.0, 800.0, 799.0), 0.0);
        assert_eq!(follow_scroll(400.0, 800.0, 400.0), 400.0, "the left edge itself is in view");
        assert_eq!(follow_scroll(400.0, 800.0, 1000.0), 400.0);
    }

    #[test]
    fn follow_turns_a_page_at_the_right_edge() {
        // at the edge: the playhead lands 5 % of the width in from the left
        assert_eq!(follow_scroll(0.0, 800.0, 800.0), 760.0);
        assert_eq!(follow_scroll(760.0, 800.0, 1559.0), 760.0, "the next page holds until its own edge");
        assert_eq!(follow_scroll(760.0, 800.0, 1560.0), 1520.0);
        // far past the end of the view (a jump forward): straight to the playhead, not one page
        assert_eq!(follow_scroll(0.0, 800.0, 10_000.0), 9_960.0);
    }

    #[test]
    fn follow_goes_back_when_the_playhead_is_left_of_the_view() {
        // the loop wrapped to the start: back to 0, never negative
        assert_eq!(follow_scroll(1520.0, 800.0, 0.0), 0.0);
        assert_eq!(follow_scroll(1520.0, 800.0, 20.0), 0.0);
        assert_eq!(follow_scroll(1520.0, 800.0, 1000.0), 960.0);
    }

    #[test]
    fn follow_ignores_bad_input() {
        assert_eq!(follow_scroll(300.0, 0.0, 5000.0), 300.0, "a view with no width keeps its scroll");
        assert_eq!(follow_scroll(300.0, -5.0, 5000.0), 300.0);
        assert_eq!(follow_scroll(300.0, 800.0, f32::NAN), 300.0);
        assert_eq!(follow_scroll(300.0, f32::INFINITY, 5000.0), 300.0);
        assert_eq!(follow_scroll(f32::NAN, 800.0, 100.0), 0.0);
        assert_eq!(follow_scroll(-50.0, 800.0, 100.0), 0.0, "a negative scroll is read as 0");
    }

    #[test]
    fn follow_view_pages_only_while_active_and_stops_at_the_content_end() {
        let mut v = FollowView::default();
        assert_eq!(v.target(true, 5000.0), None, "nothing to page from before the first frame");
        assert!(!v.observe(true, None, 0.0, 800.0, 2000.0));
        assert_eq!(v.target(false, 900.0), None, "not following: the view is left alone");
        assert_eq!(v.target(true, 400.0), None, "in view: no request");
        assert_eq!(v.target(true, 900.0), Some(860.0));
        // the last page stops at content end - view width, so the scroll area never clamps it
        assert_eq!(v.target(true, 1900.0), Some(1200.0));
    }

    #[test]
    fn follow_view_tells_a_hand_scroll_from_its_own_page_turn() {
        let mut v = FollowView::default();
        assert!(!v.observe(true, None, 0.0, 800.0, 2000.0));
        assert!(!v.observe(true, Some(860.0), 860.0, 800.0, 2000.0), "the page it asked for");
        assert!(!v.observe(true, None, 860.0, 800.0, 2000.0), "left alone");
        assert!(v.observe(true, None, 700.0, 800.0, 2000.0), "moved without being asked");
        assert!(v.observe(true, Some(1200.0), 1000.0, 800.0, 2000.0), "a hand scroll on a page-turn frame");
        // a resize or zoom changes the sizes; the clamp it causes is not a hand scroll
        assert!(!v.observe(true, None, 500.0, 900.0, 2000.0));
        assert!(!v.observe(true, None, 300.0, 900.0, 1500.0));
        // scrolling while not following is never reported
        assert!(!v.observe(false, None, 0.0, 900.0, 1500.0));
    }

    #[test]
    fn resized_len_never_panics_near_the_song_end() {
        // a note starting 3 ticks before the song's end: the snap minimum (12) is above the room left
        let start = MAX_TICKS - 3;
        assert_eq!(resized_len(3, 50, start, 12), 12);
        assert_eq!(resized_len(3, -50, start, 12), 12);
        // away from the end, the note grows and shrinks but not below the minimum or past the end
        assert_eq!(resized_len(96, 48, 0, 12), 144);
        assert_eq!(resized_len(96, -200, 0, 12), 12);
        assert_eq!(resized_len(96, 1_000_000_000, MAX_TICKS - 100, 12), 100);
    }

    fn n(key: u8, start: u32, len: u32) -> Note {
        Note { key, start, len, vel: 0.8, muted: false }
    }

    #[test]
    fn history_records_one_step_per_settle_and_undoes_and_redoes() {
        let mut p = Project::empty();
        let mut h = History::new(&p);
        assert!(!h.settle(&p), "no change, no step");
        p.tempo = 120.0;
        p.tempo = 121.0; // several frames of one drag
        assert!(h.settle(&p));
        p.name = "Beat".into();
        assert!(h.settle(&p));
        let back = h.undo(&p).unwrap();
        assert_eq!(back.name, "Untitled");
        assert_eq!(back.tempo, 121.0);
        let back2 = h.undo(&back).unwrap();
        assert_eq!(back2.tempo, DEFAULT_TEMPO);
        assert!(h.undo(&back2).is_none());
        let fwd = h.redo(&back2).unwrap();
        assert_eq!(fwd.tempo, 121.0);
        let fwd2 = h.redo(&fwd).unwrap();
        assert_eq!(fwd2.name, "Beat");
        assert!(h.redo(&fwd2).is_none());
    }

    #[test]
    fn transport_settings_are_not_undo_steps_and_undo_keeps_them() {
        let mut p = Project::empty();
        let mut h = History::new(&p);
        p.name = "Beat".into();
        assert!(h.settle(&p));
        p.metronome = true; // the MET button and the count-in button are not edits
        assert!(!h.settle(&p), "a transport change alone is no step");
        p.count_in_bars = 2;
        assert!(!h.settle(&p));
        assert!(h.can_undo());
        let back = h.undo(&p).unwrap();
        assert_eq!(back.name, "Untitled");
        assert_eq!((back.metronome, back.count_in_bars), (true, 2), "undo keeps the transport as it is now");
        let fwd = h.redo(&back).unwrap();
        assert_eq!((fwd.name.as_str(), fwd.transport()), ("Beat", (true, 2)));
    }

    #[test]
    fn history_undoes_an_unsettled_change_and_new_edits_end_redo() {
        let mut p = Project::empty();
        let mut h = History::new(&p);
        p.tempo = 90.0; // not settled yet
        let back = h.undo(&p).unwrap();
        assert_eq!(back.tempo, DEFAULT_TEMPO);
        let mut q = back.clone();
        q.swing = 0.3; // a new edit after undo
        assert!(h.redo(&q).is_none());
        assert!(!h.can_redo());
        assert!(h.can_undo());
    }

    #[test]
    fn history_drops_the_oldest_step_past_its_limit_and_reset_clears() {
        let mut p = Project::empty();
        let mut h = History::new(&p);
        for i in 0..History::DEFAULT_LIMIT + 5 {
            p.tempo = 60.0 + i as f32;
            h.settle(&p);
        }
        let mut steps = 0;
        let mut cur = p.clone();
        while let Some(prev) = h.undo(&cur) {
            cur = prev;
            steps += 1;
        }
        assert_eq!(steps, History::DEFAULT_LIMIT);
        assert_eq!(cur.tempo, 64.0);
        h.reset(&Project::demo());
        assert!(!h.can_undo() && !h.can_redo());
    }

    #[test]
    fn snap_grids() {
        assert_eq!(Snap::Step.ticks(), 24);
        assert_eq!(Snap::StepTriplet.ticks(), 16);
        assert_eq!(Snap::Bar.ticks(), BAR_TICKS);
        assert_eq!(Snap::Off.ticks(), 1);
        assert_eq!(Snap::Beat.floor(191.0), 96);
        assert_eq!(Snap::Beat.round(150.0), 192);
        assert_eq!(Snap::Step.floor(-5.0), 0);
        assert_eq!(Snap::Off.round(37.4), 37);
    }

    #[test]
    fn selection_keeps_sorted_unique_indexes() {
        let mut s = Selection::from(vec![3, 1, 3, 0]);
        assert_eq!(s.indexes(), &[0, 1, 3]);
        s.toggle(1);
        s.toggle(2);
        assert_eq!(s.indexes(), &[0, 2, 3]);
        s.clamp(3);
        assert_eq!(s.indexes(), &[0, 2]);
        assert!(s.contains(2) && !s.contains(3));
    }

    #[test]
    fn copy_paste_and_remove_notes() {
        let mut notes = vec![n(60, 96, 24), n(64, 120, 24), n(67, 400, 24)];
        let sel = Selection::from(vec![0, 1]);
        let clip = copy_selected(&notes, &sel);
        assert_eq!(clip, vec![n(60, 0, 24), n(64, 24, 24)]);
        let pasted = paste_at(&mut notes, &clip, 768);
        assert_eq!(pasted.indexes(), &[3, 4]);
        assert_eq!(notes[3], n(60, 768, 24));
        assert_eq!(notes[4], n(64, 792, 24));
        assert_eq!(remove_selected(&mut notes, &Selection::from(vec![0, 2])), 2);
        assert_eq!(notes, vec![n(64, 120, 24), n(60, 768, 24), n(64, 792, 24)]);
    }

    #[test]
    fn duplicate_places_copies_after_the_selection_on_the_grid() {
        let mut notes = vec![n(60, 0, 24), n(62, 48, 30)];
        let dup = duplicate_selected(&mut notes, &Selection::all(2), Snap::Beat);
        // span 0..78 rounds up to one beat (96)
        assert_eq!(dup.indexes(), &[2, 3]);
        assert_eq!(notes[2].start, 96);
        assert_eq!(notes[3].start, 144);
        assert!(duplicate_selected(&mut notes, &Selection::default(), Snap::Beat).is_empty());
    }

    #[test]
    fn nudge_and_transpose_keep_the_selection_shape_at_the_edges() {
        let mut notes = vec![n(120, 24, 24), n(125, 48, 24), n(10, 0, 24)];
        let sel = Selection::from(vec![0, 1]);
        nudge_selected(&mut notes, &sel, -100);
        assert_eq!((notes[0].start, notes[1].start), (0, 24));
        assert_eq!(notes[2].start, 0, "unselected note untouched");
        assert_eq!(transpose_selected(&mut notes, &sel, 12, 0, 127), 2);
        assert_eq!((notes[0].key, notes[1].key), (122, 127));
        assert_eq!(transpose_selected(&mut notes, &Selection::default(), 5, 0, 127), 0);
        // a smaller visible range: the selection stops at its top
        let mut v = vec![n(100, 0, 24), n(105, 0, 24)];
        assert_eq!(transpose_selected(&mut v, &Selection::all(2), 12, 24, 107), 2);
        assert_eq!(v[1].key, 107);
    }

    #[test]
    fn bounded_shift_never_inverts_and_keeps_groups_together() {
        // a group wider than the range: no panic, and it is not pushed further out
        assert_eq!(bounded_shift(5, 24, 112, 24, 107), 0);
        assert_eq!(bounded_shift(-5, 24, 112, 24, 107), 0);
        assert_eq!(bounded_shift(3, 1, 25, 0, 23), 0);
        assert_eq!(bounded_shift(-3, 1, 25, 0, 23), -1);
        // a group already outside may move back in
        assert_eq!(bounded_shift(-10, 110, 112, 24, 107), -10);
        assert_eq!(bounded_shift(4, 10, 20, 0, 22), 2);
    }

    #[test]
    fn nudge_and_duplicate_stay_inside_the_song() {
        let end = MAX_TICKS;
        let mut notes = vec![n(60, end - 2 * BAR_TICKS, 24), n(62, end - BAR_TICKS, 24)];
        nudge_selected(&mut notes, &Selection::all(2), BAR_TICKS as i64 * 5);
        assert_eq!(notes[1].start + notes[1].len, end, "stops at the end");
        assert_eq!(notes[1].start - notes[0].start, BAR_TICKS, "spacing kept");
        assert!(duplicate_selected(&mut notes, &Selection::all(2), Snap::Bar).is_empty());
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn rectangle_selection_picks_overlapping_notes_and_clips() {
        let notes = vec![n(60, 0, 24), n(62, 48, 24), n(72, 48, 24)];
        assert_eq!(notes_in_rect(&notes, 20, 50, 58, 64).indexes(), &[0, 1]);
        let clips = vec![
            Clip { track: 0, pattern: 0, start: 0, len: BAR_TICKS, offset: 0, muted: false },
            Clip { track: 2, pattern: 0, start: BAR_TICKS, len: BAR_TICKS, offset: 0, muted: false },
            Clip { track: 5, pattern: 0, start: 0, len: BAR_TICKS, offset: 0, muted: false },
        ];
        assert_eq!(clips_in_rect(&clips, 0, BAR_TICKS + 1, 0, 3).indexes(), &[0, 1]);
        let mut cl = clips.clone();
        let dup = duplicate_selected(&mut cl, &Selection::from(vec![1]), Snap::Bar);
        assert_eq!(cl[dup.indexes()[0]].start, BAR_TICKS * 2);
        assert_eq!(cl[3].track, 2);
    }

    #[test]
    fn slice_chop_legato_flip_arp_strum_and_scales() {
        // Slice notes
        let mut notes = vec![n(60, 0, 96)];
        assert_eq!(slice_notes(&mut notes, 48, None), 1);
        assert_eq!(notes.len(), 2);
        assert_eq!((notes[0].len, notes[1].start, notes[1].len), (48, 48, 48));

        // Chop notes
        let mut notes = vec![n(60, 0, 96)];
        chop_notes(&mut notes, &Selection::default(), 24);
        assert_eq!(notes.len(), 4);
        assert_eq!(notes[3].start, 72);

        // Legato
        let mut notes = vec![n(60, 0, 24), n(64, 96, 24)];
        legato_notes(&mut notes, &Selection::default());
        assert_eq!(notes[0].len, 96);

        // Flip horizontal & vertical
        let mut notes = vec![n(60, 0, 24), n(72, 72, 24)];
        flip_horizontal(&mut notes, &Selection::default());
        assert_eq!((notes[0].start, notes[1].start), (72, 0));
        flip_vertical(&mut notes, &Selection::default(), 24, 107);
        assert_eq!((notes[0].key, notes[1].key), (72, 60));

        // Arpeggiate & Strum
        let mut chord = vec![n(60, 0, 72), n(64, 0, 72), n(67, 0, 72)];
        strum_notes(&mut chord, &Selection::default(), 6);
        assert_eq!((chord[0].start, chord[1].start, chord[2].start), (0, 6, 12));

        let mut chord2 = vec![n(60, 0, 72), n(64, 0, 72), n(67, 0, 72)];
        arpeggiate_notes(&mut chord2, &Selection::default(), 24);
        assert_eq!(chord2.len(), 3);
        assert_eq!((chord2[0].key, chord2[1].key, chord2[2].key), (60, 64, 67));
        assert_eq!((chord2[0].start, chord2[1].start, chord2[2].start), (0, 24, 48));

        // Scales
        assert!(Scale::Minor.contains(9, 69)); // A in A minor
        assert!(!Scale::Minor.contains(9, 70)); // A# not in A minor
        assert!(Scale::Minor.contains(9, Scale::Minor.snap_key(9, 70, 24, 107)));
    }

    #[test]
    fn slice_clips_preserves_pattern_offset() {
        let pats = vec![Pattern::new(0, 1)];
        let mut clips = vec![Clip { track: 0, pattern: 0, start: 0, len: BAR_TICKS, offset: 0, muted: false }];
        assert_eq!(slice_clips(&mut clips, &pats, BAR_TICKS / 2, Some((0, 0))), 1);
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].len, clips[1].start, clips[1].len, clips[1].offset), (BAR_TICKS / 2, BAR_TICKS / 2, BAR_TICKS / 2, BAR_TICKS / 2));
    }

    /// Three channels of 8 steps; channel `c` has velocity `c + 1` on steps 0..=c.
    fn rack() -> Vec<ChannelPattern> {
        (0..3)
            .map(|c| {
                let mut steps = vec![0.0; 8];
                for s in steps.iter_mut().take(c + 1) {
                    *s = (c + 1) as f32 * 0.1;
                }
                let mut d = ChannelPattern { steps, ..Default::default() };
                d.resize_steps(8);
                d
            })
            .collect()
    }

    #[test]
    fn step_rect_is_inclusive_orders_corners_and_clips_to_the_pattern() {
        let r = StepRect::between((2, 5), (0, 3));
        assert_eq!(r, StepRect { ch0: 0, ch1: 2, s0: 3, s1: 5 });
        assert_eq!(r.origin(), (0, 3));
        assert!(r.contains(2, 5) && r.contains(0, 3) && !r.contains(0, 6) && !r.contains(3, 4));
        assert_eq!(r.clipped(2, 8), Some(StepRect { ch0: 0, ch1: 1, s0: 3, s1: 5 }));
        assert_eq!(r.clipped(3, 4), Some(StepRect { ch0: 0, ch1: 2, s0: 3, s1: 3 }));
        assert_eq!(r.clipped(0, 8), None);
        assert_eq!(StepRect::between((0, 9), (0, 9)).clipped(3, 8), None);
        assert_eq!(StepRect::all(3, 8), Some(StepRect { ch0: 0, ch1: 2, s0: 0, s1: 7 }));
        assert_eq!(StepRect::all(0, 8), None);
    }

    #[test]
    fn copy_takes_the_rectangle_including_off_steps() {
        let data = rack();
        let clip = copy_steps(&data, StepRect { ch0: 0, ch1: 1, s0: 1, s1: 2 }, 8);
        assert_eq!(clip.rows, vec![vec![0.0, 0.0], vec![0.2, 0.0]]);
        assert_eq!(clip.size(), (2, 2));
        assert!(!clip.is_empty());
        // a rectangle past the end copies only the cells inside
        let edge = copy_steps(&data, StepRect { ch0: 2, ch1: 9, s0: 6, s1: 9 }, 8);
        assert_eq!(edge.size(), (1, 2));
        assert!(copy_steps(&data, StepRect { ch0: 3, ch1: 4, s0: 0, s1: 1 }, 8).is_empty());
    }

    #[test]
    fn paste_lands_at_the_origin_and_drops_what_falls_outside() {
        let mut data = rack();
        let clip = copy_steps(&data, StepRect { ch0: 0, ch1: 2, s0: 0, s1: 1 }, 8);
        // a copy of 3 channels x 2 steps pasted at (1, 6): channels 1..=2 and steps 6..=7 fit
        let written = paste_steps(&mut data, &clip, (1, 6), 8);
        assert_eq!(written, Some(StepRect { ch0: 1, ch1: 2, s0: 6, s1: 7 }));
        assert_eq!(data[1].steps[6], clip.rows[0][0]);
        assert_eq!(data[2].steps[7], clip.rows[1][1]);
        assert_eq!(data[0].steps[6], 0.0, "row above the origin untouched");
        assert_eq!(data[1].steps[5], 0.0, "step before the origin untouched");
        // a paste that starts beyond the last channel or step writes nothing
        assert_eq!(paste_steps(&mut data, &clip, (3, 0), 8), None);
        assert_eq!(paste_steps(&mut data, &clip, (0, 8), 8), None);
        assert_eq!(paste_steps(&mut data, &StepClip::default(), (0, 0), 8), None);
    }

    #[test]
    fn paste_overwrites_with_off_steps_and_round_trips_a_copy() {
        let mut data = rack();
        let clip = copy_steps(&data, StepRect { ch0: 0, ch1: 0, s0: 0, s1: 3 }, 8);
        assert_eq!(clip.rows, vec![vec![0.1, 0.0, 0.0, 0.0]]);
        // pasting the copy onto its own cell and onto a filled cell clears the off steps
        paste_steps(&mut data, &clip, (2, 0), 8);
        assert_eq!(data[2].steps, vec![0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(copy_steps(&data, StepRect { ch0: 2, ch1: 2, s0: 0, s1: 3 }, 8), clip);
    }

    #[test]
    fn clear_turns_off_only_the_rectangle_inside_the_pattern() {
        let mut data = rack();
        clear_steps(&mut data, StepRect { ch0: 1, ch1: 9, s0: 0, s1: 0 }, 8);
        assert_eq!(data[0].steps[0], 0.1);
        assert_eq!(data[1].steps[0], 0.0);
        assert_eq!(data[2].steps[0], 0.0);
        assert_ne!(data[2].steps[1], 0.0, "a step outside the rectangle is kept");
        clear_steps(&mut data, StepRect { ch0: 0, ch1: 2, s0: 0, s1: 7 }, 8);
        assert!(data.iter().all(|d| d.steps.iter().all(|&v| v == 0.0)));
    }

    #[test]
    fn copy_paste_and_clear_carry_the_per_step_values() {
        let mut data = rack();
        data[0].set(StepParam::Pitch, 0, 5.0);
        data[0].set(StepParam::Shift, 0, 0.5);
        let clip = copy_steps(&data, StepRect { ch0: 0, ch1: 0, s0: 0, s1: 1 }, 8);
        paste_steps(&mut data, &clip, (2, 4), 8);
        assert_eq!(data[2].params(4), StepParams { pitch: 5.0, pan: 0.0, shift: 0.5 });
        assert_eq!(data[2].params(5), StepParams::default());
        // a clip without per-step values pastes neutral ones
        data[1].set(StepParam::Pan, 0, 0.7);
        paste_steps(&mut data, &StepClip { rows: vec![vec![0.3]], ..Default::default() }, (1, 0), 8);
        assert_eq!(data[1].params(0), StepParams::default());
        clear_steps(&mut data, StepRect { ch0: 2, ch1: 2, s0: 4, s1: 4 }, 8);
        assert_eq!(data[2].params(4), StepParams::default());
        assert_eq!(data[0].params(0).pitch, 5.0, "outside the rectangle is kept");
    }

    #[test]
    fn paste_never_grows_a_pattern() {
        // a 16-step copy pasted into an 8-step pattern never grows it
        let mut data = rack();
        let long = StepClip { rows: vec![vec![0.5; 16]], ..Default::default() };
        let written = paste_steps(&mut data, &long, (0, 4), 8);
        assert_eq!(written, Some(StepRect { ch0: 0, ch1: 0, s0: 4, s1: 7 }));
        assert_eq!(data[0].steps.len(), 8);
        assert_eq!(copy_steps(&data, StepRect { ch0: 0, ch1: 0, s0: 4, s1: 7 }, 8).rows, vec![vec![0.5; 4]]);
    }

    fn note(key: u8, start: u32, len: u32, vel: f32) -> Note {
        Note { key, start, len, vel, muted: false }
    }

    #[test]
    fn glue_joins_touching_and_overlapping_notes_per_key() {
        let mut notes = vec![note(72, 0, 24, 0.9), note(72, 24, 24, 0.5), note(72, 40, 40, 0.3), note(72, 200, 24, 0.7), note(60, 24, 24, 0.4)];
        let sel = glue_notes(&mut notes, &Selection::default());
        assert!(sel.is_empty());
        assert_eq!(notes, vec![note(72, 0, 80, 0.9), note(72, 200, 24, 0.7), note(60, 24, 24, 0.4)]);
    }

    #[test]
    fn glue_leaves_untargeted_notes_alone() {
        let mut notes = vec![note(72, 0, 24, 0.9), note(72, 24, 24, 0.5), note(72, 48, 24, 0.5), note(72, 72, 24, 0.5)];
        let sel = glue_notes(&mut notes, &Selection::from(vec![0, 1]));
        assert_eq!(notes, vec![note(72, 0, 48, 0.9), note(72, 48, 24, 0.5), note(72, 72, 24, 0.5)]);
        assert_eq!(sel, Selection::from(vec![0]));
    }

    #[test]
    fn flam_adds_a_quiet_grace_note_before_each_note() {
        let mut notes = vec![note(60, 0, 24, 1.0), note(62, 96, 24, 0.5)];
        let sel = flam_notes(&mut notes, &Selection::from(vec![0, 1]), 6);
        assert_eq!(notes.len(), 3, "the note at tick 0 gets no grace note");
        assert_eq!(notes[1], Note { key: 62, start: 90, len: 6, vel: 0.3, muted: false });
        assert_eq!(notes[2], note(62, 96, 24, 0.5));
        assert_eq!(sel, Selection::from(vec![0, 2]));
    }

    #[test]
    fn flam_with_a_selection_only_touches_the_selected_notes() {
        let mut notes = vec![note(60, 48, 24, 1.0), note(62, 96, 24, 0.5)];
        let sel = flam_notes(&mut notes, &Selection::from(vec![1]), 6);
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[sel.indexes()[0]], note(62, 96, 24, 0.5));
    }

    #[test]
    fn scale_velocity_clamps_at_both_ends() {
        let mut notes = vec![note(60, 0, 24, 0.95), note(62, 0, 24, 0.051), note(64, 0, 24, 0.5)];
        scale_velocity(&mut notes, &Selection::from(vec![0, 1]), 1.1);
        assert_eq!(notes[0].vel, 1.0);
        assert!((notes[1].vel - 0.0561).abs() < 1e-6);
        assert_eq!(notes[2].vel, 0.5);
        scale_velocity(&mut notes, &Selection::default(), 0.01);
        assert!(notes.iter().all(|n| n.vel == 0.05));
    }

    #[test]
    fn selection_tools_pick_the_right_notes() {
        let mut notes = vec![note(60, 0, 24, 1.0), note(62, 24, 24, 1.0), note(60, 48, 24, 1.0)];
        notes[1].muted = true;
        assert_eq!(invert_selection(3, &Selection::from(vec![0])), Selection::from(vec![1, 2]));
        assert_eq!(invert_selection(3, &Selection::default()), Selection::all(3));
        assert_eq!(select_muted(&notes), Selection::from(vec![1]));
        assert_eq!(select_same_keys(&notes, &Selection::from(vec![2])), Selection::from(vec![0, 2]));
        assert!(select_same_keys(&notes, &Selection::default()).is_empty());
    }
}
