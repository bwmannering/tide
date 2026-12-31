//! Tide's window. All reading, linking, searching and map math lives in the `brain` library.

// No black console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use brain::badge;
use brain::export::{export, Format, FORMATS};
use brain::scene::{Colors, Scene};
use brain::{add_photo, among, day_of, keep, key, kind_of, pieces, pin, pins, plain, prompt, real, stamp_of, stamps, target, vault_names, vaults, versions, Hit, Kind, Map, Saver, Vault};
use chrono::{Datelike, Days, Local, Months, NaiveDate};
use dioxus::desktop::tao::event::{Event as AppEvent, WindowEvent};
use dioxus::desktop::wry::{http::Response, RequestAsyncResponder};
use dioxus::desktop::tao::dpi::LogicalPosition;
use dioxus::desktop::tao::window::{Icon as Badge, ResizeDirection};
use dioxus::desktop::{use_asset_handler, window, use_wry_event_handler, Config, LogicalSize, WindowBuilder};
use base64::{engine::general_purpose::STANDARD, Engine};
use dioxus::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use dioxus::desktop::tao::window::WindowId;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
mod links;
mod offer;

static START: OnceLock<Instant> = OnceLock::new();
/// What to open instead of today, if a file was asked for.
static FIRST: OnceLock<Start> = OnceLock::new();
static SAVER: OnceLock<Saver> = OnceLock::new();
static TROUBLE: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The window's size, kept to open the same way next time.
static SIZE: Mutex<Option<(f64, f64)>> = Mutex::new(None);
/// Every open window, and how to tell it something.
static WINDOWS: Mutex<Vec<(WindowId, UnboundedSender<News>)>> = Mutex::new(Vec::new());
/// Vaults renamed since the start, for letters typed just before.
static RENAMED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// The window used last, which is the one to show trouble in.
static FRONT: Mutex<Option<WindowId>> = Mutex::new(None);

/// What one window tells the others, so none of them holds an old copy of anything. The path is the vault's.
#[derive(Clone)]
enum News {
    Text(PathBuf, String, String),
    /// A note has another name.
    Renamed(PathBuf, String, String),
    /// A folder has another path.
    Went(PathBuf, String, String),
    Gone(PathBuf, View),
    /// A vault's folder has another name.
    Vault(PathBuf, PathBuf),
    /// Files were made, moved or removed, so read them again.
    Files(PathBuf),
    /// Colors, font or size.
    Look,
    Quit,
}

fn alone() -> bool {
    WINDOWS.lock().unwrap().len() < 2
}

fn tell(news: News) {
    let me = window().id();
    for (id, to) in WINDOWS.lock().unwrap().iter() {
        if *id != me {
            let _ = to.send(news.clone());
        }
    }
}

static MAP: Mutex<Option<Map>> = Mutex::new(None);
static SCENE: Mutex<Option<Scene>> = Mutex::new(None);

/// Whether Windows draws text on the red, green and blue parts of each pixel, in that order. The map's names follow suit.
#[cfg(windows)]
fn clear_type() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, number: u32, answer: *mut u32, tell: u32) -> i32;
    }
    let ask = |action| {
        let mut answer = 0u32;
        // SAFETY: each of these questions writes one 32-bit number to the place given.
        (unsafe { SystemParametersInfoW(action, 0, &mut answer, 0) } != 0).then_some(answer)
    };
    // Smoothing is on, it is ClearType, and the parts run red to blue.
    ask(0x4A).is_some_and(|on| on != 0) && ask(0x200A) == Some(2) && ask(0x2012) == Some(1)
}

#[cfg(not(windows))]
fn clear_type() -> bool {
    false
}

/// On Windows Tide draws its own top edge: the tabs and the window's buttons share one row.
/// Elsewhere that can be tried with TIDE_BARE=1.
fn bare() -> bool {
    static BARE: OnceLock<bool> = OnceLock::new();
    *BARE.get_or_init(|| cfg!(windows) || std::env::var_os("TIDE_BARE").is_some())
}

/// What has to happen before the window goes away.
fn leave(small: bool) {
    saver().flush();
    if small {
        return;
    }
    // The small windows go with the main one.
    tell(News::Quit);
    if let Some((w, h)) = *SIZE.lock().unwrap() {
        remember("window", &format!("{w:.0}x{h:.0}"));
    }
}

fn main() {
    START.set(Instant::now()).ok();
    // Inside WSL the web view draws without a graphics card, and its path made for one is much slower.
    if std::fs::read_to_string("/proc/version").is_ok_and(|v| v.to_lowercase().contains("microsoft")) && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    #[cfg(windows)]
    links::own_place();
    SAVER.set(Saver::start(|e| TROUBLE.lock().unwrap().push(e))).ok();
    if let Some(file) = &asked().1 {
        let start = match among(root(), file) {
            // A note of one's own opens as such.
            Some((vault, title, folder)) => Start { vault, view: View::Note(title), folder, file: None },
            None => {
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if let Err(why) = Vault::alone(root(), file) {
                    return offer::say(&why);
                }
                Start { vault: String::new(), view: View::Note(name), folder: String::new(), file: Some(file.clone()) }
            }
        };
        FIRST.set(start).ok();
        return LaunchBuilder::desktop().with_cfg(frame(820.0, 860.0)).launch(App);
    }
    let last = choice("window").and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?))));
    let (w, h) = last.unwrap_or((1180.0, 800.0));
    LaunchBuilder::desktop().with_cfg(frame(w, h)).launch(App);
}

/// How each window is made.
fn frame(w: f64, h: f64) -> Config {
    let [r, g, b] = rgb(THEMES[Theme::chosen()].back);
    let window = WindowBuilder::new()
        .with_title("Tide")
        .with_inner_size(LogicalSize::new(w.clamp(360.0, 8000.0), h.clamp(420.0, 8000.0)))
        .with_min_inner_size(LogicalSize::new(360.0, 420.0))
        // A window shown before its page has anything to draw waits half a second for it. `App` shows it.
        .with_visible(false);
    let icon = Mark::chosen().badge(Theme::chosen(), 64);
    let window = window.with_window_icon(icon.clone()).with_decorations(!bare());
    // The shadow is Windows' own, and brings its rounded corners and edges to pull on.
    #[cfg(windows)]
    let window = {
        use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
        window.with_taskbar_icon(icon).with_undecorated_shadow(true)
    };
    // A test copy says so, stays off the screen and never takes the keyboard.
    let window = match std::env::var_os("TIDE_TEST") {
        Some(_) => window.with_title("Tide TEST").with_focused(false).with_focusable(false).with_position(LogicalPosition::new(-6000.0, 100.0)),
        None => window,
    };
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_background_color((r, g, b, 255))
        .with_custom_head(format!("<style>{}</style><script>{}</script><script>{}</script>", include_str!("look.css"), include_str!("editor.bundle.js"), include_str!("drag.js")));
    // Off, or Windows keeps photos dropped on a note from reaching it.
    #[cfg(windows)]
    let config = config.with_disable_drag_drop_handler(true);
    // For testing on Windows: TIDE_BROWSER_ARGS=--remote-debugging-port=9420 lets a script look inside.
    #[cfg(windows)]
    let config = match std::env::var("TIDE_BROWSER_ARGS") {
        Ok(args) => config.with_windows_browser_args(args),
        Err(_) => config,
    };
    config
}


/// What the command line asks for: Tide's own folder, a file to open, both or neither.
/// Windows sends `--open FOLDER FILE` for a file that was double-clicked, or only the file.
fn asked() -> &'static (Option<PathBuf>, Option<PathBuf>) {
    static ASKED: OnceLock<(Option<PathBuf>, Option<PathBuf>)> = OnceLock::new();
    ASKED.get_or_init(|| {
        let mut all = std::env::args_os().skip(1).map(PathBuf::from);
        match all.next() {
            Some(first) if first.as_os_str() == "--open" => (all.next(), all.next().map(|f| real(&f))),
            Some(first) if first.is_file() => (None, Some(real(&first))),
            other => (other, None),
        }
    })
}

/// Tide's own folder, which holds the vaults and the settings: the one named on the command line,
/// or `TIDE_DIR`, or `Tide` in the home folder.
fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let named = asked().0.clone().or_else(|| std::env::var_os("TIDE_DIR").map(PathBuf::from));
        named.unwrap_or_else(|| {
            // The app was called Wake at first.
            let home = std::env::home_dir().unwrap_or_default();
            let (new, old) = (home.join("Tide"), home.join("Wake"));
            if old.is_dir() && !new.exists() { old } else { new }
        })
    })
}

type Frame = (String, RequestAsyncResponder);

/// Moves and draws the map on its own thread, one picture for each the screen asks for.
fn paint_thread() -> mpsc::Sender<Frame> {
    let (tx, rx) = mpsc::channel::<Frame>();
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let (mut count, mut busy, mut since) = (0, Duration::ZERO, Instant::now());
        while let Ok((path, responder)) = rx.recv() {
            let asked: Vec<f32> = path.split('/').filter_map(|p| p.parse().ok()).collect();
            let start = Instant::now();
            let seconds = last.elapsed().as_secs_f32().min(0.05);
            last = start;
            let mut body = Vec::new();
            if let (&[w, h, scale, still, fresh], Some(map)) = (&asked[..], MAP.lock().unwrap().as_mut()) {
                let mut slot = SCENE.lock().unwrap();
                let scene = slot.get_or_insert_with(Scene::default);
                // A screen that holds nothing yet.
                if fresh > 0.0 {
                    scene.forget();
                }
                // Where the pointer went since the last picture comes along with the asking.
                match path.rsplit('/').next().unwrap_or("") {
                    "out" => scene.leave(),
                    place => {
                        if let [x, y, held] = place.split(',').filter_map(|n| n.parse::<f32>().ok()).collect::<Vec<_>>()[..] {
                            scene.point(x, y, held > 0.0);
                        }
                    }
                }
                scene.play(map, seconds);
                map.step(seconds * 60.0);
                let drew = scene.draw(map, (w as usize).clamp(1, 8192), (h as usize).clamp(1, 8192), scale.clamp(0.25, 8.0), seconds, still > 0.0);
                body = scene.patch(drew);
            }
            busy += start.elapsed();
            responder.respond(Response::new(body));
            count += 1;
            if since.elapsed() > Duration::from_secs(2) {
                if std::env::var_os("JOURNAL_TIMING").is_some() {
                    eprintln!("map: {:.0} pictures a second, {:.2} ms to draw each", count as f32 / since.elapsed().as_secs_f32(), busy.as_secs_f32() * 1000.0 / count as f32);
                }
                (count, busy, since) = (0, Duration::ZERO, Instant::now());
            }
        }
    });
    tx
}

/// Runs something on the map's view.
fn scene<T>(act: impl FnOnce(&mut Scene) -> T) -> T {
    act(SCENE.lock().unwrap().get_or_insert_with(Scene::default))
}

/// Every setting, one `name = value` to a line.
static CHOICES: Mutex<Option<String>> = Mutex::new(None);

fn choices() -> String {
    let read = |name| std::fs::read_to_string(root().join(name));
    read("tide-settings.txt").or_else(|_| read("wake-settings.txt")).unwrap_or_default()
}

fn choice(name: &str) -> Option<String> {
    CHOICES.lock().unwrap().get_or_insert_with(choices).lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_string())
}

/// Changes one choice and leaves the others.
fn remember(name: &str, value: &str) {
    let old = choices();
    let mut lines: Vec<String> = old.lines().filter(|l| l.split('=').next().map(str::trim) != Some(name)).map(String::from).collect();
    lines.push(format!("{name} = {value}"));
    let text = lines.join("\n") + "\n";
    *CHOICES.lock().unwrap() = Some(text.clone());
    if let Err(e) = std::fs::create_dir_all(root()).and_then(|_| std::fs::write(root().join("tide-settings.txt"), text)) {
        TROUBLE.lock().unwrap().push(format!("Could not remember that choice: {e}"));
    }
}

fn wants_flat() -> bool {
    choice("map").as_deref() == Some("2d")
}

/// The icon someone picked: that of a theme, or of whichever theme is in use, with a box behind the moon or without.
#[derive(Clone, Copy, PartialEq)]
struct Mark {
    of: Option<usize>,
    minimal: bool,
}

impl Mark {
    fn chosen() -> Mark {
        let said = choice("icon").unwrap_or_default();
        let name = said.strip_suffix("minimal").unwrap_or(&said).trim();
        Mark { of: THEMES.iter().position(|t| t.name == name), minimal: said.ends_with("minimal") }
    }

    /// How it is kept in the settings.
    fn said(self) -> String {
        format!("{}{}", self.of.map_or("match", |i| THEMES[i].name), if self.minimal { " minimal" } else { "" })
    }

    /// Its colors in the taskbar, while this theme is in use.
    fn dress(self, theme: usize) -> badge::Dress {
        let which = self.of.unwrap_or(theme);
        // The second moon is for a light taskbar, where a pale one without a box would hardly show.
        let (moon, dusk, behind, front) = match THEMES[which].name {
            "Shore" => (0xd9a648, 0xd9a648, 0x4f9a86, 0x1a6b5a),
            "Kelp" => (0xdbbc7f, 0xc9a45c, 0x7fa08a, 0xa7c080),
            HULL => (0xefe1c6, 0xd3b078, 0xa8701f, 0xeaa93f),
            NIGHT => (0xe8e4dd, 0xa9a59d, 0x85858f, 0x4b4b55),
            _ => (badge::DEEP[1], 0xcdb27c, badge::DEEP[2], badge::DEEP[3]),
        };
        [THEMES[which].back, if self.minimal && offer::light_taskbar() { dusk } else { moon }, behind, front]
    }

    fn badge(self, theme: usize, size: u32) -> Option<Badge> {
        Badge::from_rgba(badge::draw(size as usize, self.dress(theme), !self.minimal), size, size).ok()
    }
}

struct Face {
    /// Its name in the style sheet and in the settings.
    name: &'static str,
    shown: &'static str,
    about: &'static str,
    /// Evens out faces that look small beside the others.
    scale: f64,
    file: &'static [u8],
}

const FACES: [Face; 5] = [
    Face { name: "Literata", shown: "Literata", about: "Like a good novel", scale: 1.0, file: include_bytes!("../fonts/Literata.ttf") },
    Face { name: "STIX", shown: "STIX Two", about: "Like a scientific paper", scale: 1.1, file: include_bytes!("../fonts/STIX.ttf") },
    Face { name: "SourceSerif", shown: "Source Serif 4", about: "Like a modern textbook", scale: 1.04, file: include_bytes!("../fonts/SourceSerif.ttf") },
    Face { name: "Plex", shown: "Plex Serif", about: "Like an engineer's notebook", scale: 1.0, file: include_bytes!("../fonts/Plex.ttf") },
    Face { name: "Grenze", shown: "Grenze", about: "Like an old spellbook", scale: 1.1, file: include_bytes!("../fonts/Grenze.ttf") },
];

/// Colors as 0xRRGGBB. Buttons and picked days write in `dim` on `page` and `lit`.
#[derive(Clone, Copy)]
struct Theme {
    name: &'static str,
    about: &'static str,
    dark: bool,
    back: u32,
    dim: u32,
    lift: u32,
    line: u32,
    ink: u32,
    soft: u32,
    faint: u32,
    page: u32,
    person: u32,
    tag: u32,
    lit: u32,
    bad: u32,
}

/// The theme with one accent, chosen from these.
const NIGHT: &str = "Midnight";
const ACCENTS: [(&str, u32); 4] = [("Anglerfish", 0xf0ae2e), ("Biolume", 0x22d3bd), ("Shipwreck", 0xe87a48), ("Kraken", 0x9d8cf5)];

/// What the main theme is trimmed with: its own colors, or light brown titles and links.
const DEEP: &str = "Deep";
const HULL: &str = "Hull";
const TRIMS: [(&str, u32); 2] = [("Seafoam", 0x56cda2), ("Driftwood", 0xd6995a)];

#[rustfmt::skip]
const THEMES: [Theme; 5] = [
    Theme { name: DEEP, about: "Deep water, seafoam and sand", dark: true, back: 0x101d24, dim: 0x172c36, lift: 0x23414c, line: 0x2c4a55, ink: 0xe6d8bb, soft: 0xabc3bd, faint: 0x87a5a5, page: 0x56cda2, person: 0xf0935f, tag: 0x5fb6ee, lit: 0xeab54c, bad: 0xf5877a },
    Theme { name: "Shore", about: "Sand, sea glass and daylight", dark: false, back: 0xf4ecdb, dim: 0xe8decA, lift: 0xddd1b8, line: 0xcdbf9f, ink: 0x21414c, soft: 0x44616a, faint: 0x586d71, page: 0x1a6b5a, person: 0x9c4727, tag: 0x1d628a, lit: 0x7d5915, bad: 0xa83c33 },
    Theme { name: "Kelp", about: "Kelp forest, driftwood and lantern light", dark: true, back: 0x2d353b, dim: 0x232a2e, lift: 0x343f44, line: 0x3d484d, ink: 0xd3c6aa, soft: 0xa3ada2, faint: 0x859289, page: 0xa7c080, person: 0xe69875, tag: 0x7fbbb3, lit: 0xdbbc7f, bad: 0xe67e80 },
    Theme { name: HULL, about: "Below deck: old wood, brass and seafoam", dark: true, back: 0x231811, dim: 0x322318, lift: 0x483424, line: 0x614832, ink: 0xefe1c6, soft: 0xd6c5ac, faint: 0xbfab92, page: 0x5fd0a6, person: 0xf39a63, tag: 0x7cc0de, lit: 0xeaa93f, bad: 0xf5897c },
    Theme { name: NIGHT, about: "Past where the sun reaches. Pick what glows", dark: true, back: 0x17171a, dim: 0x1f1f23, lift: 0x2c2c31, line: 0x3a3a40, ink: 0xe8e4dd, soft: 0xb8b4ae, faint: 0x9a9690, page: 0xf0ae2e, person: 0xdf9f86, tag: 0x8aaedb, lit: 0xf0ae2e, bad: 0xef7f86 },
];

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

