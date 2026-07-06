#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use anyhow::{anyhow, bail, Result};

#[cfg_attr(not(windows), allow(dead_code))]
mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload_manifest.rs"));
}

const APP_NAME: &str = "ClearLine";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const SETUP_EXE_NAME: &str = "ClearLineSetup.exe";
const HELPER_RELATIVE_PATH: &str = "installer/clearline-installer-helper.exe";
const DEVICE_NAME: &str = "ClearLine Virtual Microphone";
const UNINSTALL_KEY: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\ClearLine";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
struct SetupLog {
    path: PathBuf,
    file: File,
}

#[cfg(windows)]
impl SetupLog {
    fn create() -> Result<Self> {
        let path = setup_log_path()?;
        let parent = path
            .parent()
            .ok_or_else(|| anyhow!("invalid setup log path: {}", path.display()))?;
        fs::create_dir_all(parent)?;
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let mut log = Self { path, file };
        log.line(format!("{APP_NAME} setup log started"));
        Ok(log)
    }

    fn line(&mut self, message: impl AsRef<str>) {
        let _ = writeln!(self.file, "{}", message.as_ref());
        let _ = self.file.flush();
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SetupCommand {
    Install {
        target_dir: Option<PathBuf>,
        quiet: bool,
    },
    Uninstall {
        target_dir: Option<PathBuf>,
        quiet: bool,
    },
    CleanupInstallDir {
        target_dir: PathBuf,
        quiet: bool,
    },
    Help,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("ClearLine setup failed: {error:#}");
        #[cfg(windows)]
        show_message(
            "ClearLine 安装器",
            &format!("ClearLine 安装器失败：\n{error:#}"),
        );
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let command = parse_args(env::args().skip(1))?;
    match command {
        SetupCommand::Install { target_dir, quiet } => install(target_dir, quiet),
        SetupCommand::Uninstall { target_dir, quiet } => uninstall(target_dir, quiet),
        SetupCommand::CleanupInstallDir { target_dir, quiet } => {
            cleanup_install_dir(target_dir, quiet)
        }
        SetupCommand::Help => {
            println!("{}", usage());
            Ok(())
        }
    }
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<SetupCommand> {
    let mut mode = "install";
    let mut target_dir = None;
    let mut cleanup_dir = None;
    let mut quiet = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--install" => mode = "install",
            "--uninstall" => mode = "uninstall",
            "--cleanup-install-dir" => {
                mode = "cleanup";
                cleanup_dir = Some(PathBuf::from(expect_value(
                    &mut args,
                    "--cleanup-install-dir",
                )?));
            }
            "--target" => target_dir = Some(PathBuf::from(expect_value(&mut args, "--target")?)),
            "--quiet" => quiet = true,
            "--help" | "-h" | "/?" => return Ok(SetupCommand::Help),
            unknown => bail!("unknown argument: {unknown}\n{}", usage()),
        }
    }

    match mode {
        "install" => Ok(SetupCommand::Install { target_dir, quiet }),
        "uninstall" => Ok(SetupCommand::Uninstall { target_dir, quiet }),
        "cleanup" => Ok(SetupCommand::CleanupInstallDir {
            target_dir: cleanup_dir
                .ok_or_else(|| anyhow!("--cleanup-install-dir requires a directory"))?,
            quiet,
        }),
        _ => unreachable!(),
    }
}

fn expect_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    args.next()
        .filter(|value| !value.starts_with("--"))
        .ok_or_else(|| anyhow!("{flag} requires a value"))
}

fn usage() -> &'static str {
    "usage:\n  ClearLineSetup.exe [--install] [--target <dir>] [--quiet]\n  ClearLineSetup.exe --uninstall [--target <dir>] [--quiet]"
}

#[cfg(not(windows))]
fn install(_target_dir: Option<PathBuf>, _quiet: bool) -> Result<()> {
    bail!("ClearLineSetup.exe is only supported on Windows")
}

#[cfg(not(windows))]
fn uninstall(_target_dir: Option<PathBuf>, _quiet: bool) -> Result<()> {
    bail!("ClearLineSetup.exe is only supported on Windows")
}

