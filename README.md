<p align="center"><img src="assets/horsepower.png" width="160" alt="HorsePower icon"></p>

# HorsePower

A small app written in Rust that replaces the myHP settings I use on an **HP Spectre x360 2-n-1 Laptop 16-aa0097nr**. On Windows it talks to the HP BIOS and to Windows directly, so the myHP window does not need to be open. A first Linux build is also published.

> **Warning:** HorsePower **writes BIOS settings**. The Windows app has only been tested on one laptop. The Linux build has been compiled and started in a virtual machine, and has not been run on a real HP PC. Other models may behave differently or not work at all. Use it at your own risk.

This is an unofficial personal project. It is not affiliated with, or endorsed by, HP Inc. or the Rust Foundation. HP, myHP and Spectre are trademarks of their owners.

## Compatibility check

The first time you open HorsePower, it checks which of these features work on this PC: HP thermal profiles, battery details and health, the two BIOS switches, Windows power mode and plans, speakers, microphone, DTS presets, noise reduction, Speaker Swap, screen brightness, HDR and touchpad edge swipes. The check only reads; it changes no settings, so it cannot prove that every change will work.

- If everything passes, HorsePower opens and does not check again for this version.
- If the HP thermal profiles or the Windows power mode fail, you see a warning with the errors and cannot go further. The check runs again the next time you open it.
- If only other features fail, the warning lists them and you can continue without them. HorsePower then does not check again for this version. If you close it instead, the check runs again next time.

After a version upgrade, HorsePower runs the check again: the saved result is tied to the version that passed (`CompatibleVersion`). It also runs again if the BIOS version changed. Settings also has "Check this PC again", which runs the check the next time the window opens.

Until you are past the check, the background process ends at once: no tray icon and no automatic profiles. With the lid closed, or the built-in speakers or microphone disabled, some features can be reported as missing. External monitors and HP's own apps are optional and not checked. The result is kept for your account under `HKLM\SOFTWARE\HorsePower\Options`, also after an uninstall. The command-line tool does not use this check.

HorsePower needs Windows 11.

## What it does

`horsepower.exe` is one window: a start page with the battery state and a tile for each of the nine pages below. A control is hidden when its value cannot be read on the PC.

