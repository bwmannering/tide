//! The icon outside Tide's window. Windows takes the one on the taskbar from Tide's shortcut, open or not, so a new icon has to go on the
//! shortcuts too: in the Start menu, on the desktop and pinned to the taskbar. Only those that open this very Tide are touched.

use brain::badge::{self, Dress};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, IShellLinkW, ITaskbarList, SHChangeNotify, SHGetKnownFolderPath, ShellLink, TaskbarList, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_PATHW};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible};

/// Puts an icon on the shortcuts, once nothing else was chosen for a moment.
///
/// Windows does not look at a shortcut again while its window is on the taskbar. So the window goes away, the shortcut changes, and it comes back.
/// It can miss the first change of a shortcut for up to three seconds, so once nothing more is chosen it all happens once more.
pub fn wear(name: String, dress: Dress, boxed: bool) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    /// Held while the taskbar changes. Whether the second time is still to come.
    static AGAIN: Mutex<bool> = Mutex::new(false);
    let turn = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        let latest = || LAST.load(Ordering::SeqCst) == turn;
        let mut again = AGAIN.lock().unwrap_or_else(|e| e.into_inner());
        if !latest() {
            return;
        }
        let Ok(me) = std::env::current_exe() else { return };
        // SAFETY: this thread is new, and COM is only used on it.
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            return;
        }
        let mine: Vec<(PathBuf, IShellLinkW)> = shortcuts().into_iter().filter_map(|at| Some((opens(&at, &me)?, at))).map(|(link, at)| (at, link)).collect();
        if mine.is_empty() {
            return;
        }
        let Some(icon) = kept(&me, &name, dress, boxed) else { return };
        // The one Tide came with is as good, if that is the one wanted.
        let first = (dress == badge::DEEP && boxed).then(|| me.with_file_name("tide.ico"));
        let mine: Vec<_> = mine.into_iter().filter(|(_, link)| !first.as_ref().is_some_and(|f| wears(link, f))).collect();
        if mine.iter().any(|(_, link)| !wears(link, &icon)) {
            look_again(&mine, &icon);
            *again = true;
        }
        if *again {
            drop(again);
            std::thread::sleep(Duration::from_millis(3500));
            let mut again = AGAIN.lock().unwrap_or_else(|e| e.into_inner());
            if latest() {
                look_again(&mine, &icon);
                *again = false;
            }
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

/// Every shortcut where Tide's own could be.
fn shortcuts() -> Vec<PathBuf> {
    // SAFETY: Windows gives text that ends in a zero and is ours to free, which happens once it is copied.
    let known = |id| unsafe {
        let given = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = given.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(given.0.cast()));
        path
    };
    let pinned = known(&FOLDERID_RoamingAppData).map(|p| p.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    [known(&FOLDERID_Programs), known(&FOLDERID_Desktop), pinned]
        .into_iter()
        .flatten()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|all| all.flatten().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .collect()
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
        if !wears(link, icon) {
            link.SetIconLocation(&HSTRING::from(icon), 0)?;
            link.cast::<IPersistFile>()?.Save(&at, true)?;
        }
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSH, Some(at.as_ptr().cast()), None);
    }
    Ok(())
}

/// Takes Tide's windows off the taskbar, gives the shortcuts their icon, and puts the windows back.
fn look_again(mine: &[(PathBuf, IShellLinkW)], icon: &Path) {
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
        for (at, link) in mine {
            let _ = put(at, link, icon);
        }
        std::thread::sleep(Duration::from_millis(300));
        for w in &all {
            let _ = bar.AddTab(*w);
            if GetForegroundWindow() == *w {
                let _ = bar.ActivateTab(*w);
            }
        }
    }
}

