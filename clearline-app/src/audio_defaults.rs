//! Windows 默认录音设备检查与设置（用户态 COM，不需要管理员权限）。
//!
//! 仅用于 ClearLine 启动时检查当前默认录音设备是否为 CABLE Output，
//! 如不是则强制设回。这是为了解决 Windows 重启后默认录音设备被
//! 自动切到物理麦克风的问题。

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use directories::BaseDirs;
use windows::core::{Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED, STGM_READ,
};

const CLSID_POLICY_CONFIG_CLIENT: GUID =
    GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

windows::core::imp::define_interface!(
    IPolicyConfig,
    IPolicyConfig_Vtbl,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
windows::core::imp::interface_hierarchy!(IPolicyConfig, windows::core::IUnknown);

#[repr(C)]
#[allow(non_snake_case)]
pub struct IPolicyConfig_Vtbl {
    pub base__: windows::core::IUnknown_Vtbl,
    pub GetMixFormat:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *mut *mut c_void) -> HRESULT,
    pub GetDeviceFormat:
        unsafe extern "system" fn(*mut c_void, PCWSTR, i32, *mut *mut c_void) -> HRESULT,
    pub ResetDeviceFormat: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    pub SetDeviceFormat:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *const c_void, *const c_void) -> HRESULT,
    pub GetProcessingPeriod:
        unsafe extern "system" fn(*mut c_void, PCWSTR, i32, *mut i64, *mut i64) -> HRESULT,
    pub SetProcessingPeriod:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *const i64) -> HRESULT,
    pub GetShareMode: unsafe extern "system" fn(*mut c_void, PCWSTR, *mut c_void) -> HRESULT,
    pub SetShareMode:
        unsafe extern "system" fn(*mut c_void, PCWSTR, *const c_void) -> HRESULT,
    pub GetPropertyValue: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        *const PROPERTYKEY,
        *mut c_void,
    ) -> HRESULT,
    pub SetPropertyValue: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        *const PROPERTYKEY,
        *const c_void,
    ) -> HRESULT,
    pub SetDefaultEndpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    pub SetEndpointVisibility: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
}

impl IPolicyConfig {
    unsafe fn set_default_endpoint(&self, device_id: &str, role: ERole) -> Result<(), String> {
        let wide = to_wide(device_id);
        let result = (Interface::vtable(self).SetDefaultEndpoint)(
            Interface::as_raw(self),
            PCWSTR(wide.as_ptr()),
            role,
        );
        if result == S_OK {
            Ok(())
        } else {
            Err(format!(
                "IPolicyConfig::SetDefaultEndpoint failed for role {:?}: 0x{:08x}",
                role,
                result.0 as u32
            ))
        }
    }
}

struct ComApartment;

impl ComApartment {
    fn new() -> Result<Self, String> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|err| format!("CoInitializeEx failed: {err}"))?;
        }
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

/// 启动时强制检查的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnforceOutcome {
    /// 当前默认录音设备已经是 CABLE Output，无需切换。
    AlreadyCableOutput,
    /// 已将 CABLE Output 设为默认录音设备（Console/Multimedia/Communications 三个角色）。
    SetToCableOutput,
    /// 系统中找不到 CABLE Output 录音端点（VB-CABLE 未安装或未加载）。
    CableOutputNotFound,
}

/// 标记是否已经输出过一次"全部端点列表"诊断日志。
/// 避免每轮复查都刷屏——端点列表只需在启动时看一次即可。
static ENDPOINTS_LISTED: AtomicBool = AtomicBool::new(false);

/// 单个角色的默认设备快照。
struct RoleDefaultSnapshot {
    role_name: &'static str,
    device_id: Option<String>,
    device_name: Option<String>,
    is_cable_output: bool,
}