| Page | Controls |
|---|---|
| Performance | The HP performance profiles the BIOS reports as supported (with the matching Windows power mode), the BIOS "Fan Always On" switch, the Windows power mode and the Windows power plan. A notice with a link to Windows settings shows while energy saver is on |
| Audio | Default speaker and microphone, volume, mute. Noise reduction for the microphone, with the mic mode (Conference or Personal) while it is on, where the Realtek audio service offers it. For outputs that DTS processes (on the test laptop, the Realtek ones): the sound preset (Music, Movie, Voice; with headphones also Strategy, RPG, Shooter) and a ten-band equalizer. Under "Advanced audio settings", Speaker Swap, on HP laptops whose Realtek speaker driver answers for it |
| Display | Internal panel brightness, HDR, touchpad edge swipes for brightness and volume (Elan and Synaptics drivers), and brightness and contrast on compatible external monitors |
| Battery | Battery health (full-charge capacity against design capacity), temperature, charge cycles, capacities, voltage, current, manufacturer, serial and CT number, the BIOS "Adaptive Battery Extender" switch and its status, and a button that opens HP's battery check in myHP |
| Profiles | Save the current settings under a name, apply or delete them, optionally set one to apply on battery and one when plugged in, and bind any of them to an app (one per exe) so it applies while that app has the focus. The sound preset and noise reduction are included. The battery extender and Speaker Swap are not, and neither is the equalizer, because DTS keeps one with each sound preset |
| Device | Model, product and serial number, BIOS version, system board, processor, Windows, memory, graphics and audio devices, and HP BIOS enumerated settings, read locally |
| Support | Diagnostics (HP audio check and operating system check, Windows memory test, HP performance tune-up, which deletes temporary files, HP Support Assistant, the Store page of HP Presence Video, HP's hardware diagnostics page), HP warranty and support pages, and privacy links. Web pages, Windows settings and Store apps open through Explorer, so they do not inherit administrator rights. HP's two test programs and the Windows memory test need those rights and are started directly. The tune-up also asks for them, but is opened through Explorer so that Windows prompts you first |
| HP software | Stops the HP apps and services that HorsePower replaces or does not need, and shows the memory they use. See [HP software](#hp-software) |
| Settings | Start with Windows, start minimized, close to tray, minimize to tray, and [updates](#updates) of HorsePower itself |

The window also shows battery level and power source, and re-reads the settings every few seconds. The two BIOS switches are slow to read, so those are only read when it starts, when one is changed here and when a profile applies. The sound preset and equalizer are also read only then, or when the output changes, so a change made to them in myHP meanwhile does not show until then. Opening HorsePower again brings the open window to the front.

Battery, plugged-in and app profiles switch by themselves. Those switches can write BIOS settings without a click. Leaving an app, or closing HorsePower, puts back the settings its profile overwrote, except ones you changed in HorsePower meanwhile. Windows keeps a separate power mode for battery and for plugged in, and each audio device keeps its own volume; those are put back where they came from. If a profile's speaker or microphone is not connected, its volume and mute are skipped.

With the installed app this also works while the window is closed: the same exe, run as `horsepower.exe --background`, starts when you sign in and shows only a tray icon. Click the icon to open the window; right-click it for Exit, which ends HorsePower until you open it or sign in again. The window is a separate process, so closing it to the tray frees its memory. While no saved profile is automatic it only re-reads the profile list every few seconds; otherwise it checks the focused app and power source every second. It switches only while no HorsePower window is open. Opening the window hands over to it: an app profile is put back, and applies again when you return to the app. Closing the window hands back. Without the install, close to tray starts the same tray icon, but nothing starts at sign-in.

- At sign-in, and whenever the window or tray process starts switching, HorsePower reads whether the PC is on battery or plugged in and applies that power source's profile if one is saved. Later plug and unplug events still switch as before.
- If a background profile switch fails, HorsePower keeps the error (`LastSwitchError`) and the window shows it the next time it opens. Dismiss clears that notice. A change that fails is not retried until the next switch.
- Another program that also changes the power plan when the charger is connected or removed can override the profile. Each plan keeps its own screen brightness, so the brightness changes with it.
- If it is ended while an app profile is applied (sign-out, shutdown, reinstall or uninstall), that profile's settings stay.

The Display tab can also dim background windows while HorsePower's window is open. Restore default sets, on Audio: speakers and microphone unmuted, speaker volume 50%, microphone volume 100%, noise reduction on in Conference mode, every equalizer flat and off, and the Music preset. On Display: brightness 70%, HDR off, touchpad edge swipes on, dimming off.

## HP software

This page lists myHP, HP Command Center, OMEN Gaming Hub, HP Support Assistant and the services HP App Helper, HP Diagnostics, HP Network, HP System Info and HP Insights Analytics, as far as the PC has them. Nothing is uninstalled. For each one:

- **Automatic**: starts by itself, as HP set it up.
- **Manual**: no longer starts by itself. For a service that is its start type. For an app, HorsePower turns off its background permission, its entry in Windows' startup apps and its scheduled tasks.
- **Off**: does not run at all. The service is disabled, or Windows marks the app as disabled, and it does not open until you change this back.

"Set all to manual" is the recommended choice. It leaves alone what was already off. "Close all now" only ends what is running. "Put back" restores what each item was before you changed it here; HorsePower remembers that under `HKLM\SOFTWARE\HorsePower\HpSoftware`. Use it before you uninstall HorsePower.

Only an administrator can start HP's services, so on Manual an HP app that is opened from the Start menu runs without them. "Open" on this page starts the services first. HorsePower finds no driver or BIOS updates; open HP Support Assistant now and then for those. The audio services of DTS and Realtek, the touchpad service and the drivers behind the HP BIOS interface are not in the list, because the PC and HorsePower use them. Reading the BIOS settings and changing the performance profile were tested with the four HP services stopped.

## Limits

- HP Thermal Control 1.11.62.0 and HorsePower use the same HP BIOS thermal profile command (76). HorsePower enumerates the profiles advertised by firmware and reads the selection back. The older HP CoolSense motion-sensor feature uses a separate command (44) and has no control here.
- External monitor brightness and contrast use Windows DDC/CI when the display advertises the control and returns a valid range. HP Display Center also provides model-specific options such as input switching, picture presets, KVM and camera settings. Those require separate hardware and protocol verification. The external monitor controls here have not been tested with a real monitor. [HP Display Center controls](https://support.hp.com/us-en/document/ish_5455732-5455779-16) · [Windows monitor configuration](https://learn.microsoft.com/en-us/windows/win32/monitor/monitor-configuration)
- The Device tab reads the settings enumerated by HP's Instrumented BIOS provider. Other HP models can expose different settings, including Battery Health Manager on supported business notebooks. HP CMSL documents broader firmware management and model-specific options. [HP Battery Health Manager](https://support.hp.com/ee-en/document/ish_4449597-3519507-16) · [HP Client Management Solutions](https://www.hp.com/us-en/solutions/client-management-solutions.html)
- Not covered from myHP: the 80% charge limit (the test laptop's BIOS does not offer it), per-application audio/display profiles as separate lists (a HorsePower profile can be bound to an app instead), pen button settings, a nickname for the device, and warranty dates inside the app (the Support tab links to HP's page).
- The only BIOS things it writes are the performance profile, "Fan Always On" and "Adaptive Battery Extender".
- The two BIOS switches are written with an empty setup password, so they will fail if a BIOS setup password is set.
- Changing profile does not update myHP's saved records, so myHP can show an older selection.
- Clock speeds, power limits and fan behavior have not been measured.
- The sound presets and equalizer were tested on the laptop's speakers, not with headphones.

## Linux

HorsePower on Linux talks to the kernel and the desktop, not to myHP. It uses ACPI `platform_profile` for HP thermal profiles, `hp-bioscfg` only when that firmware interface actually lists Fan Always On or Adaptive Battery Extender, sysfs for battery and backlight, and PipeWire or PulseAudio for volume. Windows HP software tools, myHP, DTS, Realtek RPC, and the Windows debloater are not included. If a path is missing, that control stays hidden or reports unavailable. Writes are read back; a failed readback is an error. If a sysfs write needs permission, HorsePower asks once through `pkexec`. Packaged installs use the helper `/usr/lib/horsepower/horsepower-write`, which only writes the HP profile, BIOS, and backlight paths. The window itself does not run as root.

This Linux build is early. It was built and started in a QEMU virtual machine. It has not been run on a native HP laptop, so HP profile and BIOS writes are unproven on real hardware. The VM has no HP firmware, so those controls correctly stay unavailable there.

Use **Saved profiles** in the Linux window to capture selected current settings, apply them, or delete them. Profiles are stored in `$XDG_CONFIG_HOME/horsepower/profiles.conf` (default: `~/.config/horsepower/profiles.conf`). Set at most one profile for each power source, then run `horsepower --background` in your desktop session to apply those profiles when plugging in or unplugging. The watcher does not apply anything at startup, prompt for elevation, or change BIOS switches. Settings that require authorization must be applied from the window.

The window needs X11 libraries and `pkexec`. On CachyOS / Arch that is `libx11`, `libxkbcommon-x11`, and `polkit`. The window and `hp-control probe` report Linux power services and HP driver interfaces. If a Power Profiles daemon (including TuneD PPD) is active, HorsePower requests the corresponding D-Bus policy (`power-saver` for `low-power`, not `quiet`). It reports success only if the firmware returns the exact preset requested, and it does not fall back to a sysfs write. `cachy-check.sh`, in the repo and in the tarball, prints the HP firmware paths and changes no settings. The deb, rpm and pacman packages do not install that script.

Release files:

- `horsepower-linux-amd64.tar.gz`: `horsepower`, `hp-control`, icon, desktop file, helper and Cachy check script
- `horsepower_amd64.deb`: Debian, Ubuntu and other apt systems
- `horsepower-linux.x86_64.rpm`: Fedora, openSUSE and other rpm systems
- `horsepower-linux.pkg.tar.zst`: CachyOS, Arch and other pacman systems

```bash
# CachyOS / Arch
sudo pacman -U ./horsepower-linux.pkg.tar.zst

# Debian / Ubuntu
sudo apt-get install -y ./horsepower_amd64.deb

# Fedora
sudo dnf install -y ./horsepower-linux.x86_64.rpm

# Tarball
tar -xzf horsepower-linux-amd64.tar.gz
sudo install -m 755 horsepower-linux-amd64/horsepower horsepower-linux-amd64/hp-control /usr/local/bin/
sudo install -d /usr/lib/horsepower /usr/share/polkit-1/actions
sudo install -m 755 horsepower-linux-amd64/horsepower-write /usr/lib/horsepower/horsepower-write
sudo install -m 644 horsepower-linux-amd64/org.horsepower.write.policy /usr/share/polkit-1/actions/org.horsepower.write.policy
./horsepower-linux-amd64/cachy-check.sh
```

From source on CachyOS / Arch:

```bash
sudo pacman -S --needed libx11 libxkbcommon-x11 polkit
cargo build --release
./target/release/hp-control probe
./target/release/horsepower
```

## Build

You need Windows 11 and Rust with the MSVC toolchain. In an ordinary (not administrator) PowerShell, build and print the hash of the app:

```powershell
cargo build --release
(Get-FileHash .\target\release\horsepower.exe -Algorithm SHA256).Hash
```

This builds `horsepower.exe` (the app) and `hp-control.exe` (the command-line tool) in `target\release`.

Rust puts the paths of the source files, and with them your user name, into the exe. The published exe is built without them:

```powershell
cargo build --release --config "target.x86_64-pc-windows-msvc.rustflags=['-C','target-feature=+crt-static','-C','control-flow-guard','--remap-path-prefix=$HOME=~']"
```

## Install

Download `HorsePowerSetup.exe` from the [releases page](https://github.com/cedarRed123/horsepower/releases) and run it. Windows will ask for administrator once. The setup is not signed, so Windows can warn about it. Early builds are published as pre-releases, which GitHub's Latest link skips.

The installer copies the app to `C:\Program Files\HorsePower`, registers two scheduled tasks that run with highest privileges (`HorsePower` opens the window; `HorsePower Background` runs at your sign-in and is also started right away, but does nothing until the [compatibility check](#compatibility-check) is done), and adds a Start menu shortcut that starts the first. Uninstall from Windows Settings, Apps.

Rebuilding does not update the installed copy; run the install again. That administrator step is the only prompt: there is deliberately no task that updates the app from the build folder.

Once installed, open HorsePower from its Start menu entry and nothing in normal use asks for administrator, except the HP performance tune-up on the Support tab. A taskbar pin made from the running window starts the same task, so it does not ask either. Starting `horsepower.exe` itself does.

### Updates

When the window opens, HorsePower asks GitHub whether there is a newer release. If there is, the start page shows an "Update available" button and a badge on Settings. "What's new" opens a centered popup with the release notes. "Update now" opens a HorsePower Setup window with the app icon, a progress bar and the current step: download, hash check, replace, restart. The bar follows the real download size. Nothing is installed without that click, and "Check for updates" turns the question off. Settings also has an update channel: **Stable** offers full GitHub releases, and **Pre / nightly** also offers alpha, beta, and other pre-releases. If this copy itself is a GitHub pre-release and you have not picked a channel, HorsePower switches to Pre / nightly. GitHub sees your IP address and the name "HorsePower", as with any visit; nothing else is sent.

The download comes from this repository's releases over HTTPS, must be a newer version and must have the SHA-256 that GitHub lists for it. That protects against a damaged or swapped file, not against someone who can publish releases in this repository: as with a manual download, you trust that account. The exe is not signed.

Only the copy in Program Files replaces itself; if you run HorsePower without installing it, the button opens the download page. An update replaces the installed exe. A change to the scheduled tasks or shortcut needs a new `HorsePowerSetup.exe` install; the release notes will say so. Versions before 0.1.2 cannot update themselves.

### Security trade-off

Administrator is needed once to install. After that the app opens **with administrator rights and without a UAC prompt**, any program running as you can start the tasks, and an administrator HorsePower process runs whenever you are signed in. You give up that prompt for convenience. If you do not want this, skip the install and run `horsepower.exe` directly, which asks for administrator each time.

What limits the risk:

- The installed exe is under Program Files. The arguments the app acts on are `--background` and `--tray`, which both show just the tray icon, and `--restore`, which puts back HP software changes before uninstall. Only the window uses the network, for [updates](#updates). DLLs load only from System32 and the app's own folder.
- Saved profiles, options and what the HP software page changed are under `HKLM\SOFTWARE\HorsePower`, in keys for your account that ordinary programs cannot write, so they cannot create or edit a profile for the app to apply. They can still cause a saved battery, plugged-in or app profile to apply, for example by running a program with the bound exe name. Each line is still validated and unknown ones are dropped. Other accounts on the PC can read the profiles.
- The tray icon accepts only two messages from ordinary programs: a click, and the news that the taskbar restarted. A program could use the first to open the window or its menu, as it can by starting the task.
- The HP software page ends programs only by the folder HP installed them in under Program Files, or by the process Windows reports for a service, not by name.
- Both programs first reset `SystemRoot`, `ProgramFiles` and the other Windows folder variables from what Windows reports, because your own environment settings could otherwise redirect where an elevated process loads COM components from.
- HP's test programs and the memory test run with administrator rights when you click them, with no prompt. Each is started only if the file really is under Program Files (x86) or System32, with no arguments, in its own folder, and with an environment built from scratch, so your `PATH` entries and variables such as a .NET profiler do not reach it.

**Not defended against:** an account that is already compromised when you build or install. A program running as you can change the source, the installer, the built exe or the printed hash before you use it.

## Uninstall

Use Windows Settings, Apps, HorsePower, Uninstall. That stops the app, puts back HP software changes HorsePower remembers, and removes both tasks, the shortcut and the installed files. Saved profiles and options stay in the registry under `HKLM\SOFTWARE\HorsePower`. The last HP thermal profile stays as it was; uninstall does not change BIOS settings.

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

## License

The code is under the [MIT License](LICENSE): use, change and share it as you like, as long as you keep the copyright notice. It comes without any warranty.

The license does not cover the icon, and gives no right to use the names or logos of HP or the Rust Foundation. The licenses of the Rust packages inside the published exe are in `THIRD-PARTY-LICENSES.txt` with each release. The laptop picture on the start page is AI-generated and does not show an HP product.