impl Theme {
    fn chosen() -> usize {
        let name = choice("theme").map(|n| match n.as_str() {
            // What they were called at first.
            "Night" => NIGHT.to_string(),
            "Forest" => "Kelp".to_string(),
            // Hull was a trim of Deep before it was a theme.
            DEEP if choice("trim").as_deref() == Some(HULL) => HULL.to_string(),
            _ => n,
        });
        name.and_then(|n| THEMES.iter().position(|t| t.name == n)).unwrap_or(0)
    }

    fn accent() -> usize {
        let old = ["Lamp", "Sea", "Coral", "Lilac"];
        choice("accent").and_then(|n| ACCENTS.iter().position(|a| a.0 == n).or(old.iter().position(|o| *o == n))).unwrap_or(0)
    }

    fn trim() -> usize {
        choice("trim").and_then(|n| TRIMS.iter().position(|t| t.0 == n)).unwrap_or(0)
    }

    /// A theme as it looks with the accent of Midnight and the trim of Deep.
    fn with(which: usize, accent: usize, trim: usize) -> Theme {
        let mut theme = THEMES[which];
        if theme.name == NIGHT {
            (theme.page, theme.lit) = (ACCENTS[accent].1, ACCENTS[accent].1);
        }
        if theme.name == DEEP {
            theme.page = TRIMS[trim].1;
            if trim > 0 {
                // The seafoam moves to the small lit things, so it still looks like the sea.
                theme.lit = TRIMS[0].1;
            }
        }
        theme
    }

    /// The names the style sheet uses.
    fn css(&self) -> String {
        let Theme { back, dim, lift, line, ink, soft, faint, page, person, tag, lit, bad, .. } = self;
        let kind = if self.dark { "dark" } else { "light" };
        // Blue water turns gray on brown, so there the waves are the color of the lamp.
        let warm = self.dark && back >> 16 > back & 0xff;
        let (swell, crest) = if warm { (lit, lit) } else { (tag, page) };
        format!(
            ":root{{color-scheme:{kind};--bg:#{back:06x};--dim:#{dim:06x};--lift:#{lift:06x};--line:#{line:06x};--fg:#{ink:06x};--soft:#{soft:06x};--faint:#{faint:06x};\
             --page:#{page:06x};--person:#{person:06x};--tag:#{tag:06x};--lit:#{lit:06x};--bad:#{bad:06x};--swell:#{swell:06x};--crest:#{crest:06x}}}"
        )
    }

    fn colors(&self) -> Colors {
        let f = |c| rgb(c).map(f32::from);
        Colors { back: f(self.back), ink: f(self.ink), lit: f(self.lit), line: f(self.soft), page: f(self.page), person: f(self.person), tag: f(self.tag) }
    }
}

fn face_now() -> usize {
    choice("type").and_then(|n| FACES.iter().position(|f| f.name == n)).unwrap_or(0)
}

fn size_now() -> usize {
    choice("size").and_then(|n| SIZES.iter().position(|s| s.0 == n)).unwrap_or(1)
}

const SIZES: [(&str, f64); 4] = [("Small", 0.92), ("Normal", 1.0), ("Large", 1.12), ("Larger", 1.25)];
/// What notes without a name were called before.
const UNTITLED: &str = "Untitled";
/// What a note is called until it has a name: when it was made.
const TIMED: &str = "Note %Y-%m-%d %H.%M.%S";

fn untitled(title: &str) -> bool {
    title.strip_prefix(UNTITLED).is_some_and(|n| n.is_empty() || n.trim_start().parse::<u32>().is_ok()) || chrono::NaiveDateTime::parse_from_str(title, TIMED).is_ok()
}

const SIDE: f64 = 284.0;

fn saver() -> &'static Saver {
    SAVER.get().unwrap()
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// What one tab shows, and where it has been.
#[derive(Clone, PartialEq)]
struct Tab {
    view: View,
    back: Vec<View>,
}

#[derive(Clone, PartialEq)]
enum View {
    Note(String),
    /// Earlier versions of a note.
    Past(String),
    Folder(String),
    Map,
    Browse,
    Vaults,
    Export,
    Cloud,
    Settings,
}

#[derive(Clone, Copy)]
struct Journal {
    vault: Signal<Vault>,
    /// Changes only when the vault's names, links, folders or levels do. Anything that does not show
    /// the text itself reads this and then peeks at the vault, so typing does not redraw it.
    shape: Memo<u64>,
    view: Signal<View>,
    back: Signal<Vec<View>>,
    /// Pages typed on before every file had loaded.
    early: Signal<BTreeSet<String>>,
    ready: Signal<bool>,
    find: Signal<String>,
    month: Signal<NaiveDate>,
    pins: Signal<Vec<String>>,
    /// Which of `FACES` everything is set in, and which of `SIZES`.
    face: Signal<usize>,
    theme: Signal<usize>,
    accent: Signal<usize>,
    trim: Signal<usize>,
    size: Signal<usize>,
    /// The sidebar: its width, whether it is tucked away, and whether it is open over a small window.
    side: Signal<f64>,
    folded: Signal<bool>,
    drawer: Signal<bool>,
    /// Focus mode: only the page, and only the paragraph being written.
    calm: Signal<bool>,
    prompts: Signal<bool>,
    icon: Signal<Mark>,
    /// The open tabs and which one is showing. `view` and `back` hold the live state of that one.
    tabs: Signal<Vec<Tab>>,
    at: Signal<usize>,
    /// Whether the title on the page is being changed, and on the one beside it.
    renaming: Signal<bool>,
    naming_right: Signal<bool>,
    /// The note open beside the main page, how much of the width it takes, and whether it was used last.
    right: Signal<Option<String>>,
    split: Signal<f64>,
    on_right: Signal<bool>,
    /// What went wrong, shown until dismissed.
    trouble: Signal<Vec<String>>,
    /// What was right-clicked, and where.
    menu: Signal<Option<(View, f64, f64)>>,
    /// Counts readings of the whole vault, so an old one never replaces a newer one.
    loads: Signal<u32>,
    /// A small window, with only tabs and a note.
    small: bool,
    /// It holds a single file from anywhere, and nothing of the vaults.
    lone: bool,
    /// Sidebar sections and folders that are not in their usual state, open or shut.
    turned: Signal<BTreeSet<String>>,
}

impl Journal {
    /// A small window holds only notes and folders.
    fn fits(self, view: &View) -> bool {
        if self.lone {
            return matches!(view, View::Note(t) | View::Past(t) if self.vault.peek().lone.as_ref().is_some_and(|l| l.name() == *t));
        }
        !self.small || matches!(view, View::Note(_) | View::Folder(_) | View::Past(_))
    }

    fn go(mut self, view: View) {
        if !self.fits(&view) {
            return;
        }
        // Two tabs never hold the same thing.
        if let Some(i) = self.held(&view).filter(|i| i != &*self.at.peek()) {
            return self.switch(i);
        }
        let now = self.view.peek().clone();
        if now != view {
            self.back.write().push(now);
        }
        self.show(view);
    }

    /// The tab showing this already.
    fn held(self, view: &View) -> Option<usize> {
        self.tabs.peek().iter().position(|t| t.view == *view)
    }

    fn show(mut self, view: View) {
        self.drawer.set(false);
        if !matches!(view, View::Note(_)) {
            self.focus_mode(false);
        }
        if let View::Note(title) = &view {
            self.refresh(title);
            if let Some(day) = day_of(title) {
                self.month.set(day.with_day(1).unwrap());
            }
        }
        self.find.set(String::new());
        self.renaming.set(false);
        self.on_right.set(false);
        let at = *self.at.peek();
        if let Some(tab) = self.tabs.write().get_mut(at) {
            tab.view = view.clone();
        }
        self.view.set(view);
    }

    /// Goes somewhere, in a tab of its own when Ctrl is held.
    fn visit(self, view: View, event: &MouseEvent) {
        if event.modifiers().ctrl() || event.modifiers().meta() {
            self.open_tab(view);
        } else {
            self.go(view);
        }
    }

    /// A blank page in a tab of its own, ready to type on. It needs no name yet, and nothing is saved until
    /// something is written or it gets one.
    fn new_note(mut self, folder: &str) {
        if self.lone {
            return;
        }
        let title = {
            let (vault, tabs) = (self.vault.peek(), self.tabs.peek());
            let free = |t: &String| !vault.notes.contains_key(&key(t)) && vault.mentioned(t) == 0 && !tabs.iter().any(|tab| tab.view == View::Note(t.clone()));
            // Two in the same second: the later one takes the next second.
            let mut timed = (0..).map(|n| (Local::now() + Duration::from_secs(n)).format(TIMED).to_string());
            timed.find(free).unwrap()
        };
        self.vault.write().set_folder(&title, folder);
        self.open_tab(View::Note(title));
    }

    fn open_tab(mut self, view: View) {
        if !self.fits(&view) {
            return;
        }
        if let Some(i) = self.held(&view) {
            if i != *self.at.peek() {
                self.switch(i);
            }
            return;
        }
        self.tabs.write().push(Tab { view, back: Vec::new() });
        let last = self.tabs.peek().len() - 1;
        self.switch(last);
    }

    fn switch(mut self, to: usize) {
        let Some(tab) = self.tabs.peek().get(to).cloned() else { return };
        let (at, back) = (*self.at.peek(), self.back.peek().clone());
        if let Some(old) = self.tabs.write().get_mut(at) {
            old.back = back;
        }
        self.at.set(to);
        self.back.set(tab.back);
        self.show(tab.view);
    }

    fn close_tab(mut self, which: usize) {
        let (at, count) = (*self.at.peek(), self.tabs.peek().len());
        if count < 2 || which >= count {
            return;
        }
        self.tabs.write().remove(which);
        if which < at {
            self.at.set(at - 1);
        } else if which == at {
            let to = at.min(count - 2);
            let tab = self.tabs.peek()[to].clone();
            self.at.set(to);
            self.back.set(tab.back);
            self.show(tab.view);
        }
    }

    /// Opens a note beside the main page.
    fn open_right(mut self, title: &str) {
        self.refresh(title);
        self.drawer.set(false);
        self.focus_mode(false);
        self.naming_right.set(false);
        self.on_right.set(true);
        self.right.set(Some(title.to_string()));
    }

    /// Opens what was dropped on the page beside it. The tab being shown makes way for another note that is open, if there is one.
    fn put_beside(self, title: &str, tab: Option<usize>) {
        let at = *self.at.peek();
        if tab == Some(at) {
            let other = self.tabs.peek().iter().enumerate().position(|(i, t)| i != at && matches!(t.view, View::Note(_)));
            if let Some(i) = other {
                self.switch(i);
            }
        }
        self.open_right(title);
    }

    /// The two notes change places.
    fn swap_sides(mut self) {
        let (View::Note(left), Some(right)) = (self.view.peek().clone(), self.right.peek().clone()) else { return };
        if left == right {
            return;
        }
        // Two tabs never hold the same thing.
        if let Some(i) = self.held(&View::Note(right.clone())) {
            self.tabs.write()[i].view = View::Note(left.clone());
        }
        self.naming_right.set(false);
        self.show(View::Note(right));
        self.right.set(Some(left));
    }

    fn close_right(mut self) {
        document::eval("tide.close('right')");
        self.naming_right.set(false);
        self.on_right.set(false);
        self.right.set(None);
    }

    /// Opens a note or folder in a window of its own.
    fn open_window(self, view: View) {
        saver().flush();
        let folder = match &view { View::Note(t) => self.vault.peek().folder(t).to_string(), _ => String::new() };
        let dom = VirtualDom::new_with_props(Small, SmallProps { start: Start { vault: self.name_now(), view, folder, file: None } });
        let coming = window().new_window(dom, frame(820.0, 860.0));
        dioxus::core::spawn_forever(async move { drop(coming.await) });
    }

    /// The page used last, which is what shortcuts are about.
    fn current(self) -> View {
        match &*self.right.peek() {
            Some(title) if *self.on_right.peek() => View::Note(title.clone()),
            _ => self.view.peek().clone(),
        }
    }

    /// Opens the right-click menu.
    fn ask(mut self, view: View, e: &MouseEvent) {
        e.prevent_default();
        e.stop_propagation();
        if self.lone {
            return;
        }
        let at = e.client_coordinates();
        self.menu.set(Some((view, at.x, at.y)));
    }

    /// Tells the other windows about a change to files.
    fn spread(self, news: Option<News>) {
        if alone() {
            return;
        }
        saver().flush();
        if let Some(news) = news {
            tell(news);
        }
        tell(News::Files(self.vault.peek().dir.clone()));
    }

    /// Reads the whole vault again.
    fn reload(mut self) {
        // A lone file that went away keeps its words, and is written again with the next letter.
        if self.lone {
            return;
        }
        saver().flush();
        let pinned = pins(&self.vault.peek().dir);
        self.pins.set(pinned);
        self.early.write().clear();
        self.loads += 1;
        self.ready.set(false);
    }

    /// Renames a vault, which is its folder.
    fn rename_vault(self, old: &str, name: &str) {
        let new = target(name.trim().trim_start_matches('.'));
        if new.is_empty() || new == old {
            return;
        }
        let (from, to) = (root().join(old), root().join(&new));
        if to.exists() && key(&new) != key(old) {
            return self.refuse(format!("There is already a vault called {new}."));
        }
        saver().flush();
        if let Err(e) = std::fs::rename(&from, &to) {
            return self.refuse(format!("Could not rename {old}. Another program may be using its folder: {e}"));
        }
        if choice("vault").as_deref() == Some(old) {
            remember("vault", &new);
        }
        {
            let mut renamed = RENAMED.lock().unwrap();
            renamed.retain(|r| r.0 != new);
            renamed.push((old.to_string(), new));
        }
        tell(News::Vault(from.clone(), to.clone()));
        self.vault_went(&from, to);
    }

    fn vault_went(mut self, old: &Path, new: PathBuf) {
        if self.vault.peek().dir == old {
            let was = self.name_now();
            self.vault.write().dir = new;
            document::eval(&format!("tide.moved({},{})", json!(was), json!(self.name_now())));
            self.reload();
        }
    }

    /// Something from another window.
    fn learn(mut self, news: News) {
        let here = self.vault.peek().dir.clone();
        match news {
            News::Text(dir, title, text) if dir == here => {
                if !*self.ready.peek() {
                    self.early.write().insert(title.clone());
                }
                self.vault.write().put(&title, &text);
                self.show_text(&title);
            }
            News::Renamed(dir, old, new) if dir == here => self.renamed(|v| match v {
                View::Note(t) if key(t) == key(&old) => Some(View::Note(new.clone())),
                View::Past(t) if key(t) == key(&old) => Some(View::Past(new.clone())),
                _ => None,
            }),
            News::Went(dir, old, new) if dir == here => self.renamed(|v| match v {
                View::Folder(f) => inside(f, &old, &new).map(View::Folder),
                _ => None,
            }),
            News::Gone(dir, view) if dir == here => {
                self.shut(&view);
                self.left(view);
            }
            News::Files(dir) if dir == here => self.reload(),
            News::Vault(old, new) => self.vault_went(&old, new),
            News::Look => {
                self.theme.set(Theme::chosen());
                self.accent.set(Theme::accent());
                self.trim.set(Theme::trim());
                self.face.set(face_now());
                self.size.set(size_now());
                self.icon.set(Mark::chosen());
            }
            News::Quit => {
                saver().flush();
                window().close();
            }
            _ => {}
        }
    }

    /// Note files that another program made, changed or removed, such as one that syncs them.
    fn outside(mut self, paths: Vec<PathBuf>) {
        // From here on, a file that differs from what is held was not written by Tide.
        saver().flush();
        let mut moved = false;
        for path in paths {
            let name = if self.lone { path.file_name() } else { path.file_stem() };
            let Some(title) = name.map(|s| s.to_string_lossy().into_owned()) else { continue };
            let ours = self.vault.peek().notes.contains_key(&key(&title)) && self.vault.peek().path(&title) == path;
            match std::fs::read_to_string(&path) {
                Ok(raw) if ours => {
                    let text = self.vault.peek().taken(raw.clone());
                    if self.vault.peek().text(&title) != text {
                        self.vault.write().put(&title, &text);
                        saver().opened(path, raw);
                        self.show_text(&title);
                    }
                }
                Ok(_) => moved = true,
                Err(e) => moved |= ours && e.kind() == std::io::ErrorKind::NotFound,
            }
        }
        if moved {
            self.reload();
        }
    }

    /// Brings the writing area up to date with a note, if it is open there.
    fn show_text(self, title: &str) {
        let open = matches!(&*self.view.peek(), View::Note(t) if t == title) || self.right.peek().as_deref() == Some(title);
        if open {
            document::eval(&format!("tide.sync({},{},{})", json!(self.name_now()), json!(title), json!(self.vault.peek().text(title))));
        }
    }

    fn shut(self, view: &View) {
        if let View::Note(title) = view {
            document::eval(&format!("tide.shut({},{})", json!(self.name_now()), json!(title)));
        }
    }