/// 收集三个角色（Console / Multimedia / Communications）的当前默认录音设备快照。
///
/// 返回每个角色的设备名、设备 ID 以及是否匹配 `name_fragment`。
fn collect_default_capture_snapshot(
    enumerator: &IMMDeviceEnumerator,
    name_fragment: &str,
) -> Result<Vec<RoleDefaultSnapshot>, String> {
    let normalized = name_fragment.to_ascii_lowercase();
    let mut snapshots = Vec::new();
    for (role, role_name) in [
        (eConsole, "Console"),
        (eMultimedia, "Multimedia"),
        (eCommunications, "Communications"),
    ] {
        match default_endpoint(enumerator, eCapture, role) {
            Some(device) => {
                let id = device_id(&device).unwrap_or_default();
                let name = friendly_name(&device).unwrap_or_default();
                let is_cable = name.to_ascii_lowercase().contains(&normalized);
                snapshots.push(RoleDefaultSnapshot {
                    role_name,
                    device_id: Some(id),
                    device_name: Some(name),
                    is_cable_output: is_cable,
                });
            }
            None => snapshots.push(RoleDefaultSnapshot {
                role_name,
                device_id: None,
                device_name: None,
                is_cable_output: false,
            }),
        }
    }
    Ok(snapshots)
}

/// 将快照格式化为单行日志文本。
fn format_snapshot(snapshot: &[RoleDefaultSnapshot]) -> String {
    snapshot
        .iter()
        .map(|s| match (&s.device_name, &s.device_id) {
            (Some(name), Some(id)) => {
                format!("{}=[{name}|{id}] cable={}", s.role_name, s.is_cable_output)
            }
            _ => format!("{}=<none>", s.role_name),
        })
        .collect::<Vec<_>>()
        .join("  ")
}

/// 如当前默认录音设备不是 CABLE Output，则强制设为 CABLE Output。
///
/// 返回 [`EnforceOutcome`] 描述实际发生的状态变化。
pub fn ensure_default_capture_is_cable_output() -> Result<EnforceOutcome, String> {
    let _com = ComApartment::new()?;
    let enumerator = device_enumerator()?;
    let name_fragment = "cable output";

    // 首次调用时，把所有活跃录音端点写入日志（仅一次），便于事后对照。
    if !ENDPOINTS_LISTED.swap(true, Ordering::SeqCst) {
        if let Ok(endpoints) = active_endpoints(&enumerator, eCapture) {
            let detail: Vec<String> = endpoints
                .iter()
                .map(|e| format!("{}|{}", e.name, e.id))
                .collect();
            log_enforce_detail(&format!("active endpoints: {}", detail.join("  ;  ")));
        }
    }

    // 收集当前三个角色的默认设备快照并写入日志。
    let snapshot = collect_default_capture_snapshot(&enumerator, name_fragment)?;
    let all_cable = snapshot.iter().all(|s| s.is_cable_output);
    log_enforce_detail(&format!("defaults: {}", format_snapshot(&snapshot)));

    if all_cable {
        return Ok(EnforceOutcome::AlreadyCableOutput);
    }

    let Some(cable_endpoint) = find_capture_endpoint_by_name(&enumerator, name_fragment) else {
        log_enforce_detail(&format!(
            "CABLE Output not found in active endpoints; cannot set"
        ));
        return Ok(EnforceOutcome::CableOutputNotFound);
    };

    log_enforce_detail(&format!(
        "setting default to CABLE Output id={}",
        cable_endpoint.id
    ));
    let policy = policy_config()?;
    unsafe {
        policy.set_default_endpoint(&cable_endpoint.id, eConsole)?;
        policy.set_default_endpoint(&cable_endpoint.id, eMultimedia)?;
        policy.set_default_endpoint(&cable_endpoint.id, eCommunications)?;
    }

    // 验证设置是否真的生效：开机自启时音频策略子系统可能尚未就绪，
    // SetDefaultEndpoint 虽返回 S_OK 但默认设备未实际变更。此时返回错误，
    // 交由上层重试逻辑在子系统就绪后再次尝试。
    let post_snapshot = collect_default_capture_snapshot(&enumerator, name_fragment)?;
    let post_all_cable = post_snapshot.iter().all(|s| s.is_cable_output);
    log_enforce_detail(&format!(
        "post-set defaults: {}",
        format_snapshot(&post_snapshot)
    ));
    if post_all_cable {
        Ok(EnforceOutcome::SetToCableOutput)
    } else {
        Err("SetDefaultEndpoint 已调用但默认设备未变更，音频策略可能尚未就绪".to_owned())
    }
}

