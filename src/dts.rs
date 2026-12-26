//! The DTS sound presets and equaliser that myHP shows, read and set through
//! DTS's own service.
//!
//! The service has one selected output for all programs and an equaliser per
//! preset, so every call here selects its output first and reads back what it
//! wrote. It also frees each control name twice, as with myHP, so do not poll the
//! equaliser.

use windows::core::w;

use crate::rpc::{self, align, string, Account, Service};

static DTS: Service = Service::new(
    "DTS",
    Account::System,
    Some(w!("ncalrpc:[DtsApoControllerRpcEndpoint]")),
    0xebfbd919_9b6f_4f03_a7a7_b6357f2f2d7c,
    (1, 10),
);

/// Procedure numbers in DTS's interface.
const OPEN: u32 = 0;
const CLOSE: u32 = 1;
const SET_MODE: u32 = 3;
const GET_MODE: u32 = 4;
const SET_CONTROL: u32 = 5;
const GET_CONTROL: u32 = 8;
const GET_CONTROL_MAX: u32 = 10;
const GET_CONTROL_MIN: u32 = 11;
const SET_AUTOMATIC: u32 = 12;
const GET_AUTOMATIC: u32 = 13;
const HAS_DTS: u32 = 26;
const OPEN_OUTPUT: u32 = 27;

/// Centre of each equaliser band in Hz.
pub const BANDS: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// myHP's limit for a band, which it labels +6 and -6.
pub const GAIN_LIMIT: i8 = 60;
/// By the service's own numbers. It has more modes, which myHP never sets.
pub const PRESETS: [&str; 6] = ["Music", "Movie", "Voice", "Strategy", "RPG", "Shooter"];
/// myHP offers the first three for speakers, and all of them for headphones.
pub const SPEAKER_PRESETS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Equaliser {
    pub on: bool,
    pub gains: [i8; BANDS.len()],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    /// Index into `PRESETS`, or `None` for another mode.
    pub preset: Option<u8>,
    /// The equaliser of this preset, if it has one and was asked for.
    pub equaliser: Option<Equaliser>,
}

/// `None` if DTS does not process this output. `output` is its audio endpoint id.
pub fn read(output: &str, equaliser: bool) -> Result<Option<Sound>, String> {
    let Some(session) = select(output)? else {
        return Ok(None);
    };
    let preset = session.preset()?;
    let equaliser = if equaliser && preset.is_some() {
        session.equaliser()?
    } else {
        None
    };
    Ok(Some(Sound { preset, equaliser }))
}

pub fn set_preset(output: &str, preset: u8) -> Result<(), String> {
    let session = select(output)?.ok_or(NO_DTS)?;
    if usize::from(preset) >= PRESETS.len() {
        return Err("This preset cannot be chosen.".into());
    }
    session.set(SET_AUTOMATIC, &[0])?;
    session.set(SET_MODE, &u16::from(preset).to_le_bytes())?;
    session.expect_preset(preset)
}

/// Sets the equaliser of `preset`, which must be the current one.
pub fn set_equaliser(output: &str, preset: u8, wanted: &Equaliser) -> Result<(), String> {
    let session = select(output)?.ok_or(NO_DTS)?;
    session.expect_preset(preset)?;
    let (stage, on) = session.equaliser_stage()?.ok_or(NO_EQUALISER)?;
    let (lowest, highest) = session.gain_range(stage)?;
    for (band, gain) in wanted.gains.iter().enumerate() {
        let (name, gain) = (band_name(stage, band), i32::from(*gain));
        if gain < lowest || gain > highest {
            return Err("The equalizer does not take this value.".into());
        }
        if session.control(GET_CONTROL, &name)? != Some(gain) {
            session.set_control(&name, gain)?;
        }
    }
    if on != wanted.on {
        session.set_control(&enable_name(stage), i32::from(wanted.on))?;
    }
    Ok(())
}

const NO_DTS: &str = "DTS does not process this output.";
const NO_EQUALISER: &str = "This preset has no equalizer.";

fn enable_name(stage: &str) -> String {
    format!("{stage}:Eagle-GEQ Enable")
}

fn band_name(stage: &str, band: usize) -> String {
    format!("{stage}:Eagle-GEQ Band{band} Gain")
}

/// Playback endpoint ids look like `{0.0.0.00000000}.{8-4-4-4-12 hex digits}`.
fn is_output_id(id: &str) -> bool {
    let guid = id
        .strip_prefix("{0.0.0.00000000}.{")
        .and_then(|rest| rest.strip_suffix('}'));
    guid.is_some_and(|guid| {
        guid.len() == 36
            && guid.bytes().enumerate().all(|(at, byte)| match at {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => byte.is_ascii_hexdigit(),
            })
    })
}

