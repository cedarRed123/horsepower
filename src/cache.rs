use windows::core::{Interface, HSTRING};
use windows::Data::Json::JsonObject;
use windows::Foundation::IPropertyValue;
use windows::Management::Core::ApplicationDataManager;

const FAMILY: &str = "AD2F1837.myHP_v10z8vjag6ke6";

pub struct Snapshot {
    pub displayed: Option<i32>,
    pub last_non_saver: Option<i32>,
    pub energy_saver: Option<bool>,
    pub promoted: Option<bool>,
    pub on_ac: Option<bool>,
}

pub fn read() -> Result<Snapshot, String> {
    let settings = ApplicationDataManager::CreateForPackageFamily(&HSTRING::from(FAMILY))
        .and_then(|app| app.LocalSettings())
        .and_then(|settings| settings.Values())
        .map_err(|err| format!("Could not open myHP local settings: {err}"))?;

    let record = |key: &str| -> Result<Option<JsonObject>, String> {
        let key = HSTRING::from(key);
        if !settings.HasKey(&key).map_err(|err| err.to_string())? {
            return Ok(None);
        }
        settings
            .Lookup(&key)
            .and_then(|value| value.cast::<IPropertyValue>())
            .and_then(|property| property.GetString())
            .and_then(|raw| JsonObject::Parse(&raw))
            .map(Some)
            .map_err(|err| format!("Could not read myHP cache record {key}: {err}"))
    };
    let display = record(r"MessageFromProcessAppDataHelper\StorageInfo")?;
    let preferences = record(r"SystemControlAppDataHelper\StorageInfo")?;
    if display.is_none() && preferences.is_none() {
        return Err("myHP has not saved its Performance Control settings.".into());
    }
    let profile = |obj: Option<&JsonObject>, name: &str| {
        let n = obj?.GetNamedNumber(&HSTRING::from(name)).ok()?;
        (n.fract() == 0.0 && n >= i32::MIN as f64 && n <= i32::MAX as f64).then_some(n as i32)
    };
    let flag = |name: &str| display.as_ref()?.GetNamedBoolean(&HSTRING::from(name)).ok();
    Ok(Snapshot {
        displayed: profile(display.as_ref(), "DisplayModeOnUI"),
        last_non_saver: profile(preferences.as_ref(), "LastSelectedNonPowerSaverMode"),
        energy_saver: flag("IsEnergySaverMode"),
        promoted: flag("IsPromotedToPerformanceMode"),
        on_ac: flag("IsAcMode"),
    })
}
