//! Drives the real app without a window, sound card or piano. Needs the score
//! library and a GPU (or llvmpipe). Set SCREENSHOTS to a folder to keep images.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sightreader::app::{App, Paths};
use sightreader::midi::NoteEvent;

fn shoot(harness: &mut Harness<'_, App>, name: &str) {
    if let Some(folder) = std::env::var_os("SCREENSHOTS") {
        let image = harness.render().expect("render");
        image
            .save(PathBuf::from(folder).join(format!("{name}.png")))
            .expect("save");
    }
}

fn wait_for(harness: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(harness.state()) {
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
    }
    harness.run_steps(3);
}

fn play(harness: &mut Harness<'_, App>, pitch: u8, on: bool) {
    let piano = harness.state().piano();
    piano
        .send(NoteEvent {
            on,
            pitch,
            at: Instant::now(),
        })
        .unwrap();
}

#[test]
fn both_modes_play_through() {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data");
    if !data.join("library/index.json").exists() {
        eprintln!("skipped: no score library");
        return;
    }
    let state = std::env::temp_dir().join(format!("sightreader-test-{}", std::process::id()));
    let paths = Paths {
        data,
        state: state.clone(),
    };
    let mut harness = Harness::builder()
        .with_size([1280.0, 860.0])
        .wgpu()
        .build_eframe(|cc| App::new(&cc.egui_ctx, paths, false));
    harness.run_steps(3);
    shoot(&mut harness, "library");

    // The settings window opens, takes a soundfont and closes again.
    harness.get_by_label("Sound: unavailable").click();
    harness.run_steps(3);
    shoot(&mut harness, "sound-off");
    if harness.state().has_soundfonts() {
        harness.get_by_role(Role::ComboBox).click();
        harness.run_steps(3);
        harness.get_by_label("Upright Piano KW").click();
        harness.run_steps(3);
        shoot(&mut harness, "sound");
        harness.get_by_label("Performance").click();
        harness.run_steps(20);
        shoot(&mut harness, "sound-performance");
        harness.get_by_label("Reverb details").click();
        harness.run_steps(20);
        shoot(&mut harness, "sound-reverb");
        harness.get_by_label("Reset to defaults").click();
        harness.run_steps(3);
    }
    harness.get_by_label("Done").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Reset to defaults").is_none());

    harness
        .get_by_role_and_label(Role::Button, "Surprise me")
        .click();
    wait_for(&mut harness, "engraving", |app| {
        app.player().is_some_and(|p| p.ready())
    });
    shoot(&mut harness, "tempo-idle");

    // Wait mode: give the cursor what it asks for, with one wrong note.
    harness.get_by_label("Wait for me").click();
    harness.run_steps(3);
    play(&mut harness, 22, true);
    for n in 0.. {
        let wanted = harness.state().player().unwrap().wanted();
        if wanted.is_empty() {
            break;
        }
        for &pitch in &wanted {
            play(&mut harness, pitch, true);
        }
        for &pitch in &wanted {
            play(&mut harness, pitch, false);
        }
        harness.run_steps(2);
        if n == 5 {
            shoot(&mut harness, "wait");
        }
    }
    harness.run_steps(3);
    assert!(
        harness
            .state()
            .player()
            .unwrap()
            .result()
            .is_some_and(|r| r.ends_with("clean"))
    );
    shoot(&mut harness, "wait-done");

    // Tempo mode, as fast as allowed, without playing anything after the start.
    harness.get_by_label("In tempo").click();
    harness.run_steps(3);
    play(&mut harness, 21, true);
    harness.run_steps(3);
    shoot(&mut harness, "count-in");
    wait_for(&mut harness, "the end", |app| {
        app.player().unwrap().result().is_some()
    });
    assert_eq!(harness.state().player().unwrap().result(), Some("0%"));
    shoot(&mut harness, "tempo-done");

    let _ = std::fs::remove_dir_all(state);
}
