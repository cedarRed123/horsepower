//! Realtek's noise reduction for the built-in microphone, which myHP shows as a
//! switch and a "Mic mode". Windows tells the mode. It is set through Realtek's own
//! service: Windows would store it too, but only the service also sets what
//! follows from it.

use std::mem::ManuallyDrop;

use windows::core::{Result as WindowsResult, GUID, HSTRING};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    IAudioSystemEffectsPropertyStore, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Variant::VT_CLSID;

use crate::rpc::{align, string, Account, Service, Session};

static REALTEK: Service = Service::new(
    "Realtek",
    Account::User,
    // Another one each time it starts.
    None,
    0xcaaa9188_2b56_486f_b07f_71a679722189,
    (1, 0),
);
/// Procedure numbers in Realtek's interface.
const OPEN: u32 = 0;
const SET_PROPERTY: u32 = 24;

/// Under which Realtek keeps its effect settings.
const EFFECT_CONTEXT: GUID = GUID::from_u128(0x12325c6d_6d93_4ab3_bff6_d04968d361dd);
const MODE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x16b04f29_43a8_4bf5_81e8_3a2c52be0913),
    pid: 0,
};

pub const OFF: u8 = 0;
/// The modes myHP offers, in its order, with its explanations.
pub const MODES: [(u8, &str, &str); 2] = [
    (
        3,
        "Conference",
        "Reduces background noise when multiple people are speaking.",
    ),
    (
        2,
        "Personal",
        "Reduces the background noise when only one person is speaking.",
    ),
];

/// `None` if Realtek does not process this microphone. `mic` is its endpoint id.
pub fn read(mic: &str) -> Option<u8> {
    let effects = effects(mic).ok()?;
    // As it came with the driver, until it is first changed.
    let stores = unsafe {
        [
            effects.OpenUserPropertyStore(STGM_READ.0),
            effects.OpenDefaultPropertyStore(STGM_READ.0),
        ]
    };
    stores.into_iter().flatten().find_map(|store| {
        let value = unsafe { store.GetValue(&MODE) }.ok()?;
        u32::try_from(&value).ok()?.try_into().ok()
    })
}

pub fn set(mic: &str, mode: u8) -> Result<(), String> {
    if mode != OFF && !MODES.iter().any(|(known, ..)| *known == mode) {
        return Err("This microphone mode cannot be chosen.".into());
    }
    match read(mic) {
        None => return Err("Realtek does not process this microphone.".into()),
        Some(now) if now == mode => return Ok(()),
        Some(_) => {}
    }
    // Not closed: that waits a minute for a second connection, which only Realtek's
    // own clients make. The service cleans up after a client that just leaves.
    Session::open(&REALTEK, OPEN, None, &[])?.call(SET_PROPERTY, &request(mic, mode))?;
    if read(mic) == Some(mode) {
        Ok(())
    } else {
        Err("The Realtek service did not keep the change.".into())
    }
}

fn effects(mic: &str) -> WindowsResult<IAudioSystemEffectsPropertyStore> {
    let mut context = EFFECT_CONTEXT;
    // It does not own what it points to, so it must not free that.
    let mut parameter = ManuallyDrop::new(PROPVARIANT::default());
    unsafe {
        let value = &mut *parameter.Anonymous.Anonymous;
        value.vt = VT_CLSID;
        value.Anonymous.puuid = &mut context;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices
            .GetDevice(&HSTRING::from(mic))?
            .Activate(CLSCTX_ALL, Some(&*parameter))
    }
}

/// The microphone, the property, its value, and in which store to put it.
fn request(mic: &str, mode: u8) -> Vec<u8> {
    /// A session's context, which goes before all this.
    const CONTEXT: usize = 20;
    const UNSIGNED: [u8; 2] = [19, 0];
    /// The one with effect settings, not the device's own properties.
    const EFFECT_SETTINGS: u32 = 1;

    let mut request = vec![0; CONTEXT];
    request.extend(string(mic));
    align(&mut request, 4);
    request.extend(1u32.to_le_bytes()); // first pointer
    request.extend(MODE.fmtid.data1.to_le_bytes());
    request.extend(MODE.fmtid.data2.to_le_bytes());
    request.extend(MODE.fmtid.data3.to_le_bytes());
    request.extend(MODE.fmtid.data4);
    request.extend(MODE.pid.to_le_bytes());
    request.extend(2u32.to_le_bytes()); // second pointer
    align(&mut request, 8);
    // A PROPVARIANT: its type, six reserved bytes, the type again, the value.
    request.extend(UNSIGNED);
    request.extend([0; 6]);
    request.extend(UNSIGNED);
    align(&mut request, 4);
    request.extend(u32::from(mode).to_le_bytes());
    request.extend(EFFECT_SETTINGS.to_le_bytes());
    request.split_off(CONTEXT)
}
