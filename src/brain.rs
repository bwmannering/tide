//! The journal without its screen: plain Markdown files, the links between them, search and the map.
//!
//! Days live in `days/2026-12-28.md` and pages in `pages/Candy Shop.md`. The files are the truth;
//! everything else here is rebuilt from them.

use chrono::{Datelike, NaiveDate, NaiveDateTime};
pub mod badge;
pub mod export;
pub mod scene;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io, thread};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Plain,
    Heading,
    Page,
    Person,
    Tag,
}

/// Keeps track, line by line, of whether a text is in a block of code.
#[derive(Default)]
pub struct Fence(bool);

impl Fence {
    /// Whether this line belongs to one, with the marks around it.
    pub fn holds(&mut self, line: &str) -> bool {
        let rest = line.trim().strip_prefix("```");
        let was = self.0;
        // What starts a block may name a language, and what ends it is nothing but marks.
        if rest.is_some_and(|r| if was { r.trim_matches('`').is_empty() } else { !r.contains('`') }) {
            self.0 = !was;
        }
        was || self.0
    }
}

/// Cuts text into plain pieces and links. Joined back together the pieces are the text again.
/// Nothing in code is a link.
pub fn pieces(text: &str) -> Vec<(Kind, &str)> {
    let mut out = Vec::new();
    let mut fence = Fence::default();
    for line in text.split_inclusive('\n') {
        if fence.holds(line) {
            out.push((Kind::Plain, line));
            continue;
        }
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        let base = if hashes > 0 && line[hashes..].starts_with(' ') { Kind::Heading } else { Kind::Plain };
        let (mut from, mut i) = (0, 0);
        let mut before = ' ';
        while i < line.len() {
            let rest = &line[i..];
            let c = rest.chars().next().unwrap();
            if let Some(end) = rest.strip_prefix('`').and_then(|r| r.find('`')).filter(|end| *end > 0) {
                i += end + 2;
                before = '`';
                continue;
            }
            let found = if rest.starts_with("[[") {
                rest.find("]]").filter(|end| !rest[2..*end].trim().is_empty()).map(|end| (Kind::Page, end + 2))
            } else if (c == '@' || c == '#') && !before.is_alphanumeric() && before != c {
                let len: usize = rest[1..].chars().take_while(|c| word(*c)).map(char::len_utf8).sum();
                (len > 0).then_some((if c == '@' { Kind::Person } else { Kind::Tag }, len + 1))
            } else {
                None
            };
            if let Some((kind, len)) = found {
                if from < i {
                    out.push((base, &line[from..i]));
                }
                out.push((kind, &rest[..len]));
                i += len;
                from = i;
                before = ' ';
            } else {
                before = c;
                i += c.len_utf8();
            }
        }
        if from < line.len() {
            out.push((base, &line[from..]));
        }
    }
    out
}

