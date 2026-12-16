# MyImages (Rust)

A picture-frame slideshow for Windows. Any number of small borderless windows, each
showing one image at its own size and position, stepping through a folder of images on
a timer or staying on one image. Arrangements of windows can be saved as named layouts
and brought back at startup. It runs as one app with a tray icon and replaces the C#
`MyImagesExt` 1.1.2, where each window was a separate copy of the program.

[docs/design.md](docs/design.md) records the agreed behavior, the reasons behind it, and
the roadmap.

## Setup

Put `my-images.exe` in a folder of its own, with an `images\` folder next to it, and run
it. Everything the app uses or writes lives in that folder, so the whole thing can be
moved or copied as one.

```
my-images.exe
images\
  default\        the images every window uses unless set otherwise
  Space\          another image folder (any name)
  Family\         …
settings.toml     written by the app
layouts\          written by the app, one file per saved layout
```

- **`images\default\`** is where images go normally.
- **Any other subfolder of `images\`** is an *image folder* a window can be switched to
  (see [Image folders](#image-folders)).
- Files lying directly in `images\`, and subfolders inside an image folder, are ignored.
- Formats: jpg, jpeg, png, gif, bmp, tif, tiff, webp. Photos are turned upright using
  their EXIF orientation.
- Images are shown in file-name order, ignoring case, with numbers compared as numbers
  (`img2` before `img10`).
- Folders are watched while the app runs: new files join in, deleted or renamed ones
  drop out, and new image folders show up in the folder menu. No restart needed.

The first start opens one 400×400 window. After that, the app reopens the last-used
window where it was, or loads a startup layout if one is set.

## Using a window

| Mouse on the image | Effect |
|---|---|
| Left click | Next image |
| Right click | Previous image |
| Middle click | Pause / resume. The title turns gray while paused. |

Clicks on the title area do nothing.

**Hold Ctrl** to arrange a window. While Ctrl is held the window shows a thin outline and
a × in its top-right corner, and its timer is held:

| While holding Ctrl | Effect |
|---|---|
| Drag | Move the window |
| Drag an edge or corner | Resize it. The new size becomes the window's size limit (see below). |
| Click × | Close the window. This is the only way to close one. |
| Right click | Choose the window's image folder |
| N | Open a new window next to this one |

### The title area

The title is the file name, tidied up: the extension is dropped, `-` and `_` become
spaces, and words run together in CamelCase are split (`BanditFro.jpg` → "Bandit Fro",
`Sanctuary-Fountain.png` → "Sanctuary Fountain", `IMG_0650.JPG` → "IMG 0650"). Long
titles wrap onto more lines.

An image folder can use its own title rules in place of that tidying. Put a `titles.toml`
in the folder, e.g. `images\concert_tickets\titles.toml`:

```toml
rules = [["_", ", "], ["-", " "], ["DOG", "D.O.G."]]
```

Each rule is `[from, to]`. The file name (without its extension) is read from left to
right; at each point the rules are tried in order, and the first one whose `from` text
starts there writes its `to` text and skips past the match. Characters no rule matches are
kept as they are. With the rules above, `DOG-Live_Fillmore_1999.jpg` → "D.O.G. Live,
Fillmore, 1999". Nothing else is changed: no CamelCase splitting, and spaces are kept as
written. Matching is case-sensitive. Edits to the file show up without a restart; a file
that can't be read is ignored and the folder uses the default tidying.

A window using an image folder other than `default` also shows that folder's name in
small type above the title.

### Size and position

Each window has a **size limit**, the box you last resized it to in Ctrl mode (400×400 to
start, never smaller than 200×200). For each image the window takes the largest size
that fits inside that box while showing the whole image at its true shape, so it changes
shape from image to image.

The window's **top-left corner stays where you put it**. If an image would make the window
run off the screen, the window moves only as far as it has to. When the next image fits,
the window goes back to your corner, so windows don't drift. Windows stay inside the
screen area above the taskbar and handle per-monitor display scaling.

## Image folders

Every window takes its images from one image folder. New windows start on `default`.

- **Switch a window's folder:** hold Ctrl and right-click it. The menu lists `default` and
  then every other subfolder of `images\`, with the window's current folder checked.
  Picking another folder moves the window to that folder's first image not already on
  screen.
- **New windows** opened with Ctrl+N or the tray's New window use the same folder as the
  window they open next to.
- **Missing folder:** if a window's folder is renamed or deleted, the window stays on it
  and shows "No images found in …". It picks images up again if the folder comes back.
  The folder menu marks it "(missing)".
- The folder is saved with the window in layouts and in `settings.toml`.

## Several windows

- **Timer:** one interval for all windows (10 s, 30 s, 1 min or 5 min, chosen in the tray
  menu, 30 s to start). Each running window keeps its own countdown. Clicking to the next
  or previous image, or resuming, restarts that window's countdown.
- **No repeats on screen:** when the timer moves a window on, it skips images that another
  window is already showing, paused ones included. Clicking always goes to the true next
  or previous image, repeats or not.
- The windows have no taskbar buttons and don't appear in Alt+Tab. The tray icon is how
  you reach the app.
- Closing the last window quits the app.
- **One copy per folder:** starting `my-images.exe` again while it's already running from
  the same folder brings the running copy's windows to the front instead of starting a
  second copy. Copies in different folders run independently.

## Tray menu

Left- or right-click the tray icon. Hovering over it shows the version.

| Item | What it does |
|---|---|
| New window | Opens a window next to the most recently used one, on its image folder |
| Save "*name*" | Saves the current windows over the current layout (the one last loaded, saved or opened at startup), without asking. Shown only when there is a current layout. |
| Save layout as… | Asks for a name and saves the current windows as a layout. Shown as "Save layout…" when there is no current layout. |
| Layouts ▸ *name* | Load · Rename… · Load at startup (check mark; the startup layout is labeled "(startup)") · Delete… (asks first) |
| Interval | The timer presets, with the current one checked |
| Stay on top | On by default. Turned off, the windows can be covered by other windows. Applies to all windows at once. |
| Bring all windows to front | Raises every window, keeping their stacking order, and pulls any that are off-screen back onto their monitor |
| About My Images | Shows the version, when this exe was built (local time) and the folder it runs from |
| Quit | Remembers the last-used window, then exits |

In the name prompt, Enter saves, Esc cancels, Ctrl+V or Shift+Insert pastes and Ctrl+A
selects all. Using the name of an existing layout replaces that layout, and the prompt
says so before you press Enter.

## Layouts and startup

A layout records every open window: its position, size limit, image folder, current image,
whether it's paused, and how overlapping windows are stacked.

- **Loading** a layout closes the current windows and opens the layout's. If a saved image
  is gone, that window opens in its place on the next image instead, and a tray message
  lists the missing files.
- Overlapping windows come back stacked as they were when the layout was saved.
- **Load at startup** makes a layout open whenever the app starts. Without one, the app
  reopens the last-used window: its position, size limit, folder and image.
- The last-used window is the one most recently clicked or focused. It's saved as it
  changes, so nothing is lost if Windows shuts down with the app running.

## Files

All files are TOML, written next to the exe. Editing them by hand while the app isn't
running is fine. Positions are in screen pixels; sizes are in display-scaling-independent
pixels.

`settings.toml`:

```toml
interval_secs = 30          # timer interval in seconds
stay_on_top = true
startup_layout = "Desk"     # left out when there's none

