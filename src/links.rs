//! The icon outside Tide's window: on the taskbar, and on Tide's shortcuts in the Start menu, on the desktop and pinned to the taskbar.
//!
//! Left to itself Windows shows the icon of a shortcut on the taskbar, and only reads it again when the window has been away. So Tide asks
//! for a place of its own there, which shows the window's icon as it changes. Only when it is pinned, the pin's icon is the one that counts.

use brain::badge::{self, Dress};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, IShellLinkW, ITaskbarList, SHChangeNotify, SHGetKnownFolderPath, SetCurrentProcessExplicitAppUserModelID, ShellLink, TaskbarList, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_PATHW};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible};

/// Asks for a place of Tide's own on the taskbar. This has to come before its first window.
pub fn own_place() {
    let Ok(me) = std::env::current_exe() else { return };
    // A pin only holds the window if both have the same name, or neither has one.
    let name = match pinned(&me) {
        Some(name) if name.is_empty() => return,
        Some(name) => name,
        None => {
            let place = me.to_string_lossy().to_lowercase();
            format!("Tide.{:08x}", place.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193)))
        }
    };
    // SAFETY: the name ends in a zero and is copied.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(name)) };
}

/// The name on the pin that opens this program, which may be empty, if there is one.
fn pinned(me: &Path) -> Option<String> {
    let exe = me.file_name()?.to_string_lossy().to_lowercase().into_bytes();
    // Reading them as shortcuts takes longer, so only those that name the program are.
    let named = |at: &PathBuf| {
        let all: Vec<u8> = std::fs::read(at).unwrap_or_default().iter().filter(|b| **b != 0).map(|b| b.to_ascii_lowercase()).collect();
        all.windows(exe.len()).any(|w| w == exe)
    };
    let some: Vec<PathBuf> = links_in(pins()).into_iter().filter(named).collect();
    if some.is_empty() {
        return None;
    }
    let me = me.to_owned();
    let read = move || {
        // SAFETY: this thread is new, and COM is only used on it.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().ok()?;
        let link = some.iter().find_map(|at| opens(at, &me))?;
        // SAFETY: as above.
        let name = unsafe { link.cast::<IPropertyStore>().and_then(|all| all.GetValue(&PKEY_AppUserModel_ID)) };
        Some(name.map(|n| n.to_string()).unwrap_or_default())
    };
    std::thread::spawn(read).join().ok()?
}

/// Puts an icon on the shortcuts, once nothing else was chosen for a moment.
pub fn wear(name: String, dress: Dress, boxed: bool) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    /// Held while the shortcuts change.
    static BUSY: Mutex<()> = Mutex::new(());
    let turn = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if LAST.load(Ordering::SeqCst) != turn {
            return;
        }
        let Ok(me) = std::env::current_exe() else { return };
        // SAFETY: this thread is new, and COM is only used on it.
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            return;
        }
        let Some(icon) = kept(&me, &name, dress, boxed) else { return };
        // The one Tide came with is as good, if that is the one wanted.
        let first = (dress == badge::DEEP && boxed).then(|| me.with_file_name("tide.ico"));
        let fine = |link: &IShellLinkW| wears(link, &icon) || first.as_ref().is_some_and(|f| wears(link, f));
        let change = |folder| {
            for at in links_in(folder) {
                if let Some(link) = opens(&at, &me).filter(|link| !fine(link)) {
                    let _ = put(&at, &link, &icon);
                }
            }
        };
        change(known(&FOLDERID_Programs));
        change(known(&FOLDERID_Desktop));
        // Windows does not look at a pin again while its window is there.
        if links_in(pins()).iter().filter_map(|at| opens(at, &me)).any(|link| !fine(&link)) {
            while_away(|| change(pins()));
        }
    });
}

/// The file an icon is in. It is written the first time it is needed, each under a name of its own, as Windows remembers what a file looked like.
/// So the number goes up when the drawing changes.
fn kept(me: &Path, name: &str, dress: Dress, boxed: bool) -> Option<PathBuf> {
    let at = me.parent()?.join("icons").join(format!("{name}-2.ico"));
    if !at.exists() {
        std::fs::create_dir_all(at.parent()?).ok()?;
        std::fs::write(&at, badge::file(dress, boxed)).ok()?;
    }
    Some(at)
}

/// One of the folders Windows knows.
fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: Windows gives text that ends in a zero and is ours to free, which happens once it is copied.
    unsafe {
        let given = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = given.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(given.0.cast()));
        path
    }
}

/// Where Windows keeps what is pinned to the taskbar.
fn pins() -> Option<PathBuf> {
    known(&FOLDERID_RoamingAppData).map(|p| p.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"))
}

fn links_in(folder: Option<PathBuf>) -> Vec<PathBuf> {
    let all = folder.and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten().map(|f| f.path());
    all.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))).collect()
}

fn text(room: &[u16]) -> String {
    String::from_utf16_lossy(&room[..room.iter().position(|c| *c == 0).unwrap_or(room.len())])
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// The shortcut in a file, if it opens this program.
fn opens(at: &Path, me: &Path) -> Option<IShellLinkW> {
    // SAFETY: COM is ready on this thread, and the path ends in a zero.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(at), STGM_READWRITE).ok()?;
        let mut room = [0u16; 1024];
        link.GetPath(&mut room, std::ptr::null_mut(), 0).ok()?;
        same(Path::new(&text(&room)), me).then_some(link)
    }
}

/// Whether a shortcut has this icon.
fn wears(link: &IShellLinkW, icon: &Path) -> bool {
    let (mut room, mut which) = ([0u16; 1024], 0);
    // SAFETY: as above.
    unsafe { link.GetIconLocation(&mut room, &mut which) }.is_ok() && same(Path::new(&text(&room)), icon)
}

/// Gives a shortcut this icon and has Windows look at it.
fn put(at: &Path, link: &IShellLinkW, icon: &Path) -> windows::core::Result<()> {
    // SAFETY: as above.
    unsafe {
        let at = HSTRING::from(at);
        link.SetIconLocation(&HSTRING::from(icon), 0)?;
        link.cast::<IPersistFile>()?.Save(&at, true)?;
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSH, Some(at.as_ptr().cast()), None);
    }
    Ok(())
}

/// Takes Tide's windows off the taskbar, does something, and puts them back.
fn while_away(act: impl FnOnce()) {
    extern "system" fn one(window: HWND, all: LPARAM) -> windows::core::BOOL {
        // SAFETY: `all` is the list below, which outlives the search.
        unsafe {
            let mut owner = 0;
            GetWindowThreadProcessId(window, Some(&mut owner));
            if owner == std::process::id() && IsWindowVisible(window).as_bool() && GetWindowTextLengthW(window) > 0 {
                (*(all.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: COM is ready on this thread, and a window that closed meanwhile is only refused.
    unsafe {
        let _ = EnumWindows(Some(one), LPARAM(&mut all as *mut _ as isize));
        let Ok(bar) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) else { return };
        if bar.HrInit().is_err() {
            return;
        }
        for w in &all {
            let _ = bar.DeleteTab(*w);
        }
        std::thread::sleep(Duration::from_millis(150));
        act();
        std::thread::sleep(Duration::from_millis(300));
        for w in &all {
            let _ = bar.AddTab(*w);
            if GetForegroundWindow() == *w {
                let _ = bar.ActivateTab(*w);
            }
        }
    }
}