#[cfg(not(windows))]
fn cleanup_install_dir(_target_dir: PathBuf, _quiet: bool) -> Result<()> {
    bail!("ClearLineSetup.exe is only supported on Windows")
}

#[cfg(windows)]
fn install(target_dir: Option<PathBuf>, quiet: bool) -> Result<()> {
    ensure_elevated(&["--install"], target_dir.as_deref(), quiet)?;
    let mut log = SetupLog::create()?;
    let result = install_with_log(target_dir, quiet, &mut log);
    if let Err(error) = result {
        log.line(format!("ERROR: {error:#}"));
        return Err(anyhow!("{error:#}\n日志文件: {}", log.path().display()));
    }
    Ok(())
}

#[cfg(windows)]
fn install_with_log(target_dir: Option<PathBuf>, quiet: bool, log: &mut SetupLog) -> Result<()> {
    ensure_payload_available()?;

    let target_dir = target_dir.unwrap_or_else(default_install_dir);
    log.line(format!("Installing {APP_NAME} to {}", target_dir.display()));
    fs::create_dir_all(&target_dir)?;
    log.line("Writing embedded payload files");
    write_payload(&target_dir)?;
    log.line("Copying setup executable for uninstall");
    copy_self_for_uninstall(&target_dir)?;
    log.line("Creating Start Menu entries");
    create_start_menu_entries(&target_dir)?;
    log.line("Writing uninstall registry entries");
    write_uninstall_registry(&target_dir, log)?;
    log.line("Installing ClearLine virtual microphone driver");
    run_helper_logged(
        &target_dir,
        &["install-driver", "--package", "driver/package"],
        log,
    )?;
    log.line("Verifying installed ClearLine payload and virtual microphone");
    run_helper_logged(
        &target_dir,
        &["verify-install", "--app", ".", "--require-device"],
        log,
    )?;

    log.line(format!("Installed {APP_NAME} with {DEVICE_NAME}."));
    if !quiet {
        show_message(
            "ClearLine 安装完成",
            &format!(
                "ClearLine 已安装完成。请在语音软件中选择 ClearLine Virtual Microphone。\n\n日志文件：{}",
                log.path().display()
            ),
        );
    }
    Ok(())
}

#[cfg(windows)]
fn uninstall(target_dir: Option<PathBuf>, quiet: bool) -> Result<()> {
    ensure_elevated(&["--uninstall"], target_dir.as_deref(), quiet)?;
    let mut log = SetupLog::create()?;
    let result = uninstall_with_log(target_dir, quiet, &mut log);
    if let Err(error) = result {
        log.line(format!("ERROR: {error:#}"));
        return Err(anyhow!("{error:#}\n日志文件: {}", log.path().display()));
    }
    Ok(())
}

#[cfg(windows)]
fn uninstall_with_log(target_dir: Option<PathBuf>, quiet: bool, log: &mut SetupLog) -> Result<()> {
    let target_dir = target_dir.unwrap_or_else(default_install_dir);
    log.line(format!(
        "Uninstalling {APP_NAME} from {}",
        target_dir.display()
    ));

    let _ = run_helper_logged(&target_dir, &["uninstall-driver"], log);
    let _ = remove_start_menu_entries();
    let _ = delete_uninstall_registry(log);
    schedule_or_remove_install_dir(&target_dir, log)?;

    log.line(format!("Uninstalled {APP_NAME}."));
    if !quiet {
        show_message(
            "ClearLine 卸载完成",
            &format!(
                "ClearLine 已卸载。若安装目录仍短暂存在，系统会在卸载进程退出后自动清理。\n\n日志文件：{}",
                log.path().display()
            ),
        );
    }
    Ok(())
}

#[cfg(windows)]
fn ensure_elevated(base_args: &[&str], target_dir: Option<&Path>, quiet: bool) -> Result<()> {
    ensure_elevated_args(elevation_args(base_args, target_dir, quiet))
}