/// 重试截止时间：开机自启后 VB-CABLE 端点与音频策略可能需要数秒才就绪。
const ENFORCE_RETRY_DEADLINE: Duration = Duration::from_secs(60);
/// 重试间隔。
const ENFORCE_RETRY_INTERVAL: Duration = Duration::from_secs(2);

/// 带重试的启动检查：在 [`ensure_default_capture_is_cable_output`] 基础上，
/// 当未找到 CABLE Output 或设置未生效时按固定间隔重试，直到成功或超过截止时间。
/// 每次尝试会追加一行日志到 `%APPDATA%\ClearLine\enforce_default.log`，便于
/// 事后排查开机自启场景下发生的情况（状态栏提示是瞬时的，重启后容易错过）。
pub fn ensure_default_capture_is_cable_output_with_retry() -> Result<EnforceOutcome, String> {
    log_enforce_detail(&format!(
        "=== process started (pid {}) ===",
        std::process::id()
    ));
    let deadline = SystemTime::now() + ENFORCE_RETRY_DEADLINE;
    let mut attempt: u32 = 0;
    loop {
        attempt += 1;
        let result = ensure_default_capture_is_cable_output();
        let success = matches!(
            result,
            Ok(EnforceOutcome::AlreadyCableOutput) | Ok(EnforceOutcome::SetToCableOutput)
        );
        log_enforce_attempt(attempt, &result);
        if success {
            return result;
        }
        if SystemTime::now() >= deadline {
            return result;
        }
        std::thread::sleep(ENFORCE_RETRY_INTERVAL);
    }
}

/// 启动后的有限跟进检查：开机后 USB 麦克风驱动（如 MCHOSE HUB）会在数秒~数十秒内
/// 抢占默认录音设备。此函数在启动检查完成后，再做几次有限复查，覆盖抢占窗口后即退出。
/// 不做无限循环——之后用户可自由手动切换默认设备。
pub fn enforce_default_capture_followup() {
    log_enforce_detail("=== followup checks started ===");
    // 在启动后的 30 秒内做 3 次复查（间隔 10 秒），覆盖 MCHOSE HUB 抢占窗口。
    for i in 1..=3u64 {
        std::thread::sleep(Duration::from_secs(10));
        let result = ensure_default_capture_is_cable_output();
        log_enforce_recheck(i, &result);
    }
    log_enforce_detail("=== followup checks done ===");
}

