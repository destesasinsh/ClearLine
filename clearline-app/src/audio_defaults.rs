//! Windows 默认录音设备检查与设置（用户态 COM，不需要管理员权限）。
//!
//! 仅用于 ClearLine 启动时检查当前默认录音设备是否为 CABLE Output，
//! 如不是则强制设回。这是为了解决 Windows 重启后默认录音设备被
//! 自动切到物理麦克风的问题。

use std::ffi::c_void;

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

/// 如当前默认录音设备不是 CABLE Output，则强制设为 CABLE Output。
///
/// 返回 [`EnforceOutcome`] 描述实际发生的状态变化。
pub fn ensure_default_capture_is_cable_output() -> Result<EnforceOutcome, String> {
    let _com = ComApartment::new()?;
    let enumerator = device_enumerator()?;
    let name_fragment = "cable output";

    if all_default_roles_are_cable_output(&enumerator, name_fragment)? {
        return Ok(EnforceOutcome::AlreadyCableOutput);
    }

    let Some(cable_endpoint) = find_capture_endpoint_by_name(&enumerator, name_fragment) else {
        return Ok(EnforceOutcome::CableOutputNotFound);
    };

    let policy = policy_config()?;
    unsafe {
        policy.set_default_endpoint(&cable_endpoint.id, eConsole)?;
        policy.set_default_endpoint(&cable_endpoint.id, eMultimedia)?;
        policy.set_default_endpoint(&cable_endpoint.id, eCommunications)?;
    }
    Ok(EnforceOutcome::SetToCableOutput)
}

fn all_default_roles_are_cable_output(
    enumerator: &IMMDeviceEnumerator,
    name_fragment: &str,
) -> Result<bool, String> {
    for role in [eConsole, eMultimedia, eCommunications] {
        let Some(device) = default_endpoint(enumerator, eCapture, role) else {
            return Ok(false);
        };
        let name = friendly_name(&device).unwrap_or_default();
        if !name.to_ascii_lowercase().contains(name_fragment) {
            return Ok(false);
        }
    }
    Ok(true)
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
}
