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
| Battery | Battery health (full-charge capacity against design capacity), the BIOS "Adaptive Battery Extender" switch, and a button that opens HP's battery check in myHP |
| Profiles | Save the current settings under a name, apply or delete them, optionally set one to apply on battery and one when plugged in, and bind any of them to an app (one per exe) so it applies while that app has the focus. The battery extender is not included |
| Device | Model, product and serial number, BIOS version, system board, processor, Windows, memory, graphics and audio devices, read locally |
| Support | Diagnostics (HP audio check and operating system check, Windows memory test, HP performance tune-up, which deletes temporary files, HP Support Assistant, HP's hardware diagnostics page), HP warranty and support pages, and privacy links. Web pages, Windows settings and Store apps open through Explorer, so they do not inherit administrator rights. HP's two test programs and the Windows memory test need those rights and are started directly. The tune-up also asks for them, but is opened through Explorer so that Windows prompts you first |

The window also shows battery level and power source, and re-reads the settings every few seconds. The two BIOS switches are slow to read, so those are only read when it starts, when one is changed here and when a profile applies.

Battery, plugged-in and app profiles switch by themselves. Those switches can write BIOS settings without a click. Leaving an app, or closing HorsePower, puts back the settings its profile overwrote, except ones you changed in HorsePower meanwhile.

With the installed app this also works while the window is closed: the same exe, run as `horsepower.exe --background`, starts when you sign in and has no window. While no saved profile is automatic it only re-reads the profile list every few seconds; otherwise it checks the focused app and power source every second. It switches only while no HorsePower window is open. Opening the window hands over to it: an app profile is put back, and applies again when you return to the app. Closing the window hands back. Without the install, switching needs HorsePower open or minimised.

- Like the window, it reacts to changes of power source: signing in does not by itself apply the battery or plugged-in profile.
- It shows no errors. A change that fails is not retried until the next switch.
- If it is ended while an app profile is applied (sign-out, shutdown, reinstall or uninstall), that profile's settings stay.

The Display tab can also dim background windows while HorsePower is running. Restore default sets, on Audio: speakers and microphone unmuted, speaker volume 50%, microphone volume 100%. On Display: brightness 70%, HDR off, touchpad edge swipes on, dimming off.

## Limits

- Not covered from myHP: the 80% charge limit (the test laptop's BIOS does not offer it), mic noise reduction, mic mode, speaker swap and per-application audio/display profiles as separate lists (a HorsePower profile can be bound to an app instead).
- The only BIOS things it writes are the performance profile, "Fan Always On" and "Adaptive Battery Extender".
- The two BIOS switches are written with an empty setup password, so they will fail if a BIOS setup password is set.
- Changing profile does not update myHP's saved records, so myHP can show an older selection.
- Clock speeds, power limits and fan behavior have not been measured.

## Build

You need Windows and Rust with the MSVC toolchain. In an ordinary (not administrator) PowerShell, build and print the hash of the app:

```powershell
cargo build --release
(Get-FileHash .\target\release\horsepower.exe -Algorithm SHA256).Hash
```

This builds `horsepower.exe` (the app) and `hp-control.exe` (the command-line tool) in `target\release`.

## Install

In an **administrator** PowerShell, signed in as the account that will use the app, from the project folder, pass in the hash printed after the build:

```powershell
powershell -NoProfile -File .\install.ps1 -Hash <hash from the build step>
```

Do not compute the hash in the administrator window: that would only compare the file with itself. The script runs in Windows PowerShell, not PowerShell 7.

The script copies the app to `C:\Program Files\HorsePower`, registers two scheduled tasks that run with highest privileges (`HorsePower` opens the window; `HorsePower Background` runs at your sign-in and is also started right away), and adds a Start menu shortcut that starts the first. The result, including any error, is printed to the console; no log file is written. If PowerShell blocks the script, your execution policy does not allow local scripts.

Rebuilding does not update the installed copy; run the install again. That administrator step is the only prompt: there is deliberately no task that updates the app from the build folder.

Once installed, open HorsePower from its Start menu entry and nothing in normal use asks for administrator, except the HP performance tune-up on the Support tab. Starting `horsepower.exe` itself does ask, and so does a taskbar pin made from the running window, because it points at the exe.

### Security trade-off

Administrator is needed once to install. After that the app opens **with administrator rights and without a UAC prompt**, any program running as you can start the tasks, and an administrator HorsePower process runs whenever you are signed in. You give up that prompt for convenience. If you do not want this, skip the install and run `horsepower.exe` directly, which asks for administrator each time.

What limits the risk:

- The installed exe is under Program Files. The only argument the app acts on is `--background`, and it has no networking code. DLLs load only from System32 and the app's own folder.
- Saved profiles are under `HKLM\SOFTWARE\HorsePower\Profiles\<your SID>`, which ordinary programs cannot write, so they cannot create or edit a profile for the app to apply. They can still cause a saved battery, plugged-in or app profile to apply, for example by running a program with the bound exe name. Each line is still validated and unknown ones are dropped. Other accounts on the PC can read the profiles.
- Both programs first reset `SystemRoot`, `ProgramFiles` and the other Windows folder variables from what Windows reports, because your own environment settings could otherwise redirect where an elevated process loads COM components from.
- HP's test programs and the memory test run with administrator rights when you click them, with no prompt. Each is started only if the file really is under Program Files (x86) or System32, with no arguments, in its own folder, and with an environment built from scratch, so your `PATH` entries and variables such as a .NET profiler do not reach it.

**Not defended against:** an account that is already compromised when you build or install. A program running as you can change the source, the install script, the built exe or the printed hash before you use it.

## Uninstall

In an administrator PowerShell:

```powershell
powershell -NoProfile -File .\install.ps1 -Uninstall
```

This stops the app and removes both tasks, the shortcut and the installed exe. Saved profiles stay in the registry under `HKLM\SOFTWARE\HorsePower`.

Earlier builds saved profiles under `HKCU\Software\HorsePower`, where any of your programs could write them. Those are ignored, not imported: save them again in the Profiles tab.

## Command line

`hp-control.exe` runs from `target\release`, which any of your programs can write to. Running it, or `verify.ps1`, as administrator therefore gives administrator rights to whatever file is there at that moment. Do it only right after building it yourself, or not at all.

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

`verify.ps1` records the current profile, switches to another, reads it back after 10 seconds, restores the original and prints the results. Run it from an administrator terminal with `powershell -NoProfile -File .\verify.ps1` (see the warning under Command line). It changes BIOS settings. It passed on the test laptop on battery (Power Saver, Performance, Power Saver).

## Icon credits

The "hp" circle paths are from Wikimedia Commons "HP logo 2012.svg" (public domain, HP trademark). The gear is from the Rust logo by the Rust Foundation ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), Rust trademark), recoloured and with the "R" removed. HorsePower is not affiliated with or endorsed by HP or the Rust Foundation.
