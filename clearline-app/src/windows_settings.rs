use std::{fmt, io};

pub const SOUND_SETTINGS_URI: &str = "ms-settings:sound";

pub fn sound_settings_uri() -> &'static str {
    SOUND_SETTINGS_URI
}

#[derive(Debug)]
pub enum WindowsSettingsError {
    Io(io::Error),
    #[cfg(windows)]
    HelperMissing,
    #[cfg(windows)]
    HelperFailed(Option<i32>),
    #[cfg(not(windows))]
    UnsupportedPlatform,
}

impl fmt::Display for WindowsSettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "打开 Windows 设置失败：{error}"),
            #[cfg(windows)]
            Self::HelperMissing => {
                formatter.write_str("未找到安装器 helper，请使用安装版 ClearLine")
            }
            #[cfg(windows)]
            Self::HelperFailed(code) => match code {
                Some(code) => write!(formatter, "helper 退出码 {code}"),
                None => formatter.write_str("helper 被终止"),
            },
            #[cfg(not(windows))]
            Self::UnsupportedPlatform => formatter.write_str("仅 Windows 可用"),
        }
    }
}

impl std::error::Error for WindowsSettingsError {}

impl From<io::Error> for WindowsSettingsError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn open_sound_settings() -> Result<(), WindowsSettingsError> {
    open_settings_uri(sound_settings_uri())
}

pub fn set_vb_cable_output_as_default_microphone() -> Result<(), WindowsSettingsError> {
    set_default_vb_cable_microphone()
}

#[cfg(windows)]
fn open_settings_uri(uri: &str) -> Result<(), WindowsSettingsError> {
    std::process::Command::new("cmd")
        .args(["/C", "start", "", uri])
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn open_settings_uri(_uri: &str) -> Result<(), WindowsSettingsError> {
    Err(WindowsSettingsError::UnsupportedPlatform)
}

#[cfg(windows)]
fn set_default_vb_cable_microphone() -> Result<(), WindowsSettingsError> {
    let exe = std::env::current_exe()?;
    let exe_dir = exe.parent().ok_or(WindowsSettingsError::HelperMissing)?;
    let helper = [
        exe_dir
            .join("installer")
            .join("clearline-installer-helper.exe"),
        exe_dir.join("clearline-installer-helper.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .ok_or(WindowsSettingsError::HelperMissing)?;
    let status = std::process::Command::new(helper)
        .arg("set-default-vbcable-mic")
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(WindowsSettingsError::HelperFailed(status.code()))
    }
}

#[cfg(not(windows))]
fn set_default_vb_cable_microphone() -> Result<(), WindowsSettingsError> {
    Err(WindowsSettingsError::UnsupportedPlatform)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_settings_uri_targets_windows_sound_settings() {
        assert_eq!(sound_settings_uri(), "ms-settings:sound");
    }

    #[cfg(not(windows))]
    #[test]
    fn open_sound_settings_reports_unsupported_platform() {
        let error = open_sound_settings().unwrap_err();

        assert!(error.to_string().contains("仅 Windows 可用"));
    }

    #[cfg(not(windows))]
    #[test]
    fn set_default_microphone_reports_unsupported_platform() {
        let error = set_vb_cable_output_as_default_microphone().unwrap_err();

        assert!(error.to_string().contains("仅 Windows 可用"));
    }
}
