//! Speakers and microphones through Windows Core Audio.
#![allow(non_snake_case)] // the COM method keeps its Windows name

use std::ffi::c_void;

use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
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

fn volume_control(mic: bool) -> Result<IAudioEndpointVolume> {
    let flow = if mic { eCapture } else { eRender };
    unsafe {
        enumerator()?
            .GetDefaultAudioEndpoint(flow, eConsole)?
            .Activate(CLSCTX_ALL, None)
    }
}

pub fn read(mic: bool) -> Result<Endpoint> {
    let flow = if mic { eCapture } else { eRender };
    let all = enumerator()?;
    unsafe {
        let list = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut devices = Vec::new();
        for index in 0..list.GetCount()? {
            let device = list.Item(index)?;
            let name = device
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_Device_FriendlyName)?
                .to_string();
            devices.push((id(&device)?, name));
        }
        let control = volume_control(mic)?;
        Ok(Endpoint {
            devices,
            current: id(&all.GetDefaultAudioEndpoint(flow, eConsole)?)?,
            volume: (control.GetMasterVolumeLevelScalar()? * 100.0).round() as u8,
            muted: control.GetMute()?.as_bool(),
        })
    }
}

pub fn set_volume(mic: bool, percent: u8) -> Result<()> {
    let level = f32::from(percent.min(100)) / 100.0;
    unsafe { volume_control(mic)?.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
}

pub fn set_mute(mic: bool, muted: bool) -> Result<()> {
    unsafe { volume_control(mic)?.SetMute(muted, std::ptr::null()) }
}

pub fn set_default(device: &str) -> Result<()> {
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let device = HSTRING::from(device);
        for role in [eConsole, eMultimedia, eCommunications] {
            policy
                .SetDefaultEndpoint(PCWSTR(device.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}