    fn delete(mut self, view: View) {
        self.shut(&view);
        let done = match &view {
            View::Note(title) => self.vault.write().trash(saver(), title),
            View::Folder(path) => self.vault.write().remove_folder(path),
            _ => return,
        };
        match done {
            Ok(()) => {
                let dir = self.vault.peek().dir.clone();
                self.pins.set(pins(&dir));
                self.left(view.clone());
                self.spread(Some(News::Gone(dir, view)));
            }
            Err(e) => self.refuse(e),
        }
    }

    /// Follows a new name through every tab and everywhere they have been.
    fn renamed(mut self, change: impl Fn(&View) -> Option<View>) {
        let fix = |v: &mut View| {
            if let Some(new) = change(v) {
                *v = new;
            }
        };
        for tab in self.tabs.write().iter_mut() {
            fix(&mut tab.view);
            tab.back.iter_mut().for_each(fix);
        }
        self.back.write().iter_mut().for_each(fix);
        let mut view = self.view.peek().clone();
        fix(&mut view);
        self.view.set(view);
        let beside = self.right.peek().clone().and_then(|t| change(&View::Note(t)));
        if let Some(View::Note(new)) = beside {
            self.right.set(Some(new));
        }
        self.renaming.set(false);
        self.naming_right.set(false);
    }

    /// Names a page nothing was written on yet. A name already in use opens what has it.
    fn name_new(mut self, old: &str, new: &str, right: bool) {
        let title = target(&new.replace(['[', ']'], ""));
        if title.is_empty() {
            return self.refuse("A name needs at least one letter or number.".into());
        }
        let title = self.vault.peek().name(&title);
        if !self.vault.peek().notes.contains_key(&key(&title)) {
            let folder = self.vault.peek().folder(old).to_string();
            self.vault.write().set_folder(&title, &folder);
            self.typed(&title, String::new());
            self.spread(None);
        }
        if right {
            return self.open_right(&title);
        }
        if self.held(&View::Note(title.clone())).is_some() {
            let at = *self.at.peek();
            self.open_tab(View::Note(title));
            return self.close_tab(at);
        }
        self.show(View::Note(title));
    }

    fn rename_note(mut self, old: &str, new: &str, right: bool) {
        if !self.vault.peek().notes.contains_key(&key(old)) {
            return self.name_new(old, new, right);
        }
        let done = self.vault.write().rename(saver(), old, new);
        match done {
            Ok(new) => {
                let pinned = pins(&self.vault.peek().dir);
                self.pins.set(pinned);
                self.renamed(|v| match v {
                    View::Note(t) if key(t) == key(old) => Some(View::Note(new.clone())),
                    View::Past(t) if key(t) == key(old) => Some(View::Past(new.clone())),
                    _ => None,
                });
                let dir = self.vault.peek().dir.clone();
                self.spread(Some(News::Renamed(dir, old.to_string(), new)));
            }
            Err(e) => self.refuse(e),
        }
    }

    fn rename_folder(mut self, old: &str, new: &str) {
        let done = self.vault.write().rename_folder(saver(), old, new);
        self.folder_went(old, done);
    }

    /// Follows a folder to its new path, or says why it stayed.
    fn folder_went(mut self, old: &str, done: Result<String, String>) {
        let new = match done {
            Ok(new) => new,
            Err(e) => return self.refuse(e),
        };
        self.renamed(|v| match v {
            View::Folder(f) => inside(f, old, &new).map(View::Folder),
            _ => None,
        });
        // Those that were open stay open.
        let place = self.name_now();
        let (was, is) = (format!("{place}/{old}"), format!("{place}/{new}"));
        let all: BTreeSet<String> = self.turned.peek().iter().map(|t| inside(t, &was, &is).unwrap_or(t.clone())).collect();
        remember("turned", &all.iter().cloned().collect::<Vec<_>>().join("|"));
        self.turned.set(all);
        let dir = self.vault.peek().dir.clone();
        self.spread(Some(News::Went(dir, old.to_string(), new)));
    }

    /// Moves a note or a folder into a folder, and opens that one to show it arrived.
    fn move_into(mut self, what: &str, folder: bool, into: &str) {
        let done = if folder {
            self.vault.write().move_folder(saver(), what, into)
        } else {
            self.vault.write().move_note(saver(), what, into).map(|_| String::new())
        };
        let good = done.is_ok();
        if folder {
            self.folder_went(what, done);
        } else if let Err(e) = done {
            self.refuse(e);
        }
        let row = format!("{}/{into}", self.name_now());
        if good && !into.is_empty() && !self.turned.peek().contains(&row) {
            self.turn(&row);
        }
        // Photo links may have changed under the writing area.
        let open: Vec<String> = [Some(self.view.peek().clone()), self.right.peek().clone().map(View::Note)].into_iter().flatten().filter_map(|v| if let View::Note(t) = v { Some(t) } else { None }).collect();
        open.iter().for_each(|t| self.show_text(t));
        if good && !folder {
            self.spread(None);
        }
    }

    /// What the writing area needs to open a note.
    fn page(self, title: &str, right: bool) -> Value {
        let hint = if day_of(title).is_some() { "Write anything. Type / for more." } else { "Notes about this. Type / for more." };
        json!({ "vault": self.name_now(), "title": title, "text": self.vault.peek().text(title), "hint": hint, "slot": if right { "right" } else { "main" } })
    }

    fn move_tab(mut self, from: usize, to: usize) {
        let count = self.tabs.peek().len();
        if from >= count || to >= count || from == to {
            return;
        }
        {
            let mut tabs = self.tabs.write();
            let tab = tabs.remove(from);
            tabs.insert(to, tab);
        }
        let at = *self.at.peek();
        self.at.set(if at == from { to } else if from < at && at <= to { at - 1 } else if to <= at && at < from { at + 1 } else { at });
    }

    /// Makes a folder and opens it with its name ready to be typed.
    fn add_folder(mut self, inside: &str) {
        let base = if inside.is_empty() { "New folder".to_string() } else { format!("{inside}/New folder") };
        let path = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") }).find(|p| !self.vault.peek().folders.contains(p)).unwrap();
        let done = self.vault.write().new_folder(&path);
        match done {
            Ok(()) => {
                self.go(View::Folder(path));
                self.renaming.set(true);
                self.spread(None);
            }
            Err(e) => self.refuse(e),
        }
    }

    /// Leaves a note or folder that is gone, in every tab.
    fn left(self, gone: View) {
        if self.right.peek().clone().map(View::Note) == Some(gone.clone()) {
            self.close_right();
        }
        let here = *self.view.peek() == gone;
        self.renamed(|v| (*v == gone).then(|| View::Note(today().to_string())));
        if here {
            let view = self.view.peek().clone();
            self.show(view);
        }
    }

    fn refuse(mut self, why: String) {
        self.renaming.set(false);
        self.naming_right.set(false);
        self.trouble.write().push(why);
    }

    fn is_turned(self, what: &str) -> bool {
        self.turned.read().contains(what)
    }

    fn turn(mut self, what: &str) {
        let mut all = self.turned.write();
        if !all.remove(what) {
            all.insert(what.to_string());
        }
        remember("turned", &all.iter().cloned().collect::<Vec<_>>().join("|"));
    }

    fn return_back(mut self) {
        let last = self.back.write().pop();
        if let Some(view) = last {
            self.show(view);
        }
    }

    /// Starts on a vault: today's page at once, and `ready` turns on when the rest has loaded.
    fn enter(mut self, name: &str) {
        saver().flush();
        self.vault.set(begin(name));
        let pinned = pins(&self.vault.peek().dir);
        self.pins.set(pinned);
        remember("vault", name);
        self.back.write().clear();
        self.early.write().clear();
        self.close_right();
        self.loads += 1;
        self.ready.set(false);
        self.tabs.set(vec![Tab { view: View::Vaults, back: Vec::new() }]);
        self.at.set(0);
        self.show(View::Note(today().to_string()));
    }

    fn pinned(self, title: &str) -> bool {
        self.pins.read().iter().any(|p| key(p) == key(title))
    }

    /// Pins a note, or takes its pin out.
    fn pin(mut self, title: &str) {
        let done = pin(&self.vault.peek().dir, title);
        match done {
            Ok(all) => {
                self.pins.set(all);
                self.spread(None);
            }
            Err(e) => TROUBLE.lock().unwrap().push(format!("Could not save that bookmark: {e}")),
        }
    }

    fn focus_mode(mut self, on: bool) {
        if *self.calm.peek() != on {
            self.calm.set(on);
            document::eval(&format!("tide.focusing({on})"));
        }
    }

    /// Puts an earlier version back. What it replaces becomes a version too.
    fn restore(self, title: &str, text: String) {
        saver().flush();
        let vault = self.vault.peek();
        let (dir, path, now) = (vault.dir.clone(), vault.path(title), vault.text(title).to_string());
        drop(vault);
        if !now.trim().is_empty() {
            if let Err(e) = keep(&dir, &path, &self.vault.peek().given(&now)) {
                return TROUBLE.lock().unwrap().push(format!("Nothing was changed, because the current version could not be kept: {e}"));
            }
        }
        self.typed(title, text);
        self.show(View::Note(title.to_string()));
    }

    /// Something from the writing area.
    fn heard(self, message: Value) {
        let word = |name: &str| message[name].as_str().unwrap_or_default();
        let (mut vault, title) = (word("vault").to_string(), word("title"));
        for (old, new) in RENAMED.lock().unwrap().iter() {
            if vault == *old {
                vault = new.clone();
            }
        }
        let dir = root().join(&vault);
        if self.lone && !["text", "open", "window", "back", "photo"].contains(&word("kind")) {
            return;
        }
        match word("kind") {
            "text" if vault == self.name_now() => self.typed(title, word("text").to_string()),
            // The last letters typed before moving to another vault.
            "text" => {
                // Its folder is only known from the files there.
                let path = Vault::load(&dir).0.path(title);
                saver().save(&dir, path, word("text").to_string())
            }
            "open" if self.lone => self.beside_it(&target(word("name"))),
            "open" => {
                let name = self.vault.peek().name(&target(word("name")));
                if word("slot") == "right" { self.open_right(&name) } else { self.go(View::Note(name)) }
            }
            // The empty part of the top row moves the window.
            "window" if bare() => match word("act") {
                "drag" => window().drag(),
                _ => window().toggle_maximized(),
            },
            "back" => self.return_back(),
            "tab" => {
                let number = |name: &str| message[name].as_u64().map_or(usize::MAX, |n| n as usize);
                self.move_tab(number("from"), number("to"));
            }
            "beside" => self.put_beside(word("name"), message["tab"].as_u64().map(|n| n as usize)),
            "swap" => self.swap_sides(),
            "open tab" => self.open_tab(View::Note(word("name").to_string())),
            "move note" => self.move_into(word("name"), false, word("into")),
            "move folder" => self.move_into(word("name"), true, word("into")),
            "photo" => {
                let kind = word("type");
                let data = STANDARD.decode(word("data")).map_err(|e| e.to_string());
                match data.and_then(|d| add_photo(&if self.lone { self.vault.peek().photos() } else { dir.join("photos") }, kind, &d).map_err(|e| e.to_string())) {
                    Ok(name) => drop(document::eval(&format!("tide.photo({},{},{})", message["id"], json!(name), json!(self.vault.peek().up(title))))),
                    Err(e) => TROUBLE.lock().unwrap().push(format!("Could not add that photo: {e}")),
                }
            }
            _ => {}
        }
    }

    /// Opens a note linked to from a lone file, if it lies beside that.
    fn beside_it(self, name: &str) {
        let file = self.vault.peek().path("").with_file_name(format!("{name}.md"));
        if !file.is_file() {
            return TROUBLE.lock().unwrap().push(format!("There is no \"{name}.md\" beside this file."));
        }
        let run = std::env::current_exe().and_then(|me| std::process::Command::new(me).arg("--open").arg(root()).arg(&file).spawn());
        if let Err(e) = run {
            TROUBLE.lock().unwrap().push(format!("Could not open {}: {e}", file.display()));
        }
    }

    /// The vault, for something that shows no text.
    fn seen(&self) -> ReadableRef<'_, Signal<Vault>> {
        self.shape.read();
        self.vault.peek()
    }

    fn name_now(self) -> String {
        self.vault.peek().dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())
    }

    fn name(self) -> String {
        self.shape.read();
        self.vault.peek().dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())
    }

    /// One point at the chosen size.
    fn unit(self) -> f64 {
        FACES[*self.face.read()].scale * SIZES[*self.size.read()].1
    }

    fn dress_map(self) {
        let (file, size) = (FACES[*self.face.peek()].file, 15.5 * self.unit() as f32);
        let colors = Theme::with(*self.theme.peek(), *self.accent.peek(), *self.trim.peek()).colors();
        scene(|s| {
            s.stripes = clear_type();
            s.set_font(file, size);
            s.set_colors(colors);
        });
    }

    /// Puts the icon on this window. Windows makes the smaller sizes itself, sharpest from twice as big.
    fn wear(self) {
        let (theme, icon) = (*self.theme.read(), *self.icon.read());
        let window = window();
        let size = |points: f64| (points * window.scale_factor()).round() as u32;
        window.set_window_icon(icon.badge(theme, size(32.0)));
        #[cfg(windows)]
        {
            use dioxus::desktop::tao::platform::windows::WindowExtWindows;
            window.set_taskbar_icon(icon.badge(theme, size(48.0)));
            let dress = icon.dress(theme);
            // The moon is in the name too, as it is not the same on a light taskbar.
            links::wear(format!("{}-{:06x}{}", THEMES[icon.of.unwrap_or(theme)].name, dress[1], if icon.minimal { "-minimal" } else { "" }), dress, !icon.minimal);
        }
    }

    /// Brings the sidebar out if it is away.
    fn reveal(self) {
        let window = window();
        let small = window.inner_size().to_logical::<f64>(window.scale_factor()).width <= 760.0;
        if if small { !*self.drawer.peek() } else { *self.folded.peek() } {
            self.fold();
        }
    }

    fn fold(mut self) {
        if self.small {
            return;
        }
        // A small window slides the sidebar over the page, which is not worth remembering.
        let window = window();
        if window.inner_size().to_logical::<f64>(window.scale_factor()).width <= 760.0 {
            return self.drawer.toggle();
        }
        let to = !*self.folded.peek();
        self.folded.set(to);
        remember("sidebar", if to { "hidden" } else { "shown" });
    }

    /// Reads a page's file again, in case another app changed it.
    fn refresh(mut self, title: &str) {
        let path = self.vault.peek().path(title);
        saver().flush();
        match std::fs::read_to_string(&path) {
            Ok(raw) => {
                let text = self.vault.peek().taken(raw.clone());
                if self.vault.peek().text(title) != text {
                    self.vault.write().put(title, &text);
                }
                saver().opened(path, raw);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => TROUBLE.lock().unwrap().push(format!("Could not read {}: {e}", path.display())),
        }
    }

    fn typed(mut self, title: &str, text: String) {
        if !*self.ready.peek() {
            self.early.write().insert(title.to_string());
        }
        let path = self.vault.peek().path(title);
        self.vault.write().put(title, &text);
        let dir = self.vault.peek().dir.clone();
        if !alone() {
            tell(News::Text(dir.clone(), title.to_string(), text.clone()));
        }
        let text = self.vault.peek().given(&text);
        saver().save(&dir, path, text);
    }
}

/// Where something in a folder is after the folder went from `old` to `new`. Nothing if it was not in there.
fn inside(path: &str, old: &str, new: &str) -> Option<String> {
    path.strip_prefix(old).filter(|r| r.is_empty() || r.starts_with('/')).map(|r| format!("{new}{r}"))
}

/// A vault with only today's page in it.
fn begin(name: &str) -> Vault {
    let mut vault = Vault::new(&root().join(name));
    let title = today().to_string();
    let path = vault.path(&title);
    if let Err(e) = std::fs::create_dir_all(&vault.dir) {
        TROUBLE.lock().unwrap().push(format!("Could not open {}: {e}", vault.dir.display()));
    }
    if let Ok(text) = std::fs::read_to_string(&path) {
        vault.put(&title, &text);
        saver().opened(path, text);
    }
    vault
}

/// What a small window opens on. The folder is for a note not saved yet.
#[derive(Clone, PartialEq)]
struct Start {
    vault: String,
    view: View,
    folder: String,
    /// A file from anywhere to open instead of a note.
    file: Option<PathBuf>,
}

#[component]
fn App() -> Element {
    rsx! { Shell { start: FIRST.get().cloned() } }
}

/// A window with only tabs and a note.
#[component]
fn Small(start: Start) -> Element {
    rsx! { Shell { start } }
}

