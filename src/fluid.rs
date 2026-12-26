//! The few calls of libfluidsynth we need.

use std::ffi::{CStr, CString, c_char, c_double, c_float, c_int, c_void};
use std::path::Path;

use crate::store::SynthSettings;

#[repr(C)]
struct Settings {
    _opaque: [u8; 0],
}

#[repr(C)]
struct Synth {
    _opaque: [u8; 0],
}

#[repr(C)]
struct SoundFont {
    _opaque: [u8; 0],
}

#[repr(C)]
struct SoundFontPreset {
    _opaque: [u8; 0],
}

/// One instrument of a soundfont.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub bank: u16,
    pub number: u8,
    pub name: String,
}

unsafe extern "C" {
    fn new_fluid_settings() -> *mut Settings;
    fn delete_fluid_settings(settings: *mut Settings);
    fn fluid_settings_setnum(s: *mut Settings, name: *const c_char, value: c_double) -> c_int;
    fn new_fluid_synth(settings: *mut Settings) -> *mut Synth;
    fn delete_fluid_synth(synth: *mut Synth);
    fn fluid_synth_sfload(synth: *mut Synth, path: *const c_char, reset: c_int) -> c_int;
    fn fluid_synth_sfunload(synth: *mut Synth, id: c_int, reset: c_int) -> c_int;
    fn fluid_synth_noteon(synth: *mut Synth, channel: c_int, key: c_int, velocity: c_int) -> c_int;
    fn fluid_synth_noteoff(synth: *mut Synth, channel: c_int, key: c_int) -> c_int;
    fn fluid_synth_cc(synth: *mut Synth, channel: c_int, control: c_int, value: c_int) -> c_int;
    fn fluid_synth_pitch_bend(synth: *mut Synth, channel: c_int, value: c_int) -> c_int;
    fn fluid_synth_set_gain(synth: *mut Synth, gain: c_float);
    fn fluid_synth_all_sounds_off(synth: *mut Synth, channel: c_int) -> c_int;
    fn fluid_synth_set_polyphony(synth: *mut Synth, voices: c_int) -> c_int;
    fn fluid_synth_reverb_on(synth: *mut Synth, group: c_int, on: c_int) -> c_int;
    fn fluid_synth_set_reverb_group_roomsize(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_set_reverb_group_damp(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_set_reverb_group_width(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_set_reverb_group_level(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_chorus_on(synth: *mut Synth, group: c_int, on: c_int) -> c_int;
    fn fluid_synth_set_chorus_group_nr(s: *mut Synth, group: c_int, voices: c_int) -> c_int;
    fn fluid_synth_set_chorus_group_level(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_set_chorus_group_speed(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_set_chorus_group_depth(s: *mut Synth, group: c_int, v: c_double) -> c_int;
    fn fluid_synth_get_sfont_by_id(synth: *mut Synth, id: c_int) -> *mut SoundFont;
    fn fluid_sfont_iteration_start(font: *mut SoundFont);
    fn fluid_sfont_iteration_next(font: *mut SoundFont) -> *mut SoundFontPreset;
    fn fluid_preset_get_name(preset: *mut SoundFontPreset) -> *const c_char;
    fn fluid_preset_get_banknum(preset: *mut SoundFontPreset) -> c_int;
    fn fluid_preset_get_num(preset: *mut SoundFontPreset) -> c_int;
    fn fluid_synth_program_select(
        synth: *mut Synth,
        channel: c_int,
        font: c_int,
        bank: c_int,
        preset: c_int,
    ) -> c_int;
    fn fluid_synth_write_float(
        synth: *mut Synth,
        frames: c_int,
        left: *mut c_void,
        left_offset: c_int,
        left_step: c_int,
        right: *mut c_void,
        right_offset: c_int,
        right_step: c_int,
    ) -> c_int;
}

pub struct Fluid {
    settings: *mut Settings,
    synth: *mut Synth,
}

// SAFETY: FluidSynth locks its own API calls ("synth.threadsafe-api" defaults to on).
unsafe impl Send for Fluid {}
unsafe impl Sync for Fluid {}

impl Fluid {
    pub fn new(sample_rate: u32) -> Option<Self> {
        // SAFETY: the pointers are checked and only freed in Drop.
        unsafe {
            let settings = new_fluid_settings();
            if settings.is_null() {
                return None;
            }
            fluid_settings_setnum(settings, c"synth.sample-rate".as_ptr(), sample_rate.into());
            let synth = new_fluid_synth(settings);
            if synth.is_null() {
                delete_fluid_settings(settings);
                return None;
            }
            Some(Self { settings, synth })
        }
    }

    /// Loads a .sf2 or .sf3 file and returns its id.
    pub fn load(&self, path: &Path) -> Option<i32> {
        let path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        // SAFETY: valid synth and NUL-terminated path.
        let id = unsafe { fluid_synth_sfload(self.synth, path.as_ptr(), 1) };
        (id >= 0).then_some(id)
    }

    pub fn unload(&self, id: i32) {
        // SAFETY: valid synth; unknown ids are rejected by the library.
        unsafe {
            fluid_synth_all_sounds_off(self.synth, -1);
            fluid_synth_sfunload(self.synth, id, 1);
        }
    }

    /// The instruments in a loaded soundfont, by bank and number. The caller
    /// must not unload it meanwhile.
    pub fn presets(&self, id: i32) -> Vec<Preset> {
        let mut presets = Vec::new();
        // SAFETY: the pointers come from the library and are used while the
        // soundfont stays loaded; names are NUL-terminated.
        unsafe {
            let font = fluid_synth_get_sfont_by_id(self.synth, id);
            if font.is_null() {
                return presets;
            }
            fluid_sfont_iteration_start(font);
            loop {
                let preset = fluid_sfont_iteration_next(font);
                if preset.is_null() {
                    break;
                }
                presets.push(Preset {
                    bank: fluid_preset_get_banknum(preset) as u16,
                    number: fluid_preset_get_num(preset) as u8,
                    name: CStr::from_ptr(fluid_preset_get_name(preset))
                        .to_string_lossy()
                        .trim()
                        .to_owned(),
                });
            }
        }
        presets.sort_by_key(|p| (p.bank, p.number));
        presets
    }

    /// Chooses the instrument the piano plays.
    pub fn select(&self, id: i32, bank: u16, number: u8) {
        // SAFETY: valid synth; unknown presets are rejected by the library.
        unsafe {
            fluid_synth_program_select(self.synth, 0, id, bank.into(), number.into());
        }
    }

    pub fn apply(&self, settings: &SynthSettings) {
        const ALL: c_int = -1;
        let s = self.synth;
        // SAFETY: valid synth; out-of-range values are rejected by the library.
        unsafe {
            fluid_synth_set_polyphony(s, settings.polyphony.into());
            fluid_synth_reverb_on(s, ALL, settings.reverb.into());
            fluid_synth_set_reverb_group_roomsize(s, ALL, settings.reverb_room);
            fluid_synth_set_reverb_group_damp(s, ALL, settings.reverb_damping);
            fluid_synth_set_reverb_group_width(s, ALL, settings.reverb_width);
            fluid_synth_set_reverb_group_level(s, ALL, settings.reverb_level);
            fluid_synth_chorus_on(s, ALL, settings.chorus.into());
            fluid_synth_set_chorus_group_nr(s, ALL, settings.chorus_voices.into());
            fluid_synth_set_chorus_group_level(s, ALL, settings.chorus_level);
            fluid_synth_set_chorus_group_speed(s, ALL, settings.chorus_speed);
            fluid_synth_set_chorus_group_depth(s, ALL, settings.chorus_depth);
        }
    }

    pub fn set_gain(&self, gain: f32) {
        // SAFETY: valid synth.
        unsafe { fluid_synth_set_gain(self.synth, gain) }
    }

    /// Sounds a raw MIDI message from the piano, always on the first channel.
    pub fn play(&self, message: &[u8]) {
        let &[status, a, b] = message else { return };
        let (a, b) = (c_int::from(a), c_int::from(b));
        // SAFETY: valid synth; the library range-checks its arguments.
        unsafe {
            match status & 0xf0 {
                0x90 if b > 0 => fluid_synth_noteon(self.synth, 0, a, b),
                0x90 | 0x80 => fluid_synth_noteoff(self.synth, 0, a),
                0xb0 => fluid_synth_cc(self.synth, 0, a, b), // pedals
                0xe0 => fluid_synth_pitch_bend(self.synth, 0, a | (b << 7)),
                _ => 0,
            };
        }
    }

    /// Fills the first two channels of an interleaved buffer.
    pub fn render(&self, buffer: &mut [f32], channels: usize) {
        let frames = (buffer.len() / channels) as c_int;
        let out = buffer.as_mut_ptr().cast::<c_void>();
        let right = c_int::from(channels > 1);
        // SAFETY: `frames` steps of `channels` from offset 0 or 1 stay inside the buffer.
        unsafe {
            fluid_synth_write_float(
                self.synth,
                frames,
                out,
                0,
                channels as c_int,
                out,
                right,
                channels as c_int,
            );
        }
    }
}

impl Drop for Fluid {
    fn drop(&mut self) {
        // SAFETY: created in new() and dropped once.
        unsafe {
            delete_fluid_synth(self.synth);
            delete_fluid_settings(self.settings);
        }
    }
}