#[cfg(windows)]
fn ensure_elevated_args(args: Vec<String>) -> Result<()> {
    if is_user_admin() {
        return Ok(());
    }

    let current_exe = env::current_exe()?;
    let exit_code = elevate_with_runas(&current_exe, &args)?;
    std::process::exit(exit_code as i32);
}

#[cfg(windows)]
fn elevation_args(base_args: &[&str], target_dir: Option<&Path>, quiet: bool) -> Vec<String> {
    let mut args = base_args
        .iter()
        .map(|arg| (*arg).to_string())
        .collect::<Vec<_>>();
    if let Some(target_dir) = target_dir {
        args.push("--target".to_string());
        args.push(target_dir.display().to_string());
    }
    if quiet {
        args.push("--quiet".to_string());
    }
    args
}

#[cfg(windows)]
fn ensure_payload_available() -> Result<()> {
    if payload::PAYLOAD_FILE_COUNT == 0 {
        bail!("ClearLineSetup.exe does not contain embedded payload files")
    }
    println!(
        "Embedded payload: {} files, {} bytes",
        payload::PAYLOAD_FILE_COUNT,
        payload::PAYLOAD_TOTAL_BYTES
    );
    Ok(())
}

#[cfg(windows)]
fn write_payload(target_dir: &Path) -> Result<()> {
    for file in payload::PAYLOAD_FILES {
        let destination = join_payload_path(target_dir, file.relative_path)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&destination, file.bytes)
            .map_err(|err| anyhow!("write {}: {err}", destination.display()))?;
    }
    Ok(())
}

#[cfg(windows)]
fn join_payload_path(root: &Path, relative_path: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for component in relative_path.split('/') {
        if component.is_empty() || component == "." || component == ".." || component.contains('\\')
        {
            bail!("invalid embedded payload path: {relative_path}");
        }
        path.push(component);
    }
    Ok(path)
}

#[cfg(windows)]
fn copy_self_for_uninstall(target_dir: &Path) -> Result<()> {
    let setup_dir = target_dir.join("installer");
    fs::create_dir_all(&setup_dir)?;
    fs::copy(env::current_exe()?, setup_dir.join(SETUP_EXE_NAME))?;
    Ok(())
}

#[cfg(windows)]
fn run_helper_logged(target_dir: &Path, args: &[&str], log: &mut SetupLog) -> Result<()> {
    let helper = target_dir.join(HELPER_RELATIVE_PATH.replace('/', "\\"));
    if !helper.is_file() {
        bail!("installer helper missing: {}", helper.display());
    }

    let mut command = Command::new(&helper);
    command.current_dir(target_dir);
    let mut expanded_args = Vec::new();
    for arg in args {
        let expanded = match *arg {
            "driver/package" => target_dir
                .join("driver")
                .join("package")
                .display()
                .to_string(),
            "." => target_dir.display().to_string(),
            other => other.to_string(),
        };
        command.arg(&expanded);
        expanded_args.push(expanded);
    }
    log.line(format!(
        "Running helper: {} {}",
        helper.display(),
        expanded_args.join(" ")
    ));
    command.creation_flags(CREATE_NO_WINDOW);
    let output = command.output()?;
    log.line(format!("helper exit status: {}", output.status));
    if !output.stdout.is_empty() {
        log.line("helper stdout:");
        log.line(String::from_utf8_lossy(&output.stdout));
    }
    if !output.stderr.is_empty() {
        log.line("helper stderr:");
        log.line(String::from_utf8_lossy(&output.stderr));
    }
    if !output.status.success() {
        bail!("{} failed with status {}", helper.display(), output.status);
    }
    Ok(())
}

