//! Wires the screens to the piano, the sound card and the disk.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use eframe::egui::{self, Align, Key, Layout, Modifiers};

use crate::audio::Audio;
use crate::engrave::Engraver;
use crate::fluid::Preset;
use crate::library::{Piece, filter, load};
use crate::library_view::LibraryView;
use crate::midi::{Inputs, NoteEvent, listen};
use crate::player::{Action, Player};
use crate::sound_settings;
use crate::store::Store;
use crate::theme::{self, SPACE, heading, muted};

pub struct Paths {
    /// Holds library/ and soundfonts/.
    pub data: PathBuf,
    /// History, preferences and added soundfonts.
    pub state: PathBuf,
}

/// Results of work done off the UI thread.
enum Background {
    /// The instruments of the soundfont, if loading it worked.
    SoundLoaded(Option<Vec<Preset>>),
    SoundfontAdded(Result<String, String>),
}

pub struct App {
    paths: Paths,
    store: Store,
    pieces: Result<Vec<Piece>, String>,
    library: LibraryView,
    player: Option<Player>,
    engraver: Engraver,
    audio: Result<Audio, String>,
    notes: Receiver<NoteEvent>,
    notes_in: Sender<NoteEvent>,
    inputs: Inputs,
    background: Receiver<Background>,
    background_in: Sender<Background>,
    soundfonts: Vec<(String, PathBuf)>,
    sound_message: String,
    presets: Vec<Preset>,
    sound_open: bool,
    /// Settings changed but not yet written.
    unsaved: bool,
}

impl App {
    /// With `hardware` off no sound card or MIDI port is touched, for tests.
    pub fn new(ctx: &egui::Context, paths: Paths, hardware: bool) -> Self {
        theme::install(ctx);
        let (notes_in, notes) = channel();
        let (background_in, background) = channel();
        let store = Store::open(paths.state.join("state.json"));
        let audio = if hardware {
            Audio::open(store.state.settings.synth.buffer)
        } else {
            Err("sound is off".into())
        };

        let inputs = if hardware {
            let synth = audio.as_ref().ok().map(|a| a.synth.clone());
            let ctx = ctx.clone();
            listen(
                notes_in.clone(),
                move |message| {
                    if let Some(synth) = &synth {
                        synth.play(message);
                    }
                },
                move || ctx.request_repaint(),
            )
        } else {
            Inputs::default()
        };

        let wake = ctx.clone();
        let mut app = Self {
            store,
            pieces: load(&paths.data),
            library: LibraryView::default(),
            player: None,
            engraver: Engraver::start(move || wake.request_repaint()),
            audio,
            notes,
            notes_in,
            inputs,
            background,
            background_in,
            soundfonts: Vec::new(),
            sound_message: String::new(),
            presets: Vec::new(),
            sound_open: false,
            unsaved: false,
            paths,
        };
        app.find_soundfonts();
        app.apply_soundfont(ctx);
        app
    }

    /// Lets tests play the piano.
    #[allow(dead_code)]
    pub fn piano(&self) -> Sender<NoteEvent> {
        self.notes_in.clone()
    }

    #[allow(dead_code)]
    pub fn player(&self) -> Option<&Player> {
        self.player.as_ref()
    }

    #[allow(dead_code)]
    pub fn has_soundfonts(&self) -> bool {
        !self.soundfonts.is_empty()
    }

    pub fn open(&mut self, index: usize) {
        if let Ok(pieces) = &self.pieces
            && let Some(piece) = pieces.get(index)
        {
            self.stop_sounds();
            self.player = Some(Player::new(piece.clone()));
        }
    }

    fn stop_sounds(&self) {
        if let Ok(audio) = &self.audio {
            audio.stop_clicks();
        }
    }

    fn act(&mut self, action: Action) {
        self.stop_sounds();
        match action {
            Action::Library => self.player = None,
            Action::Next => {
                let (Ok(pieces), Some(player)) = (&self.pieces, &self.player) else {
                    return;
                };
                // Starting a piece drops it from an "unplayed" list, so find the
                // successor in the full order and skip what has been played.
                let history = &self.store.state.history;
                let mut filters = self.store.state.filters.clone();
                let unplayed = std::mem::replace(&mut filters.unplayed, false);
                let order = filter(pieces, &filters, history, 0);
                let at = order.iter().position(|&i| pieces[i].id == player.piece.id);
                let after = at.map_or(0, |at| at + 1);
                let next = (0..order.len())
                    .map(|n| order[(after + n) % order.len()])
                    .find(|&i| {
                        pieces[i].id != player.piece.id
                            && (!unplayed || !history.contains_key(&pieces[i].id))
                    });
                match next {
                    Some(index) => self.open(index),
                    None => self.player = None,
                }
            }
        }
    }

