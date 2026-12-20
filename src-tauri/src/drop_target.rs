#[cfg(windows)]
use std::path::PathBuf;

// Resolve the target in the native shell. Never take a destination path from JS.
pub enum Target {
    Desktop,
    #[cfg(windows)]
    Folder(PathBuf),
    #[cfg(windows)]
    Choose,
}
#[cfg(not(windows))]
pub fn under_pointer() -> Target {
    Target::Desktop
}

#[cfg(windows)]
pub fn under_pointer() -> Target {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::*};
    // SAFETY: POINT and the class-name buffer live until the calls return.
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return Target::Choose;
        }
        let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        let mut name = [0u16; 128];
        let len = GetClassNameW(root, &mut name);
        match String::from_utf16_lossy(&name[..len as usize]).as_str() {
            "Progman" | "WorkerW" => Target::Desktop,
            "CabinetWClass" | "ExploreWClass" => explorer(root.0 as isize)
                .map(Target::Folder)
                .unwrap_or(Target::Choose),
            _ => Target::Choose,
        }
    }
}

#[cfg(windows)]
fn explorer(hwnd: isize) -> Option<PathBuf> {
    use windows::{
        core::Interface,
        Win32::{System::Com::*, UI::Shell::*},
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: paired with a successful initialization on this thread.
            unsafe { CoUninitialize() }
        }
    }
    // SAFETY: shell objects are local to this apartment, released before COM.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let _apartment = Apartment;
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut target = None;
        for i in 0..shell.Count().ok()? {
            let Ok(item) = shell.Item(&i.into()) else {
                continue;
            };
            let Ok(view) = item.cast::<IWebBrowserApp>() else {
                continue;
            };
            if view.HWND().map(|h| h.0).ok() != Some(hwnd) {
                continue;
            }
            // Multiple Explorer tabs may share a handle. Don't guess.
            if target.is_some() {
                return None;
            }
            let url = tauri::Url::parse(&view.LocationURL().ok()?.to_string()).ok()?;
            if url.scheme() != "file" || url.host_str().is_some() {
                return None;
            }
            let path = url.to_file_path().ok()?;
            if !path.is_dir() {
                return None;
            }
            target = Some(path);
        }
        target
    }
}
