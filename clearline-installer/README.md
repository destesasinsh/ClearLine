# ClearLine GUI Installer

This directory contains the first full GUI installer project for ClearLine.

The installer is built with Inno Setup and packages:

- `dist/ClearLine.exe`
- `dist/models/deepfilternet/*`
- `clearline-driver/artifacts/package/*`
- `target/release/clearline-installer-helper.exe`

`clearline-installer-helper.exe` is a native Rust helper. Setup calls it for:

- `install-driver --package <installed-driver-package>`
- `verify-install --app <install-dir> --require-device`
- `uninstall-driver`

The formal installer path does not invoke PowerShell wrapper scripts for driver install or uninstall. Existing driver `.ps1` scripts can remain useful for development diagnostics, but they are not part of this GUI installer payload.

## Validate payload without compiling the installer

This command builds the native helper in release mode and validates that app, model, and driver payload files exist. It does not require Inno Setup.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1 -SkipCompile
```

## Build installer

Install Inno Setup 6, then run. With winget:

```powershell
winget install --id JRSoftware.InnoSetup -e
```

If `ISCC.exe` is not in a standard location, set `INNO_SETUP_ISCC` or pass `-ISCCPath`:

```powershell
$env:INNO_SETUP_ISCC="C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1

# or
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1 -ISCCPath "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
```

Normal build command:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\build-installer.ps1
```

Output:

```text
artifacts\installer\ClearLineSetup.exe
```

The build script automatically verifies the generated artifact. You can also run artifact verification manually:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-installer\scripts\verify-installer-artifact.ps1
```

The verifier prints file size, SHA256, version information, and Authenticode status. Unsigned development builds produce a warning but remain usable for local testing.

## Notes

This installer requests administrator rights because it installs the ClearLine Virtual Microphone driver. The current development build still depends on the current driver signing state. Public distribution still needs production Authenticode signing for the installer/app and official Microsoft driver signing for the kernel driver package.
