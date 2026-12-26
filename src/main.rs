use std::path::PathBuf;

use eframe::egui;
use sightreader::app::{App, Paths};

/// Next to the program when packaged, in the source tree during development.
fn data_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("SIGHTREADER_DATA") {
        return folder.into();
    }
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("share/sightreader")));
    match packaged {
        Some(folder) if folder.join("library").is_dir() => folder,
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data"),
    }
}

fn main() -> eframe::Result {
    let state = dirs::data_dir()
        .unwrap_or_else(|| ".".into())
        .join("sightreader");
    let paths = Paths {
        data: data_folder(),
        state,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("sightreader")
            .with_title("sightreader")
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "sightreader",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, paths, true)))),
    )
}
