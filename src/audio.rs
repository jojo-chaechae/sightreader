//! One output stream carrying the synth and the metronome.

use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, StreamConfig};

use crate::fluid::Fluid;

enum Command {
    /// Clicks with the moment each should be heard, in order.
    Schedule(Vec<(Instant, bool)>),
    Stop,
}

pub struct Audio {
    pub synth: Arc<Fluid>,
    commands: Sender<Command>,
    loaded: Arc<Mutex<Option<i32>>>,
    _stream: cpal::Stream,
}

impl Audio {
    pub fn open() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no audio output")?;
        let default = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = default.sample_rate();
        let synth = Arc::new(Fluid::new(rate).ok_or("FluidSynth failed to start")?);

        // A short buffer keeps keypress-to-sound latency low, if the device allows it.
        let mut error = String::new();
        for buffer_size in [BufferSize::Fixed(256), BufferSize::Default] {
            let config = StreamConfig {
                channels: 2,
                sample_rate: rate,
                buffer_size,
            };
            let (commands, inbox) = channel();
            let synth_out = synth.clone();
            let mut clicks: Vec<(Instant, bool)> = Vec::new();
            // Frames played of the current click, and its pitch.
            let mut voice: Option<(u32, f32)> = None;
            let stream = device.build_output_stream(
                config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    for command in inbox.try_iter() {
                        match command {
                            Command::Schedule(new) => clicks = new,
                            Command::Stop => (clicks, voice) = (Vec::new(), None),
                        }
                    }
                    out.fill(0.0);
                    synth_out.render(out, 2);

                    let time = info.timestamp();
                    let lead = time.playback.duration_since(time.callback);
                    let start = Instant::now() + lead;
                    for (i, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                        let at =
                            start + std::time::Duration::from_secs_f64(i as f64 / f64::from(rate));
                        if clicks.first().is_some_and(|c| c.0 <= at) {
                            let accent = clicks.remove(0).1;
                            voice = Some((0, if accent { 1600.0 } else { 1000.0 }));
                        }
                        let Some((n, pitch)) = &mut voice else {
                            continue;
                        };
                        let t = *n as f32 / rate as f32;
                        let sample =
                            0.35 * (std::f32::consts::TAU * *pitch * t).sin() * (-t / 0.008).exp();
                        frame[0] += sample;
                        frame[1] += sample;
                        *n += 1;
                        if t > 0.05 {
                            voice = None;
                        }
                    }
                },
                |e| eprintln!("audio: {e}"),
                None,
            );
            match stream.and_then(|s| s.play().map(|()| s)) {
                Ok(stream) => {
                    return Ok(Self {
                        synth,
                        commands,
                        loaded: Arc::default(),
                        _stream: stream,
                    });
                }
                Err(e) => error = e.to_string(),
            }
        }
        Err(error)
    }

    pub fn schedule(&self, clicks: Vec<(Instant, bool)>) {
        let _ = self.commands.send(Command::Schedule(clicks));
    }

    pub fn stop_clicks(&self) {
        let _ = self.commands.send(Command::Stop);
    }

    /// Switches soundfont in the background; `None` turns the piano sound off.
    /// `done` receives whether it worked.
    pub fn use_soundfont(&self, path: Option<&Path>, done: impl FnOnce(bool) + Send + 'static) {
        let synth = self.synth.clone();
        let loaded = self.loaded.clone();
        let path = path.map(Path::to_owned);
        std::thread::spawn(move || {
            let mut current = loaded.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(id) = current.take() {
                synth.unload(id);
            }
            *current = path.as_deref().and_then(|p| synth.load(p));
            done(path.is_none() || current.is_some());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silent, but needs a real sound card: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn opens_the_sound_card_and_loads_a_soundfont() {
        let audio = Audio::open().expect("audio");
        audio.synth.set_gain(0.0);
        let font =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("data/soundfonts/YDP Grand Piano.sf2");
        let (done, result) = channel();
        audio.use_soundfont(Some(&font), move |ok| done.send(ok).unwrap());
        assert!(
            result
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
        );
        audio.schedule(vec![]);
        audio.synth.play(&[0x90, 60, 100]);
        std::thread::sleep(std::time::Duration::from_millis(500));
        audio.synth.play(&[0x80, 60, 0]);
    }
}