[last_window]               # the window reopened when there's no startup layout
x = 1200
y = 40
box_width = 400.0
box_height = 400.0
folder = "Space"            # left out for the default folder
image = "Saturn.png"
```

`layouts\Desk.toml`, one `[[window]]` per window:

```toml
[[window]]
x = 1200
y = 40
box_width = 400.0
box_height = 400.0
folder = "Space"            # left out for the default folder
image = "Saturn.png"        # file name inside the window's image folder
paused = true
stack = 1                   # 1 = front; how this window sits among the layout's windows
```

## Troubleshooting

- **"No images found in …"**: the window's image folder is empty or missing. Put images
  in it (for the default folder, `images\default\`); the window picks them up without a
  restart.
- **Windows hidden behind others or off-screen**: use Bring all windows to front in the
  tray menu. Starting the exe again does the same.
- **Windows Defender quarantines a new build** (for example as `Trojan:Win32/…!ml`): a
  false alarm. Detection names ending in `!ml` are machine-learning guesses, and new
  unsigned programs trip them now and then. In Windows Security → Protection history,
  choose Allow on device, or report the file at
  https://www.microsoft.com/en-us/wdsi/filesubmission as incorrectly detected.

## Development

```
cargo build --release      # target\release\my-images.exe
cargo test
cargo clippy --all-targets
```

`--home <dir>` uses another folder in place of the exe's folder, which keeps test runs
away from a real setup:

```
cargo run -- --home D:\scratch\my-images
```

Windows is the only platform built and tested. Release builds have no console window;
debug builds keep one for log output.

| Source | Holds |
|---|---|
| `src/main.rs` | Startup, `--home`, the one-copy-per-folder check |
| `src/about.rs` | The About box text and the stamped build time |
| `src/app.rs` | The app: windows, timer, mouse and keyboard, tray actions, layouts |
| `src/frame.rs` | One image window: state, size and position, drawing |
| `src/header.rs` | The title area: text layout and the × |
| `src/title.rs` | Turning a file name into a title |
| `src/sizing.rs` | Fitting an image into the size limit; keeping windows on screen |
| `src/library.rs` | Image folders and the sorted image lists |
| `src/decoder.rs`, `src/picture.rs` | Background image decoding and scaling |
| `src/tray.rs`, `src/icon_art.rs` | Tray icon, menu and notifications |
| `src/prompt.rs` | The layout-name prompt |
| `src/settings.rs`, `src/layouts.rs` | `settings.toml` and `layouts\*.toml` |
| `src/stacking.rs` | Restoring a layout's stacking order as its windows appear |
| `src/instance.rs` | Detecting a copy already running from the same folder |
| `src/platform.rs` | Win32 calls winit doesn't cover (monitors, menus, message boxes, clipboard, stacking order) |

## Version

`Cargo.toml` holds the version as `major.minor.build`. The build number goes up by one
with each change that ships a new release exe. The tray icon's tooltip and the exe's file
properties show it.

## Ports

None. This is a desktop app with no network services.

## Status

Done: 1.1.2 behavior with its bugs fixed, the tray icon and layouts, image folders,
per-folder title rules, and layout stacking order.
Ideas for later, in [docs/design.md](docs/design.md): staggered timers, a per-window
interval, and a window for managing layouts.
