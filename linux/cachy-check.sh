#!/bin/sh
# Read-only check for a native CachyOS / Arch HP laptop. Changes no settings.
set -eu
echo "kernel: $(uname -r)"
echo "vendor: $(cat /sys/class/dmi/id/sys_vendor 2>/dev/null || echo unknown)"
echo "product: $(cat /sys/class/dmi/id/product_name 2>/dev/null || echo unknown)"
echo "board: $(cat /sys/class/dmi/id/board_name 2>/dev/null || echo unknown)"
echo "platform_profile: $(cat /sys/firmware/acpi/platform_profile 2>/dev/null || echo missing)"
echo "platform_profile_choices: $(cat /sys/firmware/acpi/platform_profile_choices 2>/dev/null || echo missing)"
if [ -d /sys/class/platform-profile ]; then
  ls /sys/class/platform-profile
else
  echo "platform-profile class: missing"
fi
if [ -d /sys/class/firmware-attributes/hp-bioscfg/attributes ]; then
  ls /sys/class/firmware-attributes/hp-bioscfg/attributes
else
  echo "hp-bioscfg: missing"
fi
echo "backlight:"
ls /sys/class/backlight 2>/dev/null || echo missing
echo "power_supply:"
ls /sys/class/power_supply 2>/dev/null || echo missing
command -v powerprofilesctl >/dev/null && powerprofilesctl get || echo "powerprofilesctl: missing"
command -v systemctl >/dev/null && systemctl is-active power-profiles-daemon || echo "power-profiles-daemon: inactive or missing"
test -x /usr/lib/horsepower/horsepower-write && echo "horsepower-write: installed" || echo "horsepower-write: missing"
test -f /usr/share/polkit-1/actions/org.horsepower.write.policy && echo "polkit policy: installed" || echo "polkit policy: missing"
command -v hp-control >/dev/null && hp-control status || echo "hp-control: not installed"
command -v horsepower >/dev/null && echo "horsepower: installed" || echo "horsepower: not installed"
