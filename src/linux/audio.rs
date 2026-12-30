//! Default speaker volume through PipeWire or PulseAudio, if either is present.

use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
    pub backend: &'static str,
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_wpctl(text: &str) -> Option<(u8, bool)> {
    // "Volume: 0.45" or "Volume: 0.45 [MUTED]"
    let muted = text.to_ascii_uppercase().contains("MUTED");
    let value = text.split_whitespace().nth(1)?.parse::<f32>().ok()?;
    Some((((value * 100.0).round() as i32).clamp(0, 100) as u8, muted))
}

fn parse_pactl(text: &str) -> Option<u8> {
    text.split('%')
        .next()?
        .split_whitespace()
        .last()?
        .parse()
        .ok()
}

pub fn volume() -> Option<Volume> {
    if let Some(text) = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        let (percent, muted) = parse_wpctl(&text)?;
        return Some(Volume {
            percent,
            muted,
            backend: "PipeWire",
        });
    }
    let text = run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?;
    let percent = parse_pactl(&text)?;
    let muted = run("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
        .map(|text| text.to_ascii_lowercase().contains("yes"))
        .unwrap_or(false);
    Some(Volume {
        percent,
        muted,
        backend: "PulseAudio",
    })
}

pub fn set_volume(percent: u8) -> Result<Volume, String> {
    let percent = percent.min(100);
    if run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).is_some() {
        let value = format!("{:.2}", f32::from(percent) / 100.0);
        if run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &value]).is_none() {
            return Err("Could not change the PipeWire volume.".to_owned());
        }
    } else if run(
        "pactl",
        &["set-sink-volume", "@DEFAULT_SINK@", &format!("{percent}%")],
    )
    .is_none()
    {
        return Err("No PipeWire or PulseAudio sink is available.".to_owned());
    }
    volume().ok_or_else(|| "Could not read the volume back.".to_owned())
}

pub fn set_mute(muted: bool) -> Result<Volume, String> {
    if run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).is_some() {
        let flag = if muted { "1" } else { "0" };
        if run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", flag]).is_none() {
            return Err("Could not change mute.".to_owned());
        }
    } else if run(
        "pactl",
        &[
            "set-sink-mute",
            "@DEFAULT_SINK@",
            if muted { "1" } else { "0" },
        ],
    )
    .is_none()
    {
        return Err("No PipeWire or PulseAudio sink is available.".to_owned());
    }
    volume().ok_or_else(|| "Could not read mute back.".to_owned())
}
