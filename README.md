<img src="docs/logo.svg" alt="" width="96">

# Tide

**A daily note-taking app.** Good for work, school, journaling and code.

![Today's page in Tide](docs/today.png)

Every day gets a page. Notes link to each other. A map shows how it all connects. Your notes are plain files on your own computer: no account, no subscription.

**[Download for Windows](https://github.com/bwmannering/tide/releases/latest/download/Tide-Setup.exe)** · [for Linux](#linux) · [Install](#install) · [Features](#features) · [For developers](#for-developers) · [Tide in Blood](https://github.com/bwmannering/tide-blood)

<a href="https://www.buymeacoffee.com/bwmannering"><img src="docs/coffee.svg" alt="Buy me a coffee" height="44"></a>

## Install

### Windows

1. [Download Tide-Setup.exe](https://github.com/bwmannering/tide/releases/latest/download/Tide-Setup.exe) and open it.
2. Tide is now in your Start menu.

Tested on Windows 11. Your notes are kept in a folder called `Tide` in your home folder.

Tide is not signed yet, so Windows may warn you the first time, and Smart App Control may block it. If you would rather not run it, you can [build it yourself](CONTRIBUTING.md).

- **Update:** download the new setup and open it.
- **Uninstall:** in Windows Settings, under Apps. Your notes stay.
- **Rather not install?** [Tide-windows.zip](https://github.com/bwmannering/tide/releases/latest/download/Tide-windows.zip) has the same app. Unzip it and open `Tide.exe`.

### Linux

| | Download | Then, in the folder it is in |
|---|---|---|
| **Ubuntu 24.04 or newer, Mint 22, Debian 13** | [tide_amd64.deb](https://github.com/bwmannering/tide/releases/latest/download/tide_amd64.deb) | `sudo apt install ./tide_amd64.deb` |
| **Fedora 44 or newer** | [tide-x86_64.rpm](https://github.com/bwmannering/tide/releases/latest/download/tide-x86_64.rpm) | `sudo dnf install ./tide-x86_64.rpm` |
| **Arch, CachyOS, Manjaro** | [tide-x86_64.pkg.tar.zst](https://github.com/bwmannering/tide/releases/latest/download/tide-x86_64.pkg.tar.zst) | `sudo pacman -U tide-x86_64.pkg.tar.zst` |

Tide does not update itself: download the new one and do the same again. On anything else, [build it](CONTRIBUTING.md).

### Mac and phones

Not yet. See [what's next](#whats-next).

## First steps

- **Write.** Tide opens on today's page.
- **Link.** Type `[[` and a name to link to a note, `@` for a person, `#` for a topic.
- **Insert.** Type `/` for headings, to-dos, photos and code.
- **Find.** `Ctrl+K` searches, `Ctrl+N` makes a note, `Ctrl+M` opens the map. The full list is in Settings.

## Features

| Writing | Finding | Keeping |
|---|---|---|
| A page for every day | Search as you type | Plain Markdown files you own |
| Bold, lists, to-dos and photos | A calendar of what you wrote | Earlier versions of every note |
| Code blocks with colors | A 2D and 3D map of your notes | Deleted notes go to a trash folder |
| Tabs, or two notes side by side | Folders and bookmarks | Export to Markdown, web page or JSON |
| Focus mode | Every note that links here | Separate vaults for work, school and home |

There are five color themes and five typefaces. Pick any of their icons for your taskbar, or let it follow the theme.

<p>
  <img src="docs/map.png" alt="The brain map" width="49%">
  <img src="docs/light.png" alt="The light theme" width="49%">
</p>

## For developers

![A note with Python code in color](docs/code.png)

- **Code blocks** with colors for over 20 languages and a Copy button. Type three backticks and a language, or use the `/` menu.
- **Plain Markdown files** in normal folders, so your notes work with Git, grep and your editor.
- **Keyboard first.** `Ctrl+K` to search, `Ctrl+N` for a note, `Ctrl+Tab` between tabs.
- **Yours to change.** MIT licensed, written in Rust, and small enough to read. [How to build it](CONTRIBUTING.md).

## Pick your Tide

The same app, written twice. Both open the same folder of notes, so you can try both and keep the one you like.

| | **Tide** (you are here) | [Tide (Blood)](https://github.com/bwmannering/tide-blood) |
|---|---|---|
| Made with | Rust, with a JavaScript text editor | Blood, all of it |
| Runs on | Windows and Linux | Windows |
| Pick it for | Every day. This is the steady one | Speed, and a brand new language |
| Download | Yes | Not yet, build it yourself |

## Questions

**Where are my notes?** In `Tide` in your home folder, as Markdown files. Any text editor can open them.

**Can I sync them?** Tide has no sync of its own. You can keep the folder in Google Drive, OneDrive or similar. Settings has a page on how.

**Can I move here from Obsidian?** They are Markdown files with `[[links]]` in both. Copy yours into the `pages` folder of a vault. Obsidian plugins do not carry over.

**Does it send anything anywhere?** Tide does not. On Windows it is drawn by Microsoft's WebView2, which is part of Windows.

**Was AI used?** Yes. The code was written with Claude, and directed and tested by a person.

## What's next

1. Mac, then Android, iPhone and iPad
2. More for school notes
3. Easier syncing between devices

## Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/bwmannering/tide/issues). [CONTRIBUTING.md](CONTRIBUTING.md) has how to build it and where things are.

## License

[MIT](LICENSE). The fonts are under the SIL Open Font License (see `fonts/`), and the libraries in the text editor under their own (`editor/LICENSES.txt`).
