//! The check before HorsePower is first used: whether each of its features can be
//! read on this PC. It changes no settings.

use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::{audio, bios, display, dts, modes, noise, speaker_swap, touchpad, winpower, wmi};

/// A feature that does not work here.
pub struct Problem {
    pub feature: &'static str,
    pub error: String,
}

/// HorsePower is not opened without these. The others are only warned about.
const ESSENTIAL: [&str; 4] = [COM, THERMAL, POWER_MODE, UNFINISHED];
const COM: &str = "Windows COM";
const THERMAL: &str = "HP thermal profiles";
/// Set along with each thermal profile.
const POWER_MODE: &str = "Windows power mode";
const UNFINISHED: &str = "Compatibility check";

impl Problem {
    pub fn unfinished() -> Self {
        Self {
            feature: UNFINISHED,
            error: "It stopped before it was done.".to_owned(),
        }
    }

    pub fn essential(&self) -> bool {
        ESSENTIAL.contains(&self.feature)
    }
}

const ABSENT: &str = "This PC does not offer it.";

/// Slow, so call it off the window's thread. Empty if everything works.
pub fn check() -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut note = |feature, result: Result<(), String>| {
        if let Err(error) = result {
            problems.push(Problem { feature, error });
        }
    };
    if let Err(err) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        note(COM, Err(err.to_string()));
        return problems;
    }

    let bios = bios::Bios::connect();
    let with_bios = |read: &dyn Fn(&bios::Bios) -> Result<(), String>| {
        bios.as_ref().map_err(Clone::clone).and_then(read)
    };
    note(THERMAL, with_bios(&thermal_profiles));
    note(
        "HP battery details",
        with_bios(&|bios| present(bios.battery())),
    );
    let switches = wmi::BiosSwitches::read();
    note("Fan always on", present(switches.fan));
    note("Adaptive Battery Extender", present(switches.extender));
    note("Battery health", present(crate::battery_health()));

    note(POWER_MODE, works(bios::power_mode()));
    note(
        "Windows power plans",
        works(winpower::active().and_then(|_| winpower::plans())),
    );

    let speaker = audio::read(false);
    let mic = audio::read(true);
    note(
        "DTS sound presets",
        speaker.as_ref().map_err(message).and_then(any_dts),
    );
    note(
        "Microphone noise reduction",
        mic.as_ref().map_err(message).and_then(|mic| {
            let mut devices = mic.devices.iter();
            present(devices.find_map(|(id, _)| noise::read(id)))
        }),
    );
    note("Speakers", works(speaker));
    note("Microphone", works(mic));
    note("Speaker swap", speaker_swap::read().map(drop));

    note("Screen brightness", works(display::brightness()));
    note("HDR", present(display::hdr()));
    note("Touchpad edge swipes", works(touchpad::gestures()));
    problems
}

fn message(err: &windows::core::Error) -> String {
    err.to_string()
}

fn works<T>(result: windows::core::Result<T>) -> Result<(), String> {
    result.map(drop).map_err(|err| message(&err))
}

fn present<T>(value: Option<T>) -> Result<(), String> {
    value.map(drop).ok_or_else(|| ABSENT.to_owned())
}

fn thermal_profiles(bios: &bios::Bios) -> Result<(), String> {
    let supported = modes::supported(bios.support_flags().map_err(|err| message(&err))?);
    let mode = bios.mode().map_err(|err| message(&err))?;
    if supported.is_empty() {
        Err(ABSENT.to_owned())
    } else if supported.contains(&mode) {
        Ok(())
    } else {
        Err(format!("The BIOS reports an unknown profile ({mode})."))
    }
}

/// Any output will do, as headphones may be in use that DTS does not process. The
/// one in use goes last: reading an output also selects it in the DTS service.
fn any_dts(speaker: &audio::Endpoint) -> Result<(), String> {
    let mut outputs: Vec<_> = speaker.devices.iter().map(|(id, _)| id).collect();
    outputs.sort_by_key(|id| **id == speaker.current);
    let mut result = Err(ABSENT.to_owned());
    for output in outputs {
        match dts::read(output, false) {
            Ok(Some(_)) => result = Ok(()),
            Ok(None) => {}
            Err(err) if result.is_err() => result = Err(err),
            Err(_) => {}
        }
    }
    result
}
