use std::env;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};

#[cfg(windows)]
const HARDWARE_ID: &str = r"Root\ClearLineVirtualAudio";
#[cfg(windows)]
const INSTANCE_ID: &str = r"ROOT\CLEARLINEVIRTUALAUDIO\0000";
#[cfg(windows)]
const DEVICE_NAME: &str = "ClearLine Virtual Microphone";
const INF_NAME: &str = "ClearLineVirtualAudio.inf";

#[derive(Debug, Clone, PartialEq, Eq)]
enum CommandLine {
    InstallDriver { package: PathBuf },
    UninstallDriver,
    VerifyInstall { app: PathBuf, require_device: bool },
}

fn main() -> Result<()> {
    let command = parse_args(env::args().skip(1))?;
    match command {
        CommandLine::InstallDriver { package } => install_driver(&package),
        CommandLine::UninstallDriver => uninstall_driver(),
        CommandLine::VerifyInstall {
            app,
            require_device,
        } => verify_install(&app, require_device),
    }
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CommandLine> {
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        bail!(usage());
    };

    match command.as_str() {
        "install-driver" => {
            let mut package = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--package" => {
                        package = Some(PathBuf::from(expect_value(&mut args, "--package")?))
                    }
                    _ => bail!("unknown install-driver argument: {arg}\n{}", usage()),
                }
            }
            Ok(CommandLine::InstallDriver {
                package: package
                    .ok_or_else(|| anyhow!("install-driver requires --package\n{}", usage()))?,
            })
        }
        "uninstall-driver" => {
            if let Some(extra) = args.next() {
                bail!("unknown uninstall-driver argument: {extra}\n{}", usage());
            }
            Ok(CommandLine::UninstallDriver)
        }
        "verify-install" => {
            let mut app = None;
            let mut require_device = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--app" => app = Some(PathBuf::from(expect_value(&mut args, "--app")?)),
                    "--require-device" => require_device = true,
                    _ => bail!("unknown verify-install argument: {arg}\n{}", usage()),
                }
            }
            Ok(CommandLine::VerifyInstall {
                app: app.ok_or_else(|| anyhow!("verify-install requires --app\n{}", usage()))?,
                require_device,
            })
        }
        _ => bail!("unknown command: {command}\n{}", usage()),
    }
}

fn expect_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    args.next()
        .filter(|value| !value.starts_with("--"))
        .ok_or_else(|| anyhow!("{flag} requires a value"))
}

fn usage() -> &'static str {
    "usage:\n  clearline-installer-helper install-driver --package <driver-package-dir>\n  clearline-installer-helper uninstall-driver\n  clearline-installer-helper verify-install --app <install-dir> [--require-device]"
}

fn require_file(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    if !path.is_file() {
        bail!("required file missing: {}", path.display());
    }
    Ok(())
}

fn validate_driver_package(package: &Path) -> Result<PathBuf> {
    if !package.is_dir() {
        bail!("driver package directory missing: {}", package.display());
    }
    for name in [
        INF_NAME,
        "TabletAudioSample.sys",
        "KeywordDetectorContosoAdapter.dll",
        "clearline.cat",
    ] {
        require_file(package.join(name))?;
    }
    Ok(package.join(INF_NAME))
}

fn verify_payload(app: &Path) -> Result<()> {
    require_file(app.join("ClearLine.exe"))?;
    for name in ["enc.onnx", "erb_dec.onnx", "df_dec.onnx", "config.ini"] {
        require_file(app.join("models").join("deepfilternet").join(name))?;
    }
    validate_driver_package(&app.join("driver").join("package"))?;
    Ok(())
}

#[cfg(windows)]
fn install_driver(package: &Path) -> Result<()> {
    let inf = validate_driver_package(package)?
        .canonicalize()
        .map_err(|err| anyhow!("canonicalize {}: {err}", package.join(INF_NAME).display()))?;
    let inf_text = inf.to_string_lossy().into_owned();

    println!("Installing {DEVICE_NAME} from {}", inf.display());

    let _ = run_status(
        "pnputil",
        [
            "/remove-device",
            "/deviceid",
            HARDWARE_ID,
            "/subtree",
            "/force",
        ],
    );
    delete_existing_driver_packages()?;

    run_checked_allowing_exit_codes(
        "pnputil",
        ["/add-driver", inf_text.as_str(), "/install"],
        &[0, 259],
    )?;

    register_root_device(HARDWARE_ID, DEVICE_NAME)?;
    bind_driver(HARDWARE_ID, &inf)?;
    run_checked("pnputil", ["/scan-devices"])?;

    println!("Installed {DEVICE_NAME}.");
    Ok(())
}

