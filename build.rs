//! Embeds the app icon in the exe and stamps the build time. The icon is drawn by
//! src/icon_art.rs, saved as a multi-size .ico in OUT_DIR, and compiled into the exe's
//! resources. The build time is passed to the code as `MY_IMAGES_BUILT_UNIX`.

#[path = "src/icon_art.rs"]
mod icon_art;

use image::ExtendedColorType;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    // Rerun on any source change too, so the stamped build time stays current.
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock after 1970");
    println!("cargo:rustc-env=MY_IMAGES_BUILT_UNIX={}", now.as_secs());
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