fn level(text: &str) -> u8 {
    match text.trim().len() {
        0 => 0,
        1..=199 => 1,
        200..=599 => 2,
        600..=1499 => 3,
        _ => 4,
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// The page a link points at: `[[Candy Shop]]` is "Candy Shop", `@mom` stays "@mom".
pub fn target(piece: &str) -> String {
    let name = piece.strip_prefix("[[").and_then(|p| p.strip_suffix("]]")).unwrap_or(piece).trim();
    // Names become file names, so drop what Windows refuses in one.
    let safe: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
    safe.trim_end_matches('.').to_string()
}

pub fn key(title: &str) -> String {
    title.to_lowercase()
}

pub fn kind_of(title: &str) -> Kind {
    match title.chars().next() {
        Some('@') => Kind::Person,
        Some('#') => Kind::Tag,
        _ => Kind::Page,
    }
}

pub fn day_of(title: &str) -> Option<NaiveDate> {
    if title.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(title, "%Y-%m-%d").ok()
}

#[derive(Clone, Debug)]
pub struct Note {
    pub title: String,
    pub day: Option<NaiveDate>,
    pub text: String,
    lower: String,
    links: Vec<String>,
    /// How much is written, from 0 for nothing to 4 for a lot.
    level: u8,
    pub changed: SystemTime,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub key: String,
    pub title: String,
    pub line: String,
}

#[derive(Default)]
pub struct Vault {
    pub dir: PathBuf,
    pub notes: BTreeMap<String, Note>,
    /// Every linked thing, written on or not: its name and the notes that mention it.
    names: HashMap<String, String>,
    mentions: HashMap<String, BTreeSet<String>>,
    /// The folder each note is in, inside `pages`. Those at the top are left out.
    places: HashMap<String, String>,
    /// The day each note was made. Days are not among them.
    made: HashMap<String, NaiveDate>,
    /// Every folder, even an empty one, like `School/Biology`.
    pub folders: BTreeSet<String>,
    /// A new number whenever names, links, folders or levels change. Most typing leaves it alone,
    /// so whatever shows only those need not look again at every letter.
    pub shape: u64,
    /// The one file this holds, if it is no vault but a file from anywhere.
    pub lone: Option<Lone>,
}

/// A file opened from anywhere. It stays where it is, and the way it was written.
#[derive(Clone)]
pub struct Lone {
    pub path: PathBuf,
    /// It starts with the mark some programs put before text, and its lines end the way of Windows.
    mark: bool,
    windows: bool,
}

const MARK: char = '\u{feff}';

impl Lone {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn new(path: &Path, raw: &str) -> Lone {
        // In a file with both, most of its lines decide.
        Lone { path: path.to_path_buf(), mark: raw.starts_with(MARK), windows: raw.matches("\r\n").count() * 2 > raw.matches('\n').count() }
    }

    /// The text as it is written on.
    fn taken(raw: &str) -> String {
        raw.strip_prefix(MARK).unwrap_or(raw).replace("\r\n", "\n").replace('\r', "\n")
    }

    /// The text as the file keeps it.
    fn given(&self, text: &str) -> String {
        let text = if self.windows { text.replace('\n', "\r\n") } else { text.to_string() };
        if self.mark { format!("{MARK}{text}") } else { text }
    }
}

/// A path the way people write it, with links followed.
pub fn real(path: &Path) -> PathBuf {
    let full = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let plain = full.to_string_lossy();
    match (plain.strip_prefix(r"\\?\UNC\"), plain.strip_prefix(r"\\?\")) {
        (Some(rest), _) => PathBuf::from(format!(r"\\{rest}")),
        (_, Some(rest)) => PathBuf::from(rest),
        _ => full.clone(),
    }
}

/// Where a file is among the vaults: the vault, the note and its folder. Nothing if it is somewhere else.
pub fn among(root: &Path, file: &Path) -> Option<(String, String, String)> {
    let inside = file.strip_prefix(real(root)).ok()?;
    if inside.extension()? != "md" {
        return None;
    }
    let parts: Vec<String> = inside.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let [vault, top, folder @ .., _] = parts.as_slice() else { return None };
    let hidden = parts.iter().any(|p| p.starts_with('.'));
    if hidden || !(top == "pages" || top == "days" && folder.is_empty()) {
        return None;
    }
    Some((vault.clone(), inside.file_stem()?.to_string_lossy().into_owned(), folder.join("/")))
}

impl Vault {
    /// Opens a single file from anywhere. Nothing is written beside it: its earlier versions go into `root`.
    pub fn alone(root: &Path, file: &Path) -> Result<(Vault, String), String> {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let size = fs::metadata(file).map_err(|e| format!("{name} could not be opened: {e}"))?.len();
        if size > 20_000_000 {
            return Err(format!("{name} is too big to open as a note."));
        }
        let bytes = fs::read(file).map_err(|e| format!("{name} could not be opened: {e}"))?;
        // Something else than text would be ruined by saving it.
        let raw = String::from_utf8(bytes).ok().filter(|t| !t.contains('\0')).ok_or_else(|| format!("{name} is not saved in a way Tide can read. In Notepad, use Save as and pick UTF-8, then try again."))?;
        // The same file always has the same place for its versions.
        let mut at = 0xcbf29ce484222325u64;
        for b in file.to_string_lossy().to_lowercase().bytes() {
            at = (at ^ b as u64).wrapping_mul(0x100000001b3);
        }
        let mut vault = Vault::new(&root.join(".files").join(format!("{at:016x}")));
        let lone = Lone::new(file, &raw);
        vault.put(&lone.name(), &Lone::taken(&raw));
        vault.lone = Some(lone);
        Ok((vault, raw))
    }

    /// Text read from a file, as it is written on.
    pub fn taken(&self, raw: String) -> String {
        if self.lone.is_some() { Lone::taken(&raw) } else { raw }
    }

    /// Text as its file keeps it.
    pub fn given(&self, text: &str) -> String {
        self.lone.as_ref().map_or_else(|| text.to_string(), |l| l.given(text))
    }

    /// The folder photos are in.
    pub fn photos(&self) -> PathBuf {
        self.lone.as_ref().and_then(|l| l.path.parent()).unwrap_or(&self.dir).join("photos")
    }

    pub fn new(dir: &Path) -> Vault {
        let mut vault = Vault { dir: dir.to_path_buf(), ..Default::default() };
        vault.stir();
        vault
    }

    fn stir(&mut self) {
        // One count for all vaults, so two never look the same.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.shape = NEXT.fetch_add(1, Ordering::Relaxed);
    }

    /// Reads every file. Files that cannot be read are returned, never skipped in silence.
    pub fn load(dir: &Path) -> (Vault, Vec<String>) {
        let mut vault = Vault::new(dir);
        let mut bad = Vec::new();
        let mut paths: Vec<(&str, PathBuf)> = Vec::new();
        for top in ["days", "pages"] {
            paths.extend(files(&dir.join(top), &mut |folder| {
                if top == "pages" {
                    vault.folders.insert(folder.to_string());
                }
            }).into_iter().map(|p| (top, p)));
        }
        // Slow disks spend their time answering, so ask for many files at once.
        let read = |(_, path): &(&str, PathBuf)| {
            let mut text = String::new();
            let time = fs::File::open(path).and_then(|mut f| io::Read::read_to_string(&mut f, &mut text).and_then(|_| f.metadata()?.modified()));
            time.map(|t| (text, t))
        };
        let texts: Vec<_> = thread::scope(|s| {
            let runs: Vec<_> = paths.chunks(paths.len().div_ceil(12).max(1)).map(|some| s.spawn(move || some.iter().map(read).collect::<Vec<_>>())).collect();
            runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
        });
        let known: HashMap<String, NaiveDate> = read_made(dir).into_iter().map(|(day, title)| (key(&title), day)).collect();
        let (mut dated, gone) = (Vec::new(), deletions(dir));
        for ((top, path), text) in paths.iter().zip(texts) {
            let Some(title) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            // Links go by name alone, so a second note of the same name would hide the first.
            if vault.notes.contains_key(&key(title)) {
                bad.push(format!("{}: another note has the same name. Rename one of them", path.display()));
                continue;
            }
            match text {
                Ok((text, time)) => {
                    vault.put(title, &text);
                    if let Some(note) = vault.notes.get_mut(&key(title)) {
                        note.changed = time;
                    }
                    let folder = path.parent().and_then(|p| p.strip_prefix(dir.join(top)).ok()).map_or(String::new(), slashes);
                    vault.set_folder(title, &folder);
                    if day_of(title).is_none() {
                        let (id, since) = (key(title), gone.get(&key(title)).copied());
                        // One from before a note of that name was deleted is that note's.
                        let day = known.get(&id).copied().filter(|day| since.is_none_or(|s| *day >= s.date())).unwrap_or_else(|| {
                            let day = first_day(dir, path, time, since);
                            if known.contains_key(&id) {
                                remade(dir, title, Some((day, title.to_string())));
                            } else {
                                dated.push((day, title.to_string()));
                            }
                            day
                        });
                        vault.made.insert(key(title), day);
                    }
                }
                Err(e) => bad.push(format!("{}: {e}", path.display())),
            }
        }
        // What is not written down yet is worked out once, as saving a file again loses its first date.
        add_made(dir, dated);
        (vault, bad)
    }

    pub fn path(&self, title: &str) -> PathBuf {
        if let Some(lone) = &self.lone {
            return lone.path.clone();
        }
        if day_of(title).is_some() {
            return self.dir.join("days").join(format!("{title}.md"));
        }
        // Keep to the name the file already has, whatever its capitals.
        let title = self.notes.get(&key(title)).map_or(title, |n| &n.title);
        self.dir.join("pages").join(self.folder(title)).join(format!("{title}.md"))
    }

    pub fn folder(&self, title: &str) -> &str {
        self.places.get(&key(title)).map_or("", |f| f)
    }

    /// Says where a note is, or where a new one will go. Moves nothing.
    pub fn set_folder(&mut self, title: &str, folder: &str) {
        if folder.is_empty() || day_of(title).is_some() {
            self.places.remove(&key(title));
        } else {
            self.places.insert(key(title), folder.to_string());
        }
        self.stir();
    }

    /// Notes in a folder, newest first, even those still empty. Days, people and tags are not among them.
    pub fn notes_in(&self, folder: &str) -> Vec<&Note> {
        let mut out: Vec<&Note> = self.notes.values().filter(|n| n.day.is_none() && kind_of(&n.title) == Kind::Page && self.folder(&n.title) == folder).collect();
        out.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.title.cmp(&b.title)));
        out
    }

    /// Folders directly inside another.
    pub fn folders_in(&self, folder: &str) -> Vec<String> {
        let up = |f: &str| f.rsplit_once('/').map_or(String::new(), |p| p.0.to_string());
        self.folders.iter().filter(|f| up(f) == folder).cloned().collect()
    }

    pub fn changed(&self, title: &str) -> Option<SystemTime> {
        self.notes.get(&key(title)).map(|n| n.changed)
    }

    fn forget(&mut self, title: &str) {
        self.put(title, "");
        self.notes.remove(&key(title));
        self.places.remove(&key(title));
        self.made.remove(&key(title));
        self.stir();
    }

    /// Gives a note, person or tag another name, here, on disk and in every note that links to it.
    /// Returns the name it got.
    pub fn rename(&mut self, saver: &Saver, old: &str, new: &str) -> Result<String, String> {
        let kind = kind_of(old);
        let new = target(new).replace(['[', ']'], "");
        let new = new.trim().trim_start_matches(['@', '#', '.', ' ']);
        let new = match kind {
            Kind::Person | Kind::Tag => format!("{}{}", &old[..1], new.chars().map(|c| if word(c) { c } else { '-' }).collect::<String>()),
            _ => new.to_string(),
        };
        let (from_id, to_id) = (key(old), key(&new));
        if new.trim_start_matches(['@', '#']).is_empty() {
            return Err("A name needs at least one letter or number.".into());
        }
        if day_of(old).is_some() || day_of(&new).is_some() {
            return Err("Days keep their dates as names.".into());
        }
        if new == old {
            return Ok(new);
        }
        if from_id != to_id && (self.notes.contains_key(&to_id) || self.mentions.contains_key(&to_id)) {
            return Err(format!("There is already something called {new}."));
        }
        saver.flush();
        let folder = self.folder(old).to_string();
        let (from, to) = (self.path(old), self.dir.join("pages").join(&folder).join(format!("{new}.md")));
        if from.exists() {
            if from_id != to_id && to.exists() {
                return Err(format!("There is already a file called {new}.md."));
            }
            fs::rename(&from, &to).map_err(|e| format!("Could not rename it: {e}"))?;
        }
        let past = self.dir.join(".history");
        let _ = fs::rename(past.join(old), past.join(&new));
        let pinned: Vec<String> = pins(&self.dir).into_iter().map(|p| if key(&p) == from_id { new.clone() } else { p }).collect();
        if pinned.contains(&new) {
            write_pins(&self.dir, &pinned).map_err(|e| format!("Renamed, but its pin was lost: {e}"))?;
        }

        let mut touched: Vec<String> = self.mentions.get(&from_id).into_iter().flatten().filter_map(|id| self.notes.get(id)).map(|n| n.title.clone()).collect();
        let own = self.notes.get(&from_id).cloned();
        let made = self.made.get(&from_id).copied();
        self.forget(old);
        self.names.remove(&from_id);
        self.names.insert(to_id.clone(), new.clone());
        if let Some(note) = own {
            self.put(&new, &note.text);
            self.set_folder(&new, &folder);
            self.notes.get_mut(&to_id).unwrap().changed = note.changed;
            if let Some(day) = made {
                self.made.insert(to_id.clone(), day);
                remade(&self.dir, old, Some((day, new.clone())));
            }
            saver.opened(to, note.text);
            touched.push(new.clone());
        }
        for title in touched {
            let note = self.notes[&key(&title)].clone();
            let text: String = pieces(&note.text)
                .into_iter()
                .map(|(k, piece)| match k {
                    Kind::Page if key(&target(piece)) == from_id => format!("[[{new}]]"),
                    Kind::Person | Kind::Tag if key(piece) == from_id => new.clone(),
                    _ => piece.to_string(),
                })
                .collect();
            if text != note.text {
                let path = self.path(&title);
                self.put(&title, &text);
                self.notes.get_mut(&key(&title)).unwrap().changed = note.changed;
                // Known first, so the version before this is kept.
                saver.opened(path.clone(), note.text);
                saver.save(&self.dir, path, text);
            }
        }
        Ok(new)
    }

    /// Moves a note into a folder, making the folder if need be.
    pub fn move_note(&mut self, saver: &Saver, title: &str, folder: &str) -> Result<(), String> {
        let folder = clean(folder);
        if day_of(title).is_some() || self.folder(title) == folder {
            return Ok(());
        }
        saver.flush();
        self.new_folder(&folder)?;
        let from = self.path(title);
        let to = self.dir.join("pages").join(&folder).join(from.file_name().unwrap_or_default());
        if to.exists() {
            return Err(format!("{folder} already has a note called {title}."));
        }
        if from.exists() {
            fs::rename(&from, &to).map_err(|e| format!("Could not move it: {e}"))?;
        }
        self.set_folder(title, &folder);
        self.arrived(saver, title);
        Ok(())
    }

    /// The way from a note back up to the vault.
    pub fn up(&self, title: &str) -> String {
        if self.lone.is_some() {
            return String::new();
        }
        let folder = self.folder(title);
        "../".repeat(1 + folder.split('/').filter(|p| !p.is_empty()).count())
    }

    pub fn new_folder(&mut self, folder: &str) -> Result<(), String> {
        let folder = clean(folder);
        fs::create_dir_all(self.dir.join("pages").join(&folder)).map_err(|e| format!("Could not make that folder: {e}"))?;
        let mut path = folder.as_str();
        while !path.is_empty() {
            self.folders.insert(path.to_string());
            path = path.rsplit_once('/').map_or("", |p| p.0);
        }
        self.stir();
        Ok(())
    }

    /// Gives a folder another name where it is, and returns its new path.
    pub fn rename_folder(&mut self, saver: &Saver, old: &str, name: &str) -> Result<String, String> {
        let name = clean(&name.replace('/', "-"));
        if name.is_empty() {
            return Err("A folder needs a name.".into());
        }
        let new = old.rsplit_once('/').map_or(name.clone(), |p| format!("{}/{name}", p.0));
        self.relocate(saver, old, new)
    }

    /// Puts a folder, and all that is in it, inside another. An empty name means outside of any.
    pub fn move_folder(&mut self, saver: &Saver, old: &str, into: &str) -> Result<String, String> {
        if into == old || into.starts_with(&format!("{old}/")) {
            return Err("A folder cannot go inside itself.".into());
        }
        let name = old.rsplit('/').next().unwrap_or(old);
        self.relocate(saver, old, if into.is_empty() { name.to_string() } else { format!("{into}/{name}") })
    }

    fn relocate(&mut self, saver: &Saver, old: &str, new: String) -> Result<String, String> {
        if new == old {
            return Ok(new);
        }
        let (from, to) = (self.dir.join("pages").join(old), self.dir.join("pages").join(&new));
        if to.exists() && key(old) != key(&new) {
            return Err(format!("There is already a folder called {} there.", new.rsplit('/').next().unwrap_or(&new)));
        }
        saver.flush();
        fs::rename(&from, &to).map_err(|e| format!("Could not move that folder: {e}"))?;
        let moved = |path: &str| match path.strip_prefix(old) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{new}{rest}"),
            _ => path.to_string(),
        };
        self.folders = self.folders.iter().map(|f| moved(f)).collect();
        self.places.values_mut().for_each(|f| *f = moved(f));
        self.stir();
        let inside = |f: &str| f.strip_prefix(new.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/'));
        let titles: Vec<String> = self.places.iter().filter(|p| inside(p.1)).filter_map(|p| self.notes.get(p.0)).map(|n| n.title.clone()).collect();
        for title in titles {
            self.arrived(saver, &title);
        }
        Ok(new)
    }

    /// After a note's file has moved: photos are found from where the note is, so other apps can follow them too.
    fn arrived(&mut self, saver: &Saver, title: &str) {
        let (path, old, changed) = (self.path(title), self.text(title).to_string(), self.changed(title));
        let new = photo_links(&old, &self.up(title));
        saver.opened(path.clone(), old.clone());
        if new != old {
            self.put(title, &new);
            if let (Some(note), Some(changed)) = (self.notes.get_mut(&key(title)), changed) {
                note.changed = changed;
            }
            saver.save(&self.dir, path, new);
        }
    }

    /// Takes away a folder with nothing in it. The disk refuses if there is anything.
    pub fn remove_folder(&mut self, folder: &str) -> Result<(), String> {
        fs::remove_dir(self.dir.join("pages").join(folder)).map_err(|_| "Only an empty folder can go. Move or delete what is in it first.".to_string())?;
        self.folders.remove(folder);
        self.stir();
        Ok(())
    }

    /// Puts a note in the vault's `.trash` folder.
    pub fn trash(&mut self, saver: &Saver, title: &str) -> Result<(), String> {
        saver.flush();
        let from = self.path(title);
        if from.exists() {
            let dir = self.dir.join(".trash");
            let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S");
            fs::create_dir_all(&dir).and_then(|_| fs::rename(&from, dir.join(format!("{title} (deleted {stamp}).md")))).map_err(|e| format!("Could not delete it: {e}"))?;
        }
        if pins(&self.dir).iter().any(|p| key(p) == key(title)) {
            let _ = pin(&self.dir, title);
        }
        remade(&self.dir, title, None);
        self.forget(title);
        Ok(())
    }

    pub fn put(&mut self, title: &str, text: &str) {
        let id = key(title);
        if let Some(old) = self.notes.get(&id) {
            for link in &old.links {
                if let Some(set) = self.mentions.get_mut(link) {
                    set.remove(&id);
                    if set.is_empty() {
                        self.mentions.remove(link);
                    }
                }
            }
        }
        let mut links = Vec::new();
        for (kind, piece) in pieces(text) {
            if matches!(kind, Kind::Page | Kind::Person | Kind::Tag) {
                let name = target(piece);
                let link = key(&name);
                if link != id && !links.contains(&link) {
                    self.names.entry(link.clone()).or_insert(name);
                    self.mentions.entry(link.clone()).or_default().insert(id.clone());
                    links.push(link);
                }
            }
        }
        if day_of(title).is_none() {
            self.names.insert(id.clone(), title.to_string());
            self.made.entry(id.clone()).or_insert_with(|| chrono::Local::now().date_naive());
        }
        let note = Note { title: title.to_string(), day: day_of(title), text: text.to_string(), lower: text.to_lowercase(), links, level: level(text), changed: SystemTime::now() };
        let same = self.notes.get(&id).is_some_and(|old| (&old.title, &old.links, old.level) == (&note.title, &note.links, note.level));
        self.notes.insert(id, note);
        if !same {
            self.stir();
        }
    }

    pub fn text(&self, title: &str) -> &str {
        self.notes.get(&key(title)).map_or("", |n| &n.text)
    }

    /// The name as first written, so `[[candy shop]]` opens "Candy Shop".
    pub fn name(&self, title: &str) -> String {
        self.names.get(&key(title)).cloned().unwrap_or_else(|| title.to_string())
    }

    /// How much was written on a day, from 0 to 4.
    pub fn level(&self, day: NaiveDate) -> u8 {
        self.notes.get(&day.to_string()).map_or(0, |n| n.level)
    }

    /// How many notes link to this.
    pub fn mentioned(&self, title: &str) -> usize {
        self.mentions.get(&key(title)).map_or(0, |m| m.len())
    }

    /// Everything a note links to, in the order it comes up.
    pub fn links(&self, title: &str) -> Vec<String> {
        self.notes.get(&key(title)).map_or(Vec::new(), |n| n.links.iter().map(|l| self.name(l)).collect())
    }

    /// Everything linked or with a page of its own, most mentioned first.
    pub fn topics(&self) -> Vec<(String, usize)> {
        let mut all: Vec<(String, usize)> = self
            .names
            .iter()
            .filter(|(id, _)| day_of(id).is_none())
            .map(|(id, name)| (name.clone(), self.mentions.get(id).map_or(0, |m| m.len())))
            .filter(|(name, n)| *n > 0 || self.notes.contains_key(&key(name)))
            .collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all
    }

    /// What has been on your mind: the latest mentioned first.
    pub fn lately(&self, most: usize) -> Vec<String> {
        let mut all: Vec<(Option<NaiveDate>, usize, String)> = self
            .topics()
            .into_iter()
            .map(|(name, n)| {
                // Days sort before pages, so the last day is near the end.
                let last = self.mentions.get(&key(&name)).and_then(|m| m.iter().rev().find_map(|k| day_of(k)));
                (last, n, name)
            })
            .collect();
        all.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.cmp(&b.2)));
        all.into_iter().take(most).map(|t| t.2).collect()
    }

    /// Days with something written, newest first, each with its first line.
    pub fn days(&self, most: usize) -> Vec<Hit> {
        let written = self.notes.values().rev().filter(|n| n.day.is_some());
        written
            .filter_map(|n| n.text.lines().find(|l| !l.trim().is_empty()).map(|l| Hit { key: key(&n.title), title: n.title.clone(), line: l.trim().to_string() }))
            .take(most)
            .collect()
    }

    /// Lines that mention a page, newest day first, then pages.
    pub fn backlinks(&self, title: &str) -> Vec<Hit> {
        let id = key(title);
        let Some(from) = self.mentions.get(&id) else { return Vec::new() };
        let mut notes: Vec<&Note> = from.iter().filter_map(|k| self.notes.get(k)).collect();
        notes.sort_by(|a, b| b.day.cmp(&a.day));
        let mut out = Vec::new();
        for note in notes {
            let mut fence = Fence::default();
            for line in note.text.lines() {
                if !fence.holds(line) && pieces(line).iter().any(|(k, p)| *k != Kind::Plain && *k != Kind::Heading && key(&target(p)) == id) {
                    out.push(Hit { key: key(&note.title), title: note.title.clone(), line: line.trim().to_string() });
                }
            }
        }
        out
    }

    /// Notes holding every word asked for, and how many there are in all.
    pub fn search(&self, query: &str, most: usize) -> (Vec<Hit>, usize) {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return (Vec::new(), 0);
        }
        let mut found: Vec<(bool, &Note)> = Vec::new();
        for (id, note) in &self.notes {
            let named = words.iter().all(|w| id.contains(w.as_str()));
            if named || words.iter().all(|w| note.lower.contains(w.as_str()) || id.contains(w.as_str())) {
                found.push((named, note));
            }
        }
        let mut out: Vec<Hit> = self
            .topics()
            .into_iter()
            .filter(|(name, _)| !self.notes.contains_key(&key(name)) && words.iter().all(|w| key(name).contains(w.as_str())))
            .map(|(name, n)| Hit { key: key(&name), title: name, line: format!("Mentioned {n} times") })
            .collect();
        let total = found.len() + out.len();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.day.cmp(&a.1.day)));
        for (_, note) in found.into_iter().take(most) {
            let score = |l: &str| words.iter().filter(|w| l.to_lowercase().contains(w.as_str())).count();
            // The line holding the most of the words, and the first such line.
            let line = note.text.lines().rev().max_by_key(|l| score(l)).filter(|l| score(l) > 0);
            let line = line.or_else(|| note.text.lines().find(|l| !l.trim().is_empty())).unwrap_or("");
            out.push(Hit { key: key(&note.title), title: note.title.clone(), line: line.trim().to_string() });
        }
        out.truncate(most);
        (out, total)
    }

    /// The notes made on a day, by name.
    pub fn from_day(&self, day: NaiveDate) -> Vec<&Note> {
        self.notes.iter().filter(|(id, n)| n.day.is_none() && self.made.get(*id) == Some(&day)).map(|(_, n)| n).collect()
    }

    pub fn made(&self, title: &str) -> Option<NaiveDate> {
        self.made.get(&key(title)).copied()
    }

    /// How many notes were made on each day.
    pub fn made_on(&self) -> BTreeMap<NaiveDate, usize> {
        let mut out = BTreeMap::new();
        for day in self.notes.keys().filter_map(|id| self.made.get(id)) {
            *out.entry(*day).or_insert(0) += 1;
        }
        out
    }

    /// Entries from this same date in other years.
    pub fn on_this_day(&self, day: NaiveDate) -> Vec<&Note> {
        let mut out: Vec<&Note> = self
            .notes
            .values()
            .filter(|n| n.day.is_some_and(|d| d.year() < day.year() && d.month() == day.month() && d.day() == day.day()))
            .filter(|n| !n.text.trim().is_empty())
            .collect();
        out.reverse();
        out
    }
}

