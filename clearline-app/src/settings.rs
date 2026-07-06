use serde::{Deserialize, Serialize};

pub const SETTINGS_VERSION: u32 = 1;
pub const MODE_LOW_LATENCY: &str = "low_latency";
pub const MODE_HIGH_QUALITY: &str = "high_quality";
pub const STRENGTH_GENTLE: &str = "gentle";
pub const STRENGTH_BALANCED: &str = "balanced";
pub const STRENGTH_STRONG: &str = "strong";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedSettings {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub input_device_id: Option<String>,
    #[serde(default)]
    pub input_device_name: Option<String>,
    #[serde(default)]
    pub output_device_id: Option<String>,
    #[serde(default)]
    pub output_device_name: Option<String>,
    #[serde(default = "default_suppressor_mode")]
    pub suppressor_mode: String,
    #[serde(default = "default_suppression_strength")]
    pub suppression_strength: String,
    #[serde(default)]
    pub wind_noise_reduction_enabled: bool,
    #[serde(default)]
    pub deepfilter_model_dir: String,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            input_device_id: None,
            input_device_name: None,
            output_device_id: None,
            output_device_name: None,
            suppressor_mode: MODE_LOW_LATENCY.to_owned(),
            suppression_strength: STRENGTH_BALANCED.to_owned(),
            wind_noise_reduction_enabled: false,
            deepfilter_model_dir: String::new(),
        }
    }
}

fn default_version() -> u32 {
    SETTINGS_VERSION
}

fn default_suppressor_mode() -> String {
    MODE_LOW_LATENCY.to_owned()
}

fn default_suppression_strength() -> String {
    STRENGTH_BALANCED.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_settings_defaults_are_safe() {
        let settings = PersistedSettings::default();

        assert_eq!(settings.version, 1);
        assert_eq!(settings.suppressor_mode, "low_latency");
        assert_eq!(settings.suppression_strength, "balanced");
        assert!(!settings.wind_noise_reduction_enabled);
        assert!(settings.deepfilter_model_dir.is_empty());
    }

    #[test]
    fn persisted_settings_round_trips_as_json() {
        let settings = PersistedSettings {
            version: 1,
            input_device_id: Some("input-id".to_owned()),
            input_device_name: Some("MCHOSE V9 Turbo+".to_owned()),
            output_device_id: Some("output-id".to_owned()),
            output_device_name: Some("VB-CABLE Input".to_owned()),
            suppressor_mode: "high_quality".to_owned(),
            suppression_strength: "strong".to_owned(),
            wind_noise_reduction_enabled: true,
            deepfilter_model_dir: r"E:\Dev\模型onnx".to_owned(),
        };

        let json = serde_json::to_string_pretty(&settings).unwrap();
        let restored: PersistedSettings = serde_json::from_str(&json).unwrap();

        assert_eq!(restored, settings);
    }
}
