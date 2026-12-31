//! Linux services and kernel drivers involved in hardware controls.

use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy)]
enum Service {
    Ppd,
    Tuned,
    TunedPpd,
    Tlp,
    AutoCpuFreq,
    UPower,
}

const SERVICES: [(Service, &str, &str); 6] = [
    (
        Service::Ppd,
        "power-profiles-daemon.service",
        "Power Profiles daemon",
    ),
    (Service::Tuned, "tuned.service", "TuneD"),
    (Service::TunedPpd, "tuned-ppd.service", "TuneD PPD"),
    (Service::Tlp, "tlp.service", "TLP"),
    (Service::AutoCpuFreq, "auto-cpufreq.service", "auto-cpufreq"),
    (Service::UPower, "upower.service", "UPower"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active,
    Inactive,
    Unknown,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
            Self::Unknown => "status unavailable",
        }
    }
}

fn systemd_states(text: &str) -> [State; SERVICES.len()] {
    let mut states = [State::Unknown; SERVICES.len()];
    let mut lines = text.lines();
    for state in &mut states {
        *state = match lines.next() {
            Some("active" | "reloading" | "refreshing") => State::Active,
            Some("inactive" | "failed" | "activating" | "deactivating" | "maintenance") => {
                State::Inactive
            }
            _ => State::Unknown,
        };
    }
    states
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Endpoint {
    Current,
    Legacy,
}

impl Endpoint {
    fn name(self) -> &'static str {
        match self {
            Self::Current => "org.freedesktop.UPower.PowerProfiles",
            Self::Legacy => "net.hadess.PowerProfiles",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Current => "/org/freedesktop/UPower/PowerProfiles",
            Self::Legacy => "/net/hadess/PowerProfiles",
        }
    }

    fn set(self, name: &str, interactive: bool) -> Result<(), String> {
        let authorization = if interactive {
            "--allow-interactive-authorization=yes"
        } else {
            "--allow-interactive-authorization=no"
        };
        let output = Command::new("busctl")
            .args([
                "--system",
                "--timeout=3s",
                "--auto-start=no",
                authorization,
                "set-property",
                self.name(),
                self.path(),
                self.name(),
                "ActiveProfile",
                "s",
                name,
            ])
            .output()
            .map_err(|err| err.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let message = stderr.trim();
            Err(if message.is_empty() {
                output.status.to_string()
            } else {
                message.to_owned()
            })
        }
    }
}

struct Services {
    states: [State; SERVICES.len()],
    endpoint: Option<Endpoint>,
}

impl Services {
    fn from_output(systemd: &str, bus: &str) -> Self {
        let mut states = systemd_states(systemd);
        let mut endpoint = None;
        let mut owner = None;
        for line in bus.lines() {
            let mut fields = line.split_whitespace();
            let Some(name) = fields.next() else { continue };
            if fields
                .next()
                .and_then(|pid| pid.parse::<u32>().ok())
                .is_none()
            {
                continue;
            }
            let api = match name {
                "com.redhat.tuned" => {
                    states[Service::Tuned as usize] = State::Active;
                    continue;
                }
                "org.freedesktop.UPower" => {
                    states[Service::UPower as usize] = State::Active;
                    continue;
                }
                "org.freedesktop.UPower.PowerProfiles" => Endpoint::Current,
                "net.hadess.PowerProfiles" => Endpoint::Legacy,
                _ => continue,
            };
            if endpoint == Some(Endpoint::Current) {
                continue;
            }
            endpoint = Some(api);
            owner = match fields.nth(3) {
                Some("tuned-ppd.service") => Some(Service::TunedPpd),
                Some("power-profiles-daemon.service") => Some(Service::Ppd),
                _ => None,
            };
        }
        if endpoint.is_some() {
            let owner = owner.unwrap_or_else(|| {
                if states[Service::TunedPpd as usize] == State::Active {
                    Service::TunedPpd
                } else {
                    Service::Ppd
                }
            });
            states[owner as usize] = State::Active;
        }
        Self { states, endpoint }
    }

