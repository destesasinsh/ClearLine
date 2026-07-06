# ClearLine self-contained installer

This directory contains build and verification scripts for the native Rust ClearLine installer. The generated installer is a single self-contained `ClearLineSetup.exe` and does not require users to install any external setup runtime.

The installer embeds:

- `dist/ClearLine.exe`
- `dist/models/deepfilternet/*` required by runtime
- `clearline-driver/artifacts/package/*`
- `target/release/clearline-installer-helper.exe`

At install time, `ClearLineSetup.exe` elevates with UAC when needed, extracts the embedded payload to `%ProgramFiles%\ClearLine`, registers uninstall information, creates a Start Menu entry, and calls the native helper for driver install/verification.

At uninstall time, the installed setup exe calls the helper to remove the driver, removes registry/shortcut entries, and deletes the install directory.

## Validate payload without building the installer

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1 -SkipCompile
```

## Build installer

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1
```

Output:

```text
artifacts\installer\ClearLineSetup.exe
```

When launched from a non-administrator command prompt, the setup exe triggers UAC and waits for the elevated install/uninstall process before returning its exit code. This keeps quiet-mode developer verification scripts tied to the real elevated result:

```powershell
.\artifacts\installer\ClearLineSetup.exe --quiet
```

The build script automatically verifies the generated artifact. You can also run artifact verification manually:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\verify-installer-artifact.ps1
```

The verifier prints file size, SHA256, version information, and Authenticode status. Unsigned development builds produce a warning but remain usable for local testing.

Install and uninstall logs are written to:

```text
%ProgramData%\ClearLine\logs\ClearLineSetup-*.log
```

The log records setup steps, registry commands, and helper stdout/stderr so driver install or device creation failures can be diagnosed after the GUI installer exits.

## Verify installed state

After running `ClearLineSetup.exe`, verify installed files, uninstall registry entry, Start Menu entry, helper verification, and the ClearLine virtual microphone device:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\verify-installed-clearline.ps1
```

To verify only files/registry while skipping the PnP device check:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\verify-installed-clearline.ps1 -SkipDevice
```

After uninstalling, verify cleanup:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\verify-uninstalled-clearline.ps1
```

## Notes

This installer requests administrator rights because it installs the ClearLine Virtual Microphone driver. The current development build still depends on the current driver signing state. Public distribution still needs production Authenticode signing for the installer/app and official Microsoft driver signing for the kernel driver package.