/// Pinned notes, one title to a line in the vault's own `pinned.txt`, so they travel with it.
pub fn pins(vault: &Path) -> Vec<String> {
    let text = fs::read_to_string(vault.join("pinned.txt")).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// Pins a note, or takes its pin out, and writes the list down.
pub fn pin(vault: &Path, title: &str) -> std::io::Result<Vec<String>> {
    let mut all = pins(vault);
    let had = all.len();
    all.retain(|t| key(t) != key(title));
    if all.len() == had {
        all.push(title.to_string());
    }
    write_pins(vault, &all)?;
    Ok(all)
}

fn write_pins(vault: &Path, all: &[String]) -> io::Result<()> {
    let part = vault.join("pinned.txt.part");
    fs::write(&part, all.iter().map(|t| format!("{t}\n")).collect::<String>())?;
    fs::rename(part, vault.join("pinned.txt"))
}

// When each note was made: a day and a name to a line in the vault's own `made.txt`, so it travels with the notes.
// The file's own dates do not last, as every save makes a new file.

static MADE: Mutex<()> = Mutex::new(());

fn read_made(vault: &Path) -> Vec<(NaiveDate, String)> {
    let text = fs::read_to_string(vault.join("made.txt")).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once(' ')).filter_map(|(day, title)| Some((day_of(day)?, title.trim().to_string()))).collect()
}

