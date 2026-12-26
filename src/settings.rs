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
    pub changes: Vec<Change>,
}

impl Profile {
    pub fn encode(&self) -> String {
        let mut lines: Vec<String> = self.changes.iter().map(Change::encode).collect();
        match self.when {
            When::Manual => {}
            When::OnBattery => lines.push("when=battery".to_owned()),
            When::PluggedIn => lines.push("when=ac".to_owned()),
        }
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
            changes: text.lines().filter_map(Change::decode).collect(),
        }
    }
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
    pub fn encode(&self) -> String {
        let side = |mic: &bool| if *mic { "mic" } else { "speaker" };
        match self {
            Self::Mode(mode) => format!("mode={mode}"),
            Self::Device { mic, id } => format!("{}.device={id}", side(mic)),
            Self::Volume { mic, percent } => format!("{}.volume={percent}", side(mic)),
            Self::Mute { mic, muted } => format!("{}.mute={}", side(mic), u8::from(*muted)),
            Self::Brightness(percent) => format!("brightness={percent}"),
            Self::Hdr(on) => format!("hdr={}", u8::from(*on)),
            Self::Gestures(on) => format!("gestures={}", u8::from(*on)),
            Self::FanAlwaysOn(on) => format!("fan={}", u8::from(*on)),
            Self::BatteryExtender(on) => format!("extender={}", u8::from(*on)),
            Self::Plan(plan) => format!("plan={plan:032x}"),
            Self::PowerMode(level) => format!("powermode={level}"),
        }
    }

    /// Saved profiles are user-writable, so anything unexpected is dropped.
    pub fn decode(line: &str) -> Option<Self> {
        let (key, value) = line.split_once('=')?;
        let audio = |mic: bool, what: &str| match what {
            "device" if !value.is_empty() && value.len() < 200 => Some(Self::Device {
                mic,
                id: value.to_owned(),
            }),
            "volume" => percent(value).map(|percent| Self::Volume { mic, percent }),
            "mute" => flag(value).map(|muted| Self::Mute { mic, muted }),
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
            Change::Hdr(false),
            Change::FanAlwaysOn(true),
            Change::Plan(0x381b4222_f694_41f0_9685_ff5bb260df2e),
            Change::PowerMode(2),
        ] {
            assert_eq!(Change::decode(&change.encode()), Some(change));
        }
    }

    #[test]
    fn profiles_keep_their_condition() {
        for when in When::ALL {
            let profile = Profile {
                name: "p".into(),
                when,
                changes: vec![Change::Mode(4)],
            };
            assert_eq!(Profile::decode("p".into(), &profile.encode()), profile);
        }
    }

    #[test]
    fn rejects_tampered_lines() {
        for line in [
            "mode=9",
            "brightness=101",
            "hdr=yes",
            "speaker.volume=-1",
            "Secure Boot=0",
            "x.y=1",
            "",
        ] {
            assert_eq!(Change::decode(line), None, "{line}");
        }
    }
}
