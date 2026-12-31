//! Default speaker and microphone controls through PipeWire or PulseAudio.

use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
    pub backend: &'static str,
}

type Runner<'a> = dyn Fn(&str, &[&str]) -> io::Result<String> + 'a;

fn run(program: &str, args: &[&str]) -> io::Result<String> {
    run_with_timeout(program, args, TIMEOUT)
}

fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> io::Result<String> {
    let (mut reader, writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    let result = (|| {
        let mut output = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let status = child.try_wait()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if status.is_none() && remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("{program} timed out"),
                ));
            }
            match reader.read(&mut buffer) {
                Ok(0) => {}
                Ok(n) => {
                    output.extend_from_slice(&buffer[..n]);
                    if output.len() > 64 * 1024 {
                        return Err(io::Error::other(format!("{program} output was too large")));
                    }
                    continue;
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                Err(err) => return Err(err),
            }
            if let Some(status) = status {
                return if status.success() {
                    Ok(String::from_utf8_lossy(&output).into_owned())
                } else {
                    Err(io::Error::other(format!("{program} exited with {status}")))
                };
            }
            std::thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn parse_wpctl(text: &str) -> Option<(u8, bool)> {
    let mut fields = text.split_whitespace();
    if fields.next()? != "Volume:" {
        return None;
    }
    let value = fields.next()?.parse::<f32>().ok()?;
    let percent = (value * 100.0).round();
    if value < 0.0 || !(0.0..=255.0).contains(&percent) {
        return None;
    }
    let muted = match fields.next() {
        Some(flag) if flag.eq_ignore_ascii_case("[MUTED]") => true,
        None => false,
        _ => return None,
    };
    fields.next().is_none().then_some((percent as u8, muted))
}

fn parse_pactl_volume(text: &str) -> Option<u8> {
    text.trim_start()
        .strip_prefix("Volume:")?
        .split_once('%')?
        .0
        .split_whitespace()
        .last()?
        .parse()
        .ok()
}

fn parse_pactl_mute(text: &str) -> Option<bool> {
    let (label, value) = text.trim().split_once(':')?;
    if !label.eq_ignore_ascii_case("Mute") {
        return None;
    }
    match value.trim() {
        value if value.eq_ignore_ascii_case("yes") => Some(true),
        value if value.eq_ignore_ascii_case("no") => Some(false),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Target {
    wpctl: &'static str,
    pactl: &'static str,
    kind: &'static str,
}

const SPEAKER: Target = Target {
    wpctl: "@DEFAULT_AUDIO_SINK@",
    pactl: "@DEFAULT_SINK@",
    kind: "sink",
};
const MICROPHONE: Target = Target {
    wpctl: "@DEFAULT_AUDIO_SOURCE@",
    pactl: "@DEFAULT_SOURCE@",
    kind: "source",
};

#[derive(Clone, Copy)]
enum Backend {
    PipeWire,
    PulseAudio,
}

impl Backend {
    fn read(self, target: Target, run: &Runner<'_>) -> Option<Volume> {
        let (percent, muted, backend) = match self {
            Self::PipeWire => {
                let (percent, muted) =
                    parse_wpctl(&run("wpctl", &["get-volume", target.wpctl]).ok()?)?;
                (percent, muted, "PipeWire")
            }
            Self::PulseAudio => {
                let percent = parse_pactl_volume(
                    &run(
                        "pactl",
                        &[&format!("get-{}-volume", target.kind), target.pactl],
                    )
                    .ok()?,
                )?;
                let muted = parse_pactl_mute(
                    &run(
                        "pactl",
                        &[&format!("get-{}-mute", target.kind), target.pactl],
                    )
                    .ok()?,
                )?;
                (percent, muted, "PulseAudio")
            }
        };
        Some(Volume {
            percent,
            muted,
            backend,
        })
    }
}

fn selected(target: Target, run: &Runner<'_>) -> Option<(Backend, Volume)> {
    [Backend::PipeWire, Backend::PulseAudio]
        .into_iter()
        .find_map(|backend| Some((backend, backend.read(target, run)?)))
}

pub fn volume() -> Option<Volume> {
    selected(SPEAKER, &run).map(|(_, volume)| volume)
}

pub fn mic_volume() -> Option<Volume> {
    selected(MICROPHONE, &run).map(|(_, volume)| volume)
}

enum Setting {
    Volume(u8),
    Mute(bool),
}

fn set(target: Target, setting: Setting, run: &Runner<'_>) -> Result<Volume, String> {
    let (backend, before) =
        selected(target, run).ok_or("No PipeWire or PulseAudio device is available.")?;
    let (name, value) = match setting {
        Setting::Volume(percent) => {
            let value = match backend {
                Backend::PipeWire => format!("{:.2}", f32::from(percent) / 100.0),
                Backend::PulseAudio => format!("{percent}%"),
            };
            ("volume", value)
        }
        Setting::Mute(muted) => ("mute", u8::from(muted).to_string()),
    };
    let result = match backend {
        Backend::PipeWire => run("wpctl", &[&format!("set-{name}"), target.wpctl, &value]),
        Backend::PulseAudio => run(
            "pactl",
            &[&format!("set-{}-{name}", target.kind), target.pactl, &value],
        ),
    };
    result.map_err(|err| format!("Could not change {} {name}: {err}", before.backend))?;
    let after = backend
        .read(target, run)
        .ok_or_else(|| format!("Could not read {name} back."))?;
    match setting {
        Setting::Volume(percent) if after.percent.abs_diff(percent) > 1 => Err(format!(
            "Requested {percent}% volume, but the device reports {}%.",
            after.percent
        )),
        Setting::Mute(muted) if after.muted != muted => Err(format!(
            "Requested mute {muted}, but the device reports {}.",
            after.muted
        )),
        _ => Ok(after),
    }
}

pub fn set_volume(percent: u8) -> Result<Volume, String> {
    set(SPEAKER, Setting::Volume(percent.min(100)), &run)
}

pub fn set_mute(muted: bool) -> Result<Volume, String> {
    set(SPEAKER, Setting::Mute(muted), &run)
}

pub fn set_mic_volume(percent: u8) -> Result<Volume, String> {
    set(MICROPHONE, Setting::Volume(percent.min(100)), &run)
}

pub fn set_mic_mute(muted: bool) -> Result<Volume, String> {
    set(MICROPHONE, Setting::Mute(muted), &run)
}

#[cfg(test)]
mod tests {
    use super::{
        parse_pactl_mute, parse_pactl_volume, parse_wpctl, run_with_timeout, selected, set,
        Setting, MICROPHONE, SPEAKER,
    };
    use crate::linux::test_support::TempTree;
    use std::cell::Cell;
    use std::io;
    use std::time::{Duration, Instant};

    #[test]
    fn times_out_and_recovers_with_pulseaudio() {
        let started = Instant::now();
        let run = |program: &str, args: &[&str]| match (program, args[0]) {
            ("wpctl", _) => {
                let err =
                    run_with_timeout("sleep", &["10"], Duration::from_millis(50)).unwrap_err();
                assert_eq!(err.kind(), io::ErrorKind::TimedOut);
                Err(err)
            }
            ("pactl", "get-sink-volume") => run_with_timeout(
                "printf",
                &["Volume: mono: 32768 / 50%%"],
                Duration::from_secs(2),
            ),
            ("pactl", "get-sink-mute") => {
                run_with_timeout("printf", &["Mute: no"], Duration::from_secs(2))
            }
            _ => panic!("unexpected command"),
        };
        let (_, volume) = selected(SPEAKER, &run).unwrap();
        assert_eq!((volume.backend, volume.percent), ("PulseAudio", 50));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn parses_pipewire_and_pulseaudio_output() {
        assert_eq!(parse_wpctl("Volume: 0.45\n"), Some((45, false)));
        assert_eq!(parse_wpctl("Volume: 1.25 [MUTED]"), Some((125, true)));
        assert_eq!(
            parse_pactl_volume(
                "Volume: front-left: 32768 / 50% / -18.00 dB, front-right: 32768 / 50%"
            ),
            Some(50)
        );
        assert_eq!(parse_pactl_mute("Mute: YeS\n"), Some(true));
        assert_eq!(parse_pactl_mute("Mute: NO"), Some(false));
        for text in [
            "",
            "false 0.2",
            "Volume: NaN",
            "Volume: -0.1",
            "Volume: 0.25 junk",
        ] {
            assert_eq!(parse_wpctl(text), None);
        }
        for text in ["", "Mute: yesterday", "error: yes"] {
            assert_eq!(parse_pactl_mute(text), None);
        }
        assert_eq!(parse_pactl_volume("error: 50%"), None);
    }

    #[test]
    fn falls_back_to_pulseaudio_for_malformed_pipewire_output() {
        let fixture = TempTree::new();
        fixture.write("wpctl", "unexpected");
        fixture.write("get-source-volume", "Volume: mono: 32768 / 50% / -18.00 dB");
        fixture.write("get-source-mute", "Mute: No");
        let run = |program: &str, args: &[&str]| match program {
            "wpctl" => std::fs::read_to_string(fixture.path().join(program)),
            "pactl" => std::fs::read_to_string(fixture.path().join(args[0])),
            _ => panic!("unexpected command"),
        };
        let (_, volume) = selected(MICROPHONE, &run).unwrap();
        assert_eq!(
            (volume.backend, volume.percent, volume.muted),
            ("PulseAudio", 50, false)
        );
        fixture.write("get-source-mute", "unknown");
        assert!(selected(MICROPHONE, &run).is_none());
    }

    #[test]
    fn verifies_volume_with_one_percent_tolerance() {
        for (readback, matches) in [("Volume: 0.49", true), ("Volume: 0.52", false)] {
            let written = Cell::new(false);
            let run = |program: &str, args: &[&str]| {
                assert_eq!(program, "wpctl");
                match args {
                    ["get-volume", "@DEFAULT_AUDIO_SINK@"] => Ok(if written.get() {
                        readback
                    } else {
                        "Volume: 0.25"
                    }
                    .to_owned()),
                    ["set-volume", "@DEFAULT_AUDIO_SINK@", "0.50"] => {
                        written.set(true);
                        Ok(String::new())
                    }
                    _ => panic!("unexpected command"),
                }
            };
            assert_eq!(set(SPEAKER, Setting::Volume(50), &run).is_ok(), matches);
        }
    }

    #[test]
    fn verifies_mute_and_does_not_change_backend_for_readback() {
        let written = Cell::new(false);
        let run = |program: &str, args: &[&str]| {
            assert_eq!(program, "wpctl");
            match args[0] {
                "get-volume" if written.get() => Err(io::Error::other("not available")),
                "get-volume" => Ok("Volume: 0.50".to_owned()),
                "set-mute" => {
                    assert_eq!(args[2], "1");
                    written.set(true);
                    Ok(String::new())
                }
                _ => panic!("unexpected command"),
            }
        };
        assert!(set(MICROPHONE, Setting::Mute(true), &run)
            .unwrap_err()
            .contains("Could not read mute back"));
        let unchanged = |_: &str, _: &[&str]| Ok("Volume: 0.50".to_owned());
        assert!(set(MICROPHONE, Setting::Mute(true), &unchanged)
            .unwrap_err()
            .contains("reports false"));
    }
}
