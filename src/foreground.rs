//! Which app has the focus, and which apps have a window open.

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, SwitchToThisWindow,
    GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

use crate::settings::app_name;

/// Store apps draw inside this process's window.
const FRAME_HOST: &str = "applicationframehost.exe";

fn process(window: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    id
}

fn path(id: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn exe(id: u32) -> Option<String> {
    path(id)?.rsplit('\\').next().map(str::to_lowercase)
}

unsafe extern "system" fn hosted(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: `found` points at the caller's (host, result) for the whole enumeration.
    let found = unsafe { &mut *(found.0 as *mut (u32, Option<u32>)) };
    let id = process(window);
    if id != found.0 {
        found.1 = Some(id);
    }
    BOOL::from(found.1.is_none())
}

/// The exe that owns a window, looking through the store app frame.
fn owner(window: HWND) -> Option<String> {
    let id = process(window);
    if id == std::process::id() {
        return None;
    }
    let name = exe(id)?;
    if name != FRAME_HOST {
        return app_name(&name);
    }
    let mut found = (id, None::<u32>);
    let pointer = LPARAM(&mut found as *mut _ as isize);
    let _ = unsafe { EnumChildWindows(Some(window), Some(hosted), pointer) };
    app_name(&exe(found.1?)?)
}

/// `None` means "no change": HorsePower itself, or nothing that can be named.
pub fn current() -> Option<String> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    owner(window)
}

/// Whether it is an app's own window, on screen or minimised.
fn shown(window: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        IsWindowVisible(window).as_bool()
            && cloaked == 0
            && GetWindowTextLengthW(window) > 0
            && GetWindow(window, GW_OWNER).map_or(true, |o| o.is_invalid())
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
    }
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` points at the caller's Vec for the whole enumeration.
    let list = unsafe { &mut *(list.0 as *mut Vec<String>) };
    if shown(window) {
        list.extend(owner(window));
    }
    TRUE
}

unsafe extern "system" fn other_instance(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: `found` points at the caller's Option for the whole enumeration.
    let found = unsafe { &mut *(found.0 as *mut Option<HWND>) };
    let (id, own) = (process(window), std::process::id());
    if id != own && shown(window) && path(id).is_some_and(|other| Some(other) == path(own)) {
        *found = Some(window);
    }
    BOOL::from(found.is_none())
}

/// Brings the window of another process of this same exe to the front, if any.
pub fn show_other_instance() -> bool {
    let mut found = None::<HWND>;
    let pointer = LPARAM(&mut found as *mut _ as isize);
    let _ = unsafe { EnumWindows(Some(other_instance), pointer) };
    let Some(window) = found else { return false };
    // Unlike SetForegroundWindow this also works for a process that a task started.
    unsafe { SwitchToThisWindow(window, true) };
    true
}

/// Exe names of the apps with a window on screen or minimised.
pub fn windowed() -> Vec<String> {
    let mut list = Vec::<String>::new();
    let pointer = LPARAM(&mut list as *mut _ as isize);
    let _ = unsafe { EnumWindows(Some(collect), pointer) };
    list.sort();
    list.dedup();
    list
}
