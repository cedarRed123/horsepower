//! The icon by the clock. The background process shows it, so that the window and
//! the memory it takes can go away.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    GetSystemMetrics, KillTimer, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetMenuDefaultItem, SetTimer, TrackPopupMenu,
    HICON, IMAGE_ICON, LR_SHARED, MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, SM_CXSMICON,
    SM_CYSMICON, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};

use crate::{foreground, instance};

const CLASS: PCWSTR = w!("HorsePowerTray");
/// What the taskbar sends when the icon is clicked.
const CLICKED: u32 = WM_APP + 1;
/// The number winresource gives the icon in this exe.
const RESOURCE: usize = 1;
/// From the window of this exe, after an update. Ordinary programs cannot send it.
const REPLACED: u32 = WM_APP + 2;
const RETRY: usize = 1;
const TIP: usize = 2;
const OPEN: usize = 1;
const EXIT: usize = 2;

/// Sent to every window when the taskbar starts, or starts again.
static TASKBAR: AtomicU32 = AtomicU32::new(0);

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

/// The icon in this exe, at the size the taskbar uses.
fn icon() -> Result<HICON> {
    unsafe {
        let module = HINSTANCE::from(GetModuleHandleW(None)?);
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let name = PCWSTR(RESOURCE as *const u16);
        let image = LoadImageW(Some(module), name, IMAGE_ICON, width, height, LR_SHARED)?;
        Ok(HICON(image.0))
    }
}

/// Tries again every two seconds while there is no taskbar yet, as at sign-in.
fn tip() -> String {
    match crate::options::switch_error() {
        Some(error) => format!("HorsePower: {error}"),
        None => "HorsePower".to_owned(),
    }
}

fn fill_tip(data: &mut NOTIFYICONDATAW) {
    data.szTip = [0; 128];
    for (to, from) in data.szTip.iter_mut().zip(tip().encode_utf16().take(127)) {
        *to = from;
    }
}

fn add(window: HWND) {
    let mut data = data(window);
    data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
    data.uCallbackMessage = CLICKED;
    data.hIcon = icon().unwrap_or_default();
    fill_tip(&mut data);
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            let _ = KillTimer(Some(window), RETRY);
            SetTimer(Some(window), TIP, 3000, None);
        } else {
            SetTimer(Some(window), RETRY, 2000, None);
        }
    }
}

fn menu(window: HWND) -> Result<usize> {
    unsafe {
        let menu = CreatePopupMenu()?;
        AppendMenuW(menu, MF_STRING, OPEN, w!("Open HorsePower"))?;
        SetMenuDefaultItem(menu, OPEN as u32, 0)?;
        AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
        AppendMenuW(menu, MF_STRING, EXIT, w!("Exit"))?;
        let mut at = POINT::default();
        GetCursorPos(&mut at)?;
        // Without these two the menu would stay when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        Ok(chosen.0 as usize)
    }
}

/// Ends the background process, and the window if one is open.
fn exit(window: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window)) };
    foreground::close_other_instance();
    // A window that closes to the tray starts this process if it is not there.
    let start = Instant::now();
    while instance::exists(instance::WINDOW) && start.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = unsafe { DestroyWindow(window) };
}

unsafe extern "system" fn handle(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    match message {
        CLICKED => match second.0 as u32 {
            WM_LBUTTONUP => crate::open_window(),
            WM_RBUTTONUP => match menu(window) {
                Ok(OPEN) => crate::open_window(),
                Ok(EXIT) => exit(window),
                _ => {}
            },
            _ => {}
        },
        WM_TIMER if first.0 == RETRY => add(window),
        WM_TIMER => {
            let mut data = data(window);
            data.uFlags = NIF_TIP;
            fill_tip(&mut data);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            }
        }
        WM_CLOSE => exit(window),
        // Unlike `exit`, leaves the window alone, which waits for this.
        REPLACED => unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data(window));
            let _ = DestroyWindow(window);
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if message == TASKBAR.load(Ordering::Relaxed) && message != 0 => add(window),
        _ => return unsafe { DefWindowProcW(window, message, first, second) },
    }
    LRESULT(0)
}

/// Shows the icon until Exit is chosen or `close` is called.
pub fn run() -> Result<()> {
    unsafe {
        let module = HINSTANCE::from(GetModuleHandleW(None)?);
        let class = WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: module,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        let restarted = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR.store(restarted, Ordering::Relaxed);
        // Never shown. Not a message-only window, as those miss `TaskbarCreated`.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("HorsePower tray"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module),
            None,
        )?;
        // The taskbar has fewer rights than this process, whose windows ignore such
        // senders. All another program can do with these two is open the window or
        // the menu, or have the icon added again.
        for message in [restarted, CLICKED] {
            let _ = ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, None);
        }
        add(window);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// Ends the background process of this same exe, if there is one.
pub fn close() {
    send(WM_CLOSE);
}

/// The same after an update, from the window. Waits for it, as it may have to put
/// settings back.
pub fn replace() {
    send(REPLACED);
    let start = Instant::now();
    while instance::exists(instance::BACKGROUND) && start.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn send(message: u32) {
    unsafe {
        if let Ok(window) = FindWindowW(CLASS, None) {
            if foreground::same_program(window) {
                let _ = PostMessageW(Some(window), message, WPARAM(0), LPARAM(0));
            }
        }
    }
}
