# MyImages (Rust) — Design Note

Status: agreed 2026-11-28. Replaces the C# WinForms app `MyImagesExt` 1.1.2.

## Purpose

A small, always-on-top picture-frame slideshow, rebuilt from scratch in Rust. Today
6–10 copies of the C# app run at once, sharing one `images\` folder, each showing a
different image at its own size and position, mostly paused. The rewrite makes that a
single app with many windows, and adds saving and loading of those arrangements
("layouts").

## Reference baseline

No original C# source survives. The behavioral reference is the decompiled 1.1.2
build in `cSharpReference/MyImagesExt-1.1.2-decompiled/` (`MyImages.cs` holds all the
behavior). `cSharpReference/MyImages/` is the build in daily use. The whole
`cSharpReference/` folder is kept locally only, not in the repository. Approach: **match
1.1.2 first, with its quirks fixed, then extend.**

## Image window (one "frame")

Kept from 1.1.2:

- Borderless, always on top (unless Stay on top is turned off in the tray), dark background `rgb(32,32,32)`.
- A title area at the top shows a cleaned-up file name (the rules are under **Title
  cleanup** below, unless the folder has its own title rules). Long names wrap onto
  more lines.
- **Per-folder title rules** (added 2026-12-06, 0.1.7): an image folder with a
  `titles.toml` (`rules = [["_", ", "], ["-", " "], ["DOG", "D.O.G."]]`) uses those rules
  *instead of* the default cleanup. The stem is walked by index; at each position the
  rules are tried in order, the first whose `from` matches there appends its `to` and
  advances past the match (so replacements can differ in length), and if none matches the
  character is appended unchanged. Nothing else is applied: no camel-case splitting or
  whitespace collapsing. Matching is case-sensitive; empty `from`s are ignored. The file is
  read with the folder's image list, so edits apply live through the folder watcher; a
  missing, unreadable or empty file means the default rule.