#[cfg(not(windows))]
fn install_driver(package: &Path) -> Result<()> {
    validate_driver_package(package)?;
    bail!("install-driver is only supported on Windows")
}

#[cfg(windows)]
fn uninstall_driver() -> Result<()> {
    println!("Uninstalling {DEVICE_NAME}.");
    let _ = run_status("taskkill", ["/IM", "ClearLine.exe", "/F"]);
    let _ = run_status(
        "pnputil",
        [
            "/remove-device",
            "/deviceid",
            HARDWARE_ID,
            "/subtree",
            "/force",
        ],
    );
    delete_existing_driver_packages()?;
    println!("Uninstalled {DEVICE_NAME} driver package when present.");
    Ok(())
}

#[cfg(not(windows))]
fn uninstall_driver() -> Result<()> {
    bail!("uninstall-driver is only supported on Windows")
}

#[cfg(windows)]
fn verify_install(app: &Path, require_device: bool) -> Result<()> {
    verify_payload(app)?;
    if require_device {
        run_checked("pnputil", ["/enum-devices", "/instanceid", INSTANCE_ID])?;
    }
    println!("ClearLine installation verified: {}", app.display());
    Ok(())
}

#[cfg(not(windows))]
fn verify_install(app: &Path, require_device: bool) -> Result<()> {
    verify_payload(app)?;
    if require_device {
        bail!("device verification is only supported on Windows")
    }
    println!("ClearLine installation payload verified: {}", app.display());
    Ok(())
}

#[cfg(windows)]
fn delete_existing_driver_packages() -> Result<()> {
    let windir = env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let inf_dir = windir.join("INF");
    if !inf_dir.is_dir() {
        return Ok(());
    }

    for entry in
        std::fs::read_dir(&inf_dir).map_err(|err| anyhow!("read {}: {err}", inf_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !file_name.to_ascii_lowercase().starts_with("oem") || !file_name.ends_with(".inf") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.contains(HARDWARE_ID)
            || text.contains(DEVICE_NAME)
            || text.contains("ClearLineVirtualAudio")
        {
            let _ = run_status(
                "pnputil",
                ["/delete-driver", file_name, "/uninstall", "/force"],
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn run_checked<I, S>(program: &str, args: I) -> Result<()>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    run_checked_allowing_exit_codes(program, args, &[0])
}

#[cfg(windows)]
fn run_checked_allowing_exit_codes<I, S>(program: &str, args: I, allowed: &[i32]) -> Result<()>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|err| anyhow!("start {program}: {err}"))?;
    let code = output.status.code().unwrap_or(-1);
    if allowed.contains(&code) {
        print_process_output(program, &output);
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    bail!("{program} failed with exit code {code}\nstdout:\n{stdout}\nstderr:\n{stderr}")
}

#[cfg(windows)]
fn run_status<I, S>(program: &str, args: I) -> Result<i32>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|err| anyhow!("start {program}: {err}"))?;
    print_process_output(program, &output);
    Ok(output.status.code().unwrap_or(-1))
}

#[cfg(windows)]
fn print_process_output(program: &str, output: &std::process::Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stdout.trim().is_empty() {
        println!("[{program} stdout]\n{stdout}");
    }
    if !stderr.trim().is_empty() {
        eprintln!("[{program} stderr]\n{stderr}");
    }
}

#[cfg(windows)]
fn register_root_device(hardware_id: &str, description: &str) -> Result<()> {
    use std::mem::{size_of, zeroed};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiCallClassInstaller, SetupDiCreateDeviceInfoList, SetupDiCreateDeviceInfoW,
        SetupDiDestroyDeviceInfoList, SetupDiSetDeviceRegistryPropertyW, DICD_GENERATE_ID,
        DIF_REGISTERDEVICE, SPDRP_HARDWAREID, SP_DEVINFO_DATA,
    };
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_DEVINST_ALREADY_EXISTS};

    const MEDIA_CLASS_GUID: GUID = GUID {
        data1: 0x4d36e96c,
        data2: 0xe325,
        data3: 0x11ce,
        data4: [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18],
    };

    unsafe {
        let info_set = SetupDiCreateDeviceInfoList(&MEDIA_CLASS_GUID, std::ptr::null_mut());
        if info_set == -1isize {
            return Err(last_os_error("SetupDiCreateDeviceInfoList"));
        }

        let mut data: SP_DEVINFO_DATA = zeroed();
        data.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let device_name = to_wide(description);
        let created = SetupDiCreateDeviceInfoW(
            info_set,
            device_name.as_ptr(),
            &MEDIA_CLASS_GUID,
            device_name.as_ptr(),
            std::ptr::null_mut(),
            DICD_GENERATE_ID,
            &mut data,
        );
        if created == 0 && GetLastError() != ERROR_DEVINST_ALREADY_EXISTS {
            let err = last_os_error("SetupDiCreateDeviceInfoW");
            SetupDiDestroyDeviceInfoList(info_set);
            return Err(err);
        }

        let hardware_multi_sz = to_multi_sz([hardware_id]);
        let set_hw_id = SetupDiSetDeviceRegistryPropertyW(
            info_set,
            &mut data,
            SPDRP_HARDWAREID,
            hardware_multi_sz.as_ptr() as *const u8,
            (hardware_multi_sz.len() * 2) as u32,
        );
        if set_hw_id == 0 {
            let err = last_os_error("SetupDiSetDeviceRegistryPropertyW");
            SetupDiDestroyDeviceInfoList(info_set);
            return Err(err);
        }

        let registered = SetupDiCallClassInstaller(DIF_REGISTERDEVICE, info_set, &data);
        if registered == 0 && GetLastError() != ERROR_DEVINST_ALREADY_EXISTS {
            let err = last_os_error("SetupDiCallClassInstaller");
            SetupDiDestroyDeviceInfoList(info_set);
            return Err(err);
        }

        SetupDiDestroyDeviceInfoList(info_set);
    }
    Ok(())
}

