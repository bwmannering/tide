//! The icon outside Tide's window. Windows takes the one on the taskbar from Tide's shortcut, open or not, so a new icon has to go on the
//! shortcuts too: in the Start menu, on the desktop and pinned to the taskbar. Only those that open this very Tide are touched.

use brain::badge::{self, Dress};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, IShellLinkW, ITaskbarList, SHChangeNotify, SHGetKnownFolderPath, ShellLink, TaskbarList, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_PATHW};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible};

/// Puts an icon on the shortcuts, once nothing else was chosen for a moment.
pub fn wear(name: String, dress: Dress, boxed: bool) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let turn = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        if LAST.load(Ordering::SeqCst) != turn {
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
        let mut changed = false;
        for (at, link) in mine {
            changed |= put(&at, &link, &icon).unwrap_or(false);
        }
        // Windows takes up to three seconds to notice. Pinned ones change by themselves then, the places of open windows do not.
        if changed {
            std::thread::sleep(Duration::from_millis(3500));
            if LAST.load(Ordering::SeqCst) == turn {
                show_again();
            }
        }
    });
}

/// The file an icon is in. It is written the first time it is needed, each under a name of its own, as Windows remembers what a file looked like.
fn kept(me: &Path, name: &str, dress: Dress, boxed: bool) -> Option<PathBuf> {
    let home = me.parent()?;
    let own = home.join("tide.ico");
    if boxed && dress == badge::DEEP && own.exists() {
        return Some(own);
    }
    let at = home.join("icons").join(format!("{name}.ico"));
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

/// Gives a shortcut this icon, and answers whether it had another.
fn put(at: &Path, link: &IShellLinkW, icon: &Path) -> windows::core::Result<bool> {
    // SAFETY: as above.
    unsafe {
        let (mut room, mut which) = ([0u16; 1024], 0);
        link.GetIconLocation(&mut room, &mut which)?;
        if same(Path::new(&text(&room)), icon) {
            return Ok(false);
        }
        link.SetIconLocation(&HSTRING::from(icon), 0)?;
        let at = HSTRING::from(at);
        link.cast::<IPersistFile>()?.Save(&at, true)?;
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(at.as_ptr().cast()), None);
    }
    Ok(true)
}

/// An open window's place on the taskbar keeps the icon it came with, so it goes away and comes back.
fn show_again() {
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
        std::thread::sleep(Duration::from_millis(120));
        for w in &all {
            let _ = bar.AddTab(*w);
            if GetForegroundWindow() == *w {
                let _ = bar.ActivateTab(*w);
            }
        }
    }
}

