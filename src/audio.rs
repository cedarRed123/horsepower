//! Speakers and microphones through Windows Core Audio.
#![allow(non_snake_case)] // the COM method keeps its Windows name

use std::ffi::c_void;

use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, ERole, EndpointFormFactor,
    Headphones, Headset, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows_core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT};

// The interface Windows' own sound panel uses to change the default device.
// Undocumented; the ten slots before SetDefaultEndpoint are never called.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn slot0(&self) -> HRESULT;
    unsafe fn slot1(&self) -> HRESULT;
    unsafe fn slot2(&self) -> HRESULT;
    unsafe fn slot3(&self) -> HRESULT;
    unsafe fn slot4(&self) -> HRESULT;
    unsafe fn slot5(&self) -> HRESULT;
    unsafe fn slot6(&self) -> HRESULT;
    unsafe fn slot7(&self) -> HRESULT;
    unsafe fn slot8(&self) -> HRESULT;
    unsafe fn slot9(&self) -> HRESULT;
    unsafe fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[derive(Clone)]
pub struct Endpoint {
    pub devices: Vec<(String, String)>,
    pub current: String,
    pub volume: u8,
    pub muted: bool,
    /// The device in use is headphones or a headset.
    pub headphones: bool,
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn id(device: &IMMDevice) -> Result<String> {
    unsafe {
        let raw = device.GetId()?;
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0 as *const c_void));
        Ok(id?)
    }
}

fn default(mic: bool, role: ERole) -> Result<String> {
    let flow = if mic { eCapture } else { eRender };
    id(&unsafe { enumerator()?.GetDefaultAudioEndpoint(flow, role)? })
}

/// The id of the device in use.
pub fn current(mic: bool) -> Result<String> {
    default(mic, eConsole)
}

fn volume_control(device: &str) -> Result<IAudioEndpointVolume> {
    unsafe {
        enumerator()?
            .GetDevice(&HSTRING::from(device))?
            .Activate(CLSCTX_ALL, None)
    }
}

/// Volume and mute, which every device keeps for itself.
pub fn level(device: &str) -> Result<(u8, bool)> {
    let control = volume_control(device)?;
    unsafe {
        Ok((
            (control.GetMasterVolumeLevelScalar()? * 100.0).round() as u8,
            control.GetMute()?.as_bool(),
        ))
    }
}

pub fn read(mic: bool) -> Result<Endpoint> {
    let flow = if mic { eCapture } else { eRender };
    let all = enumerator()?;
    unsafe {
        let list = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut devices = Vec::new();
        let current = current(mic)?;
        let mut headphones = false;
        for index in 0..list.GetCount()? {
            let device = list.Item(index)?;
            let store = device.OpenPropertyStore(STGM_READ)?;
            let name = store.GetValue(&PKEY_Device_FriendlyName)?.to_string();
            let id = id(&device)?;
            if id == current {
                let form = store.GetValue(&PKEY_AudioEndpoint_FormFactor)?;
                let form = u32::try_from(&form).map(|form| EndpointFormFactor(form as i32));
                headphones = form.is_ok_and(|form| form == Headphones || form == Headset);
            }
            devices.push((id, name));
        }
        let (volume, muted) = level(&current)?;
        Ok(Endpoint {
            devices,
            current,
            volume,
            muted,
            headphones,
        })
    }
}

pub fn set_volume(device: &str, percent: u8) -> Result<()> {
    let level = f32::from(percent.min(100)) / 100.0;
    unsafe { volume_control(device)?.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
}

pub fn set_mute(device: &str, muted: bool) -> Result<()> {
    unsafe { volume_control(device)?.SetMute(muted, std::ptr::null()) }
}

/// The id of the device for calls.
pub fn calls(mic: bool) -> Result<String> {
    default(mic, eCommunications)
}

pub fn set_calls(device: &str) -> Result<()> {
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let device = HSTRING::from(device);
        policy
            .SetDefaultEndpoint(PCWSTR(device.as_ptr()), eCommunications)
            .ok()
    }
}

/// Calls move along, unless Windows has a different device set for them.
pub fn set_default(mic: bool, device: &str) -> Result<()> {
    let calls = default(mic, eCommunications).ok();
    let separate = calls.is_some() && calls != current(mic).ok();
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let device = HSTRING::from(device);
        for role in [eConsole, eMultimedia, eCommunications] {
            if separate && role == eCommunications {
                continue;
            }
            policy
                .SetDefaultEndpoint(PCWSTR(device.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}