- Above the file name, the title area shows the window's image folder (e.g. "Space")
  on one line in small type (9 px on a 10 px line, against the title's 13 on 17), so a
  one-line title makes a header of about one and a half lines. A long folder name is cut
  off at the text width. Windows on the default folder show no folder line, and their
  header is as before. (Added 2026-12-03, 0.1.4; default left out in 0.1.5.) In Ctrl
  mode the × sits level with the header's first line.
- Mouse on the image: **left** = next, **right** = previous, **middle** = pause/resume.
- **Closing a window** is deliberate: only the × shown while Ctrl is held closes it.
  (Double-clicking the title used to close it too; removed because it was too easy
  to trigger by accident.)
- **Hold Ctrl** to move and resize the window; the timer is held meanwhile.
- **Ctrl+right-click** opens a menu of the image folders (see Image library), with the
  window's folder checked. Picking another folder switches the window to that folder's
  first image not already on screen.

Fixes and changes:

- **Title color** is always AntiqueWhite, including at startup. Paused dims it to
  Gray; resuming restores AntiqueWhite.
- **Resume restarts** the countdown from the full interval. Manual next/previous also
  restarts it, as in 1.1.2.
- **Ctrl mode** ends only when Ctrl is released. In 1.1.2 releasing any key ended it.
  The window stays borderless; there is no Windows title bar, so the title is shown
  only once. Instead it shows a thin AntiqueWhite outline. Dragging moves the window;
  dragging within 8 px of an edge or corner resizes it, with matching cursors. Clicks
  don't change images in Ctrl mode.
- **Close button:** a small × at the right end of the title area, shown **only in Ctrl
  mode**. It closes only that window.
- **Title wrapping** measures the real wrapped height of the text, breaking at word
  boundaries, using the font's actual line height. 1.1.2 used fixed 22 px steps plus
  floor-based math, which left extra blank lines.
- **Memory:** only the images currently on screen are decoded and held in memory, each
  freed when its window moves on. 1.1.2 kept every image loaded and leaked a copy on
  every move.
- **Background decoding:** images are decoded on a small pool of worker threads (up to
  4), so large photos never stall the windows. A window keeps showing its image until
  the next one is ready. Rapid clicks continue from the image already on its way, and
  only a window's newest request is used. A new window appears once its first image is
  decoded.
- **Font:** Microsoft Sans Serif, regular, 9.75 pt (Segoe UI if it is missing). 1.1.2's
  code asked for Monospac821 BT Bold, but that font isn't installed, so WinForms
  silently showed Microsoft Sans Serif in a simulated bold. The proportional look is
  kept, without the bold.
- **Title cleanup:** 1.1.2 put a space before *any* character that isn't a lowercase
  letter, so `IMG_0650` became "I M G _ 0 6 5 0". The new rules: `_` also becomes a
  space, and spaces go only at lower→Upper boundaries and at the end of an acronym
  (`IMG_0650` → "IMG 0650", `HTMLFile` → "HTML File"). The title is the name before
  the *last* dot (1.1.2 used the first).
- **Photo orientation:** EXIF orientation is applied, so phone photos stand upright.
  1.1.2 ignored it.

### Sizing

- Each window has a **bounding box**: the largest size it may take, set by resizing in
  Ctrl mode. The initial default is 400×400 logical px.
- For each image, the window (title area plus image) takes the largest size that fits
  inside the box while the image area keeps the image's exact aspect ratio. This applies
  to portrait and landscape alike, and images may be scaled up.
- When the window changes shape, its **top-left corner stays put**. Each window
  remembers the top-left the user gave it (by moving or resizing it in Ctrl mode, or
  from its saved placement). An image too big to fit there moves the window only as far
  as needed to stay inside its monitor's work area; the next image that fits goes back
  to the remembered top-left, so the window never drifts. Layouts and settings save the
  remembered top-left. (Changed 2026-12-03, 0.1.3: before, the corner nearest the screen
  edge stayed put, and a window pushed by one image kept the pushed position.)
- Per-monitor display scaling is respected, and a window moving between monitors
  re-renders crisply.

## Image library

- Source: the `images\` folder **next to the exe**. Images live in its subfolders, the
  **image folders**: `images\default\` is the one every window uses unless set otherwise;
  any other subfolder (e.g. `images\Space\`) is a folder a window can be set to use
  instead. An image folder's own subfolders are ignored. Formats: gif, jpg, jpeg, png, bmp,
  tif, tiff, webp.
- Each window has its own image folder, chosen with Ctrl+right-click and saved with its
  placement (`folder = "Space"`; left out for the default folder). Folder names ignore
  case, as Windows does.
- Image files directly in `images\` are ignored. (Images used to lie there; moving them
  into `images\default\` is done by hand. 0.1.2 to 0.1.5 moved them automatically, once;
  removed in 0.1.6 after the move was done.) Saved layouts and settings keep working,
  since a placement without a folder means the default folder.
- A window set to a folder that doesn't exist keeps that folder: it shows "No images
  found in …\images\Space" and picks images up if the folder appears. Its menu lists the
  folder marked "(missing)".
- Order: file name, case-insensitive, with numbers compared as numbers (`img2` comes
  before `img10`).
- **Watched live** (all of `images\`, including new and removed image folders): added
  files join the cycle; renamed or deleted files leave it. A window showing a deleted
  image keeps it until that window moves on.
- An empty or missing folder never crashes the app. Windows show "No images found in
  …" and pick up images as soon as any appear.
- Unreadable files are skipped and logged.

## Multiple windows

- One process, many independent image windows. Each has its own current image,
  bounding box, position, and paused state.
- **Timer:** one global interval, chosen from presets in the tray menu (10 s, 30 s,
  1 min, 5 min; default 30 s). Each running window keeps its own countdown.
- **No duplicates on timer moves:** a timer move skips images showing in any other
  window, paused ones included. (The same file name in two image folders is two images.) If every image is already on screen, it takes the
  plain next image. **Manual navigation ignores duplicates** and goes to the true
  next or previous image.
- **Ctrl+N** (on a focused window) opens a new window near the current one, with the
  same bounding box and image folder, running, on the next image not already shown.
  Tray New window does the same next to the most recently focused window.
- The windows have **no taskbar buttons** and are not in Alt+Tab.
- Closing the **last** window quits the app.
- **One copy per folder:** launching the exe again for the same home folder brings the
  running copy's windows to the front instead of starting a second copy. A copy run
  from a different folder is independent.

## Tray icon

The app's home; left or right click opens the menu:

- New window (next to the most recently focused window)
- Save "Name" updates the current layout (the one last loaded, saved, or opened at
  startup) without asking, and confirms with a quiet balloon. It is shown only when
  there is a current layout.
- Save layout as… (or Save layout… when there is no current layout) opens a small
  window asking for a name. The current layout's name, or "Layout N", is suggested and
  selected. A matching name is flagged as replacing that layout. Ctrl+V or
  Shift+Insert pastes (line breaks become spaces), Ctrl+A selects all, Enter saves,
  Esc cancels.
- Layouts ▸ one submenu per saved layout: Load, Rename… (the name prompt; renaming onto
  another layout's name is refused, and the startup and current layout follow the new
  name), Load at startup (a check mark; the startup layout is also labeled
  "(startup)"), Delete… (asks Yes/No first)
- Interval ▸ the presets, with the current one checked; changing it restarts the
  running windows' countdowns
- Stay on top (a check mark, on by default): app-wide, applies at once to every image
  window and to new ones; saved in `settings.toml`, not in layouts. The layout-name
  prompt always stays on top. With it off, the windows still have no taskbar buttons,
  so Bring all windows to front is the way to get covered windows back.
- Bring all windows to front (also pulls them back inside their monitor); with Stay on
  top off it raises them above other windows without making them stay on top. Their
  stacking order among themselves is kept.
- About My Images (added 2026-12-16, 0.1.8): a message box with the version, the exe's
  build date and time (stamped in UTC by `build.rs`, shown in this PC's local time) and
  the folder this copy runs from (the exe's folder, or `--home`). It runs on its own
  thread so the slideshow keeps going; only one is open at a time. `build.rs` reruns on
  any source change so local builds get a current stamp.
- Quit (remembers the focused window as the last-used one)

Notifications (missing images, unreadable layouts) are tray balloons.

## Layouts, settings, startup

- All of the app's files live **next to the exe**, making it portable alongside
  `images\`.
  - `settings.toml`: interval, stay on top, startup layout name, and the last-used window's
    position, bounding box, image folder, and image.
  - `layouts\<name>.toml`: one file per layout. For each window: image folder (omitted
    for the default), image file name (relative to that folder), position, bounding box,
    paused, and its depth in the stack of the layout's windows (`stack`, 1 = front;
    added 2026-12-16, 0.1.7). Windows are listed in screen order (top to bottom, left to
    right), not stacking order.
- **Startup:** if a startup layout is set, it's loaded. Otherwise one window opens at
  the last-used position and bounding box, running, on the last-shown image (or the
  next one after it, if that file is gone). Saved when the window closes and on Ctrl
  release. The remembered window (most recently focused, or the only one) has its
  placement saved whenever it changes, so a Windows shutdown with the app running
  loses nothing.
- **Loading a layout** replaces the current windows. A window whose image is missing
  still opens at its saved position and size, shows the next image in the list
  instead, and keeps its saved paused state; a tray notification lists the missing
  files (as `Space\name.jpg` for a window in another image folder).
- **Stacking order:** overlapping windows come back stacked as they were saved. Windows
  appear one by one as their images finish decoding; each is slotted in directly behind
  the nearest already-shown window saved in front of it (or in front of them all), so
  the stack is right at every step and nothing reshuffles. Saving reads the order from
  Windows. Layouts saved before `stack` existed load as before, in whatever order the
  images finish decoding.
- Position memory beyond this is expected to grow with later extensions.

## Technology

- Rust; Windows is the target and the only platform built and tested. Nothing in the
  stack rules out other platforms later.
- `winit`: windows, events, borderless/topmost, off-taskbar, scaling. Platform-specific
  window styles go through the raw window handle where winit falls short.
- `softbuffer` + `fast_image_resize`: CPU drawing and high-quality scaling, with
  rescaling only when the image or the window size changes.
- `image`: decoding.
- `cosmic-text`: finding installed fonts, title layout, and measuring wrapping.
- `tray-icon`: tray icon and menu.
- `notify`: watching the images folder.
- `serde` + `toml`: settings and layouts.
- No network ports are used.

## Milestones

1. **1.1.2 parity, with fixes** (done 2026-11-28): one window at startup, with all of
   the image-window behavior, sizing, live folder watching, last-window settings, and
   Ctrl+N with the timer skipping images already on screen.
2. **Tray and layouts** (done 2026-11-28): tray icon and menu, named layouts, startup
   layout, interval presets, bring-all-to-front, and a missing-image notification.
3. **Image folders** (done 2026-12-03, 0.1.2): `images\default\` plus other image
   folders, chosen per window with Ctrl+right-click, saved in layouts.
4. **Per-folder title rules** (done 2026-12-06, 0.1.7): a `titles.toml` in an image
   folder replaces the default title cleanup for that folder.
5. **Layout stacking order** (done 2026-12-16, 0.1.7): layouts save and restore how
   overlapping windows are stacked; Bring all windows to front keeps that order.

## Versioning

`Cargo.toml` holds `major.minor.build`; the build number goes up by one with each change
that ships a new release exe (starting at 0.1.1, the Stay on top toggle). The tray
tooltip and the exe's file properties show the version.

## Later / open

- Further extensions beyond layouts are expected and may expand what is saved.
- Possible later: staggered timers across running windows; a per-window interval; a
  manager window for layouts.
