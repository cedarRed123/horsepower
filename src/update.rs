//! Newer versions of HorsePower, from its own releases on GitHub. This is the only
//! code that uses the network, and only the window runs it.
//!
//! The new exe runs as administrator without a prompt. So it is only put into the
//! installed folder, which ordinary programs cannot write to, and only if it has the
//! SHA-256 that GitHub gives for the release.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use eframe::egui;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, INTERNET_DEFAULT_HTTPS_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::UI::Shell::FOLDERID_ProgramFiles;

use crate::environment::known_folder;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "/repos/cedarRed123/horsepower/releases/latest";
const DOWNLOADS: &str = "/cedarRed123/horsepower/releases/download";
const EXE: &str = "horsepower.exe";
/// The version that was running during an update, until the next start.
const OLD: &str = "horsepower.old";
const NEW: &str = "horsepower.new";
const LARGEST: usize = 100 << 20;

type Version = (u32, u32, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    version: Version,
    sha256: [u8; 32],
    /// GitHub's release notes, shown in the window.
    pub body: String,
}

impl Release {
    pub fn name(&self) -> String {
        let (major, minor, patch) = self.version;
        format!("{major}.{minor}.{patch}")
    }
}

/// `1.2.3`, and nothing else.
fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.').map(|part| {
        let digits = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        digits.then(|| part.parse().ok()).flatten()
    });
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn sha256_from(text: &str) -> Option<[u8; 32]> {
    let digits = text.strip_prefix("sha256:")?.as_bytes();
    if digits.len() != 64 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut hash = [0; 32];
    for (byte, pair) in hash.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(hash)
}

fn sha256(data: &[u8]) -> Result<[u8; 32], String> {
    let mut hash = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }
        .ok()
        .map_err(|err| format!("Could not check the download: {err}"))?;
    Ok(hash)
}

/// GitHub's description of a release.
fn parse(json: &str) -> Option<Release> {
    let release = JsonObject::Parse(&HSTRING::from(json)).ok()?;
    let tag = release.GetNamedString(&HSTRING::from("tag_name")).ok()?;
    let assets = release.GetNamedArray(&HSTRING::from("assets")).ok()?;
    let sha256 = (0..assets.Size().ok()?).find_map(|index| {
        let asset = assets.GetObjectAt(index).ok()?;
        let text = |name: &str| asset.GetNamedString(&HSTRING::from(name)).ok();
        (text("name")? == EXE).then(|| sha256_from(&text("digest")?.to_string()))?
    })?;
    let body = release
        .GetNamedString(&HSTRING::from("body"))
        .ok()
        .map(|text| text.to_string())
        .unwrap_or_default();
    Some(Release {
        version: version(tag.to_string().strip_prefix('v')?)?,
        sha256,
        body,
    })
}

/// Closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> windows::core::Result<Self> {
        if handle.is_null() {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Windows checks the certificate, and follows no redirect away from https.
fn get(host: PCWSTR, path: &str) -> Result<Vec<u8>, String> {
    let (status, body) =
        request(host, path).map_err(|err| format!("Could not reach GitHub: {err}"))?;
    match status {
        200 if body.len() <= LARGEST => Ok(body),
        200 => Err("The download is too large.".to_owned()),
        _ => Err(format!("GitHub answered with error {status}.")),
    }
}

fn request(host: PCWSTR, path: &str) -> windows::core::Result<(u32, Vec<u8>)> {
    request_with_progress(host, path, |_, _| {})
}

fn request_with_progress(
    host: PCWSTR,
    path: &str,
    mut progress: impl FnMut(u64, Option<u64>),
) -> windows::core::Result<(u32, Vec<u8>)> {
    let none = PCWSTR::null();
    unsafe {
        // GitHub wants a name. Nothing about the PC or the user is sent.
        let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(w!("HorsePower"), access, none, none, 0))?;
        let port = INTERNET_DEFAULT_HTTPS_PORT;
        let connection = Handle::new(WinHttpConnect(session.0, host, port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            none,
            none,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            none,
            Some((&mut status as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        let mut total = None;
        let mut length_text = [0u16; 32];
        let mut length_size = (length_text.len() * 2) as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            none,
            Some(length_text.as_mut_ptr().cast()),
            &mut length_size,
            std::ptr::null_mut(),
        )
        .is_ok()
        {
            let text = String::from_utf16_lossy(
                &length_text[..(length_size as usize / 2).saturating_sub(1)],
            );
            total = text.trim_end_matches('\0').parse().ok();
        }
        let mut body = Vec::new();
        let mut buffer = vec![0u8; 64 << 10];
        progress(0, total);
        while body.len() <= LARGEST {
            let mut read = 0;
            let length = buffer.len() as u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), length, &mut read)?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buffer[..read as usize]);
            progress(body.len() as u64, total);
        }
        Ok((status, body))
    }
}

