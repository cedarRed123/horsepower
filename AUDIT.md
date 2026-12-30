# HorsePower audit

Audit of the HorsePower tree on 2026-12-29, covering every source file, script, and the README. Ticket #30. No release was made.

Supported in practice: HP Spectre x360 2-n-1 Laptop 16-aa0097nr, Windows 11. Other models fail closed on missing HP WMI/BIOS features after the compatibility check. There is no OEM allowlist; support is feature detection.

## Method

Read every `.rs`, `.ps1`, `.toml`, and markdown file in the repo. Hardware writes were traced from UI/profile apply through BIOS, WMI, DTS, Realtek, DDC, power, services, and the registry. Unit tests were run. The live window was not reinstalled for this audit.

## Findings

### Critical

None found that would brick an incompatible PC by writing unknown EC/MSR/power-limit/GPU-clock registers. HorsePower does not touch those. BIOS writes are limited to the thermal profile (`bios.rs`) and two named switches (`wmi.rs`).

### High

1. **Sliders applied only on release.** `src/widgets.rs` (`settled`, previously used by `Rows::slider`) and equalizer bands in `src/bin/horsepower.rs` waited for drag stop. Brightness, volume, external-monitor brightness/contrast, and EQ did not live-preview. **Fixed:** throttled live writes (`preview` / `preview_every`).

2. **BIOS switch writes had no readback.** `src/wmi.rs` `BiosSwitch::write` trusted the WMI return code. **Fixed:** re-read Fan Always On / Adaptive Battery Extender and fail if the value did not stick.

3. **Uninstall left HP software changes in place.** `install.ps1 -Uninstall` removed the exe and tasks but did not run Put back. **Fixed:** uninstall runs `horsepower.exe --restore`, which calls `hp_software::restore_all`.

4. **Published remap build could drop hardening flags.** README told builders to replace `rustflags` with only `--remap-path-prefix`, which drops `crt-static` and Control Flow Guard from `.cargo/config.toml`. **Fixed:** README now keeps those flags.