fn log_enforce_recheck(iter: u64, result: &Result<EnforceOutcome, String>) {
    let Some(dir) = enforce_log_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("enforce_default.log");
    let summary = match result {
        Ok(outcome) => format!("{outcome:?}"),
        Err(error) => format!("Err({error})"),
    };
    let line = format!("[{}] recheck #{iter}: {summary}\n", timestamp_utc());
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

fn log_enforce_attempt(attempt: u32, result: &Result<EnforceOutcome, String>) {
    let Some(dir) = enforce_log_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("enforce_default.log");
    let summary = match result {
        Ok(outcome) => format!("{outcome:?}"),
        Err(error) => format!("Err({error})"),
    };
    let attempt_label = if attempt == 0 {
        "recheck".to_string()
    } else {
        format!("attempt {attempt}")
    };
    let line = format!("[{}] {attempt_label}: {summary}\n", timestamp_utc());
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// 写入一条诊断明细行（以 `  detail:` 前缀标识），记录每次检查时实际看到的设备信息。
fn log_enforce_detail(message: &str) {
    let Some(dir) = enforce_log_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("enforce_default.log");
    let line = format!("[{}]   detail: {message}\n", timestamp_utc());
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

fn enforce_log_dir() -> Option<PathBuf> {
    BaseDirs::new().map(|dirs| dirs.config_dir().join("ClearLine"))
}

/// 将当前时间格式化为 UTC `YYYY-MM-DD HH:MM:SS`（不引入额外依赖）。
fn timestamp_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    // Howard Hinnant 的 civil_from_days 算法：由 1970-01-01 起的天数推导日期。
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    let h = tod / 3600;
    let m = (tod % 3600) / 60;
    let s = tod % 60;
    format!("{year:04}-{month:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}

fn device_enumerator() -> Result<IMMDeviceEnumerator, String> {
    unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|err| format!("CoCreateInstance(MMDeviceEnumerator) failed: {err}"))
    }
}

fn policy_config() -> Result<IPolicyConfig, String> {
    unsafe {
        CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            .map_err(|err| format!("CoCreateInstance(PolicyConfigClient) failed: {err}"))
    }
}

fn default_endpoint(
    enumerator: &IMMDeviceEnumerator,
    dataflow: EDataFlow,
    role: ERole,
) -> Option<IMMDevice> {
    unsafe { enumerator.GetDefaultAudioEndpoint(dataflow, role).ok() }
}

struct EndpointInfo {
    id: String,
    name: String,
}

fn find_capture_endpoint_by_name(
    enumerator: &IMMDeviceEnumerator,
    name_fragment: &str,
) -> Option<EndpointInfo> {
    let endpoints = active_endpoints(enumerator, eCapture).ok()?;
    let normalized = name_fragment.to_ascii_lowercase();
    endpoints
        .into_iter()
        .find(|endpoint| endpoint.name.to_ascii_lowercase().contains(&normalized))
}

fn active_endpoints(
    enumerator: &IMMDeviceEnumerator,
    dataflow: EDataFlow,
) -> Result<Vec<EndpointInfo>, String> {
    let collection = unsafe {
        enumerator
            .EnumAudioEndpoints(dataflow, DEVICE_STATE_ACTIVE)
            .map_err(|err| format!("EnumAudioEndpoints failed: {err}"))?
    };
    let count = unsafe {
        collection
            .GetCount()
            .map_err(|err| format!("IMMDeviceCollection::GetCount failed: {err}"))?
    };
    let mut endpoints = Vec::new();
    for index in 0..count {
        let device = unsafe {
            collection
                .Item(index)
                .map_err(|err| format!("IMMDeviceCollection::Item({index}) failed: {err}"))?
        };
        let id = device_id(&device)?;
        let name = friendly_name(&device).unwrap_or_else(|_| id.clone());
        endpoints.push(EndpointInfo { id, name });
    }
    Ok(endpoints)
}

fn device_id(device: &IMMDevice) -> Result<String, String> {
    let id = unsafe {
        device
            .GetId()
            .map_err(|err| format!("IMMDevice::GetId failed: {err}"))?
    };
    let text = pwstr_to_string(id);
    unsafe {
        CoTaskMemFree(Some(id.0 as *const c_void));
    }
    Ok(text)
}

fn friendly_name(device: &IMMDevice) -> Result<String, String> {
    let store = unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .map_err(|err| format!("OpenPropertyStore failed: {err}"))?
    };
    let mut value = unsafe {
        store
            .GetValue(&PKEY_DEVICE_FRIENDLY_NAME)
            .map_err(|err| format!("IPropertyStore::GetValue(PKEY_Device_FriendlyName) failed: {err}"))?
    };
    let text_ptr = unsafe {
        PropVariantToStringAlloc(&value).map_err(|err| format!("PropVariantToStringAlloc failed: {err}"))?
    };
    let text = pwstr_to_string(text_ptr);
    unsafe {
        CoTaskMemFree(Some(text_ptr.0 as *const c_void));
        let _ = PropVariantClear(&mut value);
    }
    Ok(text)
}

fn pwstr_to_string(value: PWSTR) -> String {
    if value.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0;
        while *value.0.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(value.0, len))
    }
}

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforce_outcome_variants_are_distinct() {
        let already = EnforceOutcome::AlreadyCableOutput;
        let set = EnforceOutcome::SetToCableOutput;
        let not_found = EnforceOutcome::CableOutputNotFound;

        assert_ne!(already, set);
        assert_ne!(set, not_found);
        assert_ne!(already, not_found);
    }

    #[test]
    #[ignore = "runtime diagnostic: calls real Windows COM and may change the default device"]
    fn diagnose_current_default_capture() {
        let result = ensure_default_capture_is_cable_output_with_retry();
        eprintln!("diagnose_current_default_capture => {result:?}");
    }
}