/// The latest release, newer than this one or not.
fn latest() -> Result<Release, String> {
    let json = get(w!("api.github.com"), LATEST)?;
    parse(&String::from_utf8_lossy(&json))
        .ok_or_else(|| "GitHub's answer about the latest release was not understood.".to_owned())
}

/// The latest release, if it is newer than this one.
fn check() -> Result<(Option<Release>, Release), String> {
    let release = latest()?;
    let newer = (Some(release.version) > version(VERSION)).then_some(release.clone());
    Ok((newer, release))
}

fn download(release: &Release) -> Result<Vec<u8>, String> {
    let exe = download_with_progress(release, |_, _| {})?;
    if sha256(&exe)? == release.sha256 {
        Ok(exe)
    } else {
        Err("The download is damaged or not the released file. Nothing was changed.".to_owned())
    }
}

fn download_with_progress(
    release: &Release,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let path = format!("{DOWNLOADS}/v{}/{EXE}", release.name());
    let (status, exe) = request_with_progress(w!("github.com"), &path, progress)
        .map_err(|err| format!("Could not reach GitHub: {err}"))?;
    match status {
        200 if exe.len() <= LARGEST => Ok(exe),
        200 => Err("The download is too large.".to_owned()),
        _ => Err(format!("GitHub answered with error {status}.")),
    }
}

/// The folder of `install.ps1`, if this is the copy in it.
fn installed_folder() -> Option<PathBuf> {
    let folder = known_folder(&FOLDERID_ProgramFiles)?.join("HorsePower");
    let own = std::env::current_exe().ok()?.canonicalize().ok()?;
    (own == folder.join(EXE).canonicalize().ok()?).then_some(folder)
}

/// Windows lets a running exe be renamed, but not overwritten.
fn swap(folder: &Path, exe: &[u8]) -> std::io::Result<()> {
    let [current, old, new] = [EXE, OLD, NEW].map(|name| folder.join(name));
    if old.exists() {
        std::fs::remove_file(&old)?;
    }
    std::fs::write(&new, exe)?;
    std::fs::rename(&current, &old)?;
    std::fs::rename(&new, &current).inspect_err(|_| {
        let _ = std::fs::rename(&old, &current);
    })
}

fn swap_back(folder: &Path) {
    let [current, old, new] = [EXE, OLD, NEW].map(|name| folder.join(name));
    if old.exists() && std::fs::rename(&current, &new).is_ok() {
        let _ = std::fs::rename(&old, &current);
        let _ = std::fs::remove_file(&new);
    }
}

/// For when the new version cannot be started.
pub fn undo() {
    if let Some(folder) = installed_folder() {
        swap_back(&folder);
    }
}

fn install(release: &Release, progress: &Sender<Progress>, window: &egui::Context) -> Result<(), String> {
    let folder = installed_folder().ok_or("Only an installed HorsePower can update itself.")?;
    let _ = progress.send(Progress::Downloading { got: 0, total: None });
    window.request_repaint();
    let exe = download_with_progress(release, |got, total| {
        let _ = progress.send(Progress::Downloading { got, total });
        window.request_repaint();
    })?;
    let _ = progress.send(Progress::Verifying);
    window.request_repaint();
    if sha256(&exe)? != release.sha256 {
        return Err("The download is damaged or not the released file. Nothing was changed.".to_owned());
    }
    let _ = progress.send(Progress::Replacing);
    window.request_repaint();
    swap(&folder, &exe).map_err(|err| format!("Could not replace HorsePower: {err}"))
}

