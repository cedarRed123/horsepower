//! Every setting HorsePower can change, and the saved-profile text format.

/// Audio device ids are compared against the live device list before use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Mode(u8),
    Device {
        mic: bool,
        id: String,
    },
    Volume {
        mic: bool,
        percent: u8,
    },
    Mute {
        mic: bool,
        muted: bool,
    },
    /// A DTS sound preset of the speakers.
    Preset(u8),
    /// The equaliser of the current preset. DTS keeps it with the preset, so it is
    /// not part of a profile.
    Equaliser {
        preset: u8,
        on: bool,
        gains: [i8; 10],
    },
    SpeakerSwap(bool),
    /// The microphone's noise reduction: 0 off, 2 for one speaker, 3 for several.
    Noise(u8),
    Brightness(u8),
    Hdr(bool),
    Gestures(bool),
    FanAlwaysOn(bool),
    BatteryExtender(bool),
    Plan(u128),
    /// 0 best efficiency, 1 balanced, 2 best performance.
    PowerMode(u8),
}

/// When a saved profile applies by itself. At most one profile holds each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Manual,
    OnBattery,
    PluggedIn,
}

impl When {
    pub const ALL: [Self; 3] = [Self::Manual, Self::OnBattery, Self::PluggedIn];

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Only when I click",
            Self::OnBattery => "On battery",
            Self::PluggedIn => "Plugged in",
        }
    }

    pub fn power(on_ac: bool) -> Self {
        if on_ac {
            Self::PluggedIn
        } else {
            Self::OnBattery
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub when: When,
    /// Exe name; the profile applies while that app has the focus. One per exe.
    pub app: Option<String>,
    pub changes: Vec<Change>,
}

impl Profile {
    /// Whether it ever applies without a click.
    pub fn automatic(&self) -> bool {
        self.app.is_some() || self.when != When::Manual
    }

    pub fn encode(&self) -> String {
        let mut lines: Vec<String> = self.changes.iter().filter_map(Change::encode).collect();
        match self.when {
            When::Manual => {}
            When::OnBattery => lines.push("when=battery".to_owned()),
            When::PluggedIn => lines.push("when=ac".to_owned()),
        }
        lines.extend(self.app.iter().map(|app| format!("app={app}")));
        lines.join("\n")
    }

    pub fn decode(name: String, text: &str) -> Self {
        let when = text
            .lines()
            .find_map(|line| match line {
                "when=battery" => Some(When::OnBattery),
                "when=ac" => Some(When::PluggedIn),
                _ => None,
            })
            .unwrap_or(When::Manual);
        Self {
            name,
            when,
            app: text
                .lines()
                .find_map(|line| line.strip_prefix("app=").and_then(app_name)),
            changes: text.lines().filter_map(Change::decode).collect(),
        }
    }
}

/// A bare exe name, lower-cased. HorsePower itself can never be bound.
pub fn app_name(value: &str) -> Option<String> {
    let name = value.to_lowercase();
    let plain = |c: char| !c.is_control() && !r#"\/:*?"<>|"#.contains(c);
    (name.len() > 4
        && name.len() <= 100
        && name.ends_with(".exe")
        && name.chars().all(plain)
        && name != "horsepower.exe")
        .then_some(name)
}

/// The entries of `current` that applying `touched` would alter.
pub fn altered(current: &[Change], touched: &[Change]) -> Vec<Change> {
    let new: Vec<_> = touched.iter().filter(|t| !current.contains(t)).collect();
    current
        .iter()
        .filter(|c| new.iter().any(|t| t.unsettles(c)))
        .cloned()
        .collect()
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

fn percent(value: &str) -> Option<u8> {
    value.parse().ok().filter(|p| *p <= 100)
}

impl Change {
    /// Same setting, or the HP mode, which also moves the Windows power mode.
    pub fn overwrites(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Device { mic: a, .. }, Self::Device { mic: b, .. })
            | (Self::Volume { mic: a, .. }, Self::Volume { mic: b, .. })
            | (Self::Mute { mic: a, .. }, Self::Mute { mic: b, .. }) => a == b,
            (Self::Mode(_), Self::PowerMode(_)) => true,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    /// Overwrites it, or may: a power plan can bring its own brightness and power
    /// mode, and each audio device has its own volume.
    pub fn unsettles(&self, other: &Self) -> bool {
        self.overwrites(other)
            || match (self, other) {
                (Self::Plan(_), Self::PowerMode(_) | Self::Brightness(_)) => true,
                (Self::Device { mic, .. }, other) => other.of_device() == Some(*mic),
                _ => false,
            }
    }

    /// For what each audio device keeps for itself: whether it is a microphone.
    pub fn of_device(&self) -> Option<bool> {
        match self {
            Self::Volume { mic, .. } | Self::Mute { mic, .. } => Some(*mic),
            Self::Preset(_) | Self::Equaliser { .. } => Some(false),
            Self::Noise(_) => Some(true),
            _ => None,
        }
    }

    /// Whether it is one of the BIOS switches.
    pub fn in_bios(&self) -> bool {
        matches!(self, Self::FanAlwaysOn(_) | Self::BatteryExtender(_))
    }

    /// Its line in a saved profile.
    pub fn encode(&self) -> Option<String> {
        let side = |mic: &bool| if *mic { "mic" } else { "speaker" };
        Some(match self {
            Self::Equaliser { .. } | Self::SpeakerSwap(_) => return None,
            Self::Mode(mode) => format!("mode={mode}"),
            Self::Device { mic, id } => format!("{}.device={id}", side(mic)),
            Self::Volume { mic, percent } => format!("{}.volume={percent}", side(mic)),
            Self::Mute { mic, muted } => format!("{}.mute={}", side(mic), u8::from(*muted)),
            Self::Preset(preset) => format!("speaker.preset={preset}"),
            Self::Noise(mode) => format!("mic.noise={mode}"),
            Self::Brightness(percent) => format!("brightness={percent}"),
            Self::Hdr(on) => format!("hdr={}", u8::from(*on)),
            Self::Gestures(on) => format!("gestures={}", u8::from(*on)),
            Self::FanAlwaysOn(on) => format!("fan={}", u8::from(*on)),
            Self::BatteryExtender(on) => format!("extender={}", u8::from(*on)),
            Self::Plan(plan) => format!("plan={plan:032x}"),
            Self::PowerMode(level) => format!("powermode={level}"),
        })
    }

    /// Anything unexpected is dropped.
    pub fn decode(line: &str) -> Option<Self> {
        let (key, value) = line.split_once('=')?;
        let audio = |mic: bool, what: &str| match what {
            "device" if !value.is_empty() && value.len() < 200 => Some(Self::Device {
                mic,
                id: value.to_owned(),
            }),
            "volume" => percent(value).map(|percent| Self::Volume { mic, percent }),
            "mute" => flag(value).map(|muted| Self::Mute { mic, muted }),
            "preset" if !mic => value.parse().ok().filter(|p| *p <= 5).map(Self::Preset),
            "noise" if mic => {
                let mode = value.parse().ok();
                mode.filter(|m| matches!(m, 0 | 2 | 3)).map(Self::Noise)
            }
            _ => None,
        };
        match key.split_once('.') {
            Some(("speaker", what)) => audio(false, what),
            Some(("mic", what)) => audio(true, what),
            Some(_) => None,
            None => match key {
                "mode" => value.parse().ok().filter(|m| *m <= 6).map(Self::Mode),
                "brightness" => percent(value).map(Self::Brightness),
                "hdr" => flag(value).map(Self::Hdr),
                "gestures" => flag(value).map(Self::Gestures),
                "fan" => flag(value).map(Self::FanAlwaysOn),
                "extender" => flag(value).map(Self::BatteryExtender),
                "plan" => u128::from_str_radix(value, 16).ok().map(Self::Plan),
                "powermode" => value.parse().ok().filter(|l| *l <= 2).map(Self::PowerMode),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for change in [
            Change::Mode(4),
            Change::Device {
                mic: true,
                id: "{0.0.1.00000000}.{abc}".into(),
            },
            Change::Volume {
                mic: false,
                percent: 100,
            },
            Change::Mute {
                mic: true,
                muted: true,
            },
            Change::Preset(5),
            Change::Noise(3),
            Change::Hdr(false),
            Change::FanAlwaysOn(true),
            Change::Plan(0x381b4222_f694_41f0_9685_ff5bb260df2e),
            Change::PowerMode(2),
        ] {
            assert_eq!(
                change.encode().and_then(|line| Change::decode(&line)),
                Some(change)
            );
        }
    }

    #[test]
    fn profiles_keep_their_condition() {
        for when in When::ALL {
            let profile = Profile {
                name: "p".into(),
                when,
                app: Some("game.exe".into()),
                changes: vec![Change::Mode(4)],
            };
            assert_eq!(Profile::decode("p".into(), &profile.encode()), profile);
        }
    }

    #[test]
    fn only_bound_profiles_are_automatic() {
        for (text, automatic) in [
            ("mode=1", false),
            ("when=never\napp=..\\a.exe", false),
            ("when=ac", true),
            ("app=game.exe", true),
        ] {
            assert_eq!(Profile::decode("p".into(), text).automatic(), automatic);
        }
    }

    #[test]
    fn validates_app_names() {
        assert_eq!(
            app_name("My Game (x64).EXE"),
            Some("my game (x64).exe".into())
        );
        let long = format!("{}.exe", "a".repeat(100));
        for bad in [
            "",
            ".exe",
            "cmd",
            r"c:\x\a.exe",
            "../a.exe",
            "a\u{0}.exe",
            "HorsePower.exe",
            &long,
        ] {
            assert_eq!(app_name(bad), None, "{bad}");
        }
        let decoded = Profile::decode("p".into(), "app=..\\a.exe\nmode=1");
        assert_eq!(
            (decoded.app, decoded.changes),
            (None, vec![Change::Mode(1)])
        );
    }

    #[test]
    fn restores_only_what_a_profile_alters() {
        let volume = |mic, percent| Change::Volume { mic, percent };
        let current = [
            Change::Mode(1),
            Change::PowerMode(1),
            volume(false, 30),
            volume(true, 80),
            Change::Preset(0),
            Change::Hdr(false),
        ];
        assert_eq!(
            altered(&current, &[Change::Mode(0), volume(true, 10)]),
            [Change::Mode(1), Change::PowerMode(1), volume(true, 80)]
        );
        // The profile's plan is new, its volume is not.
        assert_eq!(
            altered(&current, &[Change::Plan(7), volume(false, 30)]),
            [Change::PowerMode(1)]
        );
        let speaker = Change::Device {
            mic: false,
            id: "a".into(),
        };
        assert_eq!(
            altered(&current, &[speaker]),
            [volume(false, 30), Change::Preset(0)]
        );
    }

    #[test]
    fn maps_power_source_to_when() {
        assert_eq!(When::power(true), When::PluggedIn);
        assert_eq!(When::power(false), When::OnBattery);
    }

    #[test]
    fn rejects_tampered_lines() {
        for line in [
            "mode=9",
            "brightness=101",
            "hdr=yes",
            "speaker.volume=-1",
            "speaker.preset=6",
            "mic.preset=1",
            "mic.noise=1",
            "speaker.noise=2",
            "Secure Boot=0",
            "x.y=1",
            "",
        ] {
            assert_eq!(Change::decode(line), None, "{line}");
        }
    }
}