/// Selects the output in the service, or returns `None` if DTS does not process
/// it. The service would accept an unknown id and then have nothing selected,
/// for myHP too, so it is asked first.
fn select(output: &str) -> Result<Option<Session>, String> {
    if !is_output_id(output) {
        return Err("This is not the id of an audio output.".into());
    }
    let id = string(output);
    let [failed, has_dts] = DTS.field(&Session::open(OPEN, &[])?.call(HAS_DTS, &id)?, 0)?;
    if failed != 0 || has_dts == 0 {
        return Ok(None);
    }
    Session::open(OPEN_OUTPUT, &id).map(Some)
}

struct Session(rpc::Session);

impl Session {
    fn open(procedure: u32, arguments: &[u8]) -> Result<Self, String> {
        rpc::Session::open(&DTS, procedure, Some(CLOSE), arguments).map(Self)
    }

    fn call(&self, procedure: u32, arguments: &[u8]) -> Result<Vec<u8>, String> {
        self.0.call(procedure, arguments)
    }

    fn set(&self, procedure: u32, arguments: &[u8]) -> Result<(), String> {
        if succeeded(&self.call(procedure, arguments)?, 0)? {
            Ok(())
        } else {
            Err("The DTS service refused the change.".into())
        }
    }

    fn preset(&self) -> Result<Option<u8>, String> {
        let mode = self.call(GET_MODE, &[])?;
        let automatic = self.call(GET_AUTOMATIC, &[])?;
        if !succeeded(&mode, 2)? || !succeeded(&automatic, 1)? {
            return Err("The DTS service did not give the preset.".into());
        }
        let preset = u16::from_le_bytes(DTS.field(&mode, 0)?);
        let chosen = DTS.field(&automatic, 0)? == [0] && usize::from(preset) < PRESETS.len();
        Ok(chosen.then_some(preset as u8))
    }

    fn expect_preset(&self, preset: u8) -> Result<(), String> {
        if self.preset()? == Some(preset) {
            Ok(())
        } else {
            Err("Another preset is active.".into())
        }
    }

    /// A control's value or limit, or `None` if the preset does not have it.
    fn control(&self, procedure: u32, name: &str) -> Result<Option<i32>, String> {
        let reply = self.call(procedure, &string(name))?;
        let value = i32::from_le_bytes(DTS.field(&reply, 0)?);
        Ok(succeeded(&reply, 4)?.then_some(value))
    }

    fn set_control(&self, name: &str, value: i32) -> Result<(), String> {
        let mut arguments = string(name);
        align(&mut arguments, 4);
        arguments.extend(value.to_le_bytes());
        self.set(SET_CONTROL, &arguments)?;
        if self.control(GET_CONTROL, name)? == Some(value) {
            Ok(())
        } else {
            Err("The DTS service did not keep the change.".into())
        }
    }

    /// The processing stage that holds the equaliser, tried in myHP's order, and
    /// whether the equaliser is on.
    fn equaliser_stage(&self) -> Result<Option<(&'static str, bool)>, String> {
        for stage in ["MFX", "EFX", "SFX"] {
            if let Some(on) = self.control(GET_CONTROL, &enable_name(stage))? {
                return Ok(Some((stage, on != 0)));
            }
        }
        Ok(None)
    }

    fn gain_range(&self, stage: &str) -> Result<(i32, i32), String> {
        let (name, limit) = (band_name(stage, 0), i32::from(GAIN_LIMIT));
        let lowest = self
            .control(GET_CONTROL_MIN, &name)?
            .ok_or_else(|| DTS.bad_reply())?;
        let highest = self
            .control(GET_CONTROL_MAX, &name)?
            .ok_or_else(|| DTS.bad_reply())?;
        let range = (lowest.max(-limit), highest.min(limit));
        if range.0 < range.1 {
            Ok(range)
        } else {
            Err(DTS.bad_reply())
        }
    }

    fn equaliser(&self) -> Result<Option<Equaliser>, String> {
        let Some((stage, on)) = self.equaliser_stage()? else {
            return Ok(None);
        };
        let (lowest, highest) = self.gain_range(stage)?;
        let mut gains = [0; BANDS.len()];
        for (band, gain) in gains.iter_mut().enumerate() {
            let value = self.control(GET_CONTROL, &band_name(stage, band))?;
            // Within an i8, as the range is.
            *gain = value.ok_or_else(|| DTS.bad_reply())?.clamp(lowest, highest) as i8;
        }
        Ok(Some(Equaliser { on, gains }))
    }
}

/// The service's own result, which follows the values in a reply. Those are only
/// filled in if it is 1.
fn succeeded(reply: &[u8], at: usize) -> Result<bool, String> {
    match DTS.field(reply, at)? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err(DTS.bad_reply()),
    }
}