pub fn made_lines(all: &[(NaiveDate, String)]) -> String {
    all.iter().map(|(day, title)| format!("{day} {title}\n")).collect()
}

/// Not being able to write it only means that it is worked out again next time.
fn write_made(vault: &Path, mut all: Vec<(NaiveDate, String)>) {
    all.sort();
    let part = vault.join("made.txt.part");
    let _ = fs::write(&part, made_lines(&all)).and_then(|_| fs::rename(part, vault.join("made.txt")));
}

/// Writes down the notes that are not there yet.
fn add_made(vault: &Path, more: Vec<(NaiveDate, String)>) {
    if more.is_empty() {
        return;
    }
    let _one = MADE.lock().unwrap();
    let mut all = read_made(vault);
    let known: BTreeSet<String> = all.iter().map(|m| key(&m.1)).collect();
    let had = all.len();
    all.extend(more.into_iter().filter(|m| !known.contains(&key(&m.1))));
    if all.len() > had {
        write_made(vault, all);
    }
}

/// A note got another name, or went away.
fn remade(vault: &Path, old: &str, now: Option<(NaiveDate, String)>) {
    let _one = MADE.lock().unwrap();
    let mut all = read_made(vault);
    all.retain(|m| key(&m.1) != key(old) && now.as_ref().is_none_or(|n| key(&m.1) != key(&n.1)));
    all.extend(now);
    write_made(vault, all);
}

/// The day a note was made as far as can be told: from its name, its earliest version or its file.
/// Versions from before `since` are of another note of that name, which was deleted then.
fn first_day(vault: &Path, path: &Path, changed: SystemTime, since: Option<NaiveDateTime>) -> NaiveDate {
    let title = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some(at) = title.strip_prefix("Note ").or(title.strip_prefix("Idea ")).and_then(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H.%M.%S").ok()) {
        return at.date();
    }
    let made = fs::metadata(path).and_then(|m| m.created()).map_or(changed, |c| c.min(changed));
    let made = chrono::DateTime::<chrono::Local>::from(made).date_naive();
    versions(vault, path).iter().rfind(|v| since.is_none_or(|s| v.0 > s)).map_or(made, |v| v.0.date().min(made))
}

/// When notes were last deleted, by their keys.
fn deletions(vault: &Path) -> HashMap<String, NaiveDateTime> {
    let mut out = HashMap::new();
    for file in fs::read_dir(vault.join(".trash")).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let Some((title, when)) = name.strip_suffix(").md").and_then(|n| n.rsplit_once(" (deleted ")) else { continue };
        if let Ok(when) = NaiveDateTime::parse_from_str(when, STAMP) {
            let last = out.entry(key(title)).or_insert(when);
            *last = when.max(*last);
        }
    }
    out
}

/// When each note file last changed, and its size, to notice what other programs do.
pub fn stamps(vault: &Path) -> BTreeMap<PathBuf, (SystemTime, u64)> {
    let all = ["days", "pages"].into_iter().flat_map(|top| files(&vault.join(top), &mut |_| {}));
    all.filter_map(|path| {
        let about = fs::metadata(&path).ok()?;
        Some((path, (about.modified().ok()?, about.len())))
    }).collect()
}

/// The same for a single file.
pub fn stamp_of(path: &Path) -> BTreeMap<PathBuf, (SystemTime, u64)> {
    let about = fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    about.into_iter().map(|a| (path.to_path_buf(), a)).collect()
}

/// Every note file in a folder and the folders in it, telling `seen` about each of those. Hidden ones are left alone.
fn files(top: &Path, seen: &mut dyn FnMut(&str)) -> Vec<PathBuf> {
    let (mut out, mut left) = (Vec::new(), vec![top.to_path_buf()]);
    while let Some(dir) = left.pop() {
        // The listing already says what most things are, which saves asking the disk about each.
        let mut here: Vec<(PathBuf, Option<fs::FileType>)> = fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| (f.path(), f.file_type().ok().filter(|t| !t.is_symlink()))).collect();
        here.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, kind) in here {
            if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
                continue;
            }
            if path.extension().is_some_and(|e| e == "md") && kind.map_or_else(|| path.is_file(), |k| k.is_file()) {
                out.push(path);
            } else if kind.map_or_else(|| path.is_dir(), |k| k.is_dir()) {
                seen(&slashes(path.strip_prefix(top).unwrap_or(&path)));
                left.push(path);
            }
        }
    }
    out
}