#[cfg(windows)]
fn bind_driver(hardware_id: &str, inf: &Path) -> Result<()> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        UpdateDriverForPlugAndPlayDevicesW, INSTALLFLAG_FORCE, INSTALLFLAG_NONINTERACTIVE,
    };

    let hardware_id = to_wide(hardware_id);
    let inf = to_wide_path(inf);
    let mut reboot_required = 0;
    let result = unsafe {
        UpdateDriverForPlugAndPlayDevicesW(
            std::ptr::null_mut(),
            hardware_id.as_ptr(),
            inf.as_ptr(),
            INSTALLFLAG_FORCE | INSTALLFLAG_NONINTERACTIVE,
            &mut reboot_required,
        )
    };
    if result == 0 {
        return Err(last_os_error("UpdateDriverForPlugAndPlayDevicesW"));
    }
    if reboot_required != 0 {
        println!("Driver install requested a reboot.");
    }
    Ok(())
}

#[cfg(windows)]
fn last_os_error(function: &str) -> anyhow::Error {
    let err = std::io::Error::last_os_error();
    anyhow!("{function} failed: {err}")
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn to_wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn to_multi_sz<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let mut result = Vec::new();
    for value in values {
        result.extend(OsStr::new(value).encode_wide());
        result.push(0);
    }
    result.push(0);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(values: &[&str]) -> Result<CommandLine> {
        parse_args(values.iter().map(|value| value.to_string()))
    }

    #[test]
    fn parses_install_driver_package() {
        assert_eq!(
            parse(&[
                "install-driver",
                "--package",
                r"C:\ClearLine\driver\package"
            ])
            .unwrap(),
            CommandLine::InstallDriver {
                package: PathBuf::from(r"C:\ClearLine\driver\package"),
            }
        );
    }

    #[test]
    fn parses_uninstall_driver_without_arguments() {
        assert_eq!(
            parse(&["uninstall-driver"]).unwrap(),
            CommandLine::UninstallDriver
        );
    }

    #[test]
    fn parses_verify_install_with_required_device() {
        assert_eq!(
            parse(&[
                "verify-install",
                "--app",
                r"C:\Program Files\ClearLine",
                "--require-device"
            ])
            .unwrap(),
            CommandLine::VerifyInstall {
                app: PathBuf::from(r"C:\Program Files\ClearLine"),
                require_device: true,
            }
        );
    }

    #[test]
    fn rejects_missing_install_package() {
        let error = parse(&["install-driver"]).unwrap_err().to_string();
        assert!(error.contains("requires --package"));
    }
}