#[cfg(windows)]
fn write_uninstall_registry(target_dir: &Path, log: &mut SetupLog) -> Result<()> {
    let uninstall_exe = target_dir.join("installer").join(SETUP_EXE_NAME);
    let uninstall_string = format!("\"{}\" --uninstall", uninstall_exe.display());
    let quiet_uninstall_string = format!("\"{}\" --uninstall --quiet", uninstall_exe.display());
    let estimated_size_kb = (payload::PAYLOAD_TOTAL_BYTES / 1024).max(1).to_string();

    reg_add("DisplayName", "REG_SZ", APP_NAME, log)?;
    reg_add("DisplayVersion", "REG_SZ", VERSION, log)?;
    reg_add("Publisher", "REG_SZ", "ClearLine", log)?;
    reg_add(
        "InstallLocation",
        "REG_SZ",
        &target_dir.display().to_string(),
        log,
    )?;
    reg_add(
        "DisplayIcon",
        "REG_SZ",
        &target_dir.join("ClearLine.exe").display().to_string(),
        log,
    )?;
    reg_add("UninstallString", "REG_SZ", &uninstall_string, log)?;
    reg_add(
        "QuietUninstallString",
        "REG_SZ",
        &quiet_uninstall_string,
        log,
    )?;
    reg_add("EstimatedSize", "REG_DWORD", &estimated_size_kb, log)?;
    reg_add("NoModify", "REG_DWORD", "1", log)?;
    reg_add("NoRepair", "REG_DWORD", "1", log)?;
    Ok(())
}

#[cfg(windows)]
fn reg_add(name: &str, value_type: &str, value: &str, log: &mut SetupLog) -> Result<()> {
    run_checked(
        "reg.exe",
        &[
            "add",
            UNINSTALL_KEY,
            "/v",
            name,
            "/t",
            value_type,
            "/d",
            value,
            "/f",
        ],
        log,
    )
}

#[cfg(windows)]
fn delete_uninstall_registry(log: &mut SetupLog) -> Result<()> {
    run_checked("reg.exe", &["delete", UNINSTALL_KEY, "/f"], log)
}

#[cfg(windows)]
fn create_start_menu_entries(target_dir: &Path) -> Result<()> {
    let start_menu_dir =
        PathBuf::from(env::var_os("ProgramData").ok_or_else(|| anyhow!("ProgramData is not set"))?)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("ClearLine");
    fs::create_dir_all(&start_menu_dir)?;
    let app = target_dir.join("ClearLine.exe");
    let icon = app.display();
    let url = format!(
        "[InternetShortcut]\r\nURL=file:///{}\r\nIconFile={}\r\nIconIndex=0\r\n",
        app.display()
            .to_string()
            .replace('\\', "/")
            .replace(' ', "%20"),
        icon
    );
    fs::write(start_menu_dir.join("ClearLine.url"), url)?;
    Ok(())
}

#[cfg(windows)]
fn remove_start_menu_entries() -> Result<()> {
    let start_menu_dir =
        PathBuf::from(env::var_os("ProgramData").ok_or_else(|| anyhow!("ProgramData is not set"))?)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("ClearLine");
    if start_menu_dir.exists() {
        fs::remove_dir_all(start_menu_dir)?;
    }
    Ok(())
}

#[cfg(windows)]
fn schedule_or_remove_install_dir(target_dir: &Path, log: &mut SetupLog) -> Result<()> {
    let current_exe = env::current_exe().unwrap_or_default();
    let running_from_target = current_exe.starts_with(target_dir);
    if running_from_target {
        spawn_cleanup_copy(target_dir, log)?;
        return Ok(());
    }

    remove_install_dir_now(target_dir, log)
}

#[cfg(windows)]
fn spawn_cleanup_copy(target_dir: &Path, log: &mut SetupLog) -> Result<()> {
    let cleanup_exe = cleanup_copy_path()?;
    if let Some(parent) = cleanup_exe.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(env::current_exe()?, &cleanup_exe)?;
    log.line(format!("Copied cleanup setup to {}", cleanup_exe.display()));

    let mut cleanup = Command::new(&cleanup_exe);
    cleanup.current_dir(env::temp_dir());
    cleanup.arg("--cleanup-install-dir");
    cleanup.arg(target_dir);
    cleanup.arg("--quiet");
    cleanup.creation_flags(CREATE_NO_WINDOW);
    cleanup.spawn()?;
    log.line(format!(
        "Spawned cleanup setup from {}",
        cleanup_exe.display()
    ));
    Ok(())
}

