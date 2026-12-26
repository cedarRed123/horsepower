use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Foundation::Uri;
use windows::System::{Launcher, LauncherOptions};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
};

use crate::bios::{self, Bios};
use crate::{modes, Action};

const PACKAGE: &str = "AD2F1837.myHP_v10z8vjag6ke6";

pub struct Apartment;

impl Apartment {
    pub fn initialize() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn open_app() -> Result<()> {
    let activation: IApplicationActivationManager =
        unsafe { CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)? };
    unsafe {
        activation.ActivateApplication(
            w!("AD2F1837.myHP_v10z8vjag6ke6!App"),
            PCWSTR::null(),
            AO_NONE,
        )?
    };
    Ok(())
}

fn open_performance_control() -> Result<bool> {
    let uri = Uri::CreateUri(&HSTRING::from("myhp://pcsystemcontrol"))?;
    let options = LauncherOptions::new()?;
    options.SetTargetApplicationPackageFamilyName(&HSTRING::from(PACKAGE))?;
    Launcher::LaunchUriWithOptionsAsync(&uri, &options)?.join()
}

fn power_line() -> std::result::Result<String, String> {
    let (ac, overlay) = bios::power_mode()
        .map_err(|err| format!("Could not read the Windows power mode: {err}"))?;
    let source = if ac { "AC" } else { "battery" };
    Ok(format!("Windows power mode ({source}): {}", overlay.name()))
}

pub fn run(action: Action) -> std::result::Result<(), String> {
    if action == Action::Open {
        if let Ok(true) = open_performance_control() {
            println!("Sent the Performance Control link to myHP.");
        } else {
            open_app().map_err(|err| format!("Could not open the myHP package: {err}"))?;
            println!("Sent the launch request to myHP. Open Performance Control in the app.");
        }
        return Ok(());
    }
    let requested = match &action {
        Action::Set(name) => Some(modes::parse(name).ok_or_else(|| {
            let names: Vec<_> = modes::MODES.iter().map(|(_, _, name)| *name).collect();
            format!("Unknown profile: {name}. Profiles: {}", names.join(", "))
        })?),
        _ => None,
    };

    let bios = Bios::connect()?;
    let read = |err| format!("Could not read the BIOS profile: {err}");
    match action {
        Action::Status => {
            let mode = bios.mode().map_err(read)?;
            println!("BIOS profile: {} ({mode})", modes::name(mode));
            println!("{}", power_line()?);
        }
        Action::List => {
            let current = bios.mode().map_err(read)?;
            for mode in modes::supported(bios.support_flags().map_err(read)?) {
                let selection = if mode == current { "\tcurrent" } else { "" };
                println!("{}{selection}", modes::name(mode));
            }
        }
        Action::Set(_) => {
            let mode = requested.expect("parsed above");
            bios.apply(mode)?;
            println!("BIOS profile: {} ({mode})", modes::name(mode));
            println!("{}", power_line()?);
        }
        _ => unreachable!("handled by the caller"),
    }
    Ok(())
}
