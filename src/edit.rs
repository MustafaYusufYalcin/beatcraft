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
    pub fn settle(&mut self, now: &Project) -> bool {
        if *now == self.base {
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
        let prev = self.undo.pop()?;
        let cur = std::mem::replace(&mut self.base, prev.clone());
        self.redo.push(cur);
        Some(prev)
    }

    pub fn redo(&mut self, now: &Project) -> Option<Project> {
        if self.settle(now) {
            // a new edit since the last undo ends the redo chain
            return None;
        }
        let next = self.redo.pop()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn n(key: u8, start: u32, len: u32) -> Note {
        Note { key, start, len, vel: 0.8 }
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
            Clip { track: 0, pattern: 0, start: 0, len: BAR_TICKS },
            Clip { track: 2, pattern: 0, start: BAR_TICKS, len: BAR_TICKS },
            Clip { track: 5, pattern: 0, start: 0, len: BAR_TICKS },
        ];
        assert_eq!(clips_in_rect(&clips, 0, BAR_TICKS + 1, 0, 3).indexes(), &[0, 1]);
        let mut cl = clips.clone();
        let dup = duplicate_selected(&mut cl, &Selection::from(vec![1]), Snap::Bar);
        assert_eq!(cl[dup.indexes()[0]].start, BAR_TICKS * 2);
        assert_eq!(cl[3].track, 2);
    }
}
