//! Embeds the app icon in the exe. The icon is drawn by src/icon_art.rs, saved as a
//! multi-size .ico in OUT_DIR, and compiled into the exe's resources.

#[path = "src/icon_art.rs"]
mod icon_art;

use image::ExtendedColorType;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let ico_path = out.join("app.ico");
    let pixels: Vec<(u32, Vec<u8>)> = [16, 24, 32, 48, 64, 256].into_iter().map(|s| (s, icon_art::rgba(s))).collect();
    let frames: Vec<IcoFrame> = pixels
        .iter()
        .map(|(size, rgba)| IcoFrame::as_png(rgba, *size, *size, ExtendedColorType::Rgba8).expect("icon frame"))
        .collect();
    let file = std::fs::File::create(&ico_path).expect("create app.ico");
    IcoEncoder::new(file).encode_images(&frames).expect("write app.ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().expect("OUT_DIR is valid UTF-8"));
    res.set("FileDescription", "My Images");
    res.set("ProductName", "My Images");
    res.compile().expect("embed the icon resource");
}
