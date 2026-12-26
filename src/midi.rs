//! Listens to every MIDI input, including ones plugged in later.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use midir::{MidiInput, MidiInputConnection};

#[derive(Clone, Copy, Debug)]
pub struct NoteEvent {
    pub on: bool,
    pub pitch: u8,
    pub at: Instant,
}

/// Names of the connected inputs, kept current by the listener thread.
pub type Inputs = Arc<Mutex<Vec<String>>>;

const CLIENT: &str = "sightreader";

pub fn listen(
    events: Sender<NoteEvent>,
    on_message: impl Fn(&[u8]) + Send + Sync + 'static,
    wake: impl Fn() + Send + Sync + 'static,
) -> Inputs {
    let names = Inputs::default();
    let shared = names.clone();
    let on_message = Arc::new(on_message);
    let wake = Arc::new(wake);
    std::thread::spawn(move || {
        let mut open: HashMap<String, (String, MidiInputConnection<()>)> = HashMap::new();
        loop {
            let Ok(scan) = MidiInput::new(CLIENT) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let ports: Vec<_> = scan
                .ports()
                .into_iter()
                .filter_map(|port| Some((scan.port_name(&port).ok()?, port)))
                .filter(|(name, _)| !name.contains("Midi Through") && !name.starts_with(CLIENT))
                .collect();
            let before = open.len();
            open.retain(|id, _| ports.iter().any(|(_, p)| p.id() == *id));
            let mut changed = open.len() != before;

            for (name, port) in ports {
                if open.contains_key(&port.id()) {
                    continue;
                }
                let Ok(input) = MidiInput::new(CLIENT) else {
                    continue;
                };
                let (events, on_message, wake) = (events.clone(), on_message.clone(), wake.clone());
                let connection = input.connect(
                    &port,
                    CLIENT,
                    move |_, message, ()| {
                        let at = Instant::now();
                        on_message(message);
                        let &[status, pitch, velocity] = message else {
                            return;
                        };
                        if matches!(status & 0xf0, 0x80 | 0x90) {
                            let on = status & 0xf0 == 0x90 && velocity > 0;
                            let _ = events.send(NoteEvent { on, pitch, at });
                            wake();
                        }
                    },
                    (),
                );
                if let Ok(connection) = connection {
                    // ALSA names read "Device:Port 24:0"; the device is enough.
                    let short = name.split(':').next().unwrap_or(&name).to_owned();
                    open.insert(port.id(), (short, connection));
                    changed = true;
                }
            }
            if changed {
                *shared.lock().unwrap_or_else(|e| e.into_inner()) =
                    open.values().map(|(name, _)| name.clone()).collect();
                wake();
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    names
}
