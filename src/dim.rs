//! Focus mode "Dim background windows": a click-through black overlay over all
//! monitors, kept directly behind the foreground window.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::core::{w, Error};
use windows::Win32::Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Overlay opacity, out of 255.
const ALPHA: u8 = 128;
/// How often focus, z-order and monitor layout are checked.
const POLL: Duration = Duration::from_millis(50);

/// The overlay stays up while this lives; dropping it removes the overlay.
pub struct Dim {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Dim {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts dimming on a thread of its own.
pub fn start() -> io::Result<Dim> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let (ready, started) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("dim".into())
        .spawn(move || run(&flag, &ready))?;
    let dim = Dim {
        stop,
        thread: Some(thread),
    };
    match started.recv() {
        Ok(Ok(())) => Ok(dim),
        Ok(Err(e)) => Err(io::Error::other(e)),
        Err(_) => Err(io::Error::other("dim thread ended early")),
    }
}

fn run(stop: &AtomicBool, ready: &mpsc::Sender<Result<(), Error>>) {
    let overlay = match create() {
        Ok(hwnd) => hwnd,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(()));

    let mut area = (0, 0, 0, 0);
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: plain message pump and window calls on the thread that owns `overlay`.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        follow(overlay, &mut area);
        thread::sleep(POLL);
    }
    // SAFETY: `overlay` was created on this thread.
    unsafe {
        let _ = RemovePropW(overlay, w!("NonRudeHWND"));
        let _ = DestroyWindow(overlay);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: forwards the arguments Windows passed in.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Creates the overlay window, still hidden.
fn create() -> Result<HWND, Error> {
    // SAFETY: the class name and window procedure are static; the brush is a stock object.
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: w!("HpControlDim"),
            ..Default::default()
        };
        // Fails harmlessly when a previous overlay already registered the class.
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        if let Err(e) = SetLayeredWindowAttributes(hwnd, COLORREF(0), ALPHA, LWA_ALPHA) {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        // Stops the shell from taking a screen-sized window for a full-screen app.
        let _ = SetPropW(
            hwnd,
            w!("NonRudeHWND"),
            Some(HANDLE(std::ptr::without_provenance_mut(1))),
        );
        Ok(hwnd)
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer length is passed with the slice.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0).min(buf.len())])
}

/// The furthest visible owner, so a dialog's parent window stays bright too.
fn root_owner(mut hwnd: HWND) -> HWND {
    for _ in 0..16 {
        // SAFETY: queries only; a stale handle just returns an error.
        match unsafe { GetWindow(hwnd, GW_OWNER) } {
            Ok(owner) if unsafe { IsWindowVisible(owner) }.as_bool() => hwnd = owner,
            _ => break,
        }
    }
    hwnd
}

fn is_topmost(hwnd: HWND) -> bool {
    // SAFETY: query only.
    unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Whether `overlay` is already the first visible window below `target`.
fn is_behind(overlay: HWND, target: HWND) -> bool {
    let mut next = target;
    for _ in 0..64 {
        // SAFETY: queries only.
        match unsafe { GetWindow(next, GW_HWNDNEXT) } {
            Ok(h) if h == overlay => return true,
            Ok(h) if !unsafe { IsWindowVisible(h) }.as_bool() => next = h,
            _ => break,
        }
    }
    false
}

/// Moves the overlay behind the foreground window and over the whole desktop.
fn follow(overlay: HWND, area: &mut (i32, i32, i32, i32)) {
    // SAFETY: window queries and positioning of our own window; handles that die
    // between calls only make those calls fail.
    unsafe {
        let foreground = GetForegroundWindow();
        // Nothing has focus for a moment while it changes hands.
        if foreground.is_invalid() || foreground == overlay {
            return;
        }
        match class_name(foreground).as_str() {
            // Using the taskbar should not move the dimming.
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => return,
            // The desktop is focused: there is no window to set apart.
            "Progman" | "WorkerW" => {
                let _ = ShowWindow(overlay, SW_HIDE);
                return;
            }
            _ => {}
        }
        if !IsWindowVisible(foreground).as_bool() || IsIconic(foreground).as_bool() {
            return;
        }
        let target = root_owner(foreground);
        let now = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        if now == *area && IsWindowVisible(overlay).as_bool() && is_behind(overlay, target) {
            return;
        }
        let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // Once inserted behind a topmost window, the overlay stays topmost until told otherwise.
        if is_topmost(overlay) && !is_topmost(target) {
            let _ = SetWindowPos(
                overlay,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                flags | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        if SetWindowPos(
            overlay,
            Some(target),
            now.0,
            now.1,
            now.2,
            now.3,
            flags | SWP_SHOWWINDOW,
        )
        .is_ok()
        {
            *area = now;
        }
    }
}
