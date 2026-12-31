# Working on Tide

## Reporting a bug

Open an [issue](https://github.com/bwmannering/tide/issues) with what you did, what happened, and your system. Please leave private notes out of screenshots.

## Ideas behind it

- **Fast above all.** Opening, typing and switching notes should feel instant.
- **Simple first.** Opening it and writing takes no setup. Deeper features stay out of the way until wanted.
- **Cozy.** Watery colors, serif type, soft shapes, one typeface at a time.
- **Your files are yours.** Plain Markdown, easy to export. Never lose a word.

For anything big, please open an issue before writing code.

## Build

On Ubuntu, or Ubuntu in WSL:

    sh setup.sh     # once, as root: installs Rust and the web view
    sh build.sh     # runs the tests, builds, installs to ~/bin/tide

For Windows, also from Ubuntu in WSL. Once, as root:

    apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
    rustup target add x86_64-pc-windows-gnu

Then `sh build-windows.sh`, which puts `Tide.exe` in `%LOCALAPPDATA%\Programs\Tide`.

After changing anything in `editor/`, run `npm install` once and then `npm run build` in there.

## Test

    cargo test --lib

Try the app only on made-up notes. This makes 60 days of them: `cargo run --bin demo FOLDER/Notes 60`, then `tide FOLDER`.

## Make the downloads

`sh packaging/build.sh` makes the Windows installer, the zip and the packages for Ubuntu, Fedora and Arch, all into `dist/`. The top of the script says what it needs.

## Where things are

| | |
|---|---|
| `src/brain.rs` | Notes, links, search, saving, history and the map's physics. No interface |
| `src/main.rs` | The window and everything in it |
| `src/scene.rs`, `src/map.js` | Drawing the brain map |
| `src/export.rs` | Exporting |
| `src/offer.rs` | "Open in Tide" on Windows |
| `src/drag.js` | Dragging tabs and notes |
| `src/look.css` | Colors and layout |
| `editor/` | The text editor (CodeMirror 6). Its built copy is `src/editor.bundle.js` |
| `src/bin/demo.rs` | Makes made-up notes |

The app uses [Dioxus](https://dioxuslabs.com) 0.7. `brain.rs` and `export.rs` should carry over to phones as they are; `main.rs` expects a window, a mouse and a keyboard.

## Switches

- `tide FOLDER` uses that folder. Without one, `TIDE_DIR` is used, then `Tide` in the home folder.
- `Tide.exe --open FOLDER FILE` opens one file with the look of that folder.
- `TIDE_TEST=1` keeps the window off the screen, and `TIDE_BROWSER_ARGS=--remote-debugging-port=9420` lets a script look inside.
- `TIDE_KEYS=Software\SomeTestKey` keeps "Open in Tide" away from the real registry entries.
- `TIDE_BARE=1` hides the title bar on Linux.
- `JOURNAL_TIMING=1` prints how long starting, typing and the map take.