#[component]
fn Shell(start: Option<Start>) -> Element {
    let app = use_context_provider(|| {
        if std::env::var_os("JOURNAL_TIMING").is_some() {
            eprintln!("first drawing after {:?}", START.get().unwrap().elapsed());
        }
        // The last vault used, or the first there is, or a new one.
        let known = vault_names(root());
        let last = choice("vault").filter(|v| known.contains(v));
        let name = start.as_ref().map(|s| s.vault.clone());
        let alone = start.as_ref().and_then(|s| s.file.as_ref()).and_then(|file| match Vault::alone(root(), file) {
            Ok((vault, raw)) => {
                saver().opened(file.clone(), raw);
                Some(vault)
            }
            Err(why) => {
                TROUBLE.lock().unwrap().push(why);
                None
            }
        });
        let lone = alone.is_some();
        let mut vault = alone.unwrap_or_else(|| begin(&name.or(last).or_else(|| known.first().cloned()).unwrap_or_else(|| "My notes".into())));
        let first = start.as_ref().map_or(View::Note(today().to_string()), |s| s.view.clone());
        if let (Some(start), View::Note(title), false) = (&start, &first, lone) {
            vault.set_folder(title, &start.folder);
            let path = vault.path(title);
            if let Ok(text) = std::fs::read_to_string(&path) {
                vault.put(title, &text);
                saver().opened(path, text);
            }
        }
        let pinned = pins(&vault.dir);
        let side = choice("sidebar width").and_then(|w| w.parse::<f64>().ok()).unwrap_or(SIDE);
        let vault = Signal::new(vault);
        Journal {
            vault,
            shape: Memo::new(move || vault.read().shape),
            view: Signal::new(first.clone()),
            back: Signal::new(Vec::new()),
            early: Signal::new(BTreeSet::new()),
            ready: Signal::new(lone),
            find: Signal::new(String::new()),
            month: Signal::new(today().with_day(1).unwrap()),
            pins: Signal::new(pinned),
            face: Signal::new(face_now()),
            theme: Signal::new(Theme::chosen()),
            accent: Signal::new(Theme::accent()),
            trim: Signal::new(Theme::trim()),
            size: Signal::new(size_now()),
            side: Signal::new(side.clamp(230.0, 440.0)),
            folded: Signal::new(start.is_none() && choice("sidebar").as_deref() == Some("hidden")),
            drawer: Signal::new(false),
            calm: Signal::new(false),
            tabs: Signal::new(vec![Tab { view: first.clone(), back: Vec::new() }]),
            at: Signal::new(0),
            renaming: Signal::new(false),
            naming_right: Signal::new(false),
            right: Signal::new(None),
            split: Signal::new(choice("split").and_then(|s| s.parse::<f64>().ok()).unwrap_or(50.0).clamp(25.0, 70.0)),
            on_right: Signal::new(false),
            trouble: Signal::new(Vec::new()),
            menu: Signal::new(None),
            loads: Signal::new(0),
            small: start.is_some(),
            lone,
            turned: Signal::new(choice("turned").unwrap_or_default().split('|').filter(|s| !s.is_empty()).map(String::from).collect()),
            prompts: Signal::new(choice("prompt").as_deref() != Some("off")),
            icon: Signal::new(Mark::chosen()),
        }
    });
    let mut trouble = app.trouble;
    use_effect(|| window().set_visible(true));
    // Hears what the other windows did.
    use_hook(|| {
        let (to, mut from) = unbounded_channel();
        WINDOWS.lock().unwrap().push((window().id(), to));
        spawn(async move {
            while let Some(news) = from.recv().await {
                app.learn(news);
            }
        });
    });
    use_drop({
        let me = use_hook(|| window().id());
        move || WINDOWS.lock().unwrap().retain(|w| w.0 != me)
    });

    use_hook(|| app.dress_map());
    use_effect(move || app.wear());
    use_effect(move || {
        if *app.ready.read() {
            return;
        }
        spawn(async move {
            let mut app = app;
            let turn = *app.loads.peek();
            let dir = app.vault.peek().dir.clone();
            let from = dir.clone();
            let Ok((mut full, bad)) = tokio::task::spawn_blocking(move || Vault::load(&from)).await else { return };
            // Someone may have moved to another vault meanwhile, or it changed again.
            if app.vault.peek().dir != dir || *app.loads.peek() != turn {
                return;
            }
            for title in app.early.peek().iter() {
                let was = app.vault.peek().folder(title).to_string();
                full.put(title, app.vault.peek().text(title));
                if !was.is_empty() {
                    full.set_folder(title, &was);
                }
            }
            if std::env::var_os("JOURNAL_TIMING").is_some() {
                eprintln!("read {} notes after {:?}", full.notes.len(), START.get().unwrap().elapsed());
            }
            // Blank pages have no file yet that says where they go.
            for tab in app.tabs.peek().iter() {
                if let View::Note(t) = &tab.view {
                    let place = app.vault.peek().folder(t).to_string();
                    if !place.is_empty() && !full.notes.contains_key(&key(t)) {
                        full.set_folder(t, &place);
                    }
                }
            }
            // An open page whose file went away keeps its words. Syncing can take a file away for a moment.
            let beside = app.right.peek().clone();
            let main = match &*app.view.peek() { View::Note(t) => Some(t.clone()), _ => None };
            let open: Vec<String> = main.into_iter().chain(beside).collect();
            for title in &open {
                if full.notes.contains_key(&key(title)) {
                    continue;
                }
                let (was, place) = (app.vault.peek().text(title).to_string(), app.vault.peek().folder(title).to_string());
                if !was.trim().is_empty() {
                    full.put(title, &was);
                    full.set_folder(title, &place);
                }
            }
            app.vault.set(full);
            app.ready.set(true);
            open.iter().for_each(|t| app.show_text(t));
            TROUBLE.lock().unwrap().extend(bad.into_iter().map(|b| format!("Could not read {b}")));
        });
    });
    use_future(move || async move {
        loop {
            let front = FRONT.lock().unwrap().is_none_or(|w| w == window().id());
            let new: Vec<String> = if front { TROUBLE.lock().unwrap().drain(..).collect() } else { Vec::new() };
            if !new.is_empty() {
                trouble.write().extend(new);
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    use_drop({
        let me = use_hook(|| window().id());
        move || {
            let mut front = FRONT.lock().unwrap();
            if *front == Some(me) {
                *front = None;
            }
        }
    });
    use_wry_event_handler(move |event, _| {
        match event {
            AppEvent::WindowEvent { event: WindowEvent::Focused(true), .. } => *FRONT.lock().unwrap() = Some(window().id()),
            AppEvent::WindowEvent { event: WindowEvent::Resized(size), .. } => {
                // Open next time at the size it had before filling the screen.
                if !app.small && !window().is_maximized() && !window().is_minimized() {
                    let size = size.to_logical::<f64>(window().scale_factor());
                    *SIZE.lock().unwrap() = Some((size.width, size.height));
                }
            }
            AppEvent::WindowEvent { event: WindowEvent::CloseRequested, .. } => leave(app.small),
            _ => {}
        }
    });
    use_asset_handler("fonts", |request, responder| {
        let name = request.uri().path().rsplit('/').next().unwrap_or("").trim_end_matches(".ttf");
        let font: &[u8] = if name == "PlexBold" { include_bytes!("../fonts/PlexBold.ttf") } else { FACES.iter().find(|f| f.name == name).unwrap_or(&FACES[0]).file };
        responder.respond(Response::builder().header("Content-Type", "font/ttf").header("Access-Control-Allow-Origin", "*").body(font.to_vec()).unwrap());
    });
    use_asset_handler("photos", move |request, responder| {
        let name = request.uri().path().rsplit('/').next().unwrap_or("").to_string();
        let plain = !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        let file = app.vault.peek().photos().join(&name);
        std::thread::spawn(move || {
            let (code, body) = match std::fs::read(file) {
                Ok(data) if plain => (200, data),
                _ => (404, Vec::new()),
            };
            let kind = match name.rsplit('.').next() { Some("jpg") => "jpeg", Some(k) => k, None => "png" };
            responder.respond(Response::builder().status(code).header("Content-Type", format!("image/{kind}")).body(body).unwrap());
        });
    });
    // Another page starts at its top.
    use_effect(move || {
        app.view.read();
        document::eval("document.querySelector('.halves > .main')?.scrollTo(0,0)");
    });
    // Watches the files, so what another computer wrote shows up by itself.
    use_future(move || async move {
        let mut last: Option<(PathBuf, std::collections::BTreeMap<PathBuf, (std::time::SystemTime, u64)>)> = None;
        loop {
            let dir = app.vault.peek().dir.clone();
            let (from, start) = (dir.clone(), Instant::now());
            let lone = app.vault.peek().lone.as_ref().map(|l| l.path.clone());
            if let Ok(now) = tokio::task::spawn_blocking(move || lone.map_or_else(|| stamps(&from), |file| stamp_of(&file))).await {
                // A vault still loading is looked at next time.
                if *app.ready.peek() && app.vault.peek().dir == dir {
                    if let Some((_, was)) = last.as_ref().filter(|l| l.0 == dir) {
                        let mut changed: Vec<PathBuf> = now.iter().filter(|(p, s)| was.get(*p) != Some(s)).map(|(p, _)| p.clone()).collect();
                        changed.extend(was.keys().filter(|p| !now.contains_key(*p)).cloned());
                        if !changed.is_empty() {
                            app.outside(changed);
                        }
                    }
                    last = Some((dir, now));
                }
            }
            // Rests longer where looking takes long.
            tokio::time::sleep(Duration::from_secs(2).max(start.elapsed() * 20)).await;
        }
    });
    // One line to the writing area for the whole session, so nothing typed is lost between pages.
    use_future(move || async move {
        loop {
            let mut line = document::eval("tide.listen(m=>dioxus.send(m));await new Promise(()=>{})");
            loop {
                match line.recv::<Value>().await {
                    Ok(message) => app.heard(message),
                    Err(e) => {
                        TROUBLE.lock().unwrap().push(format!("The writing area lost touch and is reconnecting: {e}"));
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    // How long a letter takes to be handled, and then to be on the screen.
    use_future(move || async move {
        if std::env::var_os("JOURNAL_TIMING").is_none() {
            return;
        }
        let mut line = document::eval("let a=[],b=[];const mid=l=>l.sort((x,y)=>x-y)[l.length>>1].toFixed(1),top=l=>l[Math.floor(l.length*.95)].toFixed(1);addEventListener('keydown',()=>{const t=performance.now();setTimeout(()=>a.push(performance.now()-t));requestAnimationFrame(()=>setTimeout(()=>{b.push(performance.now()-t);if(b.length>=100){dioxus.send(`key: handled in ${mid(a)} ms (95% under ${top(a)}), shown in ${mid(b)} ms (95% under ${top(b)})`);a=[];b=[]}}))},true);await new Promise(()=>{})");
        while let Ok(said) = line.recv::<String>().await {
            eprintln!("{said}");
        }
    });
    let names = use_memo(move || app.seen().topics().into_iter().map(|t| t.0).collect::<Vec<_>>());
    use_effect(move || {
        document::eval(&format!("tide.names({})", json!(*names.read())));
    });
    let painter = use_hook(paint_thread);
    use_asset_handler("map", move |request, responder| {
        let _ = painter.send((request.uri().path().to_string(), responder));
    });

    // When the box being typed in goes away, keep hearing the shortcuts.
    use_effect(move || {
        app.view.read();
        app.find.read();
        document::eval("setTimeout(()=>{if(document.activeElement===document.body)document.querySelector('.app').focus()},30)");
    });

    let mut app = app;
    let mut grip = use_signal(|| false);
    let mut let_go = move || {
        grip.set(false);
        remember("sidebar width", &format!("{:.0}", app.side.peek()));
    };
    let mut seam = use_signal(|| false);
    let mut seam_done = move || {
        seam.set(false);
        remember("split", &format!("{:.0}", app.split.peek()));
    };
    let place = app.name();
    let beside = app.right.read().clone();
    let view = app.view.read().clone();
    let finding = !app.find.read().trim().is_empty();
    rsx! {
        div {
            class: "app",
            class: if *app.folded.read() { "folded" },
            class: if *app.drawer.read() { "drawer" },
            class: if *app.calm.read() { "calm" },
            class: if grip() { "dragging" },
            class: if bare() { "bare" },
            class: if app.small { "small" },
            class: if app.lone { "lone" },
            style: "--type:{FACES[*app.face.read()].name};--u:{app.unit()}px;--side:{app.side}px;--split:{app.split}%",
            tabindex: "-1",
            onkeydown: move |e| {
                let command = e.modifiers().ctrl() || e.modifiers().meta();
                if e.key() == Key::Escape {
                    app.menu.set(None);
                    return app.focus_mode(false);
                }
                let pressed = match e.key() {
                    Key::Character(c) if command => c.to_lowercase(),
                    Key::ArrowLeft if e.modifiers().alt() => "back".into(),
                    Key::Tab if command => "tab".into(),
                    Key::F2 => "rename".into(),
                    _ => return,
                };
                match pressed.as_str() {
                    "k" if app.small => {}
                    // These are about the vaults.
                    "j" | "w" | "rename" | "d" | "p" | "/" | "," if app.lone => {}
                    "k" => {
                        app.focus_mode(false);
                        app.reveal();
                        document::eval("setTimeout(()=>document.getElementById('find').focus(),40)");
                    }
                    "j" => app.go(View::Note(today().to_string())),
                    "n" => {
                        let folder = match &*app.view.peek() { View::Folder(f) => f.clone(), _ => String::new() };
                        app.new_note(&folder);
                    }
                    "t" => app.new_note(""),
                    "w" if *app.on_right.peek() && app.right.peek().is_some() => app.close_right(),
                    "w" => {
                        let at = *app.at.peek();
                        app.close_tab(at);
                    }
                    "tab" => {
                        let count = app.tabs.peek().len();
                        let step = if e.modifiers().shift() { count - 1 } else { 1 };
                        if count > 1 {
                            let to = (*app.at.peek() + step) % count;
                            app.switch(to);
                        }
                    }
                    "rename" => {
                        let can = match app.current() { View::Note(t) => day_of(&t).is_none(), View::Folder(_) => true, _ => false };
                        let right = *app.on_right.peek() && app.right.peek().is_some();
                        if right { app.naming_right.set(can) } else { app.renaming.set(can) }
                    }
                    "m" => app.go(View::Map),
                    "e" => app.go(View::Export),
                    "o" => app.go(View::Browse),
                    "f" if e.modifiers().shift() => {
                        let on = !*app.calm.peek() && matches!(*app.view.peek(), View::Note(_));
                        app.focus_mode(on);
                    }
                    "h" => {
                        if let View::Note(title) = app.current() {
                            app.go(View::Past(title));
                        }
                    }
                    "/" => {
                        app.go(View::Settings);
                        document::eval("setTimeout(()=>document.getElementById('help')?.scrollIntoView(),60)");
                    }
                    // Ctrl+P is what it used to be.
                    "d" | "p" => {
                        if let View::Note(title) = app.current() {
                            app.pin(&title);
                        }
                    }
                    "," => app.go(View::Settings),
                    "\\" => app.fold(),
                    "back" => app.return_back(),
                    _ => return,
                }
                e.prevent_default();
            },
            style { "{Theme::with(*app.theme.read(), *app.accent.read(), *app.trim.read()).css()}" }
            svg { class: "sea", view_box: "0 0 1200 120", preserve_aspect_ratio: "none", "aria-hidden": "true",
                path { d: "M-200 60 C-100 20 0 20 100 52 S300 92 420 58 S640 14 780 50 S1000 88 1120 54 S1300 24 1400 50 V120 H-200Z" }
                path { d: "M-200 74 C-80 104 40 100 160 74 S380 40 520 72 S760 108 900 76 S1120 46 1240 74 S1360 92 1400 84 V120 H-200Z" }
                path { d: "M-200 100 C-60 78 60 80 200 98 S460 116 600 98 S860 78 1000 96 S1240 112 1400 94 V120 H-200Z" }
            }
            if bare() { Edge {} }
            if !app.small { Side {} }
            div {
                class: "grip",
                title: "Drag to resize, double-click to reset",
                onpointerdown: move |e| { e.prevent_default(); grip.set(true) },
                ondoubleclick: move |_| { app.side.set(SIDE); let_go() },
            }
            // Only there during a drag, so moving the mouse costs nothing the rest of the time.
            if grip() {
                div {
                    class: "pull",
                    onpointermove: move |e| {
                        if e.held_buttons().is_empty() {
                            return let_go();
                        }
                        app.side.set(e.client_coordinates().x.clamp(230.0, 440.0));
                    },
                    onpointerup: move |_| let_go(),
                }
            }
            div { class: "shade", onclick: move |_| app.drawer.set(false) }
            div { class: "stage",
                button { class: "icon menu", "aria-label": "Show sidebar", title: "Ctrl+\\", onclick: move |_| app.fold(), Icon { shape: "M4 7h16M4 12h16M4 17h16" } }
                Tabs {}
                div { class: "halves",
                div { class: "main", onpointerdown: move |_| app.on_right.set(false),
                if finding {
                    Found {}
                } else {
                    match view {
                        View::Note(title) => rsx! { Sheet { key: "{place}/{title}", title, right: false } },
                        View::Folder(path) => rsx! { FolderView { key: "{path}", path } },
                        View::Map => rsx! { MapView {} },
                        View::Browse => rsx! { Browse {} },
                        View::Past(title) => rsx! { Past { key: "{place}/{title}", title } },
                        View::Vaults => rsx! { VaultsView {} },
                        View::Export => rsx! { ExportView {} },
                        View::Cloud => rsx! { CloudView {} },
                        View::Settings => rsx! { SettingsView {} },
                    }
                }
                }
                if let Some(title) = beside {
                    div { class: "seam", title: "Drag to resize, double-click to reset",
                        onpointerdown: move |e| { e.prevent_default(); seam.set(true) },
                        ondoubleclick: move |_| { app.split.set(50.0); remember("split", "50") },
                    }
                    div { class: "main right", onpointerdown: move |_| app.on_right.set(true),
                        // A key only counts in a list. Without one, another note here would get its title over the words of the last.
                        for title in [title] { Sheet { key: "{place}/{title}", title: title.clone(), right: true } }
                    }
                }
                }
            }
            if seam() {
                div {
                    class: "pull",
                    onpointermove: move |e| {
                        if e.held_buttons().is_empty() {
                            return seam_done();
                        }
                        let all = window().inner_size().to_logical::<f64>(window().scale_factor()).width;
                        let from = if app.small || *app.folded.peek() || all <= 760.0 { 0.0 } else { *app.side.peek() };
                        app.split.set(((all - e.client_coordinates().x) / (all - from) * 100.0).clamp(25.0, 70.0));
                    },
                    onpointerup: move |_| seam_done(),
                }
            }
            Menu {}
            if !trouble.read().is_empty() {
                div { class: "bad", role: "alert",
                    for line in trouble.read().iter().rev().take(3) { div { "{line}" } }
                    button { onclick: move |_| trouble.write().clear(), "Dismiss" }
                }
            }
        }
    }
}

#[component]
fn Icon(shape: &'static str) -> Element {
    rsx! { svg { view_box: "0 0 24 24", "aria-hidden": "true", path { d: shape } } }
}

const SUN: &str = "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 3v1.5M12 19.500v1.500M3 12h1.500M19.500 12h1.500M5.600 5.600l1.100 1.100M17.300 17.300l1.100 1.100M5.600 18.400l1.100-1.100M17.300 6.700l1.100-1.100";
const PEN: &str = "M4 20h4L19 9l-4-4L4 16zM13 7l4 4";
const STACK: &str = "M6 4h12v16H6zM9 8.500h6M9 12h6M9 15.500h3";
const FOLDER: &str = "M3 7a2 2 0 0 1 2-2h4l2 2.500h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
const PLUS_FOLDER: &str = "M3 7a2 2 0 0 1 2-2h4l2 2.500h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12 10.500v5M9.500 13h5";
const OUT: &str = "M12 15V4M8 8l4-4 4 4M5 14v5h14v-5";
const DIALS: &str = "M4 8h9M17 8h3M15 6v4M4 16h3M11 16h9M9 14v4";
const RIBBON: &str = "M7 4h10v16l-5-4-5 4z";
const SWAP: &str = "M8 5L4 9l4 4M4 9h13M16 11l4 4-4 4M20 15H7";
const CROSS: &str = "M7 7l10 10M17 7L7 17";
const PAST: &str = "M4 12a8 8 0 1 0 2.500-5.800M4 4v4.500h4.500M12 8v4.500l3 1.800";
const CHEVRON: &str = "M9 6l6 6-6 6";

/// What a view is called on its tab.
fn label(view: &View) -> String {
    match view {
        // The whole date and time would be cut off before the part that differs.
        View::Note(t) if chrono::NaiveDateTime::parse_from_str(t, TIMED).is_ok() => format!("Note {}", t.rsplit(' ').next().unwrap_or(t)),
        View::Note(t) => day_of(t).map_or(t.clone(), |d| if d == today() { "Today".into() } else { d.format("%b %-d, %Y").to_string() }),
        View::Past(t) => format!("Versions of {t}"),
        View::Folder(f) => f.rsplit('/').next().unwrap_or(f).into(),
        View::Map => "Brain map".into(),
        View::Browse => "All notes".into(),
        View::Vaults => "Vaults".into(),
        View::Export => "Export".into(),
        View::Cloud => "Cloud sync".into(),
        View::Settings => "Settings".into(),
    }
}

/// The window's own buttons, and a thin top edge to resize by. The other edges are Windows' own.
#[component]
fn Edge() -> Element {
    let app = use_context::<Journal>();
    let mut full = use_signal(|| false);
    use_wry_event_handler(move |event, _| {
        if let AppEvent::WindowEvent { event: WindowEvent::Resized(_), .. } = event {
            let now = window().is_maximized();
            if now != *full.peek() {
                full.set(now);
            }
        }
    });
    let (word, shape) = if full() { ("Restore", "M10 7h7v7M7 10h7v7H7z") } else { ("Maximize", "M7.500 7.500h9v9h-9z") };
    rsx! {
        if !full() {
            for (side, way) in [("up", ResizeDirection::North), ("up left", ResizeDirection::NorthWest), ("up right", ResizeDirection::NorthEast)] {
                div { class: "edge {side}", onmousedown: move |e| { e.prevent_default(); _ = window().drag_resize_window(way); } }
            }
        }
        div { class: "strip" }
        div { class: "frame",
            button { class: "icon", tabindex: "-1", "aria-label": "Minimize", title: "Minimize", onclick: move |_| window().set_minimized(true), Icon { shape: "M7 12h10" } }
            button { class: "icon", tabindex: "-1", "aria-label": "{word}", title: "{word}", onclick: move |_| window().toggle_maximized(),
                Icon { shape }
            }
            button { class: "icon close", tabindex: "-1", "aria-label": "Close", title: "Close", onclick: move |_| { leave(app.small); window().close() }, Icon { shape: CROSS } }
        }
    }
}

#[component]
fn Tabs() -> Element {
    let app = use_context::<Journal>();
    let at = *app.at.read();
    // A tab that holds a note can also be dragged into a folder.
    let names: Vec<(String, Option<String>, Option<String>, String, View)> = app.tabs.read().iter().map(|t| {
        let note = match &t.view { View::Note(n) if !app.lone && kind_of(n) == Kind::Page && day_of(n).is_none() => Some(n.clone()), _ => None };
        let home = note.as_ref().map_or(String::new(), |n| app.seen().folder(n).to_string());
        let open = match &t.view { View::Note(n) if !app.lone => Some(n.clone()), _ => None };
        (label(&t.view), note, open, home, t.view.clone())
    }).collect();
    let many = names.len() > 1;
    use_effect(move || {
        app.at.read();
        document::eval("setTimeout(()=>document.querySelector('.tab.here')?.scrollIntoView({block:'nearest',inline:'nearest'}),30)");
    });
    rsx! {
        div { class: "tabs", role: "tablist",
            button { class: "icon before", "aria-label": "Back", title: "Back (Alt+Left)", disabled: app.back.read().is_empty(), onclick: move |_| app.return_back(), Icon { shape: "M15 6l-6 6 6 6" } }
            for (i, (name, note, open, home, view)) in names.into_iter().enumerate() {
                div { class: "tab", class: if i == at { "here" }, "data-tab": "{i}", "data-note": note, "data-open": open, "data-home": "{home}",
                    oncontextmenu: move |e: MouseEvent| if matches!(view, View::Note(_) | View::Folder(_)) { app.ask(view.clone(), &e) },
                    onmousedown: move |e| if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Auxiliary) { e.prevent_default(); app.close_tab(i) },
                    button { class: "name", role: "tab", "aria-selected": "{i == at}", title: "{name}", onclick: move |_| if i != at { app.switch(i) }, "{name}" }
                    if many { button { class: "shut", "aria-label": "Close {name}", title: "Close (Ctrl+W)", onclick: move |_| app.close_tab(i), Icon { shape: CROSS } } }
                }
            }
            if !app.lone { button { class: "icon", "aria-label": "New tab", title: "New tab (Ctrl+T)", onclick: move |_| app.new_note(""), Icon { shape: "M12 6v12M6 12h12" } } }
        }
    }
}

/// The folders in a folder, each opening in place, and then its notes, all by name so they stay put.
#[component]
fn Tree(folder: String, depth: usize) -> Element {
    let app = use_context::<Journal>();
    let vault = app.seen();
    let place = app.name();
    let folders = vault.folders_in(&folder);
    // Pinned ones are just above.
    let mut notes: Vec<String> = vault.notes_in(&folder).into_iter().map(|n| n.title.clone()).filter(|n| depth > 0 || !app.pinned(n)).collect();
    notes.sort_by_key(|n| key(n));
    let more = notes.len().saturating_sub(200);
    let view = app.view.read().clone();
    let inset = format!("padding-left:{}px", 10 + depth * 18);
    rsx! {
        for path in folders {
            div { key: "{path}",
                div { class: "row dir", class: if view == View::Folder(path.clone()) { "here" }, style: "{inset}", "data-folder": "{path}", "data-home": "{folder}", "data-into": "{path}",
                    oncontextmenu: { let path = path.clone(); move |e: MouseEvent| app.ask(View::Folder(path.clone()), &e) },
                    button {
                        class: "slot chev",
                        "aria-label": "Open or close",
                        "aria-expanded": if app.is_turned(&format!("{place}/{path}")) { "true" } else { "false" },
                        onclick: { let what = format!("{place}/{path}"); move |_| app.turn(&what) },
                        Icon { shape: CHEVRON }
                    }
                    button {
                        class: "name",
                        onclick: { let (path, what) = (path.clone(), format!("{place}/{path}")); move |e: MouseEvent| {
                            if !app.is_turned(&what) {
                                app.turn(&what);
                            }
                            app.visit(View::Folder(path.clone()), &e);
                        } },
                        {path.rsplit('/').next().unwrap_or(&path).to_string()}
                    }
                }
                if app.is_turned(&format!("{place}/{path}")) {
                    Tree { folder: path.clone(), depth: depth + 1 }
                }
            }
        }
        for name in notes.into_iter().take(200) {
            button {
                key: "{name}",
                class: "row",
                class: if view == View::Note(name.clone()) { "here" },
                style: "{inset}",
                title: "{name}",
                "data-note": "{name}",
                "data-home": "{folder}",
                "data-into": "{folder}",
                oncontextmenu: { let name = name.clone(); move |e: MouseEvent| app.ask(View::Note(name.clone()), &e) },
                onclick: { let name = name.clone(); move |e: MouseEvent| app.visit(View::Note(name.clone()), &e) },
                i { class: "slot" }
                span { "{name}" }
            }
        }
        if more > 0 {
            button { class: "row faded", style: "{inset}", onclick: { let folder = folder.clone(); move |e: MouseEvent| app.visit(if folder.is_empty() { View::Browse } else { View::Folder(folder.clone()) }, &e) }, i { class: "slot" } span { "{more} more" } }
        }
    }
}

/// A small picture of what the map holds, and the way to it.
#[component]
fn MapCard() -> Element {
    let app = use_context::<Journal>();
    let top = use_memo(move || app.seen().topics().into_iter().take(18).map(|t| t.0).collect::<Vec<_>>());
    let spots: Vec<(f32, f32, f32, Kind)> = top.read().iter().enumerate().map(|(i, name)| {
        let (out, spin) = (((i as f32 + 0.6) / 18.0).sqrt(), i as f32 * 2.399_963 + 0.6);
        (124.0 + out * 112.0 * spin.cos(), 38.0 + out * 30.0 * spin.sin(), 6.2 - 0.22 * i as f32, kind_of(name))
    }).collect();
    // Each joins the two nearest that came before it.
    let mut lines = String::new();
    for (i, a) in spots.iter().enumerate() {
        let mut near: Vec<_> = spots[..i].iter().collect();
        near.sort_by(|p, q| (p.0 - a.0).hypot(p.1 - a.1).total_cmp(&(q.0 - a.0).hypot(q.1 - a.1)));
        for b in near.into_iter().take(2) {
            // A slight bend, like the lines on the map.
            let (mx, my) = ((a.0 + b.0) / 2.0 - (b.1 - a.1) * 0.12, (a.1 + b.1) / 2.0 + (b.0 - a.0) * 0.12);
            lines += &format!("M{:.1} {:.1}Q{mx:.1} {my:.1} {:.1} {:.1}", a.0, a.1, b.0, b.1);
        }
    }
    // As a finished picture it is painted once, not at every letter typed.
    let theme = Theme::with(*app.theme.read(), *app.accent.read(), *app.trim.read());
    let dots: String = spots.iter().map(|(x, y, r, kind)| {
        let color = match kind { Kind::Person => theme.person, Kind::Tag => theme.tag, _ => theme.page };
        format!("<circle cx='{x:.1}' cy='{y:.1}' r='{:.1}' fill='#{color:06x}' opacity='.16'/><circle cx='{x:.1}' cy='{y:.1}' r='{r:.1}' fill='#{color:06x}'/><circle cx='{:.1}' cy='{:.1}' r='{:.1}' fill='#fff' opacity='.16'/>", r * 1.9, x - r * 0.2, y - r * 0.25, r * 0.55)
    }).collect();
    let drawing = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 248 76'><path d='{lines}' fill='none' stroke='#{:06x}' stroke-width='.7' opacity='.35'/>{dots}</svg>", theme.soft);
    let picture = format!("data:image/svg+xml;base64,{}", STANDARD.encode(drawing));
    let here = *app.view.read() == View::Map;
    rsx! {
        button { class: "mapcard", class: if here { "here" }, title: "Brain map (Ctrl+M)", onclick: move |e| app.visit(View::Map, &e),
            img { src: "{picture}", alt: "", draggable: "false" }
            span { "Brain map" }
        }
    }
}

#[component]
fn Side() -> Element {
    let mut app = use_context::<Journal>();
    let view = app.view.read().clone();
    let pinned = app.pins.read().clone();
    let bare = pinned.is_empty() && app.seen().folders.is_empty() && app.seen().notes_in("").is_empty();
    // The box holds its own text, so empty it when the search is over.
    let cleared = use_memo(move || app.find.read().is_empty());
    use_effect(move || {
        if cleared() {
            document::eval("document.getElementById('find').value=''");
        }
    });
    let places = [("Today", Some(View::Note(today().to_string())), "Ctrl+J", SUN), ("New note", None, "Ctrl+N", PEN), ("All notes", Some(View::Browse), "Ctrl+O", STACK)];
    rsx! {
        div { class: "side", "data-into": "",
            div { class: "head",
                button { class: "vault", title: "Switch vault", onclick: move |_| app.go(View::Vaults),
                    span { "{app.name()}" }
                    Icon { shape: "M6 9l6 6 6-6" }
                }
                button { class: "icon", "aria-label": "Hide sidebar", title: "Hide (Ctrl+\\)", onclick: move |_| app.fold(), Icon { shape: "M11 6l-6 6 6 6M18 6l-6 6 6 6" } }
            }
            div { class: "start",
                label { class: "seek", title: "Ctrl+K",
                    Icon { shape: "M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12M15.500 15.500L20 20" }
                    input {
                        id: "find",
                        placeholder: "Search",
                        "aria-label": "Search",
                        autocomplete: "off",
                        oninput: move |e| app.find.set(e.value()),
                        onkeydown: move |e| match e.key() {
                            Key::Escape => app.find.set(String::new()),
                            // In a small window the results are behind the sidebar.
                            Key::Enter => app.drawer.set(false),
                            _ => {}
                        },
                    }
                }
                div { class: "nav",
                    for (name, to, keys, shape) in places {
                        button { class: "row", class: if to.as_ref() == Some(&view) { "here" }, title: keys, "data-open": match &to { Some(View::Note(day)) => Some(day.clone()), _ => None }, onclick: move |e: MouseEvent| if let Some(to) = &to { app.visit(to.clone(), &e) } else { app.new_note("") }, i { class: "slot", Icon { shape } } span { "{name}" } }
                    }
                }
                Calendar {}
                div { class: "label",
                    span { "Notes" }
                    button { class: "icon", "aria-label": "New folder", title: "New folder", onclick: move |_| app.add_folder(""), Icon { shape: PLUS_FOLDER } }
                }
            }
            div { class: "list",
                if bare {
                    div { class: "none", "Notes you make show up here." }
                }
                for name in pinned {
                    button {
                        key: "{name}",
                        class: "row",
                        class: if matches!(&view, View::Note(t) if key(t) == key(&name)) { "here" },
                        title: "{name}",
                        "data-note": (day_of(&name).is_none() && kind_of(&name) == Kind::Page).then(|| name.clone()),
                        "data-home": app.seen().folder(&name).to_string(),
                        oncontextmenu: { let name = name.clone(); move |e: MouseEvent| app.ask(View::Note(name.clone()), &e) },
                        onclick: { let name = name.clone(); move |e: MouseEvent| app.visit(View::Note(name.clone()), &e) },
                        i { class: "slot pinned", Icon { shape: RIBBON } }
                        span { match day_of(&name) { Some(d) => d.format("%B %-d, %Y").to_string(), None => name.clone() } }
                    }
                }
                Tree { folder: "", depth: 0 }
            }
            MapCard {}
            div { class: "foot",
                button { class: "row", class: if view == View::Settings { "here" }, title: "Ctrl+,", onclick: move |e: MouseEvent| app.visit(View::Settings, &e), i { class: "slot", Icon { shape: DIALS } } span { "Settings" } }
                button { class: "row", class: if view == View::Export { "here" }, title: "Ctrl+E", onclick: move |e: MouseEvent| app.visit(View::Export, &e), i { class: "slot", Icon { shape: OUT } } span { "Export" } }
            }
        }
    }
}

/// A title that turns into a box when clicked.
#[component]
fn Name(text: String, class: String, naming: Signal<bool>, save: EventHandler<String>) -> Element {
    let mut naming = naming;
    let mut draft = use_signal(String::new);
    if !*naming.read() {
        return rsx! { h1 { button { class: "name {class}", class: if untitled(&text) { "unnamed" }, title: if untitled(&text) { "Name it (F2)" } else { "Rename (F2)" }, onclick: move |_| naming.set(true), "{text}" } } };
    }
    let mut finish = {
        let text = text.clone();
        move || {
            // Enter also takes the box away, which counts as leaving it.
            if !*naming.peek() {
                return;
            }
            let new = draft.peek().trim().to_string();
            if new.is_empty() || new == text {
                naming.set(false);
            } else {
                save.call(new);
            }
        }
    };
    rsx! {
        input {
            id: "rename",
            class: "title {class}",
            "aria-label": "New name",
            autocomplete: "off",
            initial_value: if untitled(&text) { "" } else { "{text}" },
            placeholder: "Name this note",
            onmounted: { let text = text.clone(); move |_| { draft.set(text.clone()); document::eval("const r=document.getElementById('rename');r.focus();r.select();"); } },
            oninput: move |e| draft.set(e.value()),
            onblur: { let mut finish = finish.clone(); move |_| finish() },
            onkeydown: move |e| match e.key() {
                Key::Enter => finish(),
                Key::Escape => naming.set(false),
                _ => {}
            },
        }
    }
}

/// The folders a page is in, each a way back up.
#[component]
fn Path_(folder: String) -> Element {
    let app = use_context::<Journal>();
    let parts: Vec<(String, String)> = folder.match_indices('/').map(|m| m.0).chain([folder.len()]).map(|end| (folder[..end].to_string(), folder[..end].rsplit('/').next().unwrap_or("").to_string())).filter(|p| !p.1.is_empty()).collect();
    rsx! {
        if !parts.is_empty() {
            div { class: "way-up",
                for (path, name) in parts {
                    button { onclick: move |e| app.visit(View::Folder(path.clone()), &e), "{name}" }
                }
            }
        }
    }
}

#[component]
fn FolderView(path: String) -> Element {
    let app = use_context::<Journal>();
    let vault = app.seen();
    let (up, name) = path.rsplit_once('/').unwrap_or(("", &path));
    let folders = vault.folders_in(&path);
    let notes: Vec<String> = vault.notes_in(&path).into_iter().map(|n| n.title.clone()).collect();
    let (count, inside) = (notes.len(), folders.len());
    rsx! {
        div { class: "sheet wide",
            Path_ { folder: up.to_string() }
            Name { text: name.to_string(), class: "", naming: app.renaming, save: { let path = path.clone(); move |new: String| app.rename_folder(&path, &new) } }
            p { class: "under", "{count} " if count == 1 { "note" } else { "notes" } if inside > 0 { ", {inside} " if inside == 1 { "folder" } else { "folders" } } }
            div { class: "bar",
                button { class: "act", onclick: { let path = path.clone(); move |_| app.new_note(&path) }, "New note here" }
                button { class: "quiet", onclick: { let path = path.clone(); move |_| app.add_folder(&path) }, "New folder" }
                if count + inside == 0 {
                    button { class: "quiet", onclick: { let path = path.clone(); move |_| app.delete(View::Folder(path.clone())) }, "Delete folder" }
                }
            }
            if inside > 0 {
                div { class: "cards",
                    for f in folders {
                        button { key: "{f}", "data-folder": "{f}", "data-home": "{path}", "data-into": "{f}", oncontextmenu: { let f = f.clone(); move |e: MouseEvent| app.ask(View::Folder(f.clone()), &e) }, onclick: { let f = f.clone(); move |e: MouseEvent| app.visit(View::Folder(f.clone()), &e) }, Icon { shape: FOLDER } {f.rsplit('/').next().unwrap_or(&f).to_string()} }
                    }
                }
            }
            Cards { names: notes }
        }
    }
}

/// How long ago, in words.
fn ago(time: SystemTime) -> String {
    let minutes = time.elapsed().map_or(0, |t| t.as_secs() / 60);
    let day = chrono::DateTime::<Local>::from(time).date_naive();
    match (today() - day).num_days() {
        _ if minutes < 2 => "Just now".into(),
        _ if minutes < 60 => format!("{minutes} minutes ago"),
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n if n < 7 => format!("{n} days ago"),
        _ => day.format("%b %-d, %Y").to_string(),
    }
}

/// Notes, people and tags, each with how it starts, where it is and when it last changed.
#[component]
fn Cards(names: Vec<String>) -> Element {
    let app = use_context::<Journal>();
    let vault = app.seen();
    let cards: Vec<(String, String, String, String, bool)> = names.into_iter().map(|name| {
        let start: Vec<String> = vault.text(&name).lines().map(plain).filter(|l| !l.is_empty()).take(4).collect();
        let start = start.join("  ").replace("[[", "").replace("]]", "").chars().take(150).collect();
        let folder = vault.folder(&name).to_string();
        let mut foot: Vec<String> = Vec::new();
        if !folder.is_empty() {
            foot.push(folder.replace('/', " / "));
        }
        foot.extend(vault.changed(&name).map(ago));
        match vault.mentioned(&name) {
            0 => {}
            1 => foot.push("1 mention".into()),
            n => foot.push(format!("{n} mentions")),
        }
        // Only what has a file can be moved.
        let real = kind_of(&name) == Kind::Page && vault.notes.contains_key(&key(&name));
        (name, start, folder, foot.join("  \u{b7}  "), real)
    }).collect();
    rsx! {
        div { class: "topics",
            for (name, start, folder, foot, real) in cards {
                button {
                    key: "{name}",
                    title: "{name}",
                    "data-note": real.then(|| name.clone()),
                    "data-home": "{folder}",
                    oncontextmenu: { let name = name.clone(); move |e: MouseEvent| app.ask(View::Note(name.clone()), &e) },
                    onclick: { let name = name.clone(); move |e: MouseEvent| app.visit(View::Note(name.clone()), &e) },
                    b { class: "{kind_of(&name):?}", "{name}" }
                    if !start.is_empty() { p { "{start}" } }
                    i { "{foot}" }
                }
            }
        }
    }
}

/// Picks a folder to move something into, or makes one.
#[component]
fn Move(what: View, done: EventHandler<()>) -> Element {
    let app = use_context::<Journal>();
    let mut place = use_signal(String::new);
    let me = use_signal(|| what.clone());
    let put = move |folder: String| {
        match &*me.peek() {
            View::Note(title) => app.move_into(title, false, &brain::clean(&folder)),
            View::Folder(path) => app.move_into(path, true, &brain::clean(&folder)),
            _ => {}
        }
        done.call(());
    };
    let (now, own) = match &what {
        View::Folder(path) => (path.rsplit_once('/').map_or(String::new(), |p| p.0.to_string()), Some(path.clone())),
        View::Note(title) => (app.seen().folder(title).to_string(), None),
        _ => (String::new(), None),
    };
    // A folder cannot go into itself.
    let fits = |f: &String| *f != now && own.as_ref().is_none_or(|own| inside(f, own, "").is_none());
    let folders: Vec<String> = app.seen().folders.iter().filter(|f| fits(f) && key(f).contains(&key(place.read().trim()))).cloned().collect();
    rsx! {
        form { onsubmit: move |e| { e.prevent_default(); let to = place.peek().trim().to_string(); if !to.is_empty() { put(to) } },
            input { id: "place", class: "find", placeholder: "Find or name a folder", "aria-label": "Folder", autocomplete: "off", onmounted: move |_| { document::eval("document.getElementById('place').focus()"); }, oninput: move |e| place.set(e.value()) }
        }
        div { class: "places",
            if !now.is_empty() { button { onclick: move |_| put(String::new()), "No folder" } }
            for f in folders { button { key: "{f}", onclick: { let f = f.clone(); move |_| put(f.clone()) }, {f.replace('/', " / ")} } }
            if !place.read().trim().is_empty() { button { onclick: move |_| { let to = place.peek().clone(); put(to) }, "Make \"{place.read().trim()}\"" } }
        }
    }
}

/// Less common things to do with a note.
#[component]
fn More(title: String, right: bool) -> Element {
    let mut app = use_context::<Journal>();
    let mut open = use_signal(|| false);
    let mut moving = use_signal(|| false);
    let mut sure = use_signal(|| false);
    let day = day_of(&title).is_some();
    let me = use_signal(|| title.clone());
    let mut shut = move || { open.set(false); moving.set(false); sure.set(false) };
    rsx! {
        div { class: "more-menu",
            button { class: "icon", "aria-label": "More", "aria-expanded": "{open}", title: "More", onclick: move |_| if open() { shut() } else { open.set(true) }, Icon { shape: "M6 12h.01M12 12h.01M18 12h.01" } }
            if open() {
                div { class: "veil", onclick: move |_| shut() }
                div { class: "pop",
                    if moving() {
                        Move { what: View::Note(title.clone()), done: move |_| shut() }
                    } else {
                        if right {
                            button { onclick: move |_| { let title = me.peek().clone(); app.close_right(); app.open_tab(View::Note(title)) }, "Make it a tab" }
                        } else {
                            button { onclick: move |_| { shut(); app.open_right(&me.peek()) }, "Open to the right" }
                        }
                        button { onclick: move |_| { shut(); app.open_window(View::Note(me.peek().clone())) }, "Open in new window" }
                        hr {}
                        if !day {
                            button { onclick: move |_| { shut(); if right { app.naming_right.set(true) } else { app.renaming.set(true) } }, "Rename" kbd { "F2" } }
                            if kind_of(&title) == Kind::Page { button { onclick: move |_| moving.set(true), "Move to a folder" } }
                        }
                        button { onclick: move |_| { let title = me.peek().clone(); shut(); app.go(View::Past(title)) }, "Earlier versions" kbd { "Ctrl+H" } }
                        hr {}
                        button { class: "danger", onclick: move |_| if sure() { app.delete(View::Note(me.peek().clone())) } else { sure.set(true) }, if sure() { "Click again to delete" } else { "Delete" } }
                    }
                }
            }
        }
    }
}

/// The right-click menu of whatever was clicked.
#[component]
fn Menu() -> Element {
    let mut app = use_context::<Journal>();
    let asked = app.menu.read().clone();
    rsx! {
        for (what, x, y) in asked {
            div { key: "{x} {y}",
                div { class: "veil over", onpointerdown: move |_| app.menu.set(None), oncontextmenu: move |e: MouseEvent| { e.prevent_default(); app.menu.set(None) } }
                Choices { what, x, y }
            }
        }
    }
}

#[component]
fn Choices(what: View, x: f64, y: f64) -> Element {
    let mut app = use_context::<Journal>();
    let mut moving = use_signal(|| false);
    let mut sure = use_signal(|| false);
    let me = use_signal(|| what.clone());
    let mut shut = move || app.menu.set(None);
    let it = move || me.peek().clone();
    // Never past an edge of the window, also when it grows.
    use_effect(move || {
        moving();
        document::eval(&format!("const p=document.querySelector('.pop.at');if(p){{p.style.left=Math.max(6,Math.min({x},innerWidth-p.offsetWidth-6))+'px';p.style.top=Math.max(6,Math.min({y},innerHeight-p.offsetHeight-6))+'px';p.style.visibility='visible'}}"));
    });
    let title = match &what { View::Note(t) => t.clone(), _ => String::new() };
    let folder = matches!(what, View::Folder(_));
    // Things only mentioned so far have no file to move or delete.
    let real = folder || app.seen().notes.contains_key(&key(&title));
    let fixed = !folder && day_of(&title).is_some();
    rsx! {
        div { class: "pop at", role: "menu", oncontextmenu: move |e: MouseEvent| e.prevent_default(),
            if moving() {
                Move { what: what.clone(), done: move |_| shut() }
            } else {
                button { onclick: move |_| { shut(); app.open_tab(it()) }, "Open in new tab" }
                if !folder { button { onclick: move |_| { shut(); app.open_right(&title) }, "Open to the right" } }
                button { onclick: move |_| { shut(); app.open_window(it()) }, "Open in new window" }
                hr {}
                if folder {
                    button { onclick: move |_| { shut(); if let View::Folder(f) = it() { app.new_note(&f) } }, "New note here" }
                    button { onclick: move |_| { shut(); if let View::Folder(f) = it() { app.add_folder(&f) } }, "New folder inside" }
                } else if real {
                    button { onclick: move |_| { shut(); if let View::Note(t) = it() { app.pin(&t) } }, if matches!(&what, View::Note(t) if app.pinned(t)) { "Remove bookmark" } else { "Bookmark" } }
                }
                if !fixed && real {
                    button { onclick: move |_| { shut(); app.go(it()); app.renaming.set(true) }, "Rename" }
                    if folder || matches!(&what, View::Note(t) if kind_of(t) == Kind::Page) { button { onclick: move |_| moving.set(true), "Move to a folder" } }
                }
                if !folder && real {
                    button { onclick: move |_| { shut(); if let View::Note(t) = it() { app.go(View::Past(t)) } }, "Earlier versions" }
                }
                if real {
                    hr {}
                    button { class: "danger", onclick: move |_| if sure() { shut(); app.delete(it()) } else { sure.set(true) }, if sure() { "Click again to delete" } else { "Delete" } }
                }
            }
        }
    }
}

/// Everything there is: notes, people, tags and days.
#[component]
fn Browse() -> Element {
    let app = use_context::<Journal>();
    let mut tab = use_signal(|| 0usize);
    let mut order = use_signal(|| 0usize);
    let mut part = use_signal(String::new);
    let want = part.read().trim().to_lowercase();
    let vault = app.seen();
    let mut all: Vec<(String, usize)> = vault
        .topics()
        .into_iter()
        .filter(|(name, _)| match tab() { 1 => kind_of(name) == Kind::Page, 2 => kind_of(name) == Kind::Person, 3 => kind_of(name) == Kind::Tag, _ => true })
        .filter(|(name, _)| key(name).contains(&want) || key(vault.folder(name)).contains(&want))
        .collect();
    match order() {
        0 => all.sort_by_key(|(name, _)| std::cmp::Reverse(vault.changed(name).unwrap_or(SystemTime::UNIX_EPOCH))),
        1 => all.sort_by_key(|(name, _)| key(name.trim_start_matches(['@', '#']))),
        _ => {}
    }
    let days: Vec<Hit> = if tab() == 4 {
        vault.days(usize::MAX).into_iter().filter(|h| key(&nice(&h.title)).contains(&want) || key(&h.line).contains(&want)).collect()
    } else {
        Vec::new()
    };
    let rows: Vec<String> = all.iter().take(300).map(|t| t.0.clone()).collect();
    let folders = if tab() < 2 && want.is_empty() { vault.folders_in("") } else { Vec::new() };
    let total = if tab() == 4 { days.len() } else { all.len() };
    rsx! {
        div { class: "sheet wide",
            h1 { "All notes" }
            p { class: "under",
                if total == 0 && want.is_empty() { "Nothing here yet. Make a note, or link things with [[Page]], @person or #tag as you write." }
                else if total == 0 { "Nothing matches. To look inside your notes, use Search in the sidebar." }
                else if tab() != 4 && total > 300 { "{total} in all, showing the first 300" }
                else { "{total} in all" }
            }
            div { class: "bar",
                div { class: "pick", role: "group", "aria-label": "What to show",
                    for (i, name) in ["All", "Notes", "People", "Tags", "Days"].into_iter().enumerate() {
                        button { "aria-pressed": "{tab() == i}", onclick: move |_| tab.set(i), "{name}" }
                    }
                }
                if tab() != 4 {
                    div { class: "pick", role: "group", "aria-label": "Order",
                        for (i, name) in ["Newest", "A to Z", "Most linked"].into_iter().enumerate() {
                            button { "aria-pressed": "{order() == i}", onclick: move |_| order.set(i), "{name}" }
                        }
                    }
                }
                input { class: "find", placeholder: "Filter by name or folder", "aria-label": "Filter", oninput: move |e| part.set(e.value()) }
            }
            if tab() == 4 {
                Hits { hits: days.into_iter().take(400).collect::<Vec<_>>() }
            } else {
                if !folders.is_empty() {
                    div { class: "cards",
                        for f in folders {
                            button { key: "{f}", "data-folder": "{f}", "data-home": "", "data-into": "{f}", oncontextmenu: { let f = f.clone(); move |e: MouseEvent| app.ask(View::Folder(f.clone()), &e) }, onclick: { let f = f.clone(); move |e: MouseEvent| app.visit(View::Folder(f.clone()), &e) }, Icon { shape: FOLDER } "{f}" }
                        }
                    }
                }
                Cards { names: rows }
            }
        }
    }
}

#[component]
fn VaultsView() -> Element {
    let app = use_context::<Journal>();
    let mut name = use_signal(String::new);
    let mut naming = use_signal(|| None::<String>);
    let mut draft = use_signal(String::new);
    let here = app.name();
    let known = vaults(root());
    let new = target(name.read().trim().trim_start_matches('.'));
    let taken = known.iter().find(|v| key(&v.0) == key(&new)).map(|v| v.0.clone());
    let label = if taken.is_some() { "Open vault" } else { "Create vault" };
    rsx! {
        div { class: "sheet",
            h1 { "Vaults" }
            p { class: "under", "A vault is a separate set of notes with its own map. One is plenty for most people. Add another to keep things apart, like work and home." }
            for (vault, n) in known {
                if naming.read().as_ref() == Some(&vault) {
                    form {
                        class: "make vault-row",
                        onsubmit: { let vault = vault.clone(); move |e: FormEvent| { e.prevent_default(); app.rename_vault(&vault, &draft.peek()); naming.set(None) } },
                        onkeydown: move |e| if e.key() == Key::Escape { naming.set(None) },
                        input { id: "vault-name", class: "find", "aria-label": "New name for {vault}", autocomplete: "off", initial_value: "{vault}", oninput: move |e| draft.set(e.value()), onmounted: move |_| { document::eval("const r=document.getElementById('vault-name');r.focus();r.select();"); } }
                        button { class: "act", r#type: "submit", "Rename" }
                        button { class: "quiet", r#type: "button", onclick: move |_| naming.set(None), "Cancel" }
                    }
                } else {
                    div { class: "vault-row",
                        button { class: "way", onclick: { let vault = vault.clone(); move |_| app.enter(&vault) },
                            b { "{vault}" }
                            p { "{n} " if n == 1 { "note" } else { "notes" } if vault == here { ", open now" } }
                        }
                        button { class: "icon", "aria-label": "Rename {vault}", title: "Rename", onclick: { let vault = vault.clone(); move |_| { draft.set(vault.clone()); naming.set(Some(vault.clone())) } }, Icon { shape: PEN } }
                    }
                }
            }
            form {
                class: "make",
                onsubmit: move |e| {
                    e.prevent_default();
                    if !new.is_empty() {
                        app.enter(taken.as_deref().unwrap_or(&new));
                    }
                },
                input { class: "find", placeholder: "Name a new vault", "aria-label": "New vault name", autocomplete: "off", oninput: move |e| name.set(e.value()) }
                button { class: "act", r#type: "submit", "{label}" }
            }
            p { class: "under", style: "margin-top:24px", "Each one is a plain folder in {root().display()}, so you can copy it or back it up like anything else." }
        }
    }
}

const HOTKEYS: [(&str, &str); 27] = [
    ("Today", "Ctrl+J"), ("New note", "Ctrl+N"), ("Search", "Ctrl+K"), ("Browse", "Ctrl+O"), ("Brain map", "Ctrl+M"), ("Export", "Ctrl+E"), ("Settings", "Ctrl+,"), ("This help", "Ctrl+/"),
    ("New tab", "Ctrl+T"), ("Close this tab", "Ctrl+W"), ("Next tab", "Ctrl+Tab"), ("Open in a new tab", "Ctrl+click"), ("Open beside, move, delete", "Right-click"), ("Go through months", "Scroll over the calendar"), ("Rename", "F2"), ("Go back", "Alt+Left, or the mouse's back button"), ("Hide the sidebar", "Ctrl+\\"), ("Focus mode", "Ctrl+Shift+F"), ("Bookmark this", "Ctrl+D"), ("Earlier versions", "Ctrl+H"),
    ("Bold", "Ctrl+B"), ("Italic", "Ctrl+I"), ("Heading", "Ctrl+1, 2 or 3"), ("Check off a to-do", "Ctrl+Enter"), ("Insert menu", "/"), ("Follow a link you wrote", "Ctrl+click"), ("Undo, redo", "Ctrl+Z, Ctrl+Y"),
];

/// What to type, how it looks in the writing area, and what it becomes.
const GUIDE: [(&str, &str, &str); 15] = [
    ("# Title", "md-h2", "Title"),
    ("## Smaller title", "md-h3", "Smaller title"),
    ("**bold**", "md-bold", "bold"),
    ("*italic*", "md-italic", "italic"),
    ("~~crossed out~~", "md-strike", "crossed out"),
    ("- a point", "", "•  a point"),
    ("1. a step", "", "1.  a step"),
    ("- [ ] a to-do", "", "☐  a to-do"),
    ("> a quote", "md-quote", "a quote"),
    ("---", "", "A line across the page"),
    ("`code`", "md-code", "code"),
    ("```", "", "A block of code, in color"),
    ("[[Any page]]", "Page", "Any page"),
    ("@someone", "Person", "@someone"),
    ("#topic", "Tag", "#topic"),
];

/// Earlier versions of a note, to read or bring back.
#[component]
fn Past(title: String) -> Element {
    let app = use_context::<Journal>();
    let mut open = use_signal(|| None::<usize>);
    let all = use_hook(|| {
        saver().flush();
        let now = app.vault.peek().text(&title).to_string();
        let read = versions(&app.vault.peek().dir, &app.vault.peek().path(&title)).into_iter().filter_map(|(when, path)| Some((when, app.vault.peek().taken(std::fs::read_to_string(path).ok()?))));
        read.filter(|v| v.1 != now).collect::<Vec<_>>()
    });
    rsx! {
        div { class: "sheet",
            h1 { "Earlier versions" }
            p { class: "under",
                if all.is_empty() { "Nothing here yet. Tide keeps a version now and then as you change " } else { "Of " }
                button { class: "inline Page", onclick: { let title = title.clone(); move |_| app.go(View::Note(title.clone())) }, {nice(&title)} }
                "."
            }
            for (i, (when, text)) in all.into_iter().enumerate() {
                button { class: "way", "aria-expanded": "{open() == Some(i)}", onclick: move |_| open.set(if open() == Some(i) { None } else { Some(i) }),
                    b { if when.date() == today() { {when.format("Today, %-I:%M %p").to_string()} } else { {when.format("%B %-d, %Y, %-I:%M %p").to_string()} } }
                    p { "{text.split_whitespace().count()} words" }
                }
                if open() == Some(i) {
                    div { class: "note old", Linked { line: text.clone() } }
                    button { class: "act back", onclick: { let title = title.clone(); move |_| app.restore(&title, text.clone()) }, "Bring this back" }
                }
            }
        }
    }
}

#[component]
fn SettingsView() -> Element {
    let mut app = use_context::<Journal>();
    rsx! {
        div { class: "sheet",
            div { class: "top",
                h1 { "Settings" }
                a { class: "coffee", href: "https://www.buymeacoffee.com/bwmannering", title: "Tide is free, made by one person. If it is good to you, a coffee helps.", "Buy me a coffee" }
            }
            h2 { "Colors" }
            div { class: "faces two", role: "group", "aria-label": "Colors",
                for (i, t) in (0..THEMES.len()).map(|i| (i, Theme::with(i, *app.accent.read(), *app.trim.read()))) {
                    button {
                        style: "background:#{t.back:06x};color:#{t.ink:06x}",
                        "aria-pressed": "{*app.theme.read() == i}",
                        onclick: move |_| { app.theme.set(i); app.dress_map(); remember("trim", TRIMS[*app.trim.peek()].0); remember("theme", t.name); tell(News::Look) },
                        b { "{t.name}" }
                        span { style: "color:#{t.soft:06x}", "{t.about}" }
                        div { class: "dabs",
                            for c in if t.name == NIGHT { ACCENTS.map(|a| a.1) } else { [t.page, t.tag, t.lit, t.person] } { i { style: "background:#{c:06x}" } }
                        }
                    }
                }
            }
            if THEMES[*app.theme.read()].name == NIGHT {
                div { class: "pick accents", role: "group", "aria-label": "Accent color",
                    for (i, (name, color)) in ACCENTS.into_iter().enumerate() {
                        button { "aria-pressed": "{*app.accent.read() == i}", onclick: move |_| { app.accent.set(i); app.dress_map(); remember("accent", name); tell(News::Look) }, i { style: "background:#{color:06x}" } "{name}" }
                    }
                }
            }
            if THEMES[*app.theme.read()].name == DEEP {
                div { class: "pick accents", role: "group", "aria-label": "Trim",
                    for (i, (name, color)) in TRIMS.into_iter().enumerate() {
                        button { "aria-pressed": "{*app.trim.read() == i}", onclick: move |_| { app.trim.set(i); app.dress_map(); remember("trim", name); tell(News::Look) }, i { style: "background:#{color:06x}" } "{name}" }
                    }
                }
            }
            h2 { "App icon" }
            p { class: "under", style: "margin-bottom:10px", {if cfg!(windows) { "Pick one for the taskbar and your shortcuts. My theme changes with the colors above." } else { "Pick one for the window. My theme changes with the colors above." }} }
            for minimal in [false, true] {
                div { class: "icons", role: "group", "aria-label": if minimal { "App icon, without a box" } else { "App icon" },
                    for of in std::iter::once(None).chain((0..THEMES.len()).map(Some)) {
                        IconChoice { of, minimal }
                    }
                }
            }
            h2 { "Font" }
            div { class: "faces", role: "group", "aria-label": "Font",
                for (i, face) in FACES.iter().enumerate() {
                    button {
                        style: "font-family:{face.name}",
                        "aria-pressed": "{*app.face.read() == i}",
                        onclick: move |_| { app.face.set(i); app.dress_map(); remember("type", face.name); tell(News::Look) },
                        b { "{face.shown}" }
                        span { "{face.about}" }
                    }
                }
            }
            h2 { "Text size" }
            div { class: "pick", role: "group", "aria-label": "Text size",
                for (i, (name, _)) in SIZES.into_iter().enumerate() {
                    button { "aria-pressed": "{*app.size.read() == i}", onclick: move |_| { app.size.set(i); app.dress_map(); remember("size", name); tell(News::Look) }, "{name}" }
                }
            }
            h2 { "Cloud sync" }
            p { class: "under", style: "margin-bottom:10px", "Back up your notes or share them between computers, with Google Drive or another cloud drive." }
            button { class: "quiet", onclick: move |_| app.go(View::Cloud), "Show me how" }
            if cfg!(windows) { Offer {} }
            h2 { "Daily question" }
            p { class: "under", style: "margin-bottom:10px", "A small question under an empty page, for days when nothing comes. Ignore it and it goes away as you type." }
            div { class: "pick", role: "group", "aria-label": "Daily question",
                for (on, name) in [(true, "Show"), (false, "Hide")] {
                    button { "aria-pressed": "{*app.prompts.read() == on}", onclick: move |_| { app.prompts.set(on); remember("prompt", if on { "on" } else { "off" }) }, "{name}" }
                }
            }
            h2 { id: "help", "Hotkeys" }
            div { class: "keys",
                for (what, keys) in HOTKEYS { div { b { "{what}" } kbd { "{keys}" } } }
            }
            h2 { "How writing works" }
            p { class: "under", style: "margin-bottom:10px", "Just write. When you want more, type what's on the left and it turns into what's on the right. This is called Markdown, and lots of other apps read it too. The symbols hide when you move away and come back when you return to change them." }
            div { class: "guide",
                for (typed, class, shown) in GUIDE { code { "{typed}" } span { class, "{shown}" } }
            }
            p { class: "under", style: "margin-top:16px", "Don't want to remember any of it? Type / for a menu, or select some words and a small bar appears." }
        }
    }
}

/// One icon to pick, as it will look.
#[component]
fn IconChoice(of: Option<usize>, minimal: bool) -> Element {
    let mut app = use_context::<Journal>();
    let icon = Mark { of, minimal };
    let name = of.map_or("My theme", |i| THEMES[i].name);
    let id = format!("moon{}{}", of.map_or(0, |i| i + 1), if minimal { "m" } else { "" });
    rsx! {
        button {
            "aria-pressed": "{*app.icon.read() == icon}",
            "aria-label": if minimal { "{name}, without a box" } else { "{name}" },
            onclick: move |_| { app.icon.set(icon); remember("icon", &icon.said()); tell(News::Look) },
            i { dangerous_inner_html: badge::svg(&id, icon.dress(*app.theme.read()), !minimal) }
            "{name}"
        }
    }
}

/// The month. Each day fills like a glass with how much was written on it.
/// One thing to press in the calendar: a day, a month or a year, by its first day.
struct Cell {
    first: NaiveDate,
    label: String,
    title: String,
    class: String,
    style: String,
}

/// What the calendar shows: 0 for the days of a month, 1 for the months of a year, 2 for a dozen years.
type Pane = (u8, NaiveDate);

/// Whether Windows offers to open files from anywhere in Tide.
#[component]
fn Offer() -> Element {
    let me = use_hook(|| std::env::current_exe().unwrap_or_default());
    let mut on = use_signal(|| offer::offered(&me, root()));
    let set = move |want: bool| {
        if want {
            match offer::offer(&me, root()) {
                Ok(()) => on.set(true),
                Err(why) => TROUBLE.lock().unwrap().push(why),
            }
        } else {
            offer::withdraw();
            on.set(false);
        }
    };
    rsx! {
        h2 { "Open in Tide" }
        p { class: "under", style: "margin-bottom:10px", "Open Markdown and text files from anywhere on your computer. They stay where they are and save in place. In Explorer, right-click a file and look under Open with." }
        div { class: "pick", role: "group", "aria-label": "Open in Tide",
            for (want, name) in [(true, "On"), (false, "Off")] {
                button { "aria-pressed": "{on() == want}", onclick: { let mut set = set.clone(); move |_| set(want) }, "{name}" }
            }
        }
        if on() {
            p { class: "under", style: "margin:14px 0 10px", "To open them with a double-click too, make Tide the default app. Windows only lets you choose that yourself." }
            button { class: "quiet", onclick: move |_| offer::choose(), "Choose in Windows" }
        }
    }
}

fn year(y: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or_default()
}

fn pane(zoom: u8, month: NaiveDate) -> Pane {
    match zoom {
        0 => (0, month),
        1 => (1, year(month.year())),
        _ => (2, year(month.year() - month.year().rem_euclid(12))),
    }
}

/// `back` is for a calendar moving toward the past, where the wave runs the other way.
fn cells(vault: &Vault, (zoom, start): Pane, here: Option<NaiveDate>, back: bool) -> Vec<Cell> {
    let now = today();
    let wide = if zoom == 0 { 7 } else { 4 };
    let skip = if zoom == 0 { start.weekday().num_days_from_sunday() as usize } else { 0 };
    let firsts: Vec<NaiveDate> = match zoom {
        0 => start.iter_days().take_while(|d| d.month() == start.month()).collect(),
        1 => (0..12).map(|m| start + Months::new(m)).collect(),
        _ => (0..12).map(|y| year(start.year() + y)).collect(),
    };
    // The months or years with something written in them.
    let same = |a: NaiveDate, b: NaiveDate| a.year() == b.year() && (zoom == 2 || a.month() == b.month());
    let made = vault.made_on();
    let written: BTreeSet<NaiveDate> = if zoom == 0 { BTreeSet::new() } else { vault.notes.keys().filter_map(|k| day_of(k)).collect() };
    firsts.into_iter().enumerate().map(|(n, first)| {
        let full = match zoom {
            0 => [0, 28, 48, 72, 100][vault.level(first) as usize],
            _ => if written.iter().any(|d| same(*d, first)) { 28 } else { 0 },
        };
        let is = |d: NaiveDate| if zoom == 0 { d == first } else { same(d, first) };
        let notes: usize = if zoom == 0 { made.get(&first).copied().unwrap_or(0) } else { made.iter().filter(|m| same(*m.0, first)).map(|m| m.1).sum() };
        let notes = match notes { 0 => String::new(), 1 => ", 1 note".into(), n => format!(", {n} notes") };
        // The dot is for when there is nothing else to see.
        let marks = [(full > 0, "has"), (full == 0 && !notes.is_empty(), "made"), (is(now), "today"), (first > now, "later"), (here.is_some_and(is), "here")];
        let (row, column) = ((n + skip) / wide, (n + skip) % wide);
        let lag = if back { wide - 1 - column } else { column };
        let place = if n == 0 && skip > 0 { format!(";grid-column-start:{}", skip + 1) } else { String::new() };
        Cell {
            first,
            label: match zoom { 0 => first.day().to_string(), 1 => first.format("%b").to_string(), _ => first.year().to_string() },
            title: match zoom { 0 => first.format("%A, %B %-d").to_string(), 1 => first.format("%B %Y").to_string(), _ => first.year().to_string() } + &notes,
            class: marks.iter().filter(|m| m.0).map(|m| m.1).collect::<Vec<_>>().join(" "),
            style: format!("--full:{full}%;--row:{row};--lag:{lag}{place}"),
        }
    }).collect()
}

#[component]
fn Calendar() -> Element {
    let mut app = use_context::<Journal>();
    let mut zoom = use_signal(|| 0u8);
    // What is shown, and what it took the place of.
    let mut shown = use_hook(|| CopyValue::new((pane(0, *app.month.peek()), None::<Pane>)));
    let mut rolled = use_hook(|| CopyValue::new((0.0f64, Instant::now())));
    let month = *app.month.read();
    let now = pane(zoom(), month);
    if shown.read().0 != now {
        let was = shown.read().0;
        // Only things of a kind flow into each other.
        shown.set((now, (was.0 == now.0).then_some(was)));
    }
    let gone = shown.read().1;
    let back = gone.is_some_and(|g| g.1 > now.1);
    let here = match &*app.view.read() {
        View::Note(title) => day_of(title),
        _ => None,
    };
    let vault = app.seen();
    let panes: Vec<(Pane, &str, Vec<Cell>)> = gone.map(|g| (g, "gone")).into_iter().chain([(now, if gone.is_some() { "in" } else { "" })]).map(|(p, class)| (p, class, cells(&vault, p, here, back))).collect();
    let mut step = move |by: i32| {
        let far = [1, 12, 144][*zoom.peek() as usize] * by.unsigned_abs();
        let month = *app.month.peek();
        let to = if by < 0 { month.checked_sub_months(Months::new(far)) } else { month.checked_add_months(Months::new(far)) };
        if let Some(to) = to.filter(|d| (1..9990).contains(&d.year())) {
            app.month.set(to);
        }
    };
    let kind = ["month", "year", "years"][zoom() as usize];
    let (name, rest) = match zoom() {
        0 => (month.format("%B").to_string(), month.format(" %Y").to_string()),
        1 => (month.year().to_string(), String::new()),
        _ => (format!("{} to {}", now.1.year(), now.1.year() + 11), String::new()),
    };
    let hint = ["Jump to another month", "Jump to another year", "Back to the days"][zoom() as usize];
    // The rows the days take up, which the notes below follow.
    let rows = if zoom() == 0 { (month.weekday().num_days_from_sunday() + (month + Months::new(1) - Days::new(1)).day()).div_ceil(7) as f32 } else { 5.6 };
    let way = if back { -1 } else { 1 };
    rsx! {
        div {
            class: "calendar",
            // Rolling the wheel over it goes through time.
            onwheel: move |e| {
                let (sum, last) = *rolled.read();
                let sum = if last.elapsed() > Duration::from_millis(250) { 0.0 } else { sum } + e.delta().strip_units().y;
                let turn = sum.abs() >= 60.0;
                rolled.set((if turn { 0.0 } else { sum }, Instant::now()));
                if turn {
                    step(if sum > 0.0 { 1 } else { -1 });
                }
            },
            div { class: "month",
                button { class: "name", title: "{hint}", onclick: move |_| { let next = (*zoom.peek() + 1) % 3; zoom.set(next) }, b { "{name}" } "{rest}" }
                button { class: "icon", "aria-label": "Earlier {kind}", onclick: move |_| step(-1), Icon { shape: "M15 6l-6 6 6 6" } }
                button { class: "icon", "aria-label": "Later {kind}", onclick: move |_| step(1), Icon { shape: "M9 6l6 6-6 6" } }
            }
            if zoom() == 0 {
                div { class: "days week", for d in ["S", "M", "T", "W", "T", "F", "S"] { span { "{d}" } } }
            }
            div { class: "slide", style: "--rows:{rows};--way:{way}",
                for ((zoomed, start), class, cells) in panes {
                    div { key: "{zoomed} {start}", class: "days {class}", class: if zoomed > 0 { "wide" }, "aria-hidden": if class == "gone" { "true" },
                        for cell in cells {
                            button {
                                key: "{cell.first}",
                                class: "{cell.class}",
                                style: "{cell.style}",
                                title: "{cell.title}",
                                onclick: move |e: MouseEvent| match zoomed {
                                    0 => app.visit(View::Note(cell.first.to_string()), &e),
                                    1 => { app.month.set(cell.first); zoom.set(0) }
                                    _ => {
                                        let month = app.month.peek().with_year(cell.first.year());
                                        app.month.set(month.unwrap_or(cell.first));
                                        zoom.set(1);
                                    }
                                },
                                "{cell.label}"
                            }
                        }
                    }
                }
                if zoom() > 0 {
                    button { class: "quiet now", onclick: move |_| { app.month.set(today().with_day(1).unwrap()); zoom.set(0) }, "This month" }
                }
            }
        }
    }
}

/// A line of someone's writing with its links ready to press.
#[component]
fn Linked(line: String) -> Element {
    let app = use_context::<Journal>();
    rsx! {
        for (kind, piece) in pieces(&line) {
            if matches!(kind, Kind::Plain | Kind::Heading) {
                "{piece}"
            } else {
                span {
                    class: "{kind:?} inline",
                    onclick: { let name = target(piece); move |e: MouseEvent| {
                        e.stop_propagation();
                        app.visit(View::Note(app.vault.peek().name(&name)), &e);
                    } },
                    "{target(piece)}"
                }
            }
        }
    }
}

fn nice(title: &str) -> String {
    day_of(title).map_or(title.to_string(), |d| d.format("%A, %B %-d, %Y").to_string())
}

#[component]
fn Hits(hits: Vec<Hit>) -> Element {
    let app = use_context::<Journal>();
    rsx! {
        for hit in hits {
            div {
                class: "hit",
                "data-note": (day_of(&hit.title).is_none() && kind_of(&hit.title) == Kind::Page).then(|| hit.title.clone()),
                "data-home": app.seen().folder(&hit.title).to_string(),
                oncontextmenu: { let title = hit.title.clone(); move |e: MouseEvent| app.ask(View::Note(title.clone()), &e) },
                onclick: { let title = hit.title.clone(); move |e: MouseEvent| app.visit(View::Note(title.clone()), &e) },
                button { h3 { {nice(&hit.title)} } }
                p { Linked { line: hit.line.lines().map(plain).collect::<Vec<_>>().join("\n") } }
            }
        }
    }
}

#[component]
fn Found() -> Element {
    let app = use_context::<Journal>();
    let (hits, total) = app.vault.read().search(&app.find.read(), 60);
    let shown = hits.len();
    rsx! {
        div { class: "sheet",
            h1 { if total == 0 { "Nothing found" } else if total == 1 { "1 match" } else { "{total} matches" } }
            p { class: "under",
                if !*app.ready.read() { "Still reading your files. " }
                if shown < total { "Showing the first {shown}. Add a word to narrow it down." }
            }
            Hits { hits }
        }
    }
}

#[component]
fn Words(title: String) -> Element {
    let app = use_context::<Journal>();
    let count = app.vault.read().text(&title).split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    rsx! { "{count} " if count == 1 { "word" } else { "words" } }
}

#[component]
fn Sheet(title: String, right: bool) -> Element {
    let app = use_context::<Journal>();
    let day = day_of(&title);
    let me = use_signal(|| title.clone());
    let mut skip = use_signal(|| 0usize);

    // Typing redraws only the word count, and this when the page becomes empty or stops being so.
    let blank = use_memo(move || app.vault.read().text(&me.peek()).trim().is_empty());
    let links = use_memo(move || app.seen().links(&me.peek()));
    let mentions = use_memo(move || app.seen().backlinks(&me.peek()));
    let (links, mentions) = (links.read().clone(), mentions.read().clone());
    let before: Vec<Hit> = day.map_or(Vec::new(), |d| {
        let vault = app.seen();
        vault
            .on_this_day(d)
            .iter()
            .map(|n| Hit { key: key(&n.title), title: n.title.clone(), line: n.text.trim().chars().take(400).collect() })
            .collect()
    });
    let from_day: Vec<Hit> = day.map_or(Vec::new(), |d| {
        let vault = app.seen();
        let first = |text: &str| text.lines().map(|l| plain(l).replace("[[", "").replace("]]", "").trim().to_string()).find(|l| !l.is_empty()).unwrap_or_default();
        let mut all: Vec<Hit> = vault.from_day(d).iter().map(|n| Hit { key: key(&n.title), title: n.title.clone(), line: first(&n.text).chars().take(160).collect() }).collect();
        // Empty ones are last.
        all.sort_by_key(|h| h.line.is_empty());
        all.truncate(60);
        all
    });
    let under = match day {
        Some(d) if d == today() => "Today".to_string(),
        Some(d) if d + Days::new(1) == today() => "Yesterday".to_string(),
        Some(d) => match (today() - d).num_days() {
            -1 => "Tomorrow".to_string(),
            n if n > 0 => format!("{n} days ago"),
            n => format!("In {} days", -n),
        },
        None => match mentions.iter().map(|h| &h.key).collect::<BTreeSet<_>>().len() {
            0 => "A note".to_string(),
            1 => "Mentioned in 1 entry".to_string(),
            n => format!("Mentioned in {n} entries"),
        },
    };
    let where_from = app.vault.peek().lone.as_ref().and_then(|l| l.path.parent()).map_or(String::new(), |p| p.display().to_string());
    let asking = *app.prompts.read() && day == Some(today()) && blank();
    // What follows an empty page moves up.
    let bare = asking || (blank() && !from_day.is_empty());
    let question = prompt(today(), skip());
    rsx! {
        div { class: "sheet",
            Path_ { folder: app.seen().folder(&title).to_string() }
            div { class: "top",
                if day.is_some() {
                    h1 { {nice(&title)} }
                } else if app.lone {
                    h1 { "{title}" }
                } else {
                    Name { text: title.clone(), class: "{kind_of(&title):?}", naming: if right { app.naming_right } else { app.renaming }, save: move |new: String| app.rename_note(&me.peek(), &new, right) }
                }
                div { class: "tools",
                    if !right { button { class: "icon calm-button", "aria-label": "Focus mode", "aria-pressed": "{app.calm}", title: "Focus mode (Ctrl+Shift+F)", onclick: move |_| { let on = !*app.calm.peek(); app.focus_mode(on) }, Icon { shape: "M4 9V5h4M20 9V5h-4M4 15v4h4M20 15v4h-4M9 12h6" } } }
                    if app.lone {
                        button { class: "icon", "aria-label": "Earlier versions", title: "Earlier versions (Ctrl+H)", onclick: move |_| app.go(View::Past(me.peek().clone())), Icon { shape: PAST } }
                    } else {
                    button {
                        class: "icon pin",
                        "aria-label": "Bookmark",
                        "aria-pressed": "{app.pinned(&title)}",
                        title: if app.pinned(&title) { "Remove bookmark (Ctrl+D)" } else { "Bookmark (Ctrl+D)" },
                        onclick: move |_| { app.pin(&me.peek()); document::eval("tide.focus()"); },
                        Icon { shape: RIBBON }
                    }
                    More { title: title.clone(), right }
                    }
                    // Said by the page, so that what was just typed gets here first.
                    if right && matches!(*app.view.read(), View::Note(_)) { button { class: "icon", "aria-label": "Swap sides", title: "Swap left and right", onclick: move |_| { document::eval("tide.say({kind:'swap'})"); }, Icon { shape: SWAP } } }
                    if right { button { class: "icon", "aria-label": "Close this side", title: "Close (Ctrl+W)", onclick: move |_| app.close_right(), Icon { shape: CROSS } } }
                }
            }
            p { class: "under", if app.lone { "In {where_from}, " } else { "{under}, " } Words { title: title.clone() } }
            div {
                id: if right { "write-right" } else { "write" },
                class: "write",
                class: if day.is_none() { "topic" },
                class: if bare { "asking" },
                onmounted: move |_| {
                    let title = me.peek().clone();
                    document::eval(&format!("tide.open({})", app.page(&title, right)));
                    if std::env::var_os("JOURNAL_TIMING").is_some() {
                        eprintln!("ready to type after {:?}", START.get().unwrap().elapsed());
                    }
                },
            }
            if asking {
                div { class: "ask",
                    button { title: "Start with this question", onclick: move |_| { document::eval(&format!("tide.add({},{})", json!(format!("> {question}\n\n")), json!(if right { "right" } else { "main" }))); }, "{question}" }
                    button { class: "icon", "aria-label": "Another question", title: "Another question", onclick: move |_| skip += 1, Icon { shape: "M20 11a8 8 0 1 0-2 6M20 5v6h-6" } }
                }
            }
            if !app.lone { div { class: "after",
                if !links.is_empty() {
                    div { class: "links",
                        span { "Links" }
                        for name in links {
                            button {
                                class: "{kind_of(&name):?}",
                                oncontextmenu: { let name = name.clone(); move |e: MouseEvent| app.ask(View::Note(name.clone()), &e) },
                                onclick: { let name = name.clone(); move |e: MouseEvent| if right && !e.modifiers().ctrl() { app.open_right(&name) } else { app.visit(View::Note(name.clone()), &e) } },
                                "{name}"
                            }
                        }
                    }
                }
                if !from_day.is_empty() {
                    h2 { if day == Some(today()) { "Notes from today" } else { "Notes from this day" } }
                    for hit in from_day {
                        div {
                            class: "made-row",
                            key: "{hit.key}",
                            "data-note": (kind_of(&hit.title) == Kind::Page).then(|| hit.title.clone()),
                            "data-home": app.seen().folder(&hit.title).to_string(),
                            oncontextmenu: { let title = hit.title.clone(); move |e: MouseEvent| app.ask(View::Note(title.clone()), &e) },
                            onclick: { let title = hit.title.clone(); move |e: MouseEvent| app.visit(View::Note(title.clone()), &e) },
                            button { class: "{kind_of(&hit.title):?}", {label(&View::Note(hit.title.clone()))} }
                            span { if hit.line.is_empty() { "Empty" } else { "{hit.line}" } }
                        }
                    }
                }
                if !before.is_empty() {
                    h2 { "On this day" }
                    Hits { hits: before }
                }
                if !mentions.is_empty() {
                    h2 { "Mentioned in" }
                    Hits { hits: mentions.into_iter().take(200).collect::<Vec<_>>() }
                }
            } }
        }
    }
}

#[component]
fn ExportView() -> Element {
    let app = use_context::<Journal>();
    let mut done = use_signal(|| None::<Result<String, String>>);
    let into = app.seen().dir.join("exports");
    let ready = *app.ready.read();
    let mut run = move |format: Format| {
        saver().flush();
        let vault = app.vault.peek();
        done.set(Some(match export(&vault, format, &vault.dir.join("exports")) {
            Ok((path, n)) => Ok(format!("Exported {n} notes to {}", path.display())),
            Err(e) => Err(format!("The export did not finish: {e}")),
        }));
    };
    rsx! {
        div { class: "sheet",
            h1 { "Export" }
            p { class: "under", "Copies go to {into.display()}. Your notes themselves stay as they are." }
            for (format, name, about) in FORMATS {
                button { class: "way", disabled: !ready, onclick: move |_| run(format), b { "{name}" } p { "{about}" } }
            }
            match done.read().as_ref() {
                Some(Ok(line)) | Some(Err(line)) => rsx! { div { class: "note", role: "status", "{line}" } },
                None => rsx! {},
            }
        }
    }
}

/// Shows a folder in the system's own file browser.
fn show_folder(path: &Path) {
    let with = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    if let Err(e) = std::process::Command::new(with).arg(path).spawn() {
        TROUBLE.lock().unwrap().push(format!("Could not open {}: {e}", path.display()));
    }
}

/// How to keep the notes in a cloud drive. They are plain files, so its own app does the work.
#[component]
fn CloudView() -> Element {
    let place = root().display().to_string();
    rsx! {
        div { class: "sheet cloud",
            h1 { "Cloud sync" }
            p { class: "under", "Your notes are plain files in one folder, so any cloud drive can look after them. Tide never needs your password." }
            div { class: "note", code { "{place}" } }
            button { class: "act", onclick: move |_| show_folder(root()), "Show my notes folder" }
            h2 { "Back up this computer with Google Drive" }
            ol {
                li { "Install Google Drive for desktop from google.com/drive/download and sign in." }
                li { "Click its icon near the clock, then the gear, then Preferences." }
                li { "Choose My Computer, then Add folder, and pick the folder above." }
                li { "If it asks, choose to sync with Google Drive, not Google Photos." }
            }
            p { "Your notes stay where they are and a copy is kept online." }
            h2 { "Use the same notes on two computers" }
            ol {
                li { "Set Google Drive to mirror files, in its Preferences, so your notes are there offline too. Do this on both computers." }
                li { "Close Tide. Copy your notes folder into My Drive, and wait for it to finish syncing." }
                li { "Tell Tide where it is, on both computers: right-click the Tide shortcut, choose Properties, and in Target put the folder's new place in quotes after Tide.exe, instead of any folder already there." }
                li { "Open Tide and check that everything is there before you delete the old folder." }
            }
            p { "OneDrive, Dropbox and iCloud Drive work the same way: use their folder instead of My Drive." }
            h2 { "Good to know" }
            p { "Changes from another computer show up in Tide by themselves a moment after they sync. If the same note was changed in two places at once, Tide keeps both and tells you." }
        }
    }
}

#[component]
fn MapView() -> Element {
    let app = use_context::<Journal>();
    let (first, last) = *use_memo(move || {
        let mut slot = MAP.lock().unwrap();
        let map = slot.get_or_insert_with(Map::default);
        map.set_flat(wants_flat());
        map.rebuild(&app.seen());
        // Untangle a little before showing it.
        let quick = Instant::now();
        while map.moving() && quick.elapsed() < Duration::from_millis(120) {
            map.step(1.0);
        }
        (map.first, map.last)
    })
    .read();
    let mut now = use_signal(|| last);
    let mut playing = use_signal(|| false);
    use_effect(move || now.set((app.ready)().then(|| MAP.lock().unwrap().as_ref().map_or(0, |m| m.last)).unwrap_or(last)));
    let mut set = move |day: i32| {
        now.set(day);
        if let Some(map) = MAP.lock().unwrap().as_mut() {
            map.now = day;
        }
    };
    let play = move |_| {
        if playing() {
            return playing.set(false);
        }
        playing.set(true);
        spawn(async move {
            // The whole story takes about twelve seconds.
            let step = ((last - first) as f32 / 360.0).max(0.1);
            let mut at = if *now.peek() >= last { first as f32 } else { *now.peek() as f32 };
            while *playing.peek() && at < last as f32 {
                at += step;
                set((at as i32).min(last));
                tokio::time::sleep(Duration::from_millis(33)).await;
            }
            playing.set(false);
        });
    };
    let mut flat = use_signal(wants_flat);
    let mut choose = move |to: bool| {
        flat.set(to);
        if let Some(map) = MAP.lock().unwrap().as_mut() {
            map.set_flat(to);
        }
        remember("map", if to { "2d" } else { "3d" });
    };
    let empty = app.seen().topics().is_empty();
    let shown = NaiveDate::from_num_days_from_ce_opt(now()).map_or(String::new(), |d| d.format("%b %-d, %Y").to_string());
    rsx! {
        div { class: "map",
            canvas {
                id: "map",
                onmounted: move |_| {
                    scene(Scene::forget);
                    document::eval(include_str!("map.js"));
                },
                onpointerdown: move |e| {
                    let at = e.element_coordinates();
                    scene(|s| s.press(at.x as f32, at.y as f32));
                },
                onpointerup: move |_| {
                    if let Some(i) = scene(Scene::release) {
                        let title = MAP.lock().unwrap().as_ref().and_then(|m| m.dots.get(i).map(|d| d.title.clone()));
                        if let Some(title) = title {
                            app.go(View::Note(title));
                        }
                    }
                },
                onwheel: move |e| {
                    let turn = e.delta().strip_units().y;
                    if turn != 0.0 {
                        scene(|s| s.wheel(turn > 0.0));
                    }
                },
            }
            div { class: "pick", role: "group", "aria-label": "Map style",
                button { "aria-pressed": "{flat}", onclick: move |_| choose(true), "2D" }
                button { "aria-pressed": "{!flat()}", onclick: move |_| choose(false), "3D" }
            }
            if empty {
                div { class: "empty", "Your map grows from links." br {} "Write [[Page]], @person or #tag in any entry." }
            } else if last > first {
                div { class: "time",
                    button { onclick: play, if playing() { "Stop" } else { "Play" } }
                    input {
                        r#type: "range",
                        "aria-label": "Day shown",
                        min: "{first}",
                        max: "{last}",
                        value: "{now}",
                        style: "--at:{(now() - first) as f32 * 100.0 / (last - first) as f32}%",
                        oninput: move |e| if let Ok(day) = e.value().parse() { playing.set(false); set(day) },
                    }
                    span { "{shown}" }
                }
            }
        }
    }
}
