//! Practice history and preferences, saved as one JSON file.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::library::Filters;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Record {
    pub plays: u32,
    /// Best accuracy, 0 to 1. Absent until a run is finished.
    pub best: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Tempo,
    Wait,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub bpm: u32,
    pub metronome: bool,
    pub zoom: f32,
    /// File name of the chosen soundfont; `None` leaves the sound to the piano.
    pub soundfont: Option<String>,
    pub volume: f32,
    pub synth: SynthSettings,
}

/// What the FluidSynth settings window changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthSettings {
    /// Bank and number; `None` is the soundfont's first instrument.
    pub preset: Option<(u16, u8)>,
    pub reverb: bool,
    pub reverb_room: f64,
    pub reverb_damping: f64,
    pub reverb_width: f64,
    pub reverb_level: f64,
    pub chorus: bool,
    pub chorus_voices: u8,
    pub chorus_level: f64,
    pub chorus_speed: f64,
    pub chorus_depth: f64,
    pub polyphony: u16,
    /// Audio buffer in frames; smaller reacts faster but may crackle.
    pub buffer: u32,
}

/// FluidSynth's own defaults.
impl Default for SynthSettings {
    fn default() -> Self {
        Self {
            preset: None,
            reverb: true,
            reverb_room: 0.5,
            reverb_damping: 0.2,
            reverb_width: 0.8,
            reverb_level: 0.7,
            chorus: true,
            chorus_voices: 3,
            chorus_level: 0.6,
            chorus_speed: 0.2,
            chorus_depth: 4.25,
            polyphony: 256,
            buffer: 256,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Tempo,
            bpm: 60,
            metronome: true,
            zoom: 1.2,

            soundfont: None,
            volume: 0.5,
            synth: SynthSettings::default(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub history: HashMap<String, Record>,
    pub filters: Filters,
    pub settings: Settings,
}

pub struct Store {
    pub state: State,
    path: PathBuf,
}

impl Store {
    pub fn open(path: PathBuf) -> Self {
        let state = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                // Keep the unreadable file rather than overwriting it.
                eprintln!("{}: {e}", path.display());
                let _ = std::fs::rename(&path, path.with_extension("broken.json"));
                State::default()
            }),
            Err(_) => State::default(),
        };
        Self { state, path }
    }

    pub fn save(&self) {
        let write = || -> std::io::Result<()> {
            if let Some(folder) = self.path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let partial = self.path.with_extension("tmp");
            std::fs::write(&partial, serde_json::to_vec(&self.state)?)?;
            std::fs::rename(partial, &self.path)
        };
        if let Err(e) = write() {
            eprintln!("could not save {}: {e}", self.path.display());
        }
    }

    /// A piece stops being sight-reading once you have started playing it.
    pub fn mark_started(&mut self, id: &str) {
        self.state.history.entry(id.to_owned()).or_default().plays += 1;
        self.save();
    }

    pub fn mark_finished(&mut self, id: &str, accuracy: f64) {
        let record = self.state.history.entry(id.to_owned()).or_default();
        record.plays = record.plays.max(1);
        record.best = Some(record.best.map_or(accuracy, |b| b.max(accuracy)));
        self.save();
    }
}