/// The previous version may still be closing.
fn clean_up() {
    let Some(old) = installed_folder().map(|folder| folder.join(OLD)) else {
        return;
    };
    for _ in 0..20 {
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

enum Order {
    Check,
    Install(Release),
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Unknown,
    Checking,
    Latest,
    Available(Release),
    Installing,
    /// The new version is in place and starts once this one has closed.
    Installed,
    Failed(String),
}

/// Real update steps. Download progress is bytes, not a timed animation.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Downloading { got: u64, total: Option<u64> },
    Verifying,
    Replacing,
}

impl Progress {
    pub fn fraction(&self) -> Option<f32> {
        match self {
            Self::Downloading {
                got,
                total: Some(total),
            } if *total > 0 => Some((*got as f32 / *total as f32).clamp(0.0, 1.0)),
            Self::Verifying => Some(1.0),
            Self::Replacing => Some(1.0),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Downloading { got, total } => match total {
                Some(total) => format!("Downloading HorsePower ({got} of {total} bytes)"),
                None => format!("Downloading HorsePower ({got} bytes)"),
            },
            Self::Verifying => "Checking the download hash".to_owned(),
            Self::Replacing => "Replacing the installed HorsePower".to_owned(),
        }
    }
}

pub struct Updates {
    orders: Sender<Order>,
    states: Receiver<(State, Option<Release>)>,
    progress: Receiver<Progress>,
    pub state: State,
    pub step: Progress,
    /// Notes of the latest release, once GitHub has answered.
    pub notes: Option<Release>,
    /// Otherwise the user has to download a new version.
    pub can_install: bool,
}

impl Updates {
    pub fn new(window: egui::Context, check_now: bool) -> Self {
        let (orders, queue) = channel();
        let (sender, states) = channel();
        let (progress_tx, progress) = channel();
        std::thread::spawn(move || {
            clean_up();
            for order in queue {
                let result = match order {
                    Order::Check => check().map(|(newer, latest)| {
                        (newer.map_or(State::Latest, State::Available), Some(latest))
                    }),
                    Order::Install(release) => {
                        install(&release, &progress_tx, &window).map(|()| (State::Installed, None))
                    }
                };
                if sender
                    .send(result.unwrap_or_else(|error| (State::Failed(error), None)))
                    .is_err()
                {
                    break;
                }
                window.request_repaint();
            }
        });
        let mut updates = Self {
            orders,
            states,
            progress,
            state: State::Unknown,
            step: Progress::Downloading { got: 0, total: None },
            notes: None,
            can_install: installed_folder().is_some(),
        };
        if check_now {
            updates.check();
        }
        updates
    }

    /// `true` once, when the new version is in place.
    pub fn receive(&mut self) -> bool {
        while let Ok(step) = self.progress.try_recv() {
            self.step = step;
        }
        let Ok((state, notes)) = self.states.try_recv() else {
            return false;
        };
        self.state = state;
        if notes.is_some() {
            self.notes = notes;
        }
        self.state == State::Installed
    }

    pub fn available(&self) -> bool {
        matches!(self.state, State::Available(_))
    }

    pub fn check(&mut self) {
        if self.orders.send(Order::Check).is_ok() {
            self.state = State::Checking;
        }
    }

    pub fn install(&mut self) {
        if let State::Available(release) = &self.state {
            if self.orders.send(Order::Install(release.clone())).is_ok() {
                self.state = State::Installing;
                self.step = Progress::Downloading { got: 0, total: None };
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn orders_versions_by_number() {
        assert_eq!(version("0.1.10"), Some((0, 1, 10)));
        assert!(version("0.1.10") > version("0.1.9"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.+3", "1.2.3/..", "1..3"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(version(VERSION).is_some());
    }

    #[test]
    fn reads_a_release_and_its_hash() {
        let json = |tag: &str, name: &str, digest: &str| {
            format!(
                r#"{{"tag_name":"{tag}","assets":[{{"name":"a.txt","digest":null}},{{"name":"{name}","digest":"{digest}"}}]}}"#
            )
        };
        let digest = format!("sha256:{HASH}");
        let release = parse(&json("v1.2.3", EXE, &digest)).unwrap();
        assert_eq!(release.version, (1, 2, 3));
        assert_eq!(release.body, "");
        assert_eq!(sha256(b"abc").unwrap(), release.sha256);
        let with_notes = format!(
            r#"{{"tag_name":"v1.2.3","body":"Fixed brightness.","assets":[{{"name":"{EXE}","digest":"{digest}"}}]}}"#
        );
        assert_eq!(parse(&with_notes).unwrap().body, "Fixed brightness.");
        assert_ne!(sha256(b"abd").unwrap(), release.sha256);
        // Without a usable hash there is nothing to install.
        assert_eq!(parse(&json("v1.2.3", EXE, "")), None);
        assert_eq!(parse(&json("v1.2.3", EXE, "sha256:12")), None);
        assert_eq!(parse(&json("v1.2.3", "other.exe", &digest)), None);
        assert_eq!(parse(&json("v1/2", EXE, &digest)), None);
        assert_eq!(parse("not json"), None);
    }

    #[test]
    fn swaps_and_swaps_back() {
        let name = format!("horsepower-test-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir(&folder).unwrap();
        let read = |name| std::fs::read(folder.join(name)).ok();
        std::fs::write(folder.join(EXE), "one").unwrap();
        std::fs::write(folder.join(OLD), "zero").unwrap();
        swap(&folder, b"two").unwrap();
        assert_eq!(read(EXE).unwrap(), b"two");
        assert_eq!(read(OLD).unwrap(), b"one");
        assert_eq!(read(NEW), None);
        swap_back(&folder);
        assert_eq!(read(EXE).unwrap(), b"one");
        assert_eq!((read(OLD), read(NEW)), (None, None));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "uses the network"]
    fn downloads_the_latest_release() {
        let json = get(w!("api.github.com"), LATEST).unwrap();
        let mut release = parse(&String::from_utf8(json).unwrap()).unwrap();
        assert!(!release.body.is_empty());
        assert!(download(&release).unwrap().starts_with(b"MZ"));
        release.sha256[0] ^= 1;
        assert!(download(&release).is_err());
    }
}