#[cfg(windows)]
fn cleanup_copy_path() -> Result<PathBuf> {
    let program_data =
        env::var_os("ProgramData").ok_or_else(|| anyhow!("ProgramData is not set"))?;
    Ok(PathBuf::from(program_data)
        .join("ClearLine")
        .join("cleanup")
        .join("ClearLineSetup-cleanup.exe"))
}

#[cfg(windows)]
fn cleanup_install_dir(target_dir: PathBuf, quiet: bool) -> Result<()> {
    let mut elevation_args = vec![
        "--cleanup-install-dir".to_string(),
        target_dir.display().to_string(),
    ];
    if quiet {
        elevation_args.push("--quiet".to_string());
    }
    ensure_elevated_args(elevation_args)?;
    let mut log = SetupLog::create()?;
    let result = cleanup_install_dir_with_retry(&target_dir, &mut log);
    if let Err(error) = result {
        log.line(format!("ERROR: {error:#}"));
        return Err(anyhow!("{error:#}\n日志文件: {}", log.path().display()));
    }
    schedule_cleanup_self_delete(&mut log)?;
    Ok(())
}

#[cfg(windows)]
fn cleanup_install_dir_with_retry(target_dir: &Path, log: &mut SetupLog) -> Result<()> {
    const CLEANUP_ATTEMPTS: usize = 30;
    log.line(format!(
        "Cleaning install directory with retry: {}",
        target_dir.display()
    ));
    for attempt in 1..=CLEANUP_ATTEMPTS {
        log.line(format!("Cleanup attempt {attempt}/{CLEANUP_ATTEMPTS}"));
        if !target_dir.exists() {
            log.line("Install directory is already absent");
            return Ok(());
        }
        match fs::remove_dir_all(target_dir) {
            Ok(()) => {
                log.line("Install directory removed");
                return Ok(());
            }
            Err(error) => {
                log.line(format!(
                    "Install directory removal failed on attempt {attempt}: {error}"
                ));
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    bail!(
        "failed to remove install directory after {CLEANUP_ATTEMPTS} attempts: {}",
        target_dir.display()
    )
}

#[cfg(windows)]
fn schedule_cleanup_self_delete(log: &mut SetupLog) -> Result<()> {
    let current_exe = env::current_exe()?;
    let command = format!(
        "ping -n 2 127.0.0.1 >nul & del /f /q \"{}\"",
        current_exe.display()
    );
    log.line(format!("cleanup self-delete command: {command}"));
    let mut cleanup = Command::new("cmd.exe");
    cleanup.current_dir(env::temp_dir());
    cleanup.args(["/C", &command]);
    cleanup.creation_flags(CREATE_NO_WINDOW);
    cleanup.spawn()?;
    Ok(())
}

#[cfg(windows)]
fn remove_install_dir_now(target_dir: &Path, log: &mut SetupLog) -> Result<()> {
    if target_dir.exists() {
        log.line(format!(
            "Removing install directory now: {}",
            target_dir.display()
        ));
        fs::remove_dir_all(target_dir)?;
    }
    log.line(format!(
        "Install directory removed or already absent: {}",
        target_dir.display()
    ));
    Ok(())
}

#[cfg(windows)]
fn run_checked(program: &str, args: &[&str], log: &mut SetupLog) -> Result<()> {
    log.line(format!("Running command: {program} {}", args.join(" ")));
    let mut command = Command::new(program);
    command.args(args);
    command.creation_flags(CREATE_NO_WINDOW);
    let output = command.output()?;
    log.line(format!("command exit status: {}", output.status));
    if !output.stdout.is_empty() {
        log.line("command stdout:");
        log.line(String::from_utf8_lossy(&output.stdout));
    }
    if !output.stderr.is_empty() {
        log.line("command stderr:");
        log.line(String::from_utf8_lossy(&output.stderr));
    }
    if output.status.success() {
        return Ok(());
    }
    bail!(
        "{program} failed with status {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[cfg(windows)]
fn default_install_dir() -> PathBuf {
    PathBuf::from(env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into()))
        .join("ClearLine")
}

#[cfg(windows)]
fn setup_log_path() -> Result<PathBuf> {
    let program_data =
        env::var_os("ProgramData").ok_or_else(|| anyhow!("ProgramData is not set"))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| anyhow!("system time before unix epoch: {err}"))?
        .as_secs();
    Ok(PathBuf::from(program_data)
        .join("ClearLine")
        .join("logs")
        .join(format!("ClearLineSetup-{timestamp}.log")))
}

#[cfg(windows)]
fn is_user_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

#[cfg(windows)]
fn elevate_with_runas(exe: &Path, args: &[String]) -> Result<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, WAIT_FAILED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let operation = to_wide("runas");
    let file = to_wide_path(exe);
    let params = to_wide(&join_command_line(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: std::ptr::null_mut(),
        lpVerb: operation.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        lpDirectory: std::ptr::null(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };

    let launched = unsafe { ShellExecuteExW(&mut info) };
    if launched == 0 {
        bail!("ShellExecuteExW runas failed with Win32 error {}", unsafe {
            GetLastError()
        });
    }

    if info.hProcess.is_null() {
        return Ok(0);
    }

    let wait_result = unsafe { WaitForSingleObject(info.hProcess, INFINITE) };
    if wait_result == WAIT_FAILED {
        let error = unsafe { GetLastError() };
        unsafe {
            CloseHandle(info.hProcess);
        }
        bail!("WaitForSingleObject failed with Win32 error {error}");
    }
    if wait_result != WAIT_OBJECT_0 {
        unsafe {
            CloseHandle(info.hProcess);
        }
        bail!("unexpected wait result from elevated setup process: {wait_result}");
    }

    let mut exit_code = 0;
    let got_exit_code = unsafe { GetExitCodeProcess(info.hProcess, &mut exit_code) };
    unsafe {
        CloseHandle(info.hProcess);
    }
    if got_exit_code == 0 {
        bail!("GetExitCodeProcess failed with Win32 error {}", unsafe {
            GetLastError()
        });
    }
    Ok(exit_code)
}

#[cfg(windows)]
fn join_command_line(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn quote_arg(arg: &str) -> String {
    if !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    format!("\"{}\"", arg.replace('"', "\\\""))
}

#[cfg(windows)]
fn show_message(title: &str, message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
    let title = to_wide(title);
    let message = to_wide(message);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(values: &[&str]) -> Result<SetupCommand> {
        parse_args(values.iter().map(|value| value.to_string()))
    }

    #[test]
    fn defaults_to_install() {
        assert_eq!(
            parse(&[]).unwrap(),
            SetupCommand::Install {
                target_dir: None,
                quiet: false
            }
        );
    }

    #[test]
    fn parses_uninstall_quiet_with_target() {
        assert_eq!(
            parse(&["--uninstall", "--quiet", "--target", r"C:\ClearLine"]).unwrap(),
            SetupCommand::Uninstall {
                target_dir: Some(PathBuf::from(r"C:\ClearLine")),
                quiet: true
            }
        );
    }

    #[cfg(windows)]
    #[test]
    fn elevation_args_preserve_target_and_quiet_mode() {
        assert_eq!(
            elevation_args(
                &["--install"],
                Some(Path::new(r"C:\Program Files\ClearLine")),
                true
            ),
            vec![
                "--install".to_string(),
                "--target".to_string(),
                r"C:\Program Files\ClearLine".to_string(),
                "--quiet".to_string()
            ]
        );
    }

    #[test]
    fn parses_cleanup_install_dir_quiet() {
        assert_eq!(
            parse(&[
                "--cleanup-install-dir",
                r"C:\Program Files\ClearLine",
                "--quiet"
            ])
            .unwrap(),
            SetupCommand::CleanupInstallDir {
                target_dir: PathBuf::from(r"C:\Program Files\ClearLine"),
                quiet: true
            }
        );
    }
}
