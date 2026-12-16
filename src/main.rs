// No console window in release builds; debug builds keep it for log output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
mod decoder;
mod frame;
mod header;
mod icon_art;
mod instance;
mod layouts;
mod library;
mod picture;
mod platform;
mod prompt;
mod settings;
mod sizing;
mod stacking;
mod title;
mod tray;

use std::path::PathBuf;
use winit::event_loop::EventLoop;

/// The folder holding `images\` and the app's own files: next to the exe, or the
/// folder given with `--home <dir>` (handy during development).
fn home_dir() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--home"
            && let Some(dir) = args.next()
        {
            return PathBuf::from(dir);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() {
    let home = home_dir();
    let activation = match instance::claim(&home) {
        instance::Instance::First(activation) => activation,
        instance::Instance::AlreadyRunning => return,
    };

    let event_loop = match EventLoop::<app::UserEvent>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Could not start: {e}");
            return;
        }
    };
    let proxy = event_loop.create_proxy();
    activation.watch(move || {
        let _ = proxy.send_event(app::UserEvent::Activate);
    });
    let mut app = app::App::new(home, event_loop.create_proxy());
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("Event loop ended with an error: {e}");
    }
}
