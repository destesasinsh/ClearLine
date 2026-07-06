# ClearLine GUI Installer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans and superpowers:test-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a first complete GUI installer path that packages ClearLine.exe, DeepFilterNet models, the ClearLine virtual microphone driver package, shortcuts, install verification, and uninstall hooks into an Inno Setup installer.

**Updated architecture:** Use Inno Setup as the GUI installer frontend. Do not call PowerShell wrapper scripts during formal setup/uninstall. Build and package a native Rust helper, `clearline-installer-helper.exe`, then have Inno Setup call that helper for driver install, install verification, and uninstall cleanup. The helper uses Windows driver install APIs plus `pnputil` where appropriate.

**Tech Stack:** Inno Setup `.iss`, Rust helper executable, Windows SetupAPI/NewDev, `pnputil`, existing ClearLine Rust release output, existing ClearLine driver package.

---

### Task 1: Native-helper installer layout regression test

**Files:**
- Create/modify: `tests/test-installer-layout.ps1`

- [x] **Step 1: Write the failing test**

The test asserts that installer files exist and that `ClearLine.iss` packages/calls `clearline-installer-helper.exe`, contains `install-driver --package`, `verify-install --app`, and `uninstall-driver`, and does not contain `powershell.exe` or install/uninstall/verify wrapper script names.

- [x] **Step 2: Run test to verify it fails**

Run:

```bash
/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/test-installer-layout.ps1
```

Observed RED failure: missing `clearline-installer-helper/Cargo.toml`.

### Task 2: Native Rust installer helper

**Files:**
- Modify: `Cargo.toml`
- Create: `clearline-installer-helper/Cargo.toml`
- Create: `clearline-installer-helper/src/main.rs`

- [x] **Step 1: Add workspace crate**

Add `clearline-installer-helper` to the workspace.

- [x] **Step 2: Implement CLI contract**

Commands:

```text
clearline-installer-helper install-driver --package <driver-package-dir>
clearline-installer-helper verify-install --app <install-dir> [--require-device]
clearline-installer-helper uninstall-driver
```

- [x] **Step 3: Implement Windows behavior**

On Windows:

1. Validate driver package files.
2. Remove stale ClearLine root device if present.
3. Delete stale ClearLine OEM driver package copies when present.
4. Add/install the INF via `pnputil`.
5. Create the root-enumerated media device with SetupAPI.
6. Bind the INF with `UpdateDriverForPlugAndPlayDevicesW`.
7. Verify installed app/model/driver payload and optionally device presence.

On non-Windows, the helper compiles and validates payloads where possible, but driver operations return a clear Windows-only error.

- [x] **Step 4: Add helper unit tests**

Unit tests cover the CLI parser for install, verify, uninstall, and missing required arguments.

### Task 3: Inno Setup script and build script

**Files:**
- Create/modify: `clearline-installer/ClearLine.iss`
- Create/modify: `clearline-installer/scripts/build-installer.ps1`
- Remove from formal installer path: `clearline-installer/scripts/install-driver.ps1`, `uninstall-driver.ps1`, `verify-install.ps1`

- [x] **Step 1: Implement `ClearLine.iss`**

The script must:

```ini
[Setup]
PrivilegesRequired=admin
DefaultDirName={autopf}\ClearLine
OutputDir=..\artifacts\installer
OutputBaseFilename=ClearLineSetup

[Files]
Source: "..\dist\ClearLine.exe"; DestDir: "{app}"
Source: "..\dist\models\deepfilternet\*"; DestDir: "{app}\models\deepfilternet"; Flags: recursesubdirs
Source: "..\clearline-driver\artifacts\package\*"; DestDir: "{app}\driver\package"; Flags: recursesubdirs
Source: "..\target\release\clearline-installer-helper.exe"; DestDir: "{app}\installer"
```

It also creates Start Menu/Desktop shortcuts, runs helper install + verify during setup, runs helper uninstall during uninstall, and offers postinstall launch of `ClearLine.exe`.

- [x] **Step 2: Implement build script**

`build-installer.ps1` must:

1. Resolve repo root.
2. Build `clearline-installer-helper` in release mode.
3. Validate `dist\ClearLine.exe`.
4. Validate required DeepFilterNet files.
5. Validate `clearline-driver\artifacts\package` files.
6. Validate `target\release\clearline-installer-helper.exe`.
7. Create `artifacts\installer`.
8. With `-SkipCompile`, print that payload validation passed and exit 0.
9. Without `-SkipCompile`, find `ISCC.exe` from `$env:INNO_SETUP_ISCC` or standard install locations, then compile `ClearLine.iss`.

- [x] **Step 3: Verify layout test passes**

Run:

```bash
/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/test-installer-layout.ps1
```

Expected: exits 0.

### Task 4: Full verification and commit

**Files:**
- Modify: `README.md`
- Modify: `clearline-installer/README.md`
- Modify: this plan file

- [ ] **Step 1: Update documentation**

Document payload validation, full installer build command, native helper behavior, and signing limitations.

- [ ] **Step 2: Run verification**

Run:

```bash
/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/test-installer-layout.ps1
/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -ExecutionPolicy Bypass -File clearline-installer/scripts/build-installer.ps1 -SkipCompile
cargo fmt --all -- --check
cargo test -p clearline-installer-helper
cargo test -p clearline-app
cargo check
```

If Inno Setup is installed, also run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1
```

- [ ] **Step 3: Commit**

```bash
git add Cargo.toml clearline-installer clearline-installer-helper tests/test-installer-layout.ps1 README.md docs/superpowers/plans/2026-07-07-gui-installer.md
git commit -m "installer: add native GUI setup helper"
```

### Task 5: Installer artifact verification

**Files:**
- Create: `clearline-installer/scripts/verify-installer-artifact.ps1`
- Modify: `clearline-installer/scripts/build-installer.ps1`
- Modify: `tests/test-installer-layout.ps1`
- Modify: `README.md`
- Modify: `clearline-installer/README.md`

- [x] **Step 1: Add failing layout assertion**

Require the verifier script to exist and contain markers for `ClearLineSetup.exe`, `Get-FileHash`, `Get-AuthenticodeSignature`, `Length`, and `SHA256`.

- [x] **Step 2: Implement artifact verifier**

`verify-installer-artifact.ps1` validates that the generated installer exists, has a plausible size, and prints SHA256, version metadata, and Authenticode status. Unsigned development installers warn but do not fail only because they are unsigned.

- [x] **Step 3: Call artifact verifier after full Inno build**

`build-installer.ps1` validates the verifier script during payload checks and runs it after `ClearLineSetup.exe` is produced.

- [ ] **Step 4: Verify against a real generated installer**

After Inno Setup is installed, run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\verify-installer-artifact.ps1
```
