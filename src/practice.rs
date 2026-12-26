//! Practice logic, free of UI and audio. `q` is a position in quarter notes.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct Step {
    pub q: f64,
    /// MIDI pitches that have to be struck here.
    pub pitches: Vec<u8>,
    /// Pitches that may be struck without counting as a mistake (grace notes).
    pub optional: Vec<u8>,
    /// Engraved note ids to highlight.
    pub ids: Vec<String>,
}

/// Repeated passes come back from Verovio with a "-rendN" suffix.
pub fn base_id(id: &str) -> &str {
    id.split_once("-rend").map_or(id, |(base, _)| base)
}

/// `timemap` holds (position, ids of the notes starting there), in order.
pub fn build_steps(
    timemap: &[(f64, Vec<String>)],
    pitches: &HashMap<String, u8>,
    tie_ends: &HashSet<String>,
    grace_notes: &HashSet<String>,
) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut grace: Option<(f64, Vec<u8>)> = None;
    for (q, on) in timemap {
        let pitch = |id: &String| pitches.get(id).copied();
        let graced: Vec<u8> = on
            .iter()
            .filter(|id| grace_notes.contains(base_id(id)))
            .filter_map(pitch)
            .collect();
        if !graced.is_empty() {
            grace.get_or_insert((*q, Vec::new())).1.extend(graced);
        }
        let struck: Vec<&String> = on
            .iter()
            .filter(|id| !grace_notes.contains(base_id(id)) && !tie_ends.contains(base_id(id)))
            .collect();
        let mut wanted = Vec::new();
        for p in struck.iter().filter_map(|id| pitch(id)) {
            if !wanted.contains(&p) {
                wanted.push(p);
            }
        }
        if wanted.is_empty() {
            continue;
        }
        let (grace_q, optional) = grace.take().unzip();
        steps.push(Step {
            // Grace notes delay their main note in the timemap; the player should not.
            q: grace_q.unwrap_or(*q),
            pitches: wanted,
            optional: optional.unwrap_or_default(),
            ids: struck.iter().map(|id| base_id(id).to_owned()).collect(),
        });
    }
    steps
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub q: f64,
    pub accent: bool,
}

/// Count-in (negative q) followed by a click on every beat of the piece.
/// Also returns the length of the count-in.
pub fn click_track(
    bar_starts: &[f64],
    end_q: f64,
    beats: u32,
    beat_type: u32,
) -> (f64, Vec<Click>) {
    let bar_q = f64::from(beats) * 4.0 / f64::from(beat_type);
    let compound = beat_type >= 8 && beats > 3 && beats.is_multiple_of(3);
    let beat_q = if compound {
        1.5
    } else {
        4.0 / f64::from(beat_type)
    };
    let first = bar_starts.first().copied().unwrap_or(0.0);
    let first_length = bar_starts.get(1).copied().unwrap_or(end_q) - first;
    let pickup = first_length < bar_q - 0.001;
    let mut clicks = Vec::new();

    let start = if pickup {
        first_length - 2.0 * bar_q
    } else {
        -bar_q
    };
    let mut i = 0;
    while start + f64::from(i) * beat_q < -0.001 {
        let into = f64::from(i) * beat_q;
        clicks.push(Click {
            q: start + into,
            accent: (into % bar_q).abs() < 0.001,
        });
        i += 1;
    }

    for (index, &bar) in bar_starts.iter().enumerate() {
        let end = bar_starts.get(index + 1).copied().unwrap_or(end_q);
        if index == 0 && pickup {
            let mut q = end - beat_q;
            while q >= bar - 0.001 {
                clicks.push(Click { q, accent: false });
                q -= beat_q;
            }
        } else {
            let mut q = bar;
            while q < end - 0.001 {
                clicks.push(Click {
                    q,
                    accent: q == bar,
                });
                q += beat_q;
            }
        }
    }
    clicks.sort_by(|a, b| a.q.total_cmp(&b.q));
    (-start, clicks)
}

#[derive(Debug, PartialEq)]
pub enum Press {
    Advance,
    Partial,
    Wrong,
    Ignored,
}

