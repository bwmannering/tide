# Tide

**A daily note-taking app.** Good for work, school and journaling.

Write a day or an idea equally fast, link notes together, and watch them grow into a map.

Your notes are plain Markdown files in a folder you own. No account, no cloud.

Tide is free. If it is good to you, you can [buy me a coffee](https://www.buymeacoffee.com/bwmannering).

## Pick your Tide

The same app, written twice. Both open the same folder of notes, so you can try one, then the other, and keep whichever you like.

| | **Tide** (you are here) | [Tide (Blood)](https://github.com/bwmannering/tide-blood) |
|---|---|---|
| Written in | Rust, with a JavaScript text editor | Blood, all of it |
| Runs on | Windows and Linux | Windows |
| Pick it for | Every day. This is the steady one | Speed, and the fun of a brand new language |
| A letter on the screen | 10.8 ms | 6.1 ms |
| Only here | Open windows update each other at once | Blood Tide, a dark red theme |

## Vision

An easier Obsidian: simple enough to just open and write, with room to go deep. Made for every day: work, school and journaling alike.

What that means when changing things:

- **Fast above all.** Opening, typing and switching notes should feel instant.
- **Simple first.** Opening it and writing takes no setup. Deeper features stay out of the way until wanted.
- **Cozy.** Watery, windy colors, serif type, soft shapes, one typeface at a time. No harsh outlines, no framed browser-style tabs.
- **Your files are yours.** Plain Markdown, easy to export. Never lose a word: old versions are kept, and deleted notes go to a trash folder.
- **Rust wherever it makes sense.** Only the text editor is JavaScript (CodeMirror 6). Measured, it is already fast, and replacing it would mean leaving the web view.

## What it does

Runs natively on Windows and Linux.

- A page for each day, notes that link with `[[double brackets]]`, backlinks, search, a calendar, "on this day" and a daily question
- Live Markdown, a `/` menu, a formatting bar, focus mode, photos
- Code blocks: colors for 22 languages, a Copy button, and nothing in them turns into a tag or a link (`editor/code.js`)
- On Windows, no title bar: the tab row is the top of the window. `TIDE_BARE=1` tries that on Linux too
- Right-click a note or folder anywhere to open it in a tab, beside the page or in its own window, or to rename, move, bookmark or delete it
- Windows tell each other about every change (`News` in `src/main.rs`), so none holds an old copy. Two runs of the program, or two computers, see each other's saved files within a few seconds (`outside`)
- A page in Settings on keeping notes in Google Drive or another cloud drive. Tide itself never talks to one
- "Open in Tide" (`src/offer.rs`, Windows): switched on in Settings, it offers Tide for `.md`, `.markdown` and `.txt` files under Open with. It never makes itself the default, and Off takes back all it wrote. A file from outside the vaults opens in a small window of its own, saves in place with the line ends it had, and gets nothing written beside it: its earlier versions go to `.files` in the notes folder (`Vault::alone` in `src/brain.rs`)
- Vaults can be renamed on their page. Deep has two trims, Seafoam and Driftwood, and Hull is a brown theme of its own
- The calendar flows from month to month. Its title jumps to any month or year, and so does the mouse wheel over it
- The notes made on each day, on that day's page and as a dot in the calendar (kept in the vault's `made.txt`)
- Tabs, folders inside folders, bookmarks, and dragging notes and tabs into place
- Renaming a note fixes the links to it everywhere
- The brain map in 2D and 3D, with a time slider, and dots you can grab and throw. Notes nobody named go by their first words there, smaller, and give way to the others
- Vaults, export, version history, five themes (Midnight is the plain dark one, with a choice of accent), five fonts (Grenze is the old-timey one), and a guide to hotkeys and Markdown in Settings

## Next

1. Native apps, in this order: Mac, Android, iPhone and iPad (see below).
2. School notes. Nothing chosen yet.
3. Syncing between devices. Needed before phones are much use. Keeping the folder in iCloud, Dropbox or similar may be enough on computers.

## Platforms

The app is Rust with [Dioxus](https://dioxuslabs.com) 0.7, which targets all five systems from one codebase.

| | State | What is left |
|---|---|---|
| Linux | Works | An installer |
| Windows | Works. The map draws as fast as the screen shows, checked at 360 a second | An installer and signing, before sharing it with others |
| Mac | Not tried | Needs a Mac, or a rented one such as GitHub Actions |
| Android | Not tried | Touch layout for small screens, app storage for notes, sync |
| iPhone and iPad | Not tried | The same, plus a Mac and an Apple developer account |

`src/brain.rs` and `src/export.rs` have no interface in them, so they should carry over. `src/main.rs` assumes a window, a mouse and a keyboard, so phones need a layout of their own.

## Build

On Ubuntu, or Ubuntu in WSL:

    sh setup.sh     # once, as root: installs Rust and the web view
    sh build.sh     # runs the tests, builds, installs to ~/bin/tide

For Windows, also from Ubuntu: `sh build-windows.sh`. It puts `Tide.exe` in `%LOCALAPPDATA%\Programs\Tide`. To look inside a running copy from a script, start it with `TIDE_BROWSER_ARGS=--remote-debugging-port=9420` and `TIDE_TEST=1`, which keeps it off the screen, and always with a throwaway folder.

`Tide.exe --open FOLDER FILE` opens one file, with the look of that folder. `TIDE_KEYS=Software\SomeTestKey` keeps the switch in Settings away from the real registry entries.

The program is not signed, so Smart App Control may block a new build.

On Linux, run it with `~/bin/tide <folder>`. Without a folder it uses `TIDE_DIR`, then `Tide` in your home folder.

After changing `editor/editor.js`, run `npm install` once and then `npm run build` in `editor/`.

`JOURNAL_TIMING=1` prints startup, typing and map times.

## Files

- `src/brain.rs`: notes, links, folders, search, saving, history and the map's physics. No interface.
- `src/export.rs`: exporting
- `src/main.rs`: the window and everything in it
- `src/scene.rs`, `src/map.js`: draws the brain map. Only changed pixels are sent, a few pictures ahead, one shown per screen refresh
- `src/drag.js`: dragging tabs and notes
- `src/look.css`: colors and layout
- `editor/`: the text editor; its built copy is `src/editor.bundle.js`
- `src/bin/demo.rs`: makes a vault of made-up notes to test with
- `fonts/`: the five typefaces and their licenses

## Tests

`cargo test --lib`. Test the app itself only with folders made for the purpose, for example by `cargo run --bin demo FOLDER 60`, never with real notes.

## License

MIT, see `LICENSE`. The fonts are under the SIL Open Font License (see `fonts/`), and the libraries in the text editor under their own (`editor/LICENSES.txt`).
