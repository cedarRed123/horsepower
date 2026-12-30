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

fn volume_for(sink: bool) -> Option<Volume> {
    let wpctl = if sink {
        "@DEFAULT_AUDIO_SINK@"
    } else {
        "@DEFAULT_AUDIO_SOURCE@"
    };
    if let Some(text) = run("wpctl", &["get-volume", wpctl]) {
        let (percent, muted) = parse_wpctl(&text)?;
        return Some(Volume {
            percent,
            muted,
            backend: "PipeWire",
        });
    }
    let (get_volume, get_mute) = if sink {
        ("get-sink-volume", "get-sink-mute")
    } else {
        ("get-source-volume", "get-source-mute")
    };
    let target = if sink { "@DEFAULT_SINK@" } else { "@DEFAULT_SOURCE@" };
    let text = run("pactl", &[get_volume, target])?;
    let percent = parse_pactl(&text)?;
    let muted = run("pactl", &[get_mute, target])
        .map(|text| text.to_ascii_lowercase().contains("yes"))
        .unwrap_or(false);
    Some(Volume {
        percent,
        muted,
        backend: "PulseAudio",
    })
}

pub fn volume() -> Option<Volume> {
    volume_for(true)
}

pub fn mic_volume() -> Option<Volume> {
    volume_for(false)
}

fn set_volume_for(sink: bool, percent: u8) -> Result<Volume, String> {
    let percent = percent.min(100);
    let wpctl = if sink {
        "@DEFAULT_AUDIO_SINK@"
    } else {
        "@DEFAULT_AUDIO_SOURCE@"
    };
    if run("wpctl", &["get-volume", wpctl]).is_some() {
        let value = format!("{:.2}", f32::from(percent) / 100.0);
        if run("wpctl", &["set-volume", wpctl, &value]).is_none() {
            return Err("Could not change the PipeWire volume.".to_owned());
        }
    } else {
        let command = if sink {
            "set-sink-volume"
        } else {
            "set-source-volume"
        };
        let target = if sink { "@DEFAULT_SINK@" } else { "@DEFAULT_SOURCE@" };
        if run("pactl", &[command, target, &format!("{percent}%")]).is_none() {
            return Err("No PipeWire or PulseAudio device is available.".to_owned());
        }
    }
    volume_for(sink).ok_or_else(|| "Could not read the volume back.".to_owned())
}

fn set_mute_for(sink: bool, muted: bool) -> Result<Volume, String> {
    let wpctl = if sink {
        "@DEFAULT_AUDIO_SINK@"
    } else {
        "@DEFAULT_AUDIO_SOURCE@"
    };
    if run("wpctl", &["get-volume", wpctl]).is_some() {
        let flag = if muted { "1" } else { "0" };
        if run("wpctl", &["set-mute", wpctl, flag]).is_none() {
            return Err("Could not change mute.".to_owned());
        }
    } else {
        let command = if sink { "set-sink-mute" } else { "set-source-mute" };
        let target = if sink { "@DEFAULT_SINK@" } else { "@DEFAULT_SOURCE@" };
        if run("pactl", &[command, target, if muted { "1" } else { "0" }]).is_none() {
            return Err("No PipeWire or PulseAudio device is available.".to_owned());
        }
    }
    volume_for(sink).ok_or_else(|| "Could not read mute back.".to_owned())
}

pub fn set_volume(percent: u8) -> Result<Volume, String> {
    set_volume_for(true, percent)
}

pub fn set_mute(muted: bool) -> Result<Volume, String> {
    set_mute_for(true, muted)
}

pub fn set_mic_volume(percent: u8) -> Result<Volume, String> {
    set_volume_for(false, percent)
}

pub fn set_mic_mute(muted: bool) -> Result<Volume, String> {
    set_mute_for(false, muted)
}
