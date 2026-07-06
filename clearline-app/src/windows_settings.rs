use std::{fmt, io};

pub const SOUND_SETTINGS_URI: &str = "ms-settings:sound";

pub fn sound_settings_uri() -> &'static str {
    SOUND_SETTINGS_URI
}

#[derive(Debug)]
pub enum WindowsSettingsError {
    Io(io::Error),
    #[cfg(not(windows))]
    UnsupportedPlatform,
}

impl fmt::Display for WindowsSettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "打开 Windows 设置失败：{error}"),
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
}