    fn inspect() -> Self {
        let systemd = Command::new("systemctl")
            .args(["--system", "is-active"])
            .args(SERVICES.iter().map(|(_, unit, _)| unit))
            .output()
            .ok()
            .map(|output| output.stdout)
            .unwrap_or_default();
        let bus = Command::new("busctl")
            .args([
                "--system",
                "--no-pager",
                "--no-legend",
                "--timeout=3s",
                "list",
                "--acquired",
            ])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| output.stdout)
            .unwrap_or_default();
        Self::from_output(
            &String::from_utf8_lossy(&systemd),
            &String::from_utf8_lossy(&bus),
        )
    }

    fn rows(&self) -> impl Iterator<Item = (&'static str, State)> + '_ {
        SERVICES
            .iter()
            .map(|(service, _, label)| (*label, self.states[*service as usize]))
    }

    fn route(
        &self,
        name: &str,
        set: impl FnOnce(Endpoint, &str) -> Result<(), String>,
    ) -> Result<bool, String> {
        if self.endpoint.is_none()
            && self.states[Service::Ppd as usize] != State::Active
            && self.states[Service::TunedPpd as usize] != State::Active
        {
            return Ok(false);
        }
        let hint = "Use the desktop power settings to see available daemon modes.";
        let policy = match name {
            "balanced" | "performance" | "power-saver" => name,
            "low-power" => "power-saver",
            _ => return Err(format!(
                "The power-profile daemon owns profile changes. It has no exact policy for the firmware preset '{name}'. {hint}"
            )),
        };
        let endpoint = self.endpoint.ok_or_else(|| {
            format!("The power-profile daemon owns profile changes, but its D-Bus interface is unavailable. {hint}")
        })?;
        set(endpoint, policy).map_err(|err| {
            format!("The power-profile daemon owns profile changes and could not set '{name}': {err}. {hint}")
        })?;
        Ok(true)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Drivers {
    hp_wmi: bool,
    hp_bioscfg: bool,
    platform_profile: bool,
    hp_bios_attributes: bool,
}

impl Drivers {
    fn inspect(sys: &Path) -> Self {
        Self {
            hp_wmi: sys.join("module/hp_wmi").is_dir(),
            hp_bioscfg: sys.join("module/hp_bioscfg").is_dir(),
            platform_profile: sys.join("firmware/acpi/platform_profile").is_file()
                || super::profile::class_nodes(sys).next().is_some(),
            hp_bios_attributes: sys
                .join("class/firmware-attributes/hp-bioscfg/attributes")
                .is_dir(),
        }
    }

    fn rows(&self) -> [(&'static str, &'static str); 4] {
        fn present(found: bool) -> &'static str {
            if found {
                "present"
            } else {
                "not found"
            }
        }
        [
            ("hp_wmi module", present(self.hp_wmi)),
            ("hp_bioscfg module", present(self.hp_bioscfg)),
            ("Platform profile interface", present(self.platform_profile)),
            (
                "HP BIOS attributes interface",
                present(self.hp_bios_attributes),
            ),
        ]
    }
}

pub struct Diagnostics {
    services: Services,
    drivers: Drivers,
}

impl Diagnostics {
    pub fn rows(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        self.services
            .rows()
            .map(|(name, state)| (name, state.label()))
            .chain(self.drivers.rows())
    }

    pub fn active_services(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.services
            .rows()
            .filter_map(|(name, state)| (state == State::Active).then_some(name))
    }
}

pub fn inspect() -> Diagnostics {
    Diagnostics {
        services: Services::inspect(),
        drivers: Drivers::inspect(Path::new("/sys")),
    }
}

pub(super) fn set_with_power_profiles(name: &str, interactive: bool) -> Result<bool, String> {
    Services::inspect().route(name, |endpoint, name| endpoint.set(name, interactive))
}

#[cfg(test)]
mod tests {
    use super::{systemd_states, Diagnostics, Drivers, Endpoint, Services, State};
    use crate::linux::test_support::TempTree;

    const INACTIVE: &str = "inactive\ninactive\ninactive\ninactive\ninactive\ninactive\n";
    const PPD_BOTH: &str = concat!(
        "net.hadess.PowerProfiles 42 power-profiles- root :1.2 power-profiles-daemon.service - -\n",
        "org.freedesktop.UPower.PowerProfiles 42 power-profiles- root :1.2 power-profiles-daemon.service - -\n",
    );
    const TUNED_PPD: &str =
        "org.freedesktop.UPower.PowerProfiles 42 tuned-ppd root :1.2 tuned-ppd.service - -\n";

    #[test]
    fn parses_systemd_statuses_in_unit_order() {
        assert_eq!(
            systemd_states("active\nreloading\nfailed\ninactive\nactivating\nunknown\n"),
            [
                State::Active,
                State::Active,
                State::Inactive,
                State::Inactive,
                State::Inactive,
                State::Unknown
            ]
        );
        assert_eq!(systemd_states(""), [State::Unknown; 6]);
    }

    #[test]
    fn deduplicates_systemd_and_dbus_aliases_and_prefers_current_api() {
        let sys = TempTree::new();
        let diagnostics = Diagnostics {
            services: Services::from_output(
                "active\ninactive\ninactive\ninactive\nactive\ninactive",
                &format!(
                    "{PPD_BOTH}org.freedesktop.UPower 55 upowerd root :1.3 upower.service - -"
                ),
            ),
            drivers: Drivers::inspect(sys.path()),
        };
        assert_eq!(
            diagnostics.active_services().collect::<Vec<_>>(),
            ["Power Profiles daemon", "auto-cpufreq", "UPower"]
        );
        assert_eq!(diagnostics.services.endpoint, Some(Endpoint::Current));
    }

    #[test]
    fn recognizes_tuned_owners_without_systemd() {
        let services = Services::from_output(
            "",
            &format!("com.redhat.tuned 55 tuned root :1.3 tuned.service - -\n{TUNED_PPD}"),
        );
        assert_eq!(
            services
                .rows()
                .filter(|(_, state)| *state == State::Active)
                .collect::<Vec<_>>(),
            [("TuneD", State::Active), ("TuneD PPD", State::Active)]
        );
        assert!(services
            .route("performance", |endpoint, name| {
                assert_eq!(endpoint, Endpoint::Current);
                assert_eq!(name, "performance");
                Ok(())
            })
            .unwrap());
    }

    #[test]
    fn rejects_unmapped_profiles_and_daemon_failures() {
        let services = Services::from_output(INACTIVE, PPD_BOTH);
        for name in ["quiet", "cool", "unknown"] {
            let err = services
                .route(name, |_, _| panic!("must not map distinct presets"))
                .unwrap_err();
            assert!(err.contains("no exact policy"));
            assert!(err.contains(name));
        }
        assert!(services
            .route("performance", |_, _| Err("Access denied".to_owned()))
            .unwrap_err()
            .contains("Access denied"));
        let no_api = Services::from_output("active\n", "");
        assert!(no_api
            .route("balanced", |_, _| panic!("no D-Bus endpoint"))
            .unwrap_err()
            .contains("D-Bus interface is unavailable"));
    }

    #[test]
    fn routes_low_power_to_ppd_and_tuned_ppd_without_mapping_quiet() {
        for dbus in [PPD_BOTH, TUNED_PPD] {
            let services = Services::from_output(INACTIVE, dbus);
            for name in ["low-power", "power-saver"] {
                assert!(services
                    .route(name, |endpoint, policy| {
                        assert_eq!(endpoint, Endpoint::Current);
                        assert_eq!(policy, "power-saver");
                        Ok(())
                    })
                    .unwrap());
            }
            assert!(services
                .route("quiet", |_, _| panic!("must not change the daemon policy"))
                .unwrap_err()
                .contains("no exact policy"));
        }
    }

    #[test]
    fn routes_through_legacy_dbus_or_allows_direct_write_without_a_daemon() {
        let legacy = Services::from_output(INACTIVE, PPD_BOTH.lines().next().unwrap());
        assert!(legacy
            .route("balanced", |endpoint, _| {
                assert_eq!(endpoint, Endpoint::Legacy);
                Ok(())
            })
            .unwrap());
        let none = Services::from_output(INACTIVE, "");
        assert!(!none.route("quiet", |_, _| panic!("no daemon")).unwrap());
    }

    #[test]
    fn detects_modules_and_interfaces_independently() {
        let sys = TempTree::new();
        let absent = Drivers::inspect(sys.path());
        assert!(absent
            .rows()
            .iter()
            .all(|(_, status)| *status == "not found"));
        sys.write("module/hp_wmi/initstate", "live");
        sys.write(
            "class/platform-profile/platform-profile-1/profile",
            "balanced",
        );
        sys.write(
            "class/platform-profile/platform-profile-1/choices",
            "balanced",
        );
        let drivers = Drivers::inspect(sys.path());
        assert!(drivers.hp_wmi && drivers.platform_profile);
        assert!(!drivers.hp_bioscfg && !drivers.hp_bios_attributes);
        sys.write(
            "class/firmware-attributes/hp-bioscfg/attributes/Fan Always On/current_value",
            "Enable",
        );
        sys.write("module/hp_bioscfg/initstate", "live");
        let drivers = Drivers::inspect(sys.path());
        assert!(drivers.hp_bioscfg && drivers.hp_bios_attributes);
    }
}