/// The cursor moves only once the right notes are down together.
pub struct WaitSession {
    pub steps: Vec<Step>,
    pub index: usize,
    pub wrong: usize,
    fresh: HashSet<u8>,
    missed: HashSet<usize>,
}

impl WaitSession {
    pub fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            index: 0,
            wrong: 0,
            fresh: HashSet::new(),
            missed: HashSet::new(),
        }
    }

    pub fn done(&self) -> bool {
        self.index >= self.steps.len()
    }

    /// Share of steps reached without a wrong note first.
    pub fn accuracy(&self) -> f64 {
        if self.steps.is_empty() {
            return 0.0;
        }
        1.0 - self.missed.len() as f64 / self.steps.len() as f64
    }

    pub fn stumbled(&self, index: usize) -> bool {
        self.missed.contains(&index)
    }

    pub fn press(&mut self, pitch: u8) -> Press {
        let Some(step) = self.steps.get(self.index) else {
            return Press::Ignored;
        };
        if !step.pitches.contains(&pitch) {
            if step.optional.contains(&pitch) {
                return Press::Ignored;
            }
            self.wrong += 1;
            self.missed.insert(self.index);
            return Press::Wrong;
        }
        self.fresh.insert(pitch);
        if !step.pitches.iter().all(|p| self.fresh.contains(p)) {
            return Press::Partial;
        }
        self.fresh.clear();
        self.index += 1;
        Press::Advance
    }

    pub fn release(&mut self, pitch: u8) {
        self.fresh.remove(&pitch);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoResult {
    pub expected: usize,
    pub hit: usize,
    pub extra: usize,
    pub accuracy: f64,
    /// Positive means late.
    pub offset_ms: i64,
}

/// The beat never stops; each note has to land near its moment.
pub struct TempoSession {
    pub steps: Vec<Step>,
    pub seconds_per_q: f64,
    /// How far off, in seconds, a note may be and still count.
    pub window: f64,
    hits: Vec<HashSet<u8>>,
    offsets: Vec<f64>,
    extra: usize,
}

impl TempoSession {
    pub fn new(steps: Vec<Step>, seconds_per_q: f64) -> Self {
        Self {
            window: (0.35 * seconds_per_q).clamp(0.15, 0.3),
            hits: vec![HashSet::new(); steps.len()],
            offsets: Vec::new(),
            extra: 0,
            steps,
            seconds_per_q,
        }
    }

    pub fn time_of(&self, index: usize) -> f64 {
        self.steps[index].q * self.seconds_per_q
    }

    /// `seconds` is measured from the first beat of the piece.
    pub fn press(&mut self, pitch: u8, seconds: f64) {
        let mut best = None;
        let mut distance = self.window;
        for (i, step) in self.steps.iter().enumerate() {
            let off = (seconds - self.time_of(i)).abs();
            if off <= distance && step.pitches.contains(&pitch) && !self.hits[i].contains(&pitch) {
                best = Some(i);
                distance = off;
            }
        }
        if let Some(i) = best {
            self.hits[i].insert(pitch);
            self.offsets.push(seconds - self.time_of(i));
            return;
        }
        let graced = self.steps.iter().enumerate().any(|(i, s)| {
            s.optional.contains(&pitch) && (seconds - self.time_of(i)).abs() <= self.window
        });
        // Noodling during the count-in is free.
        if !graced && seconds > -self.window {
            self.extra += 1;
        }
    }

    pub fn complete(&self, index: usize) -> bool {
        self.hits[index].len() == self.steps[index].pitches.len()
    }

    pub fn end(&self) -> f64 {
        match self.steps.len() {
            0 => 0.0,
            n => self.time_of(n - 1) + self.window,
        }
    }

    pub fn result(&self) -> TempoResult {
        let expected = self.steps.iter().map(|s| s.pitches.len()).sum();
        let hit = self.offsets.len();
        let mean = if hit == 0 {
            0.0
        } else {
            self.offsets.iter().sum::<f64>() / hit as f64
        };
        let total = expected + self.extra;
        TempoResult {
            expected,
            hit,
            extra: self.extra,
            accuracy: if total == 0 {
                0.0
            } else {
                hit as f64 / total as f64
            },
            offset_ms: (mean * 1000.0).round() as i64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(q: f64, pitches: &[u8]) -> Step {
        Step {
            q,
            pitches: pitches.to_vec(),
            ..Step::default()
        }
    }

    #[test]
    fn steps_drop_tie_ends_and_handle_repeats_and_grace_notes() {
        let ids = |s: &str| vec![s.to_owned()];
        let timemap = [
            (0.0, ids("a")),
            (1.0, ids("b")),
            (2.0, ids("g")),
            (2.5, ids("c")),
            (3.0, ids("a-rend2")),
        ];
        let pitches = [("a", 60), ("b", 62), ("g", 65), ("c", 64), ("a-rend2", 60)]
            .map(|(id, p)| (id.to_owned(), p))
            .into();
        let steps = build_steps(
            &timemap,
            &pitches,
            &HashSet::from(["b".to_owned()]),
            &HashSet::from(["g".to_owned()]),
        );
        let got: Vec<_> = steps
            .iter()
            .map(|s| (s.q, s.pitches.clone(), s.ids.clone()))
            .collect();
        assert_eq!(
            got,
            [
                (0.0, vec![60], ids("a")),
                (2.0, vec![64], ids("c")),
                (3.0, vec![60], ids("a"))
            ]
        );
        assert_eq!(steps[1].optional, [65]);
    }

    #[test]
    fn counts_in_one_bar() {
        let (count_in, clicks) = click_track(&[0.0, 3.0], 6.0, 3, 4);
        assert_eq!(count_in, 3.0);
        let qs: Vec<f64> = clicks.iter().map(|c| c.q).collect();
        assert_eq!(qs, [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        let accents: Vec<f64> = clicks.iter().filter(|c| c.accent).map(|c| c.q).collect();
        assert_eq!(accents, [-3.0, 0.0, 3.0]);
    }

    #[test]
    fn lines_a_pickup_up_with_the_end_of_a_counted_bar() {
        let (count_in, clicks) = click_track(&[0.0, 1.0], 5.0, 4, 4);
        assert_eq!(count_in, 7.0);
        let accents: Vec<f64> = clicks.iter().filter(|c| c.accent).map(|c| c.q).collect();
        assert_eq!(accents, [-7.0, -3.0, 1.0]);
    }

    #[test]
    fn beats_compound_time_in_dotted_quarters() {
        let qs: Vec<f64> = click_track(&[0.0], 3.0, 6, 8)
            .1
            .iter()
            .map(|c| c.q)
            .collect();
        assert_eq!(qs, [-3.0, -1.5, 0.0, 1.5]);
    }

    #[test]
    fn waiting_needs_every_note_of_a_chord_held_together() {
        let mut session = WaitSession::new(vec![step(0.0, &[60, 64]), step(1.0, &[62])]);
        assert_eq!(session.press(60), Press::Partial);
        session.release(60);
        assert_eq!(session.press(64), Press::Partial);
        assert_eq!(session.press(61), Press::Wrong);
        assert_eq!(session.press(60), Press::Advance);
        assert_eq!(session.press(62), Press::Advance);
        assert!(session.done());
        assert_eq!(session.accuracy(), 0.5);
    }

    #[test]
    fn tempo_scores_hits_misses_extras_and_timing() {
        let steps = vec![step(0.0, &[60]), step(1.0, &[62]), step(2.0, &[64])];
        let mut session = TempoSession::new(steps, 1.0);
        session.press(48, -2.0);
        session.press(60, 0.1);
        session.press(61, 1.0);
        session.press(64, 2.1);
        assert_eq!(
            session.result(),
            TempoResult {
                expected: 3,
                hit: 2,
                extra: 1,
                accuracy: 0.5,
                offset_ms: 100
            }
        );
    }

    #[test]
    fn tempo_matches_a_repeated_pitch_to_the_nearest_step() {
        let mut session = TempoSession::new(vec![step(0.0, &[60]), step(0.25, &[60])], 1.0);
        session.press(60, 0.24);
        assert_eq!((session.complete(0), session.complete(1)), (false, true));
    }
}