fn slashes(path: &Path) -> String {
    path.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// A folder path with every part fit to be a name.
pub fn clean(folder: &str) -> String {
    folder.split('/').map(|p| target(p).trim_start_matches('.').trim().to_string()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
}

/// Points photo links at the vault's `photos` folder by way of `up`.
fn photo_links(text: &str, up: &str) -> String {
    let mut parts = text.split("](");
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        out += "](";
        let bare = part.trim_start_matches("../");
        if bare.starts_with("photos/") {
            out += up;
            out += bare;
        } else {
            out += part;
        }
    }
    out
}

/// The vaults inside Tide's folder, each a folder of its own.
pub fn vault_names(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().is_dir())
        .filter_map(|f| f.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    out.sort_by_key(|v| v.to_lowercase());
    out
}

/// The vaults and how many notes each holds.
pub fn vaults(root: &Path) -> Vec<(String, usize)> {
    let count = |dir: PathBuf| files(&dir, &mut |_| {}).len();
    vault_names(root).into_iter().map(|name| (name.clone(), count(root.join(&name).join("days")) + count(root.join(&name).join("pages")))).collect()
}

/// A line as it reads, without the Markdown around it. Links keep their marks.
pub fn plain(line: &str) -> String {
    let mut s = line.trim();
    let hashes = s.bytes().take_while(|b| *b == b'#').count();
    if hashes > 0 && s[hashes..].starts_with(' ') {
        s = s[hashes..].trim_start();
    }
    for mark in ["> ", "- ", "* ", "+ ", "[ ] ", "[x] ", "[X] "] {
        s = s.strip_prefix(mark).unwrap_or(s);
    }
    let mut out = s.replace("**", "").replace("~~", "");
    while let Some(a) = out.find("![") {
        let Some(b) = out[a..].find("](").and_then(|m| out[a + m..].find(')').map(|e| a + m + e + 1)) else { break };
        out.replace_range(a..b, "(photo)");
    }
    out
}

/// Whether a note still has the name it was given when it was made.
pub fn nameless(title: &str) -> bool {
    let timed = title.strip_prefix("Note ").or(title.strip_prefix("Idea "));
    timed.is_some_and(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H.%M.%S").is_ok())
        || title.strip_prefix("Untitled").is_some_and(|n| n.is_empty() || n.strip_prefix(' ').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
}

/// The first few words of a note, for where its name says nothing. Empty if there are none.
pub fn opening_words(text: &str) -> String {
    const MOST: usize = 20;
    let bare = |l: &str| plain(l).replace("[[", "").replace("]]", "").replace(['`', '*'], "").trim().to_string();
    let Some(line) = text.lines().map(bare).find(|l| l.chars().any(char::is_alphanumeric)) else { return String::new() };
    if line.chars().count() <= MOST {
        return line;
    }
    let cut: String = line.chars().take(MOST + 1).collect();
    // Whole words, unless the first one is very long.
    let end = cut.rfind(' ').filter(|e| *e >= 8).unwrap_or_else(|| cut.char_indices().last().map_or(0, |c| c.0));
    format!("{}\u{2026}", cut[..end].trim_end_matches(|c: char| !c.is_alphanumeric()))
}

const PROMPTS: [&str; 32] = [
    "What surprised you today?", "What's one small thing that went right?", "Who did you think about today?", "What are you putting off, and why?",
    "What did today smell, sound or taste like?", "What would you tell a friend about today?", "What's taking up the most room in your head?", "What do you want to remember about this week?",
    "What made you laugh lately?", "If today had a title, what would it be?", "What's something you changed your mind about?", "What are you looking forward to?",
    "Where did your energy go today?", "What's a question you can't stop asking?", "What did you notice that nobody else did?", "What would make tomorrow a little easier?",
    "Describe the room you're in.", "What are you proud of but haven't said out loud?", "What's an idea you'd try if it couldn't fail?", "What felt heavy today? What felt light?",
    "What's a tiny habit that's helping?", "What did you learn from someone else lately?", "What do you wish you'd said?", "What's worth doing slowly?",
    "What's been on repeat lately: a song, a thought, a meal?", "What would a perfectly ordinary good day look like?", "What can you let go of tonight?", "What's getting better, even slowly?",
    "What do you need more of right now?", "What place keeps coming back to you?", "What's something kind that happened?", "Start with: right now, I...",
];

/// Something to write about: the same all day, and another for each skip.
pub fn prompt(day: NaiveDate, skip: usize) -> &'static str {
    PROMPTS[(day.num_days_from_ce() as usize + skip) % PROMPTS.len()]
}

/// Keeps a photo in the vault's `photos` folder and returns its file name.
pub fn add_photo(dir: &Path, kind: &str, data: &[u8]) -> io::Result<String> {
    fs::create_dir_all(dir)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    for n in 1.. {
        let name = if n == 1 { format!("{stamp}.{kind}") } else { format!("{stamp}-{n}.{kind}") };
        match fs::OpenOptions::new().write(true).create_new(true).open(dir.join(&name)) {
            Ok(mut file) => {
                io::Write::write_all(&mut file, data)?;
                return Ok(name);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

// Earlier versions, kept as plain files in the vault's `.history` folder.

const STAMP: &str = "%Y-%m-%d %H%M%S";

fn past(vault: &Path, path: &Path) -> Option<PathBuf> {
    Some(vault.join(".history").join(path.file_stem()?))
}

/// Puts away what a note held, under the time it was last changed.
pub fn keep(vault: &Path, path: &Path, text: &str) -> io::Result<()> {
    let Some(dir) = past(vault, path) else { return Ok(()) };
    let when = fs::metadata(path).and_then(|m| m.modified()).unwrap_or_else(|_| std::time::SystemTime::now());
    let mut when: chrono::DateTime<chrono::Local> = when.into();
    fs::create_dir_all(&dir)?;
    loop {
        let to = dir.join(format!("{}.md", when.format(STAMP)));
        match fs::read_to_string(&to) {
            Ok(same) if same == text => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return fs::write(to, text),
            _ => when += chrono::Duration::seconds(1),
        }
    }
}

/// Earlier versions of a note, newest first.
pub fn versions(vault: &Path, path: &Path) -> Vec<(NaiveDateTime, PathBuf)> {
    let files = past(vault, path).and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|f| f.path());
    let mut out: Vec<(NaiveDateTime, PathBuf)> = files.filter_map(|p| Some((NaiveDateTime::parse_from_str(p.file_stem()?.to_str()?, STAMP).ok()?, p))).collect();
    out.sort();
    out.reverse();
    out
}

/// Saves files on its own thread, so typing never waits for the disk.
#[derive(Clone)]
pub struct Saver(mpsc::Sender<Job>);

enum Job {
    Opened(PathBuf, String),
    /// The vault, the file and its text.
    Save(PathBuf, PathBuf, String),
    Flush(mpsc::Sender<()>),
}

impl Saver {
    /// `failed` hears about every save that did not reach the disk.
    pub fn start(failed: impl Fn(String) + Send + 'static) -> Saver {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            // What this app last knew each file to hold, to notice edits made elsewhere.
            let mut known: HashMap<PathBuf, String> = HashMap::new();
            // When each note last had a version put away.
            let mut kept: HashMap<PathBuf, Instant> = HashMap::new();
            while let Ok(job) = rx.recv() {
                let mut waiting: BTreeMap<PathBuf, (PathBuf, String)> = BTreeMap::new();
                let mut done = Vec::new();
                for job in std::iter::once(job).chain(rx.try_iter()) {
                    match job {
                        Job::Opened(path, text) => {
                            // A save still waiting is newer than what was opened.
                            if !waiting.contains_key(&path) {
                                known.insert(path, text);
                            }
                        }
                        Job::Save(vault, path, text) => drop(waiting.insert(path, (vault, text))),
                        Job::Flush(tx) => done.push(tx),
                    }
                }
                for (path, (vault, text)) in waiting {
                    if let Some(old) = known.get(&path).filter(|old| !old.trim().is_empty() && **old != text) {
                        // One when writing starts, one each ten minutes, and one before most of a note goes.
                        let due = kept.get(&path).is_none_or(|t| t.elapsed() >= Duration::from_secs(600));
                        if due || (old.len() > 200 && text.len() * 2 < old.len()) {
                            if let Err(e) = keep(&vault, &path, old) {
                                failed(format!("Could not keep an earlier version of {}: {e}", path.display()));
                            }
                            kept.insert(path.clone(), Instant::now());
                        }
                    }
                    let new = !path.exists();
                    match save(&path, &text, known.get(&path)) {
                        Ok(other) => {
                            let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                            if new && day_of(&title).is_none() {
                                add_made(&vault, vec![(chrono::Local::now().date_naive(), title)]);
                            }
                            if let Some(other) = other {
                                let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                                failed(format!("{} was also changed somewhere else. You are seeing yours, and the other one is kept beside it as \"{}\".", path.file_stem().unwrap_or_default().to_string_lossy(), name(&other)));
                            }
                            known.insert(path, text);
                        }
                        Err(e) => failed(format!("Could not save {}: {e}", path.display())),
                    }
                }
                for tx in done {
                    let _ = tx.send(());
                }
            }
        });
        Saver(tx)
    }

    /// Remembers what a file held when it was opened, to notice if something else changes it.
    pub fn opened(&self, path: PathBuf, text: String) {
        let _ = self.0.send(Job::Opened(path, text));
    }

    pub fn save(&self, vault: &Path, path: PathBuf, text: String) {
        let _ = self.0.send(Job::Save(vault.to_path_buf(), path, text));
    }

    /// Waits until everything sent so far is on disk.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        if self.0.send(Job::Flush(tx)).is_ok() {
            let _ = rx.recv();
        }
    }
}

/// Writes beside the file and then swaps, so a crash leaves the old or the new text, never half.
/// Returns the copy it made if something else had changed the file meanwhile.
fn save(path: &Path, text: &str, known: Option<&String>) -> io::Result<Option<PathBuf>> {
    let mut other = None;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if let (Some(known), Ok(disk)) = (known, fs::read_to_string(path)) {
        if disk != *known && disk != text {
            // Something else changed it since. Keep that version too.
            let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S");
            let copy = path.with_extension(format!("other copy {stamp}.txt"));
            fs::write(&copy, disk)?;
            other = Some(copy);
        }
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    fs::write(&part, text)?;
    fs::rename(&part, path)?;
    Ok(other)
}

// The map.

pub struct Dot {
    pub title: String,
    /// What the map calls it: its title, or how the note starts if nobody gave it one.
    pub name: String,
    /// It has no title of its own, so its name makes way for the others.
    pub quiet: bool,
    /// Nor any words. Its name is only there when pointed at.
    pub blank: bool,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    speed: [f32; 3],
    /// The days it was mentioned, oldest first.
    days: Vec<i32>,
}

pub struct Line {
    pub a: usize,
    pub b: usize,
    weight: f32,
    pub first: i32,
}

#[derive(Default)]
pub struct Map {
    pub dots: Vec<Dot>,
    pub lines: Vec<Line>,
    pub first: i32,
    pub last: i32,
    /// The day being shown.
    pub now: i32,
    /// Counts rebuilds, so the screen knows when to fetch names again.
    pub version: u32,
    /// Whether everything lies on one plane.
    pub flat: bool,
    /// How much the dots still move.
    heat: f32,
    /// The dot in someone's hand and where the hand is.
    pub held: Option<(usize, [f32; 3])>,
    /// How springy things are: one while being played with, then settling to nothing.
    bounce: f32,
}

impl Map {
    /// Things mentioned on the same day pull together. Dots keep their places from the old map.
    pub fn rebuild(&mut self, vault: &Vault) {
        let old: HashMap<String, (f32, f32, f32)> = self.dots.drain(..).map(|d| (d.title, (d.x, d.y, d.z))).collect();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (i, (title, _)) in vault.topics().into_iter().enumerate() {
            let spin = i as f32 * 2.399_963;
            // New dots start spread through a ball.
            let out = 34.0 * (i as f32 + 0.5).cbrt();
            let high = (i as f32 * 0.618_034).fract() * 2.0 - 1.0;
            let flat = (1.0 - high * high).sqrt() * out;
            let (x, y, z) = old.get(&title).copied().unwrap_or((flat * spin.cos(), high * out, flat * spin.sin()));
            index.insert(key(&title), i);
            let quiet = nameless(&title);
            let words = if quiet { vault.notes.get(&key(&title)).map_or_else(String::new, |n| opening_words(&n.text)) } else { title.clone() };
            let blank = words.is_empty();
            self.dots.push(Dot { name: if blank { title.clone() } else { words }, title, quiet, blank, x, y, z, speed: [0.0; 3], days: Vec::new() });
        }
        let mut pairs: HashMap<(usize, usize), (f32, i32)> = HashMap::new();
        (self.first, self.last) = (i32::MAX, i32::MIN);
        for (id, note) in &vault.notes {
            let mut here: Vec<usize> = note.links.iter().filter_map(|l| index.get(l).copied()).collect();
            let day = note.day.map_or(i32::MIN, |d| d.num_days_from_ce());
            if note.day.is_some() {
                self.first = self.first.min(day);
                self.last = self.last.max(day);
                here.iter().for_each(|i| self.dots[*i].days.push(day));
            } else if let Some(me) = index.get(id) {
                for i in here.drain(..) {
                    let pair = pairs.entry((i.min(*me), i.max(*me))).or_insert((0.0, day));
                    pair.0 += 3.0;
                }
            }
            for (n, a) in here.iter().enumerate() {
                for b in &here[n + 1..] {
                    let pair = pairs.entry((*a.min(b), *a.max(b))).or_insert((0.0, day));
                    pair.0 += 1.0;
                    pair.1 = pair.1.min(day);
                }
            }
        }
        // Everything meets everything in time, so keep only each dot's strongest ties.
        let mut best: Vec<Vec<(f32, usize, usize)>> = vec![Vec::new(); self.dots.len()];
        for ((a, b), (weight, _)) in &pairs {
            let shared = weight / ((self.dots[*a].days.len().max(1) * self.dots[*b].days.len().max(1)) as f32).sqrt();
            best[*a].push((shared, *a, *b));
            best[*b].push((shared, *a, *b));
        }
        let mut keep: BTreeMap<(usize, usize), f32> = BTreeMap::new();
        for ties in &mut best {
            ties.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
            keep.extend(ties.iter().take(4).map(|t| ((t.1, t.2), t.0)));
        }
        self.lines = keep.into_iter().map(|((a, b), weight)| Line { a, b, weight: weight.min(1.0), first: pairs[&(a, b)].1 }).collect();
        if self.first > self.last {
            (self.first, self.last) = (0, 0);
        }
        self.now = self.last;
        self.version += 1;
        self.heat = 1.0;
        self.held = None;
    }

    /// Folds the map onto a plane or lets it open out again. The dots glide there.
    pub fn set_flat(&mut self, flat: bool) {
        if self.flat != flat {
            self.flat = flat;
            self.heat = 1.0;
            if !flat {
                // A nudge off the plane, or nothing would ever push them out of it.
                for (i, d) in self.dots.iter_mut().enumerate() {
                    d.z = ((i as f32 * 0.618_034).fract() - 0.5) * 60.0;
                }
            }
        }
    }

    pub fn moving(&self) -> bool {
        self.heat > 0.02
    }

    /// Gives a dot a shove.
    pub fn nudge(&mut self, i: usize, push: [f32; 3]) {
        (0..3).for_each(|k| self.dots[i].speed[k] += push[k]);
        self.heat = self.heat.max(0.6);
        self.bounce = 1.0;
    }

    /// One step of the push and pull. Far crowds are felt as a whole, so this stays quick with thousands.
    /// `time` is in sixtieths of a second, so it looks the same on any screen, only smoother on fast ones.
    pub fn step(&mut self, time: f32) {
        let n = self.dots.len();
        self.held = self.held.filter(|h| h.0 < n);
        if self.held.is_some() {
            self.heat = self.heat.max(0.7);
            self.bounce = 1.0;
        }
        if n == 0 || !self.moving() {
            return;
        }
        let at: Vec<[f32; 3]> = self.dots.iter().map(|d| [d.x, d.y, d.z]).collect();
        let lo = at.iter().fold([f32::MAX; 3], |m, p| [0, 1, 2].map(|k| m[k].min(p[k])));
        let hi = at.iter().fold([f32::MIN; 3], |m, p| [0, 1, 2].map(|k| m[k].max(p[k])));
        let side = ((n as f32 / 8.0).cbrt().ceil() as usize).clamp(1, 14);
        let size = ([0, 1, 2].map(|k| hi[k] - lo[k]).into_iter().fold(1.0, f32::max) / side as f32) * 1.001;
        let place = |p: &[f32; 3]| [0, 1, 2].map(|k| (((p[k] - lo[k]) / size) as usize).min(side - 1));
        let mut cells: Vec<([f32; 3], Vec<usize>)> = vec![([0.0; 3], Vec::new()); side * side * side];
        for (i, p) in at.iter().enumerate() {
            let c = place(p);
            let cell = &mut cells[(c[2] * side + c[1]) * side + c[0]];
            cell.0 = [0, 1, 2].map(|k| cell.0[k] + p[k]);
            cell.1.push(i);
        }
        let full: Vec<([usize; 3], [f32; 3], &Vec<usize>)> = cells
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.1.is_empty())
            .map(|(i, c)| ([i % side, i / side % side, i / side / side], c.0.map(|v| v / c.1.len() as f32), &c.1))
            .collect();
        let push = |f: &mut [f32; 3], p: &[f32; 3], from: &[f32; 3], mass: f32| {
            let d = [0, 1, 2].map(|k| p[k] - from[k]);
            let k = 60.0 * mass / (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + 30.0);
            (0..3).for_each(|i| f[i] += d[i] * k);
        };
        let mut tied = vec![false; n];
        self.lines.iter().for_each(|l| (tied[l.a], tied[l.b]) = (true, true));
        let mut force: Vec<[f32; 3]> = Vec::with_capacity(n);
        for (i, p) in at.iter().enumerate() {
            let c = place(p);
            // A gentle pull home, and a firmer one for dots with nothing else to hold them.
            let home = if tied[i] { 0.014 } else { 0.07 };
            let mut f = p.map(|v| -v * home);
            for (cell, middle, members) in &full {
                if (0..3).all(|k| cell[k].abs_diff(c[k]) <= 1) {
                    members.iter().filter(|j| **j != i).for_each(|j| push(&mut f, p, &at[*j], 1.0));
                } else {
                    push(&mut f, p, middle, members.len() as f32);
                }
            }
            force.push(f);
        }
        for l in &self.lines {
            let d = [0, 1, 2].map(|k| at[l.b][k] - at[l.a][k]);
            let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.1);
            let k = (far - 80.0) / far * (0.02 + 0.09 * l.weight);
            for i in 0..3 {
                force[l.a][i] += d[i] * k;
                force[l.b][i] -= d[i] * k;
            }
        }
        let drag = (0.82 + 0.12 * self.bounce).powf(time);
        self.bounce *= 0.982f32.powf(time);
        for (i, (d, f)) in self.dots.iter_mut().zip(force).enumerate() {
            if let Some((_, to)) = self.held.filter(|h| h.0 == i) {
                // The hand leads and the dot follows closely, keeping its speed for when it is let go.
                let part = 1.0 - 0.6f32.powf(time);
                for (k, p) in [&mut d.x, &mut d.y, &mut d.z].into_iter().enumerate() {
                    let go = (to[k] - *p) * part;
                    *p += go;
                    d.speed[k] = (go / time.max(0.1)).clamp(-14.0, 14.0);
                }
                continue;
            }
            for k in 0..3 {
                d.speed[k] = ((d.speed[k] + f[k] * time) * drag).clamp(-24.0, 24.0);
            }
            d.x += d.speed[0] * self.heat * time;
            d.y += d.speed[1] * self.heat * time;
            d.z += d.speed[2] * self.heat * time;
            if self.flat {
                d.z *= 0.88f32.powf(time);
                d.speed[2] = 0.0;
            }
        }
        self.heat *= 0.991f32.powf(time);
    }

    /// Size and glow of a dot on the day shown. Things on your mind glow; old things dim; the future is hidden.
    fn look(&self, d: &Dot) -> (f32, f32) {
        if d.days.is_empty() {
            return (4.0, 0.25);
        }
        let seen = d.days.partition_point(|day| *day <= self.now);
        if seen == 0 {
            return (0.0, 0.0);
        }
        let since = (self.now - d.days[seen - 1]) as f32;
        (3.0 + ((seen as f32).sqrt() * 1.2).min(13.0), (-since / 30.0).exp())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("journal-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_file_from_anywhere_keeps_its_place_and_its_ways() {
        let root = temp("lone");
        let away = root.join("Downloads");
        fs::create_dir_all(&away).unwrap();
        let file = real(&away).join("2026-01-02.txt");
        fs::write(&file, "\u{feff}one\r\ntwo [[Garden]]\r\n").unwrap();
        let (vault, raw) = Vault::alone(&root.join("Tide"), &file).unwrap();
        let title = vault.lone.as_ref().unwrap().name();
        assert_eq!((title.as_str(), vault.text(&title)), ("2026-01-02.txt", "one\ntwo [[Garden]]\n"));
        assert_eq!((vault.path(&title), vault.given(vault.text(&title))), (file.clone(), raw.clone()));
        let saver = Saver::start(|e| panic!("{e}"));
        saver.opened(file.clone(), raw.clone());
        saver.save(&vault.dir, file.clone(), vault.given("one\nthree\n"));
        saver.flush();
        assert_eq!(fs::read_to_string(&file).unwrap(), "\u{feff}one\r\nthree\r\n");
        // Nothing else next to it, and what was there before is kept in Tide's own folder.
        assert_eq!(fs::read_dir(&away).unwrap().count(), 1);
        let old = versions(&vault.dir, &file);
        assert_eq!((old.len(), fs::read_to_string(&old[0].1).unwrap()), (1, raw));
        assert!(vault_names(&root.join("Tide")).is_empty());
        // Not text, so left alone.
        fs::write(&file, [0xff, 0xfe, b'a', 0]).unwrap();
        assert!(Vault::alone(&root, &file).is_err());
        fs::write(&file, "a\0b").unwrap();
        assert!(Vault::alone(&root, &file).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn files_in_a_vault_are_known_as_its_notes() {
        let root = temp("among");
        fs::create_dir_all(root.join("Home/pages/School/Bio")).unwrap();
        let at = |p: &str| among(&root, &real(&root).join(p));
        let is = |v: &str, t: &str, f: &str| Some((v.to_string(), t.to_string(), f.to_string()));
        assert_eq!(at("Home/pages/School/Bio/Cells.md"), is("Home", "Cells", "School/Bio"));
        assert_eq!(at("Home/pages/Tea.md"), is("Home", "Tea", ""));
        assert_eq!(at("Home/days/2026-01-02.md"), is("Home", "2026-01-02", ""));
        for other in ["Home/.history/Tea/2026-01-02 101010.md", "Home/made.txt", "Tea.md", "Home/Tea.md", "Home/pages/list.txt"] {
            assert_eq!(at(other), None, "{other}");
        }
        assert_eq!(among(&root, Path::new("/elsewhere/Home/pages/Tea.md")), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pieces_find_links_and_keep_every_character() {
        let text = "# Today\nPoured with @mom at [[Candy Shop]]. #idea: ship é\nmail me@x.com, a [[ ]] b ## no\n";
        assert_eq!(pieces(text).iter().map(|p| p.1).collect::<String>(), text);
        let links: Vec<String> = pieces(text).iter().filter(|p| !matches!(p.0, Kind::Plain | Kind::Heading)).map(|p| target(p.1)).collect();
        assert_eq!(links, ["@mom", "Candy Shop", "#idea"]);
    }

    #[test]
    fn nothing_in_code_is_a_link() {
        let text = "a #b `#c @d` #e `\n```c\n#include <x>\n@y [[Z]]\n```\n@f\n``` a`b #g\n";
        assert_eq!(pieces(text).iter().map(|p| p.1).collect::<String>(), text);
        let links: Vec<&str> = pieces(text).iter().filter(|p| !matches!(p.0, Kind::Plain | Kind::Heading)).map(|p| p.1).collect();
        assert_eq!(links, ["#b", "#e", "@f", "#g"]);
        let mut v = Vault::new(Path::new("x"));
        v.put("Code", "```\n[[Z]] in it\n```\nand [[Z]]");
        assert_eq!(v.backlinks("Z").iter().map(|h| h.line.as_str()).collect::<Vec<_>>(), ["and [[Z]]"]);
    }

    #[test]
    fn editing_moves_links() {
        let mut v = Vault::new(Path::new("x"));
        v.put("2026-12-28", "saw @Mom about [[Candy Shop]]\nand rain");
        v.put("2026-12-27", "[[candy shop]] again");
        assert_eq!(v.name("CANDY SHOP"), "Candy Shop");
        assert_eq!(v.backlinks("Candy Shop").iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["2026-12-28", "2026-12-27"]);
        assert_eq!(v.backlinks("@mom")[0].line, "saw @Mom about [[Candy Shop]]");
        v.put("2026-12-28", "nothing");
        assert!(v.backlinks("@mom").is_empty());
        assert_eq!(v.topics(), [("Candy Shop".to_string(), 1)]);
    }

    #[test]
    fn lately_puts_the_newest_first_and_vaults_are_folders() {
        let mut v = Vault::new(Path::new("x"));
        v.put("2026-01-01", "[[Old]] [[Old]] @both");
        v.put("2026-02-01", "\n[[New]] @both");
        v.put("Page", "[[Only here]]");
        assert_eq!(v.lately(3), ["@both", "New", "Old"]);
        assert_eq!(v.days(9).iter().map(|h| h.line.as_str()).collect::<Vec<_>>(), ["[[New]] @both", "[[Old]] [[Old]] @both"]);
        let root = temp("vaults");
        fs::create_dir_all(root.join("Work/days")).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::write(root.join("Work/days/2026-01-01.md"), "x").unwrap();
        fs::write(root.join("tide-settings.txt"), "x").unwrap();
        assert_eq!(vaults(&root), [("home".to_string(), 0), ("Work".to_string(), 1)]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_day_a_note_was_made_is_kept() {
        let dir = temp("made");
        for (path, text) in [
            ("days/2026-01-01.md", "x"), ("pages/Note 2025-03-04 10.20.30.md", "timed"), ("pages/Old.md", "old"), ("pages/Told.md", ""),
            (".history/Old/2025-02-03 101112.md", "older"), (".history/Old/2025-05-03 101112.md", "newer"),
            // Two notes that took the name of a deleted one, the second already written down wrong.
            ("pages/Again.md", "this one"), (".history/Again/2025-01-01 101112.md", "the first one"), (".history/Again/2025-06-07 101112.md", "this one"), (".trash/Again (deleted 2025-06-01 101112).md", ""),
            ("pages/Twice.md", ""), (".history/Twice/2025-06-09 101112.md", "this one"), (".trash/Twice (deleted 2025-06-01 101112).md", ""),
            ("made.txt", "2024-12-19 told\n2025-01-02 Twice\nnot a line\n2024-01-01 Away for now\n"),
        ] {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let saver = Saver::start(|e| panic!("{e}"));
        let on = |v: &Vault, day: &str| v.from_day(day_of(day).unwrap()).iter().map(|n| n.title.clone()).collect::<Vec<_>>();
        let today = chrono::Local::now().date_naive().to_string();
        let (mut v, bad) = Vault::load(&dir);
        assert!(bad.is_empty());
        assert_eq!((on(&v, "2025-03-04").len(), on(&v, "2025-02-03"), on(&v, "2024-12-19")), (1, vec!["Old".to_string()], vec!["Told".to_string()]));
        // Written down, with what is only away for now.
        assert_eq!(fs::read_to_string(dir.join("made.txt")).unwrap(), "2024-01-01 Away for now\n2024-12-19 told\n2025-02-03 Old\n2025-03-04 Note 2025-03-04 10.20.30\n2025-06-07 Again\n2025-06-09 Twice\n");
        // Another name, another folder and more words change nothing.
        v.rename(&saver, "Old", "Older").unwrap();
        v.move_note(&saver, "Older", "School").unwrap();
        for (title, text) in [("Older", "old, and more"), ("Fresh", "new"), ("Named only", "")] {
            v.put(title, text);
            saver.save(&dir, v.path(title), text.into());
        }
        v.trash(&saver, "Told").unwrap();
        saver.flush();
        let (back, _) = Vault::load(&dir);
        for v in [&v, &back] {
            assert_eq!((on(v, "2025-02-03"), on(v, "2024-12-19").len()), (vec!["Older".to_string()], 0));
            assert_eq!(on(v, &today), ["Fresh", "Named only"]);
            assert_eq!(v.made_on().len(), 5);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn renaming_and_moving_keep_every_word() {
        let dir = temp("rename");
        let saver = Saver::start(|e| panic!("{e}"));
        let mut v = Vault::new(&dir);
        for (title, text) in [("2026-01-01", "[[garden]] and [[Garden]]s with @sam, not @samuel. é"), ("Garden", "me: [[Garden]] ![](../photos/a.png) [x](../other)"), ("Other", "nothing")] {
            v.put(title, text);
            saver.save(&dir, v.path(title), text.into());
        }
        saver.flush();
        pin(&dir, "Garden").unwrap();
        assert!(v.rename(&saver, "Garden", "other").is_err());
        assert!(v.rename(&saver, "Garden", " [] ").is_err());
        assert!(v.rename(&saver, "Garden", "2026-01-01").is_err());
        assert!(v.rename(&saver, "2026-01-01", "x").is_err());
        assert_eq!(v.text("Garden"), "me: [[Garden]] ![](../photos/a.png) [x](../other)");
        assert_eq!(v.rename(&saver, "Garden", "The: Yard").unwrap(), "The- Yard");
        assert_eq!(v.rename(&saver, "@sam", "sam jr").unwrap(), "@sam-jr");
        v.move_note(&saver, "The- Yard", "Home/ Out side ").unwrap();
        saver.flush();
        assert_eq!(v.rename_folder(&saver, "Home", "House").unwrap(), "House");
        assert_eq!(v.rename(&saver, "the- yard", "the yard").unwrap(), "the yard");
        // Into another folder and out again, with the way to its photos following along.
        v.new_folder("Shed").unwrap();
        assert_eq!(v.move_folder(&saver, "House", "Shed").unwrap(), "Shed/House");
        assert!(v.text("the yard").contains("](../../../../photos/a.png)"));
        assert!(v.move_folder(&saver, "Shed", "Shed/House").is_err() && v.move_folder(&saver, "Shed", "Shed").is_err());
        assert_eq!(v.move_folder(&saver, "Shed/House", "").unwrap(), "House");
        v.remove_folder("Shed").unwrap();
        saver.flush();
        let (back, bad) = Vault::load(&dir);
        assert!(bad.is_empty(), "{bad:?}");
        for v in [&v, &back] {
            assert_eq!(v.text("2026-01-01"), "[[the yard]] and [[the yard]]s with @sam-jr, not @samuel. é");
            assert_eq!(v.text("the yard"), "me: [[the yard]] ![](../../../photos/a.png) [x](../other)");
            assert_eq!((v.folder("the yard"), v.notes.len(), v.backlinks("the yard").len()), ("House/Out side", 3, 1));
            assert_eq!((v.folders_in(""), v.folders_in("House")), (vec!["House".to_string()], vec!["House/Out side".to_string()]));
        }
        assert_eq!(pins(&dir), ["the yard"]);
        assert!(v.remove_folder("House/Out side").is_err());
        v.trash(&saver, "the yard").unwrap();
        assert!(pins(&dir).is_empty() && v.remove_folder("House/Out side").is_ok());
        assert_eq!(fs::read_dir(dir.join(".trash")).unwrap().count(), 1);
        // Two notes of one name: both files stay, and the second is reported.
        fs::create_dir_all(dir.join("pages/A")).unwrap();
        fs::write(dir.join("pages/A/Other.md"), "second").unwrap();
        let (two, bad) = Vault::load(&dir);
        assert_eq!((two.text("Other"), bad.len()), ("nothing", 1));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pins_go_in_and_come_out() {
        let dir = temp("pins");
        fs::create_dir_all(&dir).unwrap();
        assert!(pins(&dir).is_empty());
        pin(&dir, "Garden").unwrap();
        pin(&dir, "2026-01-01").unwrap();
        assert_eq!(pins(&dir), ["Garden", "2026-01-01"]);
        assert_eq!(pin(&dir, "garden").unwrap(), ["2026-01-01"]);
        assert_eq!(pins(&dir), ["2026-01-01"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_real_changes_stir_the_sidebar() {
        let mut v = Vault::new(Path::new("x"));
        v.put("2026-01-01", "a [[B]]");
        let day = day_of("2026-01-01").unwrap();
        let mut last = v.shape;
        let mut moved = |v: &Vault| std::mem::replace(&mut last, v.shape) != v.shape;
        v.put("2026-01-01", "a little more about [[B]]");
        assert!(!moved(&v));
        v.put("2026-01-01", "a little more about [[B]] and @c");
        assert!(moved(&v) && v.links("2026-01-01") == ["B", "@c"]);
        v.put("2026-01-01", &format!("[[B]] @c {}", "word ".repeat(400)));
        assert!(moved(&v) && v.level(day) == 4);
        v.put("2026-01-01", " ");
        assert!(moved(&v) && v.level(day) == 0);
        v.put("New", "");
        assert!(moved(&v) && v.notes_in("").len() == 1);
        v.set_folder("New", "Here");
        assert!(moved(&v) && Vault::new(Path::new("x")).shape != v.shape);
    }

    #[test]
    fn search_wants_every_word() {
        let mut v = Vault::new(Path::new("x"));
        v.put("2026-01-01", "cedar wax\nwith Rain");
        v.put("2026-01-02", "cedar only");
        let (hits, total) = v.search("RAIN cedar", 10);
        assert_eq!((hits.len(), total), (1, 1));
        assert_eq!(v.search("cedar", 10).0[0].title, "2026-01-02");
        assert_eq!(v.search("  ", 10).1, 0);
    }

    #[test]
    fn plain_lines_drop_the_symbols() {
        assert_eq!(plain("## A **big** day"), "A big day");
        assert_eq!(plain("- [x] call @mom"), "call @mom");
        assert_eq!(plain("#idea ![](../photos/a.jpg) ok"), "#idea (photo) ok");
        assert_eq!(plain("wow ![ no"), "wow ![ no");
        assert!((0..40).all(|n| !prompt(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(), n).is_empty()));
    }

    #[test]
    fn versions_are_kept_and_photos_never_collide() {
        let dir = temp("versions");
        let path = dir.join("pages/Plan.md");
        let saver = Saver::start(|e| panic!("{e}"));
        let long = "word ".repeat(100);
        saver.save(&dir, path.clone(), "one".into());
        saver.flush();
        for text in ["two", "three", &long, "oops", "more"] {
            saver.save(&dir, path.clone(), text.into());
            saver.flush();
        }
        let all: Vec<String> = versions(&dir, &path).into_iter().map(|v| fs::read_to_string(v.1).unwrap()).collect();
        // The first, and the long one just before it was wiped. Not every keystroke.
        assert_eq!(all, [long, "one".to_string()]);
        let (a, b) = (add_photo(&dir.join("photos"), "png", b"a").unwrap(), add_photo(&dir.join("photos"), "png", b"b").unwrap());
        assert_ne!(a, b);
        assert_eq!(fs::read(dir.join("photos").join(a)).unwrap(), b"a");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saved_files_come_back_and_outside_edits_are_kept() {
        let dir = temp("save");
        let saver = Saver::start(|e| panic!("{e}"));
        let mut v = Vault::new(&dir);
        for (title, text) in [("2026-12-28", "one"), ("2026-12-28", "one two é"), ("@mom", "likes tea")] {
            v.put(title, text);
            saver.save(&dir, v.path(title), text.into());
        }
        saver.flush();
        let (back, bad) = Vault::load(&dir);
        assert!(bad.is_empty());
        assert_eq!((back.text("2026-12-28"), back.text("@mom")), ("one two é", "likes tea"));
        fs::write(v.path("@mom"), "typed in another app").unwrap();
        saver.save(&dir, v.path("@mom"), "likes coffee".into());
        saver.flush();
        let files: Vec<String> = fs::read_dir(dir.join("pages")).unwrap().map(|f| fs::read_to_string(f.unwrap().path()).unwrap()).collect();
        assert_eq!(files.len(), 2);
        assert!(files.contains(&"typed in another app".to_string()) && files.contains(&"likes coffee".to_string()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_thrown_dot_pulls_its_neighbors_and_comes_to_rest() {
        let mut v = Vault::new(Path::new("x"));
        for day in 1..=9 {
            v.put(&format!("2026-01-0{day}"), &format!("[[Hub]] [[Leaf {day}]] [[Leaf {}]]", day % 4));
        }
        let mut map = Map::default();
        map.rebuild(&v);
        let settle = |map: &mut Map| (0..3000).for_each(|_| map.step(1.0));
        settle(&mut map);
        let hub = map.dots.iter().position(|d| d.title == "Hub").unwrap();
        let leaf = map.lines.iter().find(|l| l.a == hub || l.b == hub).map(|l| if l.a == hub { l.b } else { l.a }).unwrap();
        let before = map.dots[leaf].x;
        map.held = Some((hub, [300.0, 0.0, 0.0]));
        (0..60).for_each(|_| map.step(1.0));
        assert!((map.dots[hub].x - 300.0).abs() < 1.0 && map.dots[leaf].x > before + 20.0);
        map.held = None;
        map.nudge(leaf, [0.0, 90.0, 0.0]);
        // Slow screens take bigger steps, and that must not blow up.
        (0..1500).for_each(|_| map.step(3.0));
        assert!(!map.moving() && map.dots.iter().all(|d| d.x.hypot(d.y).hypot(d.z) < 600.0));
    }

    #[test]
    fn notes_without_a_title_go_by_their_first_words_on_the_map() {
        assert!(nameless("Note 2026-12-30 16.23.09") && nameless("Untitled") && nameless("Untitled 12"));
        assert!(!nameless("Note to self") && !nameless("Untitled album") && !nameless("Note 2026-12-30"));
        assert_eq!(opening_words("\n---\n# Call the [[landlord]] about rent\nmore"), "Call the landlord\u{2026}");
        assert_eq!(opening_words("- [ ] **eggs**"), "eggs");
        assert_eq!(opening_words("https://example.com/a/very/long/way"), "https://example.com/\u{2026}".replace("/\u{2026}", "\u{2026}"));
        assert_eq!(opening_words(" \n---\n"), "");
        let mut v = Vault::new(Path::new("x"));
        v.put("Note 2026-12-30 16.23.09", "buy oats [[Garden]]");
        v.put("Untitled", "[[Garden]]");
        let mut map = Map::default();
        map.rebuild(&v);
        let of = |t: &str| map.dots.iter().find(|d| d.title == t).unwrap();
        assert_eq!((of("Garden").name.as_str(), of("Garden").quiet), ("Garden", false));
        assert_eq!((of("Note 2026-12-30 16.23.09").name.as_str(), of("Note 2026-12-30 16.23.09").quiet), ("buy oats Garden", true));
    }

    #[test]
    fn the_map_settles_and_hides_the_future() {
        let mut v = Vault::new(Path::new("x"));
        v.put("2026-01-01", "[[A]] [[B]]");
        v.put("2026-03-01", "[[B]] @c");
        let mut map = Map::default();
        map.rebuild(&v);
        while map.moving() {
            map.step(1.0);
        }
        assert!(map.dots.iter().any(|d| d.z.abs() > 5.0));
        map.set_flat(true);
        while map.moving() {
            map.step(1.0);
        }
        assert!(map.dots.iter().all(|d| d.z.abs() < 0.01));
        assert!(map.dots.iter().all(|d| d.x.is_finite() && d.x.abs() < 1000.0));
        assert_eq!((map.dots.len(), map.lines.len()), (3, 2));
        map.now = map.first;
        let c = map.dots.iter().find(|d| d.title == "@c").unwrap();
        assert_eq!(map.look(c).0, 0.0);
    }
}
