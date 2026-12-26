//! The FluidSynth settings window.

use eframe::egui::{self, Align, CollapsingHeader, ComboBox, Grid, Layout, ScrollArea, Slider, Ui};

use crate::fluid::Preset;
use crate::store::{Settings, SynthSettings};
use crate::theme::{self, SPACE, heading, muted};

pub const OFF: &str = "Off, the piano makes its own";

/// What the window knows besides the settings themselves.
pub struct Info<'a> {
    pub soundfonts: Vec<&'a str>,
    /// Instruments of the loaded soundfont.
    pub presets: &'a [Preset],
    /// Frames per second, or `None` if there is no sound card.
    pub rate: Option<u32>,
    pub message: &'a str,
}

#[derive(Default)]
pub struct Response {
    pub add_soundfont: bool,
    pub close: bool,
}

/// Edits `settings` in place; the caller applies whatever changed.
pub fn show(ctx: &egui::Context, settings: &mut Settings, info: &Info) -> Response {
    let mut response = Response::default();
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(20);
    let window = egui::Modal::new(egui::Id::unique("sound")).frame(frame);
    let modal = window.show(ctx, |ui| {
        ui.set_width(460.0);
        ui.spacing_mut().slider_width = 220.0;
        ui.label(heading("Sound", 20.0));
        if info.rate.is_none() {
            ui.colored_label(theme::MISS, "No sound card is open.");
        }
        let height = (ctx.content_rect().height() - 180.0).max(200.0);
        // The minimum stops the window keeping its first, smaller height.
        let scroll = ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height);
        scroll.show(ui, |ui| {
            synth_controls(ui, settings, info, &mut response);
        });
        ui.add_space(SPACE);
        ui.horizontal(|ui| {
            if ui.button("Reset to defaults").clicked() {
                settings.volume = Settings::default().volume;
                settings.synth = SynthSettings::default();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::primary("Done")).clicked() {
                    response.close = true;
                }
            });
        });
    });
    response.close |= modal.should_close();
    response
}

fn grid(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui)) {
    Grid::new(id)
        .num_columns(2)
        .min_col_width(110.0)
        .spacing([SPACE * 2.0, SPACE])
        .show(ui, rows);
}

fn row(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui)) {
    ui.label(muted(label));
    control(ui);
    ui.end_row();
}

fn slider(ui: &mut Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>) {
    row(ui, label, |ui| {
        ui.add(Slider::new(value, range).fixed_decimals(2));
    });
}

fn synth_controls(ui: &mut Ui, settings: &mut Settings, info: &Info, response: &mut Response) {
    grid(ui, "font", |ui| {
        row(ui, "Soundfont", |ui| {
            let current = settings.soundfont.clone();
            ComboBox::from_id_salt("soundfont")
                .selected_text(current.as_deref().unwrap_or(OFF))
                .width(300.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut settings.soundfont, None, OFF);
                    for &name in &info.soundfonts {
                        ui.selectable_value(&mut settings.soundfont, Some(name.to_owned()), name);
                    }
                });
            // An instrument number means nothing in another soundfont.
            if settings.soundfont != current {
                settings.synth.preset = None;
            }
        });
        row(ui, "", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Add soundfont…").clicked() {
                    response.add_soundfont = true;
                }
                ui.label(muted(info.message));
            });
        });
    });
    if settings.soundfont.is_none() {
        ui.label(muted(
            "Choose a soundfont to have FluidSynth play your keys.",
        ));
        return;
    }

    let synth = &mut settings.synth;
    grid(ui, "voice", |ui| {
        row(ui, "Instrument", |ui| {
            let chosen = info
                .presets
                .iter()
                .find(|p| Some((p.bank, p.number)) == synth.preset)
                .or_else(|| info.presets.first());
            ui.add_enabled_ui(!info.presets.is_empty(), |ui| {
                ComboBox::from_id_salt("instrument")
                    .selected_text(chosen.map_or("None loaded", |p| &p.name))
                    .width(300.0)
                    .show_ui(ui, |ui| {
                        for p in info.presets {
                            let value = Some((p.bank, p.number));
                            ui.selectable_value(&mut synth.preset, value, &p.name);
                        }
                    });
            });
        });
        row(ui, "Volume", |ui| {
            ui.add(Slider::new(&mut settings.volume, 0.0..=1.5).fixed_decimals(2));
        });
    });

    ui.add_space(SPACE);
    ui.checkbox(&mut synth.reverb, "Reverb");
    if synth.reverb {
        CollapsingHeader::new("Reverb details").show(ui, |ui| {
            grid(ui, "reverb", |ui| {
                slider(ui, "Room size", &mut synth.reverb_room, 0.0..=1.0);
                slider(ui, "Damping", &mut synth.reverb_damping, 0.0..=1.0);
                // The library allows up to 100, which is far past useful.
                slider(ui, "Width", &mut synth.reverb_width, 0.0..=10.0);
                slider(ui, "Level", &mut synth.reverb_level, 0.0..=1.0);
            });
        });
    }
    ui.checkbox(&mut synth.chorus, "Chorus");
    if synth.chorus {
        CollapsingHeader::new("Chorus details").show(ui, |ui| {
            grid(ui, "chorus", |ui| {
                row(ui, "Voices", |ui| {
                    ui.add(Slider::new(&mut synth.chorus_voices, 0..=99));
                });
                slider(ui, "Level", &mut synth.chorus_level, 0.0..=10.0);
                slider(ui, "Speed (Hz)", &mut synth.chorus_speed, 0.1..=5.0);
                slider(ui, "Depth (ms)", &mut synth.chorus_depth, 0.0..=40.0);
            });
        });
    }

    ui.add_space(SPACE);
    CollapsingHeader::new("Performance").show(ui, |ui| {
        grid(ui, "performance", |ui| {
            row(ui, "Audio buffer", |ui| {
                let label = |frames: u32| match info.rate {
                    Some(rate) => {
                        let ms = f64::from(frames) * 1000.0 / f64::from(rate);
                        format!("{frames} samples, {ms:.1} ms")
                    }
                    None => format!("{frames} samples"),
                };
                ComboBox::from_id_salt("buffer")
                    .selected_text(label(synth.buffer))
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        for frames in [64, 128, 256, 512, 1024, 2048] {
                            ui.selectable_value(&mut synth.buffer, frames, label(frames));
                        }
                    });
            });
            row(ui, "", |ui| {
                ui.label(muted(
                    "Lower it for less delay, raise it if the sound crackles.",
                ));
            });
            row(ui, "Polyphony", |ui| {
                ui.add(Slider::new(&mut synth.polyphony, 16..=1024).logarithmic(true));
            });
        });
    });
}
