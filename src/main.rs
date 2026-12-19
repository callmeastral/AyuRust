#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use ayurust::ui::{AyuApp, launch::Options};

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--prepare-ayu-emoji")) {
        let Some(folder) = std::env::args_os().nth(2) else {
            std::process::exit(2)
        };
        if let Err(err) = ayurust::ui::emoji::install_from(std::path::Path::new(&folder)) {
            eprintln!("{err}");
            std::process::exit(1)
        }
        return;
    }
    let opts = Options::parse(std::env::args().skip(1));
    let native = opts.native();
    let result = eframe::run_native(
        "AyuRust",
        native,
        Box::new(move |cc| Ok(Box::new(AyuApp::new(cc, opts)))),
    );
    if let Err(e) = result {
        eprintln!("AyuRust: {e}");
        rfd::MessageDialog::new()
            .set_title("AyuRust")
            .set_description(format!("Не удалось открыть окно.\n{e}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}
