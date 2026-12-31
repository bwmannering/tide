//! "Open in Tide": tells Windows that Tide can open Markdown and text files. It only offers; which program opens
//! them by default is for each person to choose. All of it is for this user alone, and can be taken back whole.

use std::path::Path;

/// The kinds of files Tide offers to open.
pub const KINDS: [&str; 3] = ["md", "markdown", "txt"];

/// Tide's own name for such a file, and what it is listed under among the programs.
const NOTE: &str = "TideNotes.Note";
const APP: &str = "TideNotes";

/// One value to write: its key below `Software`, its name, empty for the key itself, and what it says.
type Row = (String, String, String);

/// What double-clicking a file runs. It carries Tide's own folder along, for the colors and the font.
pub fn command(program: &Path, root: &Path) -> String {
    // A backslash before a quote would swallow it.
    let root = root.to_string_lossy();
    format!("\"{}\" --open \"{}\" \"%1\"", program.display(), root.trim_end_matches('\\'))
}

/// All there is to write.
fn rows(program: &Path, root: &Path) -> Vec<Row> {
    let run = command(program, root);
    let badge = program.with_file_name("tide.ico");
    let icon = if badge.exists() { badge.display().to_string() } else { format!("{},0", program.display()) };
    let mut out: Vec<Row> = Vec::new();
    let mut say = |key: &str, name: &str, text: &str| out.push((key.into(), name.into(), text.into()));
    let own = format!("Classes\\{NOTE}");
    say(&own, "", "Note");
    say(&format!("{own}\\DefaultIcon"), "", &icon);
    say(&format!("{own}\\Application"), "ApplicationName", "Tide");
    say(&format!("{own}\\shell\\open"), "FriendlyAppName", "Tide");
    say(&format!("{own}\\shell\\open\\command"), "", &run);
    let can = format!("{APP}\\Capabilities");
    say(&can, "ApplicationName", "Tide");
    say(&can, "ApplicationDescription", "Notes that stay yours");
    say(&can, "ApplicationIcon", &icon);
    for kind in KINDS {
        say(&format!("{can}\\FileAssociations"), &format!(".{kind}"), NOTE);
        say(&format!("Classes\\.{kind}\\OpenWithProgids"), NOTE, "");
        let verb = format!("Classes\\SystemFileAssociations\\.{kind}\\shell\\{APP}");
        say(&verb, "", "Open in Tide");
        say(&verb, "Icon", &icon);
        say(&format!("{verb}\\command"), "", &run);
    }
    say("RegisteredApplications", APP, &format!("Software\\{can}"));
    out
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;

    /// What belongs to this user.
    const USER: usize = 0xffff_ffff_8000_0001;
    const TEXT: u32 = 1;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(key: usize, sub: *const u16, name: *const u16, kind: u32, data: *const c_void, len: u32) -> i32;
        fn RegGetValueW(key: usize, sub: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
        fn RegDeleteTreeW(key: usize, sub: *const u16) -> i32;
        fn RegDeleteKeyValueW(key: usize, sub: *const u16, name: *const u16) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, one: *const c_void, two: *const c_void);
        fn ShellExecuteW(window: usize, verb: *const u16, file: *const u16, with: *const u16, dir: *const u16, show: i32) -> usize;
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(window: usize, text: *const u16, title: *const u16, kind: u32) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Tests write somewhere of their own.
    fn below(key: &str) -> Vec<u16> {
        wide(&format!("{}\\{key}", std::env::var("TIDE_KEYS").unwrap_or_else(|_| "Software".into())))
    }

    fn written(key: &str, name: &str) -> Option<String> {
        let (key, name) = (below(key), wide(name));
        let mut room = vec![0u16; 4096];
        let mut len = (room.len() * 2) as u32;
        // SAFETY: both names end in a zero, and `len` is the size of `room` in bytes. 2 asks for text.
        let done = unsafe { RegGetValueW(USER, key.as_ptr(), name.as_ptr(), 2, std::ptr::null_mut(), room.as_mut_ptr().cast(), &mut len) };
        let end = room.iter().position(|c| *c == 0)?;
        (done == 0).then(|| String::from_utf16_lossy(&room[..end]))
    }

    /// Whether the taskbar is light, which Windows keeps apart from how programs look.
    pub fn light_taskbar() -> bool {
        let (key, name) = (below(r"Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("SystemUsesLightTheme"));
        let (mut on, mut len) = (0u32, 4u32);
        // SAFETY: both names end in a zero, and there is room for the four bytes asked for. 16 asks for a number.
        let done = unsafe { RegGetValueW(USER, key.as_ptr(), name.as_ptr(), 16, std::ptr::null_mut(), (&raw mut on).cast(), &mut len) };
        done == 0 && on != 0
    }

    /// Whether files open in this very Tide.
    pub fn offered(program: &Path, root: &Path) -> bool {
        written(&format!("Classes\\{NOTE}\\shell\\open\\command"), "").is_some_and(|now| now == command(program, root))
    }

    pub fn offer(program: &Path, root: &Path) -> Result<(), String> {
        for (key, name, text) in rows(program, root) {
            let (key, name, text) = (below(&key), wide(&name), wide(&text));
            // SAFETY: all three end in a zero, and the length is that of the text in bytes.
            let done = unsafe { RegSetKeyValueW(USER, key.as_ptr(), name.as_ptr(), TEXT, text.as_ptr().cast(), (text.len() * 2) as u32) };
            if done != 0 {
                withdraw();
                return Err(format!("Windows did not take it (error {done})."));
            }
        }
        tell();
        Ok(())
    }

    /// Takes back all that `offer` wrote, and nothing else.
    pub fn withdraw() {
        let drop_key = |key: &str| {
            let key = below(key);
            // SAFETY: the name ends in a zero.
            unsafe { RegDeleteTreeW(USER, key.as_ptr()) };
        };
        let drop_value = |key: &str, name: &str| {
            let (key, name) = (below(key), wide(name));
            // SAFETY: as above.
            unsafe { RegDeleteKeyValueW(USER, key.as_ptr(), name.as_ptr()) };
        };
        drop_key(&format!("Classes\\{NOTE}"));
        drop_key(APP);
        drop_value("RegisteredApplications", APP);
        for kind in KINDS {
            drop_value(&format!("Classes\\.{kind}\\OpenWithProgids"), NOTE);
            drop_key(&format!("Classes\\SystemFileAssociations\\.{kind}\\shell\\{APP}"));
        }
        tell();
    }

    /// Explorer looks again at what opens what.
    fn tell() {
        // SAFETY: this event takes nothing.
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
    }

    /// Windows' own page for choosing what opens these files.
    pub fn choose() {
        let (verb, page) = (wide("open"), wide(&format!("ms-settings:defaultapps?registeredAppUser={APP}")));
        // SAFETY: both end in a zero, and the rest may be left out.
        unsafe { ShellExecuteW(0, verb.as_ptr(), page.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    }

    /// Says something before there is a window to say it in.
    pub fn say(text: &str) {
        let (text, title) = (wide(text), wide("Tide"));
        // SAFETY: both end in a zero.
        unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x40) };
    }
}

#[cfg(windows)]
pub use windows::{choose, light_taskbar, offer, offered, say, withdraw};

#[cfg(not(windows))]
mod elsewhere {
    use super::*;
    pub fn offered(_: &Path, _: &Path) -> bool { false }
    pub fn offer(program: &Path, root: &Path) -> Result<(), String> { let _ = rows(program, root); Err("Only Windows has this.".into()) }
    pub fn withdraw() {}
    pub fn choose() {}
    pub fn light_taskbar() -> bool { false }
    pub fn say(text: &str) { eprintln!("{text}"); }
}

#[cfg(not(windows))]
pub use elsewhere::{choose, light_taskbar, offer, offered, say, withdraw};
