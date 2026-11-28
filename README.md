# MyImages (Rust)

Always-on-top picture-frame slideshow for Windows, replacing the C# `MyImagesExt` 1.1.2.
See [docs/design.md](docs/design.md) for the agreed behavior and roadmap.

## Use

Put `my-images.exe` in a folder with an `images\` folder next to it, and run it. Settings
(`settings.toml`) are written next to the exe.

| Action | Effect |
|---|---|
| Left click on image | Next image |
| Right click on image | Previous image |
| Middle click on image | Pause / resume (title dims to gray while paused) |
| Double-click title | Close this window |
| Hold Ctrl | Outline and × appear: drag to move, drag an edge to resize (the new size becomes the window's size limit), click × to close |
| Ctrl+N | New window next to this one |

The tray icon's menu has New window, Save "<current layout>", Save layout as…, Layouts
(load, rename, load at startup, delete), Interval, Bring all windows to front, and Quit. Layouts are saved as
`layouts\<name>.toml` next to the exe. The last window closing quits the app.

## Build

```
cargo build --release
cargo test
```

For development, `--home <dir>` uses another folder in place of the exe's folder:
`cargo run -- --home D:\some\folder` (expects `D:\some\folder\images\`).

## Ports

None. This is a desktop app with no network services.

## Status

Milestones 1 (1.1.2 parity with fixes) and 2 (tray and layouts) are in place.
