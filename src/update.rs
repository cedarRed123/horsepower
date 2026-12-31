//! Newer versions of HorsePower, from its own releases on GitHub. This is the only
//! code that uses the network, and only the window runs it.
//!
//! The new exe runs as administrator without a prompt. So it is only put into the
//! installed folder, which ordinary programs cannot write to, and only if it has the
//! SHA-256 that GitHub gives for the release.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use eframe::egui;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Json::{JsonArray, JsonObject};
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

/// Which GitHub releases the updater offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Nightly,
}

impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Nightly => "Pre / nightly",
        }
    }
}
const RELEASES: &str = "/repos/cedarRed123/horsepower/releases?per_page=100";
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
    /// GitHub tag, including a leading v.
    tag: String,
    sha256: [u8; 32],
    /// GitHub's release notes, shown in the window.
    pub body: String,
    /// GitHub's published date, as YYYY-MM-DD when present.
    pub published: String,
}

impl Release {
    pub fn name(&self) -> String {
        let (major, minor, patch) = self.version;
        format!("{major}.{minor}.{patch}")
    }
}

/// `1.2.3`, or `1.2.3-alpha` and similar suffixes.
fn version(text: &str) -> Option<Version> {
    let core = text.split(['-', '+']).next().unwrap_or(text);
    let mut parts = core.split('.').map(|part| {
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

fn flag(object: &JsonObject, name: &str) -> bool {
    object
        .GetNamedBoolean(&HSTRING::from(name))
        .ok()
        .unwrap_or(false)
}

fn tag_is_prerelease(tag: &str) -> bool {
    let tag = tag.to_ascii_lowercase();
    ["-alpha", "-beta", "-rc", "-nightly", "-pre", ".alpha", ".beta"]
        .iter()
        .any(|marker| tag.contains(marker))
}

/// GitHub's description of a release.
fn parse_object(release: &JsonObject) -> Option<(Release, bool)> {
    if flag(release, "draft") {
        return None;
    }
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
    let published = release
        .GetNamedString(&HSTRING::from("published_at"))
        .ok()
        .map(|text| text.to_string())
        .and_then(|text| text.get(..10).map(str::to_owned))
        .unwrap_or_default();
    let tag = tag.to_string();
    let prerelease = flag(release, "prerelease") || tag_is_prerelease(&tag);
    Some((
        Release {
            version: version(tag.strip_prefix('v')?)?,
            tag: tag.clone(),
            sha256,
            body,
            published,
        },
        prerelease,
    ))
}

#[cfg(test)]
fn parse(json: &str) -> Option<Release> {
    parse_object(&JsonObject::Parse(&HSTRING::from(json)).ok()?).map(|(release, _)| release)
}

fn parse_list(json: &str) -> Option<Vec<(Release, bool)>> {
    let list = JsonArray::Parse(&HSTRING::from(json)).ok()?;
    Some(
        (0..list.Size().ok()?)
            .filter_map(|index| parse_object(&list.GetObjectAt(index).ok()?))
            .collect(),
    )
}

fn pick(releases: &[(Release, bool)], channel: Channel) -> Option<Release> {
    releases
        .iter()
        .filter(|(_, prerelease)| channel == Channel::Nightly || !*prerelease)
        .map(|(release, _)| release)
        .max_by_key(|release| release.version)
        .cloned()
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

fn current_is_prerelease() -> bool {
    installed_is_prerelease(VERSION, |path| request(w!("api.github.com"), path).ok())
}

fn installed_is_prerelease(version: &str, fetch: impl Fn(&str) -> Option<(u32, Vec<u8>)>) -> bool {
    let path = format!("/repos/cedarRed123/horsepower/releases/tags/v{version}");
    let is_prerelease = |object: &JsonObject, prefix: Option<&str>| {
        if flag(object, "draft") {
            return false;
        }
        object
            .GetNamedString(&HSTRING::from("tag_name"))
            .ok()
            .is_some_and(|tag| {
                let tag = tag.to_string();
                prefix.is_none_or(|prefix| tag.starts_with(prefix) && tag.len() > prefix.len())
                    && (flag(object, "prerelease") || tag_is_prerelease(&tag))
            })
    };
    match fetch(&path) {
        Some((200, json)) if json.len() <= LARGEST => {
            JsonObject::Parse(&HSTRING::from(String::from_utf8_lossy(&json).as_ref()))
                .is_ok_and(|object| is_prerelease(&object, None))
        }
        Some((404, _)) => {
            let Some((200, json)) = fetch(RELEASES).filter(|(_, json)| json.len() <= LARGEST)
            else {
                return false;
            };
            let Ok(list) =
                JsonArray::Parse(&HSTRING::from(String::from_utf8_lossy(&json).as_ref()))
            else {
                return false;
            };
            let prefix = format!("v{version}-");
            (0..list.Size().unwrap_or(0)).any(|index| {
                list.GetObjectAt(index)
                    .is_ok_and(|object| is_prerelease(&object, Some(&prefix)))
            })
        }
        _ => false,
    }
}

/// If this copy is a GitHub pre-release and the user has not picked a channel,
/// switch to Pre / nightly.
fn resolved_channel(channel: Channel, chosen: bool) -> Channel {
    if chosen {
        return channel;
    }
    if current_is_prerelease() {
        Channel::Nightly
    } else {
        channel
    }
}

/// The newest release on this channel, newer than this one or not.
fn latest(channel: Channel) -> Result<Release, String> {
    let json = get(w!("api.github.com"), RELEASES)?;
    let releases = parse_list(&String::from_utf8_lossy(&json))
        .ok_or_else(|| "GitHub's answer about the latest release was not understood.".to_owned())?;
    pick(&releases, channel)
        .ok_or_else(|| "GitHub has no release for this update channel.".to_owned())
}

/// The latest release on this channel, if it is newer than this one.
fn check(
    channel: Channel,
    chosen: bool,
) -> Result<(Option<Release>, Release, Channel), String> {
    let channel = resolved_channel(channel, chosen);
    let release = latest(channel)?;
    let newer = (Some(release.version) > version(VERSION)).then_some(release.clone());
    Ok((newer, release, channel))
}

#[cfg(test)]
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
    let path = format!("{DOWNLOADS}/{}/{EXE}", release.tag);
    let (status, exe) = request_with_progress(w!("github.com"), &path, progress)
        .map_err(|err| format!("Could not reach GitHub: {err}"))?;
    match status {
        200 if exe.len() <= LARGEST => Ok(exe),
        200 => Err("The download is too large.".to_owned()),
        _ => Err(format!("GitHub answered with error {status}.")),
    }
}

/// The Program Files HorsePower folder, if this is the installed copy.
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

fn install(
    release: &Release,
    progress: &Sender<Progress>,
    window: &egui::Context,
) -> Result<(), String> {
    let folder = installed_folder().ok_or("Only an installed HorsePower can update itself.")?;
    let _ = progress.send(Progress::Downloading {
        got: 0,
        total: None,
    });
    window.request_repaint();
    let exe = download_with_progress(release, |got, total| {
        let _ = progress.send(Progress::Downloading { got, total });
        window.request_repaint();
    })?;
    let _ = progress.send(Progress::Verifying);
    window.request_repaint();
    if sha256(&exe)? != release.sha256 {
        return Err(
            "The download is damaged or not the released file. Nothing was changed.".to_owned(),
        );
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
    Check { channel: Channel, chosen: bool },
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
    states: Receiver<(State, Option<Release>, Channel)>,
    progress: Receiver<Progress>,
    pub state: State,
    pub step: Progress,
    /// Notes of the latest release, once GitHub has answered.
    pub notes: Option<Release>,
    /// Otherwise the user has to download a new version.
    pub can_install: bool,
    channel: Channel,
    chosen: bool,
    pending: Option<Release>,
}

impl Updates {
    pub fn new(window: egui::Context, check_now: bool, channel: Channel, chosen: bool) -> Self {
        let (orders, queue) = std::sync::mpsc::channel();
        let (sender, states) = std::sync::mpsc::channel();
        let (progress_tx, progress) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            clean_up();
            let mut channel = channel;
            if !chosen && current_is_prerelease() {
                channel = Channel::Nightly;
                let _ = sender.send((State::Unknown, None, channel));
                window.request_repaint();
            }
            for order in queue {
                let fallback = match order {
                    Order::Check { channel, .. } => channel,
                    Order::Install(_) => channel,
                };
                let result = match order {
                    Order::Check { channel, chosen } => {
                        check(channel, chosen).map(|(newer, latest, channel)| {
                            (
                                newer.map_or(State::Latest, State::Available),
                                Some(latest),
                                channel,
                            )
                        })
                    }
                    Order::Install(release) => install(&release, &progress_tx, &window)
                        .map(|()| (State::Installed, None, fallback)),
                };
                if sender
                    .send(result.unwrap_or_else(|error| (State::Failed(error), None, fallback)))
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
            step: Progress::Downloading {
                got: 0,
                total: None,
            },
            notes: None,
            can_install: installed_folder().is_some(),
            channel,
            chosen,
            pending: None,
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
        let Ok((state, notes, channel)) = self.states.try_recv() else {
            return false;
        };
        self.channel = channel;
        if state == State::Unknown {
            return false;
        }
        self.state = state;
        if let State::Available(release) = &self.state {
            self.pending = Some(release.clone());
        }
        if notes.is_some() {
            self.notes = notes;
        }
        self.state == State::Installed
    }

    pub fn channel(&self) -> Channel {
        self.channel
    }

    pub fn set_channel(&mut self, channel: Channel) {
        self.channel = channel;
        self.chosen = true;
        self.notes = None;
        self.check();
    }

    pub fn available(&self) -> bool {
        matches!(self.state, State::Available(_))
    }

    pub fn check(&mut self) {
        if self
            .orders
            .send(Order::Check {
                channel: self.channel,
                chosen: self.chosen,
            })
            .is_ok()
        {
            self.state = State::Checking;
        }
    }

    pub fn install(&mut self) {
        let release = match &self.state {
            State::Available(release) => Some(release.clone()),
            State::Failed(_) => self.pending.clone(),
            _ => None,
        };
        if let Some(release) = release {
            if self.orders.send(Order::Install(release)).is_ok() {
                self.state = State::Installing;
                self.step = Progress::Downloading {
                    got: 0,
                    total: None,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn detects_installed_prereleases_with_suffixed_tags_after_a_404() {
        let exact = "/repos/cedarRed123/horsepower/releases/tags/v0.1.9";
        let detect = |status, body: &str, list: &str| {
            installed_is_prerelease("0.1.9", |path| match path {
                path if path == exact => Some((status, body.as_bytes().to_vec())),
                RELEASES => {
                    assert_eq!(status, 404);
                    Some((200, list.as_bytes().to_vec()))
                }
                _ => panic!("unexpected release endpoint: {path}"),
            })
        };
        let suffixed = r#"[{"tag_name":"v0.1.9-alpha","prerelease":true}]"#;
        assert!(detect(404, "", suffixed));
        assert!(detect(
            200,
            r#"{"tag_name":"v0.1.9","prerelease":true}"#,
            ""
        ));
        assert!(!detect(200, r#"{"tag_name":"v0.1.9"}"#, suffixed));
        assert!(!detect(503, "", suffixed));
        assert!(!detect(404, "", "[]"));
        assert!(!detect(404, "", "not JSON"));
        assert!(!detect(
            404,
            "",
            r#"[
                {"tag_name":"v0.1.90-alpha","prerelease":true},
                {"tag_name":"v0.1.9-alpha","prerelease":true,"draft":true},
                {"tag_name":"v0.1.9-custom","prerelease":false}
            ]"#
        ));
        assert_eq!(resolved_channel(Channel::Stable, true), Channel::Stable);
    }

    #[test]
    fn orders_versions_by_number() {
        assert_eq!(version("0.1.10"), Some((0, 1, 10)));
        assert!(version("0.1.10") > version("0.1.9"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.+3", "1.2.3/..", "1..3"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert_eq!(version("0.1.7-alpha"), Some((0, 1, 7)));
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
        assert!(tag_is_prerelease("v0.1.7-alpha"));
        assert!(!tag_is_prerelease("v0.1.7"));
        let stable = Release {
            version: (0, 1, 6),
            tag: "v0.1.6".to_owned(),
            sha256: [0; 32],
            body: String::new(),
            published: String::new(),
        };
        let nightly = Release {
            version: (0, 1, 7),
            tag: "v0.1.7-alpha".to_owned(),
            sha256: [1; 32],
            body: String::new(),
            published: String::new(),
        };
        let releases = [(stable.clone(), false), (nightly.clone(), true)];
        assert_eq!(
            pick(&releases, Channel::Stable).unwrap().version,
            (0, 1, 6)
        );
        assert_eq!(
            pick(&releases, Channel::Nightly)
                .unwrap()
                .version,
            (0, 1, 7)
        );
        // Without a usable hash there is nothing to install.
        assert_eq!(parse(&json("v1.2.3", EXE, "")), None);
        assert_eq!(parse(&json("v1.2.3", EXE, "sha256:12")), None);
        assert_eq!(parse(&json("v1.2.3", "other.exe", &digest)), None);
        assert_eq!(parse(&json("v1/2", EXE, &digest)), None);
        assert_eq!(parse("not json"), None);
        let draft = format!(
            r#"{{"draft":true,"tag_name":"v9.9.9","assets":[{{"name":"{EXE}","digest":"{digest}"}}]}}"#
        );
        assert_eq!(parse(&draft), None);
        let dated = format!(
            r#"{{"tag_name":"v1.2.3","published_at":"2026-12-30T08:00:00Z","prerelease":true,"assets":[{{"name":"{EXE}","digest":"{digest}"}}]}}"#
        );
        let parsed = parse_object(&JsonObject::Parse(&HSTRING::from(dated)).unwrap()).unwrap();
        assert!(parsed.1);
        assert_eq!(parsed.0.published, "2026-12-30");
        let list = format!(
            r#"[{{"tag_name":"v0.1.6","assets":[{{"name":"{EXE}","digest":"{digest}"}}]}},{{"tag_name":"v0.1.7-alpha","prerelease":true,"assets":[{{"name":"{EXE}","digest":"{digest}"}}]}}]"#
        );
        let releases = parse_list(&list).unwrap();
        assert_eq!(pick(&releases, Channel::Stable).unwrap().version, (0, 1, 6));
        assert_eq!(pick(&releases, Channel::Nightly).unwrap().version, (0, 1, 7));
        assert_eq!(
            Progress::Downloading {
                got: 50,
                total: Some(100)
            }
            .fraction(),
            Some(0.5)
        );
        assert!(Progress::Downloading {
            got: 1,
            total: None
        }
        .fraction()
        .is_none());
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
        let json = get(
            w!("api.github.com"),
            "/repos/cedarRed123/horsepower/releases/latest",
        )
        .unwrap();
        let mut release = parse(&String::from_utf8(json).unwrap()).unwrap();
        assert!(!release.body.is_empty());
        assert!(download(&release).unwrap().starts_with(b"MZ"));
        release.sha256[0] ^= 1;
        assert!(download(&release).is_err());
    }
}