5. **Startup power profiles did not apply at sign-in (#29).** `Switcher` snapshotted AC/battery and only reacted to later changes. **Already fixed in 0.1.4** (`src/bin/horsepower.rs` `Switcher::new` / `tick`). Included here for completeness.

### Medium

6. **Brightness and touchpad writes had no readback.** **Fixed:** `display::set_brightness` re-reads (allows ±1); `touchpad::set_gestures` re-reads.

7. **Unsigned update channel.** `src/update.rs` trusts HTTPS plus the GitHub asset SHA-256. A compromised GitHub account could publish an admin exe. Remaining risk; signing is recommended.

8. **Install trade-off.** Scheduled tasks run HorsePower elevated with no UAC. Any program running as the user can start those tasks. Documented in the README.

9. **`hp-control set` skips the GUI compatibility gate.** It still checks BIOS support flags and reads the profile back (`bios.rs` `apply`). Acceptable for an admin CLI.

10. **Compatible flag is sticky.** After one successful check, later hardware/firmware changes are not re-checked (`options::compatible`).

11. **Background profile errors are discarded.** `switch_profiles` passes `&mut Vec::new()`. Failures are silent in the tray.

12. **Crash or kill during an app profile** leaves that profile applied. Documented.

### Low

13. No CI, issue templates, or hardware-mocked integration tests.
14. Package is still named `hp-control`.
15. `Local\` mutex names can be squatted; that can stop switching, not cause it (`instance.rs`).
16. Realtek RPC runs as the user; comments already say not to trust it with secrets (`rpc.rs`).
17. DTS `read` selects the output as a side effect (`compatibility.rs` `any_dts`).
18. No dry-run mode for hardware writes.

## Hardware write guards

| Write | Guard | Readback |
|---|---|---|
| Thermal profile | Support flags, known mode | Yes (`bios.rs` `apply`) |
| Fan / battery extender | Named switches only; Enable/Disable | Yes, after this audit |
| Brightness | Clamp 0–100 | Yes, ±1, after this audit |
| HDR / gestures / audio / DTS / noise / speaker swap | Feature must read first; unknown values rejected in profile decode | Speaker swap, noise, DTS preset already; gestures now |
| Power plan / Windows power mode | Plan GUID from enumeration; overlay from known table | Power mode is read with status |
| HP services/apps | Allowlist of 9 names; remembers previous state | Put back uses remembered values |
| Registry profiles | HKLM, per-SID, decode drops unknown lines | N/A |

No EC, MSR, PL1/PL2, fan-curve, or GPU-clock writes exist.

Fail closed: window stays on the compatibility screen until essential checks pass (`compatibility.rs`, `Gate`). Background/tray do nothing until `Compatible=1` (`horsepower.rs` `background`). Unknown BIOS modes are refused.

## Correctness

- Profile decode rejects tampered lines (`settings.rs` tests).
- App names cannot be paths or `horsepower.exe`.
- Apply skips unchanged values; missing audio devices are skipped.
- Install hashes the Program Files copy, not the source file.
- Update swaps with rollback if the new name cannot be placed.
- Environment repair and `DEPENDENTLOADFLAG` reduce DLL hijack risk.
- `#29` startup apply is in 0.1.4.

## Performance / footprint

Measured on this PC, 2026-12-29:

| | Before (installed 0.1.3) | After (local 0.1.4 + audit fixes, not installed) |
|---|---|---|
| `horsepower.exe` | 9,772,544 bytes | 9,783,296 bytes |
| `hp-control.exe` | — | 360,448 bytes |
| Background process | working set ~1.4 MB, private ~3.1 MB, ~0 CPU over 2 s | not installed |

Idle tray cost is small. The window re-reads settings about every 3 s; the tray polls focus/power every 1 s when an automatic profile exists, else every 5 s. Live sliders add writes at most every 50 ms (EQ 120 ms) while dragging.

No dependency trim was done; eframe/egui dominate size.

## Security

Good: admin manifest, System32 DLL search, clean child environment, Program Files install, HKLM profile store, profile line validation, update hash check, HP tool path checks.

Remaining: unsigned binaries, task-based elevation, GitHub as trust root, user-writable build folder for `hp-control.exe`.

## Repo health

README is detailed and mostly accurate; this audit updated slider/startup/uninstall/build notes. MIT LICENSE present. CONTRIBUTING.md present. No CI. Releases exist through v0.1.4. Tests: 21 passed, 1 ignored (network).

## Fixes applied (not released)

- Live throttled sliders and EQ bands.
- Readback for BIOS switches, brightness, gestures.
- Uninstall restore of HP software changes.
- README build flags and `--restore`.
- Unit test for live-write throttling.

## Tests

```
cargo test
21 passed; 0 failed; 1 ignored
cargo build --bin horsepower
ok
cargo build --release
ok
```

Not run: live drag on the installed GUI (installed copy is still 0.1.3), reboot profile check from #29, incompatible-OEM hardware.

## Better ways (not all implemented)

- Authenticode-sign releases; pin the update public key, not only GitHub’s digest.
- Re-run the compatibility check after BIOS/driver updates, or store a hardware fingerprint with `Compatible`.
- Show tray/background apply errors in a log the user can open.
- Restore the previous thermal profile on uninstall, or document that BIOS state is left as-is.
- Hardware-mocked tests for `modes::supported` empty machines and failed readback.
- CI: `cargo test` on Windows.
- Consider a model allowlist only as extra warning; keep feature detection as the real gate.
- Dim overlay polls every 50 ms; a focus hook would wake less.
- Live EQ still talks to DTS often; coalesce to the last value on a worker.
- `hp-control` could live under Program Files if the CLI is meant to stay.

## Remaining risks

- Other HP models may expose the same WMI classes with different meanings; feature checks reduce but do not eliminate that.
- BIOS writes use an empty setup password and fail if a password is set.
- Uninstall still leaves profiles/options in HKLM and does not revert the thermal profile.
- This audit did not reinstall or reboot the laptop.