    fn find_soundfonts(&mut self) {
        let folders = [
            self.paths.data.join("soundfonts"),
            self.paths.state.join("soundfonts"),
        ];
        self.soundfonts = folders
            .iter()
            .filter_map(|f| std::fs::read_dir(f).ok())
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|e| e == "sf2" || e == "sf3"))
            .map(|p| {
                (
                    p.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    p,
                )
            })
            .collect();
        self.soundfonts.sort();
    }

    fn apply_soundfont(&mut self, ctx: &egui::Context) {
        self.presets.clear();
        let Ok(audio) = &self.audio else { return };
        let settings = &self.store.state.settings;
        audio.synth.set_gain(settings.volume);
        audio.synth.apply(&settings.synth);
        let chosen = self
            .soundfonts
            .iter()
            .find(|(n, _)| Some(n) == settings.soundfont.as_ref());
        self.sound_message = if chosen.is_some() {
            "Loading…".into()
        } else {
            String::new()
        };
        let (done, ctx) = (self.background_in.clone(), ctx.clone());
        audio.use_soundfont(
            chosen.map(|(_, p)| p.as_path()),
            settings.synth.preset,
            move |presets| {
                let _ = done.send(Background::SoundLoaded(presets));
                ctx.request_repaint();
            },
        );
    }

    fn sound_window(&mut self, ctx: &egui::Context) {
        let before = self.store.state.settings.clone();
        let mut settings = before.clone();
        let info = sound_settings::Info {
            soundfonts: self.soundfonts.iter().map(|(n, _)| n.as_str()).collect(),
            presets: &self.presets,
            rate: self.audio.as_ref().ok().map(Audio::rate),
            message: &self.sound_message,
        };
        let response = sound_settings::show(ctx, &mut settings, &info);
        let synth_changed = settings.synth != before.synth;
        let changed = synth_changed
            || settings.volume != before.volume
            || settings.soundfont != before.soundfont;
        self.store.state.settings = settings;
        self.unsaved |= changed;

        if self.store.state.settings.soundfont != before.soundfont {
            self.apply_soundfont(ctx);
        } else if changed && let Ok(audio) = &mut self.audio {
            let now = &self.store.state.settings;
            audio.synth.set_gain(now.volume);
            audio.synth.apply(&now.synth);
            if let Some(preset) = now.synth.preset.filter(|p| Some(*p) != before.synth.preset) {
                audio.select_preset(preset.0, preset.1);
            } else if now.synth.preset.is_none()
                && before.synth.preset.is_some()
                && let Some(first) = self.presets.first()
            {
                audio.select_preset(first.bank, first.number);
            }
            if now.synth.buffer != before.synth.buffer
                && let Err(e) = audio.set_buffer(now.synth.buffer)
            {
                self.sound_message = e;
            }
        }
        if response.add_soundfont {
            self.add_soundfont(ctx);
        }
        self.sound_open = !response.close;
        // Not on every step of a dragged slider.
        if self.unsaved && (response.close || !ctx.input(|i| i.pointer.any_down())) {
            self.store.save();
            self.unsaved = false;
        }
    }

    fn add_soundfont(&self, ctx: &egui::Context) {
        let folder = self.paths.state.join("soundfonts");
        let (done, ctx) = (self.background_in.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Some(source) = rfd::FileDialog::new()
                .add_filter("SoundFont", &["sf2", "sf3"])
                .pick_file()
            else {
                return;
            };
            let copy = || -> std::io::Result<String> {
                std::fs::create_dir_all(&folder)?;
                let name = source.file_name().unwrap_or_default();
                std::fs::copy(&source, folder.join(name))?;
                Ok(source
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned())
            };
            let _ = done.send(Background::SoundfontAdded(
                copy().map_err(|e| e.to_string()),
            ));
            ctx.request_repaint();
        });
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // The settings window handles its own keys, Esc included.
        if self.sound_open || ctx.egui_wants_keyboard_input() {
            return;
        }
        let Some(player) = &mut self.player else {
            return;
        };
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Space) {
            player.toggle(&self.store, self.audio.as_ref().ok());
        } else if pressed(Key::Enter) {
            self.act(Action::Next);
        } else if pressed(Key::Escape) {
            self.act(Action::Library);
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let names = self.inputs.lock().map(|n| n.join(", ")).unwrap_or_default();
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            let colour = if names.is_empty() {
                theme::MISS
            } else {
                theme::HIT
            };
            ui.painter().circle_filled(dot.center(), 4.0, colour);
            ui.label(muted(if names.is_empty() {
                "No piano connected".into()
            } else {
                names
            }));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut zoom = self.store.state.settings.zoom;
                if ui.button("+").on_hover_text("Bigger notes").clicked() {
                    zoom += 0.1;
                }
                ui.label(muted(format!("{}%", (zoom * 100.0).round())));
                if ui.button("−").on_hover_text("Smaller notes").clicked() {
                    zoom -= 0.1;
                }
                ui.label(muted("Notes"));
                zoom = zoom.clamp(0.6, 2.0);
                if zoom != self.store.state.settings.zoom {
                    self.store.state.settings.zoom = zoom;
                    self.store.save();
                }
                ui.add_space(SPACE * 3.0);
                self.sound_button(ui);
            });
        });
    }

    fn sound_button(&mut self, ui: &mut egui::Ui) {
        let name = match &self.audio {
            Ok(_) => self
                .store
                .state
                .settings
                .soundfont
                .as_deref()
                .unwrap_or("off"),
            Err(_) => "unavailable",
        };
        let button = ui.button(format!("Sound: {name}"));
        let hover = match &self.audio {
            Ok(_) => "FluidSynth settings".to_owned(),
            Err(error) => error.clone(),
        };
        if button.on_hover_text(hover).clicked() {
            self.sound_open = true;
            if let Some(player) = &mut self.player {
                player.halt(&self.store, self.audio.as_ref().ok());
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(message) = self.background.try_recv() {
            match message {
                Background::SoundLoaded(presets) => {
                    self.sound_message = match presets {
                        Some(_) => String::new(),
                        None => "Could not load that soundfont".into(),
                    };
                    self.presets = presets.unwrap_or_default();
                }
                Background::SoundfontAdded(Ok(name)) => {
                    self.find_soundfonts();
                    self.store.state.settings.soundfont = Some(name);
                    self.store.state.settings.synth.preset = None;
                    self.store.save();
                    self.apply_soundfont(ctx);
                }
                Background::SoundfontAdded(Err(e)) => {
                    self.sound_message = format!("Not added: {e}")
                }
            }
        }

        while let Ok((request, result)) = self.engraver.results.try_recv() {
            if let Some(player) = &mut self.player {
                player.engraved(ctx, &request, result, &self.store, self.audio.as_ref().ok());
            }
        }

        self.keys(ctx);

        while let Ok(event) = self.notes.try_recv() {
            // Keys still sound while the settings are open, but play nothing.
            let Some(player) = self.player.as_mut().filter(|_| !self.sound_open) else {
                continue;
            };
            if let Some(action) = player.note(event, &mut self.store, self.audio.as_ref().ok()) {
                self.act(action);
            }
        }
        if let Some(player) = &mut self.player {
            player.tick(ctx, &mut self.store);
        }
        // Notice a piano being plugged in even when nothing else is happening.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| self.footer(ui));
        if self.sound_open {
            self.sound_window(ui.ctx());
        }

        if let Some(player) = &mut self.player {
            let action = player.show(
                ui,
                &self.paths.data,
                &self.engraver,
                &mut self.store,
                self.audio.as_ref().ok(),
            );
            if let Some(action) = action {
                self.act(action);
            }
            return;
        }
        let mut picked = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BACKGROUND))
            .show(ui, |ui| match &self.pieces {
                Ok(pieces) => picked = self.library.show(ui, pieces, &mut self.store),
                Err(error) => missing_library(ui, &self.paths.data, error),
            });
        if let Some(index) = picked {
            self.open(index);
        }
    }
}

fn missing_library(ui: &mut egui::Ui, data: &Path, error: &str) {
    ui.add_space(96.0);
    ui.vertical_centered(|ui| {
        ui.label(heading("No score library yet", 20.0));
        ui.label(muted(format!("Looked in {}", data.display())));
        ui.label(muted(error.to_owned()));
        ui.add_space(SPACE);
        ui.label("Build it with scripts/build_library.py, as described in the README.");
    });
}
