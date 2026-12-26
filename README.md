<p align="center"><img src="assets/horsepower.png" width="160" alt="HorsePower icon"></p>

# HorsePower

A small Windows app written in Rust that replaces the myHP settings I use on an **HP Spectre x360 16-aa0xxx**. It talks to the HP BIOS and to Windows directly, so the myHP window does not need to be open.

> **Warning:** HorsePower runs as administrator and **writes BIOS settings**. It has only been tested on one laptop. Other models may behave differently or not work at all. Use it at your own risk.

This is an unofficial personal project. It is not affiliated with, or endorsed by, HP Inc. or the Rust Foundation. HP, myHP and Spectre are trademarks of their owners.

## What it does

`horsepower.exe` is one window with seven tabs. A control is hidden when its value cannot be read on the PC.

| Tab | Controls |
|---|---|
| Performance | The HP performance profiles the BIOS reports as supported (with the matching Windows power mode), the BIOS "Fan Always On" switch, the Windows power mode and the Windows power plan |
| Audio | Default speaker and microphone, volume, mute |
| Display | Internal panel brightness, HDR, touchpad edge swipes for brightness and volume (Elan and Synaptics drivers) |
| Battery | Battery health (full-charge capacity against design capacity) and the BIOS "Adaptive Battery Extender" switch |
| Profiles | Save the current settings under a name, apply or delete them, optionally set one to apply on battery and one when plugged in, and bind any of them to an app (one per exe) so it applies while that app has the focus. The battery extender is not included |
| Device | Model, product and serial number, BIOS version, system board, processor, Windows, memory, graphics and audio devices, read locally |
| Support | Diagnostics (HP audio check and operating system check, Windows memory test, HP Support Assistant, HP's hardware diagnostics page), HP warranty and support pages, and privacy links. Pages and tools open through Explorer, so they do not inherit administrator rights |

The window also shows battery level and power source, and re-reads the settings every few seconds.

Battery, plugged-in and app profiles switch by themselves only while HorsePower is open or minimised. Those switches can write BIOS settings without a click. Leaving an app, or closing HorsePower, puts back the settings its profile overwrote, except ones you changed in HorsePower meanwhile.

The Display tab can also dim background windows while HorsePower is running. Restore default sets, on Audio: speakers and microphone unmuted, speaker volume 50%, microphone volume 100%. On Display: brightness 70%, HDR off, touchpad edge swipes on, dimming off.

## Limits

- Not covered from myHP: the 80% charge limit (the test laptop's BIOS does not offer it), mic noise reduction, mic mode, speaker swap and per-application audio/display profiles as separate lists (a HorsePower profile can be bound to an app instead).
- The only BIOS things it writes are the performance profile, "Fan Always On" and "Adaptive Battery Extender".
- The two BIOS switches are written with an empty setup password, so they will fail if a BIOS setup password is set.
- Changing profile does not update myHP's saved records, so myHP can show an older selection.
- Clock speeds, power limits and fan behavior have not been measured.

## Build

You need Windows and Rust with the MSVC toolchain.

```powershell
cargo build --release
```

This builds `horsepower.exe` (the app) and `hp-control.exe` (the command-line tool) in `target\release`.

## Install

In an **administrator** PowerShell, signed in as the account that will use the app, from the project folder:

```powershell
.\install.ps1 -Hash (Get-FileHash .\target\release\horsepower.exe).Hash
```

The script copies the app to `C:\Program Files\HorsePower`, registers a `HorsePower` scheduled task that runs with highest privileges, and adds a Start menu shortcut that starts that task. The result is written to `install.txt`; check it, because failures are reported there. If PowerShell blocks the script, your execution policy does not allow local scripts.

Rebuilding does not update the installed copy; run the install again.

### Security trade-off

Administrator is needed once to install. After that the app opens **with administrator rights and without a UAC prompt**, and any program running as you can start the task. You give up that prompt for convenience. If you do not want this, skip the install and run `horsepower.exe` directly, which asks for administrator each time.

What limits the risk: the installed exe is under Program Files; the app takes no arguments and has no networking code; saved profiles are user-writable, so each line is validated and unknown ones are dropped (another program running as you can still edit a profile's known settings, which apply when you click it or, for battery, plugged-in and app profiles, on a power or focus change); DLLs load only from System32 and the app's own folder.

## Uninstall

In an administrator PowerShell:

```powershell
.\install.ps1 -Uninstall
```

This removes the task, the shortcut and the installed exe. Saved profiles stay in the registry under `HKCU\Software\HorsePower`.

## Command line

```powershell
.\target\release\hp-control.exe status
.\target\release\hp-control.exe list
.\target\release\hp-control.exe set Performance
```

`status`, `list` and `set` need an administrator terminal. `set` accepts only profiles the BIOS reports as supported, writes the BIOS profile, sets the matching Windows power mode for the current power source (AC or battery), and reads the BIOS back. `open` opens myHP's Performance Control page, and `cached-status` shows what myHP last saved.

## How the profiles work

WMI class `root\wmi:hpqBIntM`, input signature `SECU`.

| Operation | Command | Type | Data |
|---|---|---|---|
| Supported profiles | 1 | 0x0D | 128 bytes out; byte 6 is the flag mask |
| Current profile | 1 | 0x4C | 4 bytes out; byte 0 is the profile |
| Set profile | 2 | 0x4C | `[profile, 0, 0, 0]` in |

| Mode ID | Profile |
|---|---|
| 0 | Performance |
| 1 | Balanced |
| 2 | Cool |
| 3 | Quiet |
| 4 | Power Saver |
| 5 | Smart sense |
| 6 | Quiet Enhanced |

Performance uses the Windows "Best performance" mode, Power Saver uses "Best power efficiency", and all others use "Balanced". The protocol was worked out by looking at how the installed myHP package behaves; no HP code or binaries are included here.

## Live test

`verify.ps1` records the current profile, switches to another, reads it back after 10 seconds, restores the original and writes `verify.txt`. Run it from an administrator terminal. It changes BIOS settings. It passed on the test laptop on battery (Power Saver, Performance, Power Saver).

## Icon credits

The "hp" circle paths are from Wikimedia Commons "HP logo 2012.svg" (public domain, HP trademark). The gear is from the Rust logo by the Rust Foundation ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), Rust trademark), recoloured and with the "R" removed. HorsePower is not affiliated with or endorsed by HP or the Rust Foundation.
