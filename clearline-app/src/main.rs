#![cfg_attr(windows, windows_subsystem = "windows")]

mod settings;
mod windows_settings;

use std::{fs, path::Path, sync::Arc, time::Duration};

use clearline_core::{
    AudioFrameFormat, AudioInputDevice, AudioOutputDevice, AudioOutputTarget, AudioPipeline,
    AudioPipelineConfig, ClearLineError, CpalDeviceEnumerator, DeepFilterNetModelBundle,
    DeviceEnumerator, DeviceId, PipelineMetrics, PipelineRuntimeInfo, PipelineState,
    SuppressionStrength, SuppressorMode,
};
use eframe::egui;
use egui::{Color32, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2};
use settings::{
    output_target_from_setting, output_target_to_setting, suppression_strength_from_setting,
    suppression_strength_to_setting, suppressor_mode_from_setting, suppressor_mode_to_setting,
    OutputTargetSetting, PersistedSettings, SettingsStore,
};

const WINDOW_SCALE: f32 = 1.3;
const BASE_INITIAL_WINDOW_SIZE: [f32; 2] = [920.0, 560.0];
const BASE_MINIMUM_WINDOW_SIZE: [f32; 2] = [760.0, 480.0];

fn main() -> eframe::Result {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(initial_window_size())
            .with_min_inner_size(minimum_window_size()),
        ..Default::default()
    };

    eframe::run_native(
        "ClearLine",
        native_options,
        Box::new(|cc| {
            configure_fonts(&cc.egui_ctx);
            configure_style(&cc.egui_ctx);
            Ok(Box::new(ClearLineApp::new()))
        }),
    )
}

fn initial_window_size() -> [f32; 2] {
    scaled_window_size(BASE_INITIAL_WINDOW_SIZE)
}

fn minimum_window_size() -> [f32; 2] {
    scaled_window_size(BASE_MINIMUM_WINDOW_SIZE)
}

fn scaled_window_size(size: [f32; 2]) -> [f32; 2] {
    [
        (size[0] * WINDOW_SCALE).round(),
        (size[1] * WINDOW_SCALE).round(),
    ]
}

struct ClearLineApp {
    enumerator: CpalDeviceEnumerator,
    devices: Vec<AudioInputDevice>,
    output_devices: Vec<AudioOutputDevice>,
    selected_device_id: Option<DeviceId>,
    selected_output_device_id: Option<DeviceId>,
    output_target: OutputTargetSelection,
    suppressor_mode: SuppressorModeSelection,
    suppression_strength: SuppressionStrength,
    wind_noise_reduction_enabled: bool,
    deepfilter_model_dir: String,
    selected_tab: AppTab,
    pipeline: AudioPipeline,
    input_level: f32,
    status_message: String,
    settings_store: Option<SettingsStore>,
    pending_settings: Option<PersistedSettings>,
    settings_loaded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppTab {
    Device,
    Status,
}

impl AppTab {
    const ALL: [AppTab; 2] = [AppTab::Device, AppTab::Status];
}

fn default_app_tab() -> AppTab {
    AppTab::Device
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SuppressorModeSelection(SuppressorMode);

impl SuppressorModeSelection {
    fn value(self) -> SuppressorMode {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputTargetSelection {
    ClearLineVirtualMicrophone,
    AudioDevice,
}

impl OutputTargetSelection {
    const ALL: [OutputTargetSelection; 2] = [
        OutputTargetSelection::ClearLineVirtualMicrophone,
        OutputTargetSelection::AudioDevice,
    ];
}

fn user_selectable_suppressor_modes() -> [SuppressorMode; 2] {
    [SuppressorMode::LowLatency, SuppressorMode::HighQuality]
}

fn default_suppressor_mode() -> SuppressorMode {
    SuppressorMode::LowLatency
}

fn resolve_input_device_from_settings(
    saved_id: Option<&str>,
    saved_name: Option<&str>,
    devices: &[AudioInputDevice],
) -> Option<DeviceId> {
    resolve_device_id_from_settings(
        saved_id,
        saved_name,
        devices
            .iter()
            .map(|device| (device.id(), device.name(), device.is_default())),
    )
}

fn resolve_output_device_from_settings(
    saved_id: Option<&str>,
    saved_name: Option<&str>,
    devices: &[AudioOutputDevice],
) -> Option<DeviceId> {
    resolve_device_id_from_settings(
        saved_id,
        saved_name,
        devices
            .iter()
            .map(|device| (device.id(), device.name(), device.is_default())),
    )
}

fn resolve_device_id_from_settings<'a>(
    saved_id: Option<&str>,
    saved_name: Option<&str>,
    devices: impl Iterator<Item = (&'a DeviceId, &'a str, bool)>,
) -> Option<DeviceId> {
    let devices = devices.collect::<Vec<_>>();

    if let Some(saved_id) = saved_id.filter(|value| !value.trim().is_empty()) {
        if let Some(device) = devices.iter().find(|device| device.0.as_str() == saved_id) {
            return Some(device.0.clone());
        }
    }

    if let Some(saved_name) = saved_name.filter(|value| !value.trim().is_empty()) {
        if let Some(device) = devices.iter().find(|device| device.1 == saved_name) {
            return Some(device.0.clone());
        }
    }

    devices
        .iter()
        .find(|device| device.2)
        .or_else(|| devices.first())
        .map(|device| device.0.clone())
}

impl ClearLineApp {
    fn new() -> Self {
        let (settings_store, pending_settings, status_message, settings_loaded) =
            match SettingsStore::new() {
                Ok(store) => match store.load() {
                    Ok(settings) => {
                        let loaded = settings.is_some();
                        let status = if loaded {
                            "已加载本地设置".to_owned()
                        } else {
                            "正在初始化设备列表".to_owned()
                        };
                        (Some(store), settings, status, loaded)
                    }
                    Err(error) => (
                        Some(store),
                        None,
                        format!("设置文件无效，已使用默认设置：{error}"),
                        false,
                    ),
                },
                Err(error) => (
                    None,
                    None,
                    format!("设置目录不可用，已使用默认设置：{error}"),
                    false,
                ),
            };

        let mut app = Self::new_with_settings_for_tests(
            settings_store,
            pending_settings,
            status_message,
            settings_loaded,
        );
        app.refresh_devices();
        app
    }

    fn new_with_settings_for_tests(
        settings_store: Option<SettingsStore>,
        pending_settings: Option<PersistedSettings>,
        status_message: String,
        settings_loaded: bool,
    ) -> Self {
        Self {
            enumerator: CpalDeviceEnumerator,
            devices: Vec::new(),
            output_devices: Vec::new(),
            selected_device_id: None,
            selected_output_device_id: None,
            output_target: OutputTargetSelection::ClearLineVirtualMicrophone,
            suppressor_mode: SuppressorModeSelection(default_suppressor_mode()),
            suppression_strength: SuppressionStrength::default(),
            wind_noise_reduction_enabled: false,
            deepfilter_model_dir: String::new(),
            selected_tab: default_app_tab(),
            pipeline: AudioPipeline::new(),
            input_level: 0.0,
            status_message,
            settings_store,
            pending_settings,
            settings_loaded,
        }
    }

    #[cfg(test)]
    fn new_without_loading_settings_for_tests() -> Self {
        Self::new_with_settings_for_tests(None, None, "正在初始化设备列表".to_owned(), false)
    }

    fn refresh_devices(&mut self) {
        let input_result = self.enumerator.input_devices();
        let output_result = self.enumerator.output_devices();

        match (input_result, output_result) {
            (Ok(input_devices), Ok(output_devices)) => {
                self.devices = input_devices;
                self.output_devices = output_devices;
                self.ensure_selected_input_device();
                self.ensure_selected_output_device();
                self.apply_pending_settings_after_refresh();
                if self.devices.is_empty()
                    || self.output_devices.is_empty()
                    || self.status_message == "正在初始化设备列表"
                {
                    self.status_message =
                        match (self.devices.is_empty(), self.output_devices.is_empty()) {
                            (true, true) => {
                                "未找到输入和输出设备。请检查 Windows 音频设备。".to_owned()
                            }
                            (true, false) => {
                                "未找到输入设备。请检查 Windows 麦克风权限和录音设备。".to_owned()
                            }
                            (false, true) => "未找到输出设备。请检查 Windows 播放设备。".to_owned(),
                            (false, false) => format!(
                                "已找到 {} 个输入设备、{} 个输出设备",
                                self.devices.len(),
                                self.output_devices.len()
                            ),
                        };
                }
            }
            (Err(error), _) => {
                self.devices.clear();
                self.selected_device_id = None;
                self.pipeline.fail(error.to_string());
                self.status_message = format!("输入设备枚举失败：{error}");
            }
            (_, Err(error)) => {
                self.output_devices.clear();
                self.selected_output_device_id = None;
                self.pipeline.fail(error.to_string());
                self.status_message = format!("输出设备枚举失败：{error}");
            }
        }
    }

    fn ensure_selected_input_device(&mut self) {
        let current_is_valid = self
            .selected_device_id
            .as_ref()
            .is_some_and(|selected| self.devices.iter().any(|device| device.id() == selected));

        if current_is_valid {
            return;
        }

        self.selected_device_id = self
            .devices
            .iter()
            .find(|device| device.is_default())
            .or_else(|| self.devices.first())
            .map(|device| device.id().clone());
    }

    fn ensure_selected_output_device(&mut self) {
        let current_is_valid = self
            .selected_output_device_id
            .as_ref()
            .is_some_and(|selected| {
                self.output_devices
                    .iter()
                    .any(|device| device.id() == selected)
            });

        if current_is_valid {
            return;
        }

        self.selected_output_device_id = self
            .output_devices
            .iter()
            .find(|device| device.is_default())
            .or_else(|| self.output_devices.first())
            .map(|device| device.id().clone());
    }

    fn selected_device_label(&self) -> String {
        match self.selected_device() {
            Some(device) => device_label(device),
            None => "选择麦克风".to_owned(),
        }
    }

    fn selected_device(&self) -> Option<&AudioInputDevice> {
        let selected = self.selected_device_id.as_ref()?;
        self.devices.iter().find(|device| device.id() == selected)
    }

    fn selected_output_device_label(&self) -> String {
        match self.selected_output_device() {
            Some(device) => output_device_label(device),
            None => "选择输出设备".to_owned(),
        }
    }

    fn selected_output_device(&self) -> Option<&AudioOutputDevice> {
        let selected = self.selected_output_device_id.as_ref()?;
        self.output_devices
            .iter()
            .find(|device| device.id() == selected)
    }

    fn apply_pending_settings_after_refresh(&mut self) {
        let Some(settings) = self.pending_settings.take() else {
            return;
        };

        self.suppressor_mode =
            SuppressorModeSelection(suppressor_mode_from_setting(&settings.suppressor_mode));
        self.suppression_strength =
            suppression_strength_from_setting(&settings.suppression_strength);
        self.output_target = match output_target_from_setting(&settings.output_target) {
            OutputTargetSetting::ClearLineVirtualMicrophone => {
                OutputTargetSelection::ClearLineVirtualMicrophone
            }
            OutputTargetSetting::AudioDevice => OutputTargetSelection::AudioDevice,
        };
        self.wind_noise_reduction_enabled = settings.wind_noise_reduction_enabled;
        self.deepfilter_model_dir = settings.deepfilter_model_dir.clone();

        self.selected_device_id = resolve_input_device_from_settings(
            settings.input_device_id.as_deref(),
            settings.input_device_name.as_deref(),
            &self.devices,
        );
        self.selected_output_device_id = resolve_output_device_from_settings(
            settings.output_device_id.as_deref(),
            settings.output_device_name.as_deref(),
            &self.output_devices,
        );

        let input_fell_back = settings.input_device_id.as_deref().is_some_and(|saved| {
            self.selected_device_id.as_ref().map(DeviceId::as_str) != Some(saved)
        });
        let output_fell_back = settings.output_device_id.as_deref().is_some_and(|saved| {
            self.selected_output_device_id
                .as_ref()
                .map(DeviceId::as_str)
                != Some(saved)
        });

        if input_fell_back || output_fell_back {
            self.status_message = "已加载本地设置，部分设备不可用，已使用可用设备".to_owned();
        } else if self.settings_loaded {
            self.status_message = "已加载本地设置".to_owned();
        }
    }

    fn persisted_settings_snapshot(&self) -> PersistedSettings {
        let input = self.selected_device();
        let output = self.selected_output_device();

        PersistedSettings {
            version: settings::SETTINGS_VERSION,
            input_device_id: self
                .selected_device_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            input_device_name: input.map(|device| device.name().to_owned()),
            output_device_id: self
                .selected_output_device_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            output_device_name: output.map(|device| device.name().to_owned()),
            output_target: output_target_to_setting(match self.output_target {
                OutputTargetSelection::ClearLineVirtualMicrophone => {
                    AudioOutputTarget::ClearLineVirtualMicrophone
                }
                OutputTargetSelection::AudioDevice => AudioOutputTarget::AudioDevice(
                    self.selected_output_device_id
                        .clone()
                        .unwrap_or_else(|| DeviceId::new("")),
                ),
            })
            .to_owned(),
            suppressor_mode: suppressor_mode_to_setting(self.suppressor_mode.value()).to_owned(),
            suppression_strength: suppression_strength_to_setting(self.suppression_strength)
                .to_owned(),
            wind_noise_reduction_enabled: self.wind_noise_reduction_enabled,
            deepfilter_model_dir: self.deepfilter_model_dir.clone(),
        }
    }

    fn save_settings_after_user_change(&mut self) {
        let Some(store) = self.settings_store.clone() else {
            return;
        };
        let settings = self.persisted_settings_snapshot();

        match store.save(&settings) {
            Ok(()) => {
                if !self.pipeline.state().is_running() {
                    self.status_message = "设置已保存".to_owned();
                }
            }
            Err(error) => {
                self.status_message = format!("设置保存失败：{error}");
            }
        }
    }

    fn start_pipeline(&mut self) {
        let Some(device_id) = self.selected_device_id.clone() else {
            self.pipeline.fail("未选择输入设备");
            self.status_message = "启动前请先选择麦克风".to_owned();
            return;
        };
        let output_device_id = match self.output_target {
            OutputTargetSelection::ClearLineVirtualMicrophone => None,
            OutputTargetSelection::AudioDevice => match self.selected_output_device_id.clone() {
                Some(output_device_id) => Some(output_device_id),
                None => {
                    self.pipeline.fail("未选择输出设备");
                    self.status_message = "启动前请先选择输出设备".to_owned();
                    return;
                }
            },
        };

        let mode = self.suppressor_mode.value();
        let output_label =
            selected_output_target_label(self.output_target, &self.selected_output_device_label());
        let model_warning = deepfilter_startup_warning(mode, &self.deepfilter_model_dir);
        let mut config = match output_device_id {
            Some(output_device_id) => AudioPipelineConfig::new(device_id, output_device_id, mode),
            None => AudioPipelineConfig::for_virtual_microphone(device_id, mode),
        }
        .with_suppression_strength(self.suppression_strength)
        .with_wind_noise_reduction(self.wind_noise_reduction_enabled);
        if mode == SuppressorMode::HighQuality {
            if let Some(bundle) = deepfilter_model_bundle_for_pipeline(&self.deepfilter_model_dir) {
                config = config.with_deepfilternet_model_bundle(bundle);
            }
        }
        let uses_deepfilter_model = config.deepfilternet_model_bundle().is_some();
        let selected_mode_label = if uses_deepfilter_model {
            "高质量降噪（DeepFilterNet 模型）".to_owned()
        } else {
            mode_label(mode).to_owned()
        };
        match self.pipeline.start(config) {
            Ok(()) => {
                self.input_level = self.pipeline.input_level();
                let running_status = format!("正在使用{selected_mode_label}输出到 {output_label}");
                self.status_message = match model_warning {
                    Some(warning) => format!("{warning}；{running_status}"),
                    None => running_status,
                };
            }
            Err(error) => {
                self.input_level = 0.0;
                self.pipeline.fail(error.to_string());
                self.status_message = format!("启动失败：{error}");
            }
        }
    }

    fn stop_pipeline(&mut self) {
        self.pipeline.stop();
        self.input_level = 0.0;
        self.status_message = "已停止".to_owned();
    }

    fn sync_pipeline_level(&mut self) {
        self.input_level = self.pipeline.input_level();
    }
}

impl eframe::App for ClearLineApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.sync_pipeline_level();
        if self.pipeline.state().is_running() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }

        egui::Frame::NONE
            .fill(ios_background())
            .inner_margin(egui::Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            self.header(ui);
                            ui.add_space(16.0);
                            self.desktop_content(ui);
                        });
                    });
            });
    }
}

impl ClearLineApp {
    fn desktop_content(&mut self, ui: &mut egui::Ui) {
        self.tab_bar(ui);
        ui.add_space(12.0);

        match self.selected_tab {
            AppTab::Device => {
                self.device_card(ui);
                ui.add_space(12.0);
                self.output_device_card(ui);
                ui.add_space(12.0);
                self.mode_card(ui);
            }
            AppTab::Status => {
                self.status_tab(ui);
            }
        }
    }

    fn status_tab(&self, ui: &mut egui::Ui) {
        ui.columns(2, |columns| {
            columns[0].vertical(|ui| {
                self.level_card(ui);
                ui.add_space(12.0);
                self.processing_card(ui);
            });

            columns[1].vertical(|ui| {
                self.buffer_card(ui);
                ui.add_space(12.0);
                self.status_card(ui);
            });
        });
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .fill(Color32::from_rgb(232, 232, 237))
            .corner_radius(18)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for tab in AppTab::ALL {
                        let selected = self.selected_tab == tab;
                        let button = egui::Button::new(
                            RichText::new(tab_label(tab))
                                .size(14.0)
                                .strong()
                                .color(if selected { Color32::WHITE } else { ios_text() }),
                        )
                        .fill(if selected {
                            ios_blue()
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE)
                        .corner_radius(15)
                        .min_size(Vec2::new(116.0, 34.0));

                        if ui.add(button).clicked() {
                            self.selected_tab = tab;
                        }
                    }
                });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let is_running = self.pipeline.state().is_running();
        let can_start = can_start_pipeline_for_target(
            self.pipeline.state(),
            self.selected_device_id.is_some(),
            self.output_target,
            self.selected_output_device_id.is_some(),
        );

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("ClearLine")
                        .size(28.0)
                        .strong()
                        .color(ios_text()),
                );
                ui.add_space(1.0);
                ui.label(
                    RichText::new("本地实时麦克风降噪")
                        .size(14.0)
                        .color(ios_secondary_text()),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(build_info_label(BuildInfo::current()))
                        .size(12.0)
                        .color(ios_secondary_text()),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                top_control_switch(ui, is_running, can_start, |action| match action {
                    ControlAction::Start => self.start_pipeline(),
                    ControlAction::Stop => self.stop_pipeline(),
                });
            });
        });
    }

    fn device_card(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            let is_running = self.pipeline.state().is_running();
            ui.set_min_width(ui.available_width());
            section_title(ui, "输入麦克风", "选择需要降噪的真实录音设备");
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                let devices = self.devices.clone();
                ui.add_enabled_ui(!is_running, |ui| {
                    egui::ComboBox::from_id_salt("input-device-selector")
                        .width(ui.available_width() - 92.0)
                        .selected_text(self.selected_device_label())
                        .show_ui(ui, |ui| {
                            for device in devices {
                                let is_selected =
                                    self.selected_device_id.as_ref() == Some(device.id());
                                if ui
                                    .selectable_label(is_selected, device_label(&device))
                                    .clicked()
                                {
                                    self.selected_device_id = Some(device.id().clone());
                                    self.save_settings_after_user_change();
                                }
                            }
                        });
                });

                let refresh_button = egui::Button::new(RichText::new("刷新").color(ios_blue()))
                    .fill(ios_control_fill())
                    .stroke(Stroke::NONE)
                    .corner_radius(12)
                    .min_size(Vec2::new(72.0, 30.0));
                if ui.add_enabled(!is_running, refresh_button).clicked() {
                    self.refresh_devices();
                }
            });

            if is_running {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(running_lock_hint())
                        .size(13.0)
                        .color(ios_secondary_text()),
                );
            }
        });
    }

    fn output_device_card(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            let is_running = self.pipeline.state().is_running();
            ui.set_min_width(ui.available_width());
            section_title(
                ui,
                "输出目标",
                "默认写入内置虚拟麦克风，也可切换到播放设备调试",
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                for target in OutputTargetSelection::ALL {
                    let selected = self.output_target == target;
                    let button = egui::Button::new(
                        RichText::new(output_target_label(target))
                            .size(14.0)
                            .color(if selected { Color32::WHITE } else { ios_text() }),
                    )
                    .fill(if selected {
                        ios_blue()
                    } else {
                        ios_control_fill()
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(18)
                    .min_size(Vec2::new(156.0, 34.0));

                    if ui.add_enabled(!is_running, button).clicked() {
                        self.output_target = target;
                        self.save_settings_after_user_change();
                    }
                }
            });

            ui.add_space(10.0);

            if self.output_target == OutputTargetSelection::ClearLineVirtualMicrophone {
                let virtual_microphone_hint =
                    "处理后的声音会写入 ClearLine Virtual Microphone，请在语音软件中选择这个录音设备。";
                ui.label(
                    RichText::new(virtual_microphone_hint)
                        .size(13.0)
                        .color(ios_secondary_text()),
                );
            } else {
                ui.horizontal(|ui| {
                    let output_devices = self.output_devices.clone();
                    ui.add_enabled_ui(!is_running, |ui| {
                        egui::ComboBox::from_id_salt("output-device-selector")
                            .width(ui.available_width() - 92.0)
                            .selected_text(self.selected_output_device_label())
                            .show_ui(ui, |ui| {
                                for device in output_devices {
                                    let is_selected =
                                        self.selected_output_device_id.as_ref() == Some(device.id());
                                    if ui
                                        .selectable_label(is_selected, output_device_label(&device))
                                        .clicked()
                                    {
                                        self.selected_output_device_id = Some(device.id().clone());
                                        self.save_settings_after_user_change();
                                    }
                                }
                            });
                    });

                    let refresh_button = egui::Button::new(RichText::new("刷新").color(ios_blue()))
                        .fill(ios_control_fill())
                        .stroke(Stroke::NONE)
                        .corner_radius(12)
                        .min_size(Vec2::new(72.0, 30.0));
                    if ui.add_enabled(!is_running, refresh_button).clicked() {
                        self.refresh_devices();
                    }
                });
            }

            if is_running {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(running_lock_hint())
                        .size(13.0)
                        .color(ios_secondary_text()),
                );
            }

            if self.output_target == OutputTargetSelection::ClearLineVirtualMicrophone {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
                self.default_recording_device_prompt(ui);
            }
        });
    }

    fn default_recording_device_prompt(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(default_recording_device_title())
                        .size(14.0)
                        .strong()
                        .color(ios_text()),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(default_recording_device_message())
                        .size(13.0)
                        .color(ios_secondary_text()),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(open_sound_settings_button_label()).color(ios_blue()),
                        )
                        .fill(ios_control_fill())
                        .stroke(Stroke::NONE)
                        .corner_radius(12)
                        .min_size(Vec2::new(112.0, 30.0)),
                    )
                    .clicked()
                {
                    match windows_settings::open_sound_settings() {
                        Ok(()) => self.status_message = sound_settings_opened_status().to_owned(),
                        Err(error) => {
                            self.status_message = sound_settings_open_failed_status(error);
                        }
                    }
                }
            });
        });
    }

    fn mode_card(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            let is_running = self.pipeline.state().is_running();
            ui.set_min_width(ui.available_width());
            section_title(ui, "降噪模式", "选择算法，并按需要启用抗风噪前处理");
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                for mode in user_selectable_suppressor_modes() {
                    let selected = self.suppressor_mode.value() == mode;
                    let button = egui::Button::new(
                        RichText::new(mode_label(mode))
                            .size(14.0)
                            .color(if selected { Color32::WHITE } else { ios_text() }),
                    )
                    .fill(if selected {
                        ios_blue()
                    } else {
                        ios_control_fill()
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(18)
                    .min_size(Vec2::new(116.0, 36.0));

                    if ui.add_enabled(!is_running, button).clicked() {
                        self.suppressor_mode = SuppressorModeSelection(mode);
                        self.save_settings_after_user_change();
                    }
                }
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("降噪强度")
                        .size(13.0)
                        .strong()
                        .color(ios_secondary_text()),
                );
                for strength in SuppressionStrength::ALL {
                    let selected = self.suppression_strength == strength;
                    let button = egui::Button::new(
                        RichText::new(strength_button_label(strength))
                            .size(14.0)
                            .color(if selected { Color32::WHITE } else { ios_text() }),
                    )
                    .fill(if selected {
                        ios_blue()
                    } else {
                        ios_control_fill()
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(18)
                    .min_size(Vec2::new(82.0, 34.0));

                    if ui.add_enabled(!is_running, button).clicked() {
                        self.suppression_strength = strength;
                        self.save_settings_after_user_change();
                    }
                }
                ui.label(
                    RichText::new(if is_running {
                        running_lock_hint()
                    } else {
                        "低延迟和高质量均生效"
                    })
                    .size(13.0)
                    .color(ios_secondary_text()),
                );
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let selected = self.wind_noise_reduction_enabled;
                let button = egui::Button::new(
                    RichText::new(wind_reduction_config_label(selected))
                        .size(14.0)
                        .color(if selected { Color32::WHITE } else { ios_text() }),
                )
                .fill(if selected {
                    Color32::from_rgb(52, 199, 89)
                } else {
                    ios_control_fill()
                })
                .stroke(Stroke::NONE)
                .corner_radius(18)
                .min_size(Vec2::new(150.0, 36.0));

                if ui.add_enabled(!is_running, button).clicked() {
                    self.wind_noise_reduction_enabled = !self.wind_noise_reduction_enabled;
                    self.save_settings_after_user_change();
                }

                ui.label(
                    RichText::new(if is_running {
                        running_lock_hint()
                    } else {
                        "强风噪、喷麦时可开启"
                    })
                    .size(13.0)
                    .color(ios_secondary_text()),
                );
            });

            ui.add_space(14.0);
            ui.separator();
            ui.add_space(12.0);
            ui.label(
                RichText::new("DeepFilterNet 模型目录")
                    .size(13.0)
                    .strong()
                    .color(ios_secondary_text()),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("可选配置：高质量模式会加载并调用该 ONNX 模型包")
                    .size(13.0)
                    .color(ios_secondary_text()),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let edit_width = (ui.available_width() - 82.0).max(240.0);
                let response = ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut self.deepfilter_model_dir)
                        .hint_text(r"C:\Models\DeepFilterNet")
                        .desired_width(edit_width),
                );
                if response.changed() {
                    self.save_settings_after_user_change();
                }
                let clear_button = egui::Button::new(RichText::new("清空").color(ios_blue()))
                    .fill(ios_control_fill())
                    .stroke(Stroke::NONE)
                    .corner_radius(12)
                    .min_size(Vec2::new(64.0, 30.0));
                if ui.add_enabled(!is_running, clear_button).clicked() {
                    self.deepfilter_model_dir.clear();
                    self.save_settings_after_user_change();
                }
            });
            ui.add_space(6.0);
            deepfilter_model_status_pill(ui, &self.deepfilter_model_dir);
        });
    }

    fn level_card(&self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_title(ui, "输入电平", "音频流接入后这里会显示实时电平");
            ui.add_space(10.0);

            ios_progress_bar(ui, self.input_level);
        });
    }

    fn buffer_card(&self, ui: &mut egui::Ui) {
        let metrics = self.pipeline.metrics();
        let runtime_info = self.pipeline.runtime_info();

        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_title(
                ui,
                "延迟与缓冲状态",
                "用于观察输出是否稳定，定位断续、溢出和延迟问题",
            );
            ui.add_space(10.0);
            ios_progress_bar(ui, metrics.fill_ratio());
            ui.add_space(10.0);
            info_row(ui, "水位", buffer_fill_text(metrics));
            ui.add_space(6.0);
            info_row(ui, "缓冲延迟", buffer_latency_label(metrics, runtime_info));
            ui.add_space(6.0);
            info_row(ui, "算法帧", algorithm_latency_label(runtime_info));
            ui.add_space(6.0);
            info_row(
                ui,
                "健康",
                buffer_health_label(
                    metrics.underrun_sample_count(),
                    metrics.dropped_sample_count(),
                ),
            );
            ui.add_space(6.0);
            info_row(ui, "建议", buffer_diagnostic_label(metrics, runtime_info));
            ui.add_space(6.0);
            info_row(ui, "欠载样本", metrics.underrun_sample_count().to_string());
            ui.add_space(6.0);
            info_row(ui, "溢出丢弃", metrics.dropped_sample_count().to_string());
        });
    }

    fn processing_card(&self, ui: &mut egui::Ui) {
        let runtime_info = self.pipeline.runtime_info();

        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_title(
                ui,
                "处理链路",
                "确认当前算法后端、格式和 RNNoise 是否真正生效",
            );
            ui.add_space(10.0);
            info_row(ui, "后端", backend_name_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "降噪", noise_suppression_status_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "强度", suppression_strength_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "抗风噪", wind_reduction_runtime_label(runtime_info));
            ui.add_space(6.0);
            info_row(
                ui,
                "DeepFilterNet",
                deepfilter_model_status_label(&self.deepfilter_model_dir),
            );
            ui.add_space(6.0);
            info_row(ui, "版本", build_info_label(BuildInfo::current()));
            ui.add_space(6.0);
            info_row(ui, "输入格式", input_format_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "输出格式", output_format_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "帧大小", frame_size_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "推理状态", inference_health_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "推理延迟", inference_latency_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "推理队列", inference_queue_label(runtime_info));
            ui.add_space(6.0);
            info_row(ui, "推理丢帧", inference_drop_label(runtime_info));
        });
    }

    fn status_card(&self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .fill(Color32::from_rgb(248, 248, 250))
            .corner_radius(16)
            .stroke(Stroke::new(1.0, ios_separator()))
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("状态")
                            .size(13.0)
                            .strong()
                            .color(ios_secondary_text()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            pipeline_state_label(self.pipeline.state()),
                            self.status_message
                        ))
                        .size(14.0)
                        .color(ios_text()),
                    );
                });
            });
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = load_first_existing_font(chinese_font_candidates()) {
        fonts.font_data.insert(
            "clearline-cjk".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );

        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "clearline-cjk".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

fn load_first_existing_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|path| fs::read(path).ok())
}

fn chinese_font_candidates() -> &'static [&'static str] {
    &[
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        "/mnt/c/Windows/Fonts/msyh.ttc",
        "/mnt/c/Windows/Fonts/simhei.ttf",
        "/mnt/c/Windows/Fonts/simsun.ttc",
    ]
}

fn configure_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.panel_fill = ios_background();
    style.visuals.window_fill = ios_card();
    style.visuals.faint_bg_color = ios_control_fill();
    style.visuals.extreme_bg_color = Color32::WHITE;
    style.visuals.hyperlink_color = ios_blue();
    style.visuals.selection.bg_fill = Color32::from_rgb(210, 232, 255);
    style.visuals.selection.stroke = Stroke::new(1.0, ios_blue());
    style.visuals.widgets.inactive.corner_radius = 12.into();
    style.visuals.widgets.hovered.corner_radius = 12.into();
    style.visuals.widgets.active.corner_radius = 12.into();
    style.visuals.widgets.inactive.bg_fill = ios_control_fill();
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(234, 234, 238);
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(224, 224, 230);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, ios_separator());
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(210, 210, 216));
    style.spacing.item_spacing = Vec2::new(9.0, 6.0);
    style.spacing.button_padding = Vec2::new(13.0, 7.0);
    style.spacing.combo_width = 280.0;
    ctx.set_style_of(egui::Theme::Light, style);
}

fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(ios_card())
        .corner_radius(22)
        .stroke(Stroke::new(1.0, ios_separator()))
        .inner_margin(egui::Margin::same(14))
}

fn section_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(16.0).strong().color(ios_text()));
    ui.add_space(2.0);
    ui.label(
        RichText::new(subtitle)
            .size(13.0)
            .color(ios_secondary_text()),
    );
}

fn info_row(ui: &mut egui::Ui, label: &str, value: impl AsRef<str>) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(13.0)
                .strong()
                .color(ios_secondary_text()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value.as_ref()).size(14.0).color(ios_text()));
        });
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlAction {
    Start,
    Stop,
}

fn top_control_switch(
    ui: &mut egui::Ui,
    is_running: bool,
    can_start: bool,
    mut on_action: impl FnMut(ControlAction),
) {
    let enabled = is_running || can_start;
    let action = if is_running {
        ControlAction::Stop
    } else {
        ControlAction::Start
    };
    let (fill, text_color) = if is_running {
        (ios_red(), Color32::WHITE)
    } else if can_start {
        (ios_blue(), Color32::WHITE)
    } else {
        (Color32::from_rgb(229, 229, 234), ios_secondary_text())
    };

    let switch_button = egui::Button::new(
        RichText::new(top_control_label(is_running, can_start))
            .size(16.0)
            .strong()
            .color(text_color),
    )
    .fill(fill)
    .stroke(Stroke::NONE)
    .corner_radius(22)
    .min_size(Vec2::new(168.0, 44.0));

    if ui.add_enabled(enabled, switch_button).clicked() {
        on_action(action);
    }
}

fn top_control_label(is_running: bool, can_start: bool) -> &'static str {
    if is_running {
        "停止降噪"
    } else if can_start {
        "开始降噪"
    } else {
        "选择设备后开始"
    }
}

#[cfg(test)]
fn can_start_pipeline(
    state: &PipelineState,
    has_input_device: bool,
    has_output_device: bool,
) -> bool {
    can_start_pipeline_for_target(
        state,
        has_input_device,
        OutputTargetSelection::AudioDevice,
        has_output_device,
    )
}

fn can_start_pipeline_for_target(
    state: &PipelineState,
    has_input_device: bool,
    output_target: OutputTargetSelection,
    has_output_device: bool,
) -> bool {
    let output_ready = match output_target {
        OutputTargetSelection::ClearLineVirtualMicrophone => true,
        OutputTargetSelection::AudioDevice => has_output_device,
    };

    !state.is_running() && has_input_device && output_ready
}

fn buffer_fill_text(metrics: PipelineMetrics) -> String {
    if metrics.capacity_samples() == 0 {
        "未运行".to_owned()
    } else {
        format!(
            "{} / {}（{:.0}%）",
            metrics.buffered_samples(),
            metrics.capacity_samples(),
            metrics.fill_ratio() * 100.0
        )
    }
}

fn buffer_health_label(underrun_sample_count: u64, dropped_sample_count: u64) -> &'static str {
    match (underrun_sample_count > 0, dropped_sample_count > 0) {
        (true, _) => "曾发生欠载",
        (false, true) => "曾发生溢出",
        (false, false) => "稳定",
    }
}

fn buffer_latency_label(
    metrics: PipelineMetrics,
    runtime_info: Option<&PipelineRuntimeInfo>,
) -> String {
    let Some(info) = runtime_info else {
        return "未运行".to_owned();
    };
    if metrics.capacity_samples() == 0 {
        return "未运行".to_owned();
    }

    let output_format = info.output_format();
    let current_ms = metrics.buffered_latency_ms(output_format).unwrap_or(0);
    let Some(capacity_ms) = metrics.capacity_latency_ms(output_format) else {
        return "未运行".to_owned();
    };

    format!("约 {current_ms}ms / 上限 {capacity_ms}ms")
}

fn algorithm_latency_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(info) = runtime_info else {
        return "未连接音频流".to_owned();
    };

    let suppressor = info.suppressor();
    let frame_size_samples = suppressor.frame_size_samples();
    if frame_size_samples == 0 {
        return "无固定算法帧".to_owned();
    }

    let frame_metrics = PipelineMetrics::new(frame_size_samples, frame_size_samples, 0, 0);
    let Some(latency_ms) = frame_metrics.buffered_latency_ms(info.input_format()) else {
        return "无固定算法帧".to_owned();
    };

    format!("约 {latency_ms}ms（{}）", mode_label(suppressor.mode()))
}

fn buffer_diagnostic_label(
    metrics: PipelineMetrics,
    runtime_info: Option<&PipelineRuntimeInfo>,
) -> String {
    let Some(info) = runtime_info else {
        return "启动后显示诊断".to_owned();
    };
    if metrics.capacity_samples() == 0 {
        return "启动后显示诊断".to_owned();
    }
    if metrics.underrun_sample_count() > 0 {
        return "曾发生欠载：可能听到断续".to_owned();
    }
    if metrics.dropped_sample_count() > 0 {
        return "曾发生溢出：输入一度快于输出".to_owned();
    }

    let current_ms = metrics
        .buffered_latency_ms(info.output_format())
        .unwrap_or(0);
    let algorithm_ms = algorithm_latency_ms_value(info).unwrap_or(0);

    if current_ms >= 250 {
        "缓冲偏高：延迟可能明显".to_owned()
    } else if algorithm_ms > 0 && current_ms < algorithm_ms {
        "缓冲较低：延迟低，注意观察欠载".to_owned()
    } else {
        "稳定：延迟和缓冲正常".to_owned()
    }
}

fn algorithm_latency_ms_value(info: &PipelineRuntimeInfo) -> Option<u32> {
    let frame_size_samples = info.suppressor().frame_size_samples();
    if frame_size_samples == 0 {
        return None;
    }

    PipelineMetrics::new(frame_size_samples, frame_size_samples, 0, 0)
        .buffered_latency_ms(info.input_format())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BuildInfo {
    version: &'static str,
    profile: &'static str,
    commit: &'static str,
}

impl BuildInfo {
    fn current() -> Self {
        Self::new(
            env!("CARGO_PKG_VERSION"),
            build_profile(),
            option_env!("CLEARLINE_GIT_COMMIT").unwrap_or("unknown"),
        )
    }

    fn new(version: &'static str, profile: &'static str, commit: &'static str) -> Self {
        Self {
            version,
            profile,
            commit,
        }
    }

    fn normalized_commit(self) -> &'static str {
        if self.commit.trim().is_empty() {
            "unknown"
        } else {
            self.commit
        }
    }
}

fn build_profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

fn build_info_label(info: BuildInfo) -> String {
    format!(
        "v{} · {} · {}",
        info.version,
        info.profile,
        info.normalized_commit()
    )
}

fn wind_reduction_config_label(enabled: bool) -> &'static str {
    if enabled {
        "抗风噪增强：开启"
    } else {
        "抗风噪增强：关闭"
    }
}

fn wind_reduction_runtime_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    runtime_info
        .map(|info| {
            if info.wind_noise_reduction_enabled() {
                "已启用".to_owned()
            } else {
                "未启用".to_owned()
            }
        })
        .unwrap_or_else(|| "未连接音频流".to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DeepFilterModelUiStatus {
    NotConfigured,
    Valid,
    MissingAsset(String),
    Invalid(String),
}

fn deepfilter_model_status(path: &str) -> DeepFilterModelUiStatus {
    let path = path.trim();
    if path.is_empty() {
        return DeepFilterModelUiStatus::NotConfigured;
    }

    match DeepFilterNetModelBundle::from_dir(path) {
        Ok(_) => DeepFilterModelUiStatus::Valid,
        Err(ClearLineError::ModelAssetMissing { path }) => {
            DeepFilterModelUiStatus::MissingAsset(model_asset_filename(&path))
        }
        Err(error) => DeepFilterModelUiStatus::Invalid(error.to_string()),
    }
}

fn deepfilter_model_status_label(path: &str) -> String {
    match deepfilter_model_status(path) {
        DeepFilterModelUiStatus::NotConfigured => "未配置模型目录".to_owned(),
        DeepFilterModelUiStatus::Valid => {
            "模型包有效：3 个 ONNX 文件和 config.ini 已找到".to_owned()
        }
        DeepFilterModelUiStatus::MissingAsset(filename) => format!("缺少模型文件：{filename}"),
        DeepFilterModelUiStatus::Invalid(message) => format!("模型目录无效：{message}"),
    }
}

fn deepfilter_model_bundle_for_pipeline(path: &str) -> Option<DeepFilterNetModelBundle> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }

    DeepFilterNetModelBundle::from_dir(path).ok()
}

fn deepfilter_startup_warning(mode: SuppressorMode, path: &str) -> Option<String> {
    if mode != SuppressorMode::HighQuality || path.trim().is_empty() {
        return None;
    }

    match deepfilter_model_status(path) {
        DeepFilterModelUiStatus::Valid | DeepFilterModelUiStatus::NotConfigured => None,
        DeepFilterModelUiStatus::MissingAsset(filename) => Some(format!(
            "高质量模型不可用，已回退到 RNNoise：缺少模型文件 {filename}"
        )),
        DeepFilterModelUiStatus::Invalid(message) => {
            Some(format!("高质量模型不可用，已回退到 RNNoise：{message}"))
        }
    }
}

fn model_asset_filename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|filename| filename.to_str())
        .unwrap_or(path)
        .to_owned()
}

fn deepfilter_model_status_pill(ui: &mut egui::Ui, path: &str) {
    let status = deepfilter_model_status(path);
    let (fill, text_color) = match status {
        DeepFilterModelUiStatus::NotConfigured => (ios_control_fill(), ios_secondary_text()),
        DeepFilterModelUiStatus::Valid => (Color32::from_rgb(225, 247, 232), ios_green()),
        DeepFilterModelUiStatus::MissingAsset(_) | DeepFilterModelUiStatus::Invalid(_) => {
            (Color32::from_rgb(255, 235, 234), ios_red())
        }
    };

    egui::Frame::NONE
        .fill(fill)
        .corner_radius(13)
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.label(
                RichText::new(deepfilter_model_status_label(path))
                    .size(13.0)
                    .strong()
                    .color(text_color),
            );
        });
}

fn backend_name_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    runtime_info
        .map(|info| info.suppressor().backend_name().to_owned())
        .unwrap_or_else(|| "未连接音频流".to_owned())
}

fn noise_suppression_status_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(info) = runtime_info else {
        return "未连接音频流".to_owned();
    };

    let suppressor = info.suppressor();
    if suppressor.is_real_noise_suppression() {
        return match suppressor.backend_name() {
            "nnnoiseless-rnnoise" => "低延迟降噪（RNNoise）已启用".to_owned(),
            "adaptive-quality-v1" => "实验降噪后端已启用".to_owned(),
            "deepfilternet" | "deepfilternet-tract" | "deepfilternet-tract-worker" => {
                "高质量降噪（DeepFilterNet 模型）已启用".to_owned()
            }
            backend => format!("{backend} 已启用"),
        };
    }

    match suppressor.mode() {
        SuppressorMode::Bypass => "未启用降噪".to_owned(),
        SuppressorMode::LowLatency => "RNNoise 不支持当前格式，已使用安全回退".to_owned(),
        SuppressorMode::HighQuality => "高质量后端不可用，未启用降噪".to_owned(),
    }
}

fn input_format_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    runtime_info
        .map(|info| runtime_format_label(info.input_format()))
        .unwrap_or_else(|| "未连接音频流".to_owned())
}

fn output_format_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    runtime_info
        .map(|info| runtime_format_label(info.output_format()))
        .unwrap_or_else(|| "未连接音频流".to_owned())
}

fn runtime_format_label(format: AudioFrameFormat) -> String {
    format!(
        "{} Hz / {}",
        format.sample_rate_hz(),
        channel_count_label(format.channels())
    )
}

fn channel_count_label(channels: u16) -> String {
    format!("{} 声道", channels.max(1))
}

fn frame_size_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(info) = runtime_info else {
        return "未连接音频流".to_owned();
    };

    let frame_size_samples = info.suppressor().frame_size_samples();
    if frame_size_samples == 0 {
        "无固定帧".to_owned()
    } else {
        format!("{frame_size_samples} samples")
    }
}

fn inference_health_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(diagnostics) = runtime_info.and_then(|info| info.suppressor().worker_diagnostics())
    else {
        return "未使用后台推理".to_owned();
    };

    if diagnostics.is_degraded() || diagnostics.inference_errors() > 0 {
        "已降级".to_owned()
    } else if diagnostics.late_output_frames() > 0
        || diagnostics.dropped_input_frames() > 0
        || diagnostics.dropped_output_frames() > 0
    {
        "推理偏慢".to_owned()
    } else {
        "稳定".to_owned()
    }
}

fn inference_latency_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(diagnostics) = runtime_info.and_then(|info| info.suppressor().worker_diagnostics())
    else {
        return "未使用后台推理".to_owned();
    };

    match (
        diagnostics.last_inference_time_ms(),
        diagnostics.max_inference_time_ms(),
    ) {
        (Some(last), Some(max)) => format!("最近 {last}ms / 最大 {max}ms"),
        (Some(last), None) => format!("最近 {last}ms / 最大 --"),
        (None, Some(max)) => format!("最近 -- / 最大 {max}ms"),
        (None, None) => "等待首帧".to_owned(),
    }
}

fn inference_queue_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(diagnostics) = runtime_info.and_then(|info| info.suppressor().worker_diagnostics())
    else {
        return "未使用后台推理".to_owned();
    };

    format!(
        "输入 {}/{} · 输出 {}/{}",
        diagnostics.pending_input_frames(),
        diagnostics.input_queue_capacity(),
        diagnostics.pending_output_frames(),
        diagnostics.output_queue_capacity()
    )
}

fn inference_drop_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(diagnostics) = runtime_info.and_then(|info| info.suppressor().worker_diagnostics())
    else {
        return "未使用后台推理".to_owned();
    };

    format!(
        "输入丢弃 {} · 输出丢弃 {} · 迟到 {}",
        diagnostics.dropped_input_frames(),
        diagnostics.dropped_output_frames(),
        diagnostics.late_output_frames()
    )
}

fn ios_progress_bar(ui: &mut egui::Ui, value: f32) {
    let desired_size = Vec2::new(ui.available_width(), 12.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let radius = 6.0;
    let fill_width =
        (rect.width() * value.clamp(0.0, 1.0)).max(if value > 0.0 { 8.0 } else { 0.0 });
    let fill_rect = egui::Rect::from_min_size(rect.min, Vec2::new(fill_width, rect.height()));

    ui.painter()
        .rect_filled(rect, radius, Color32::from_rgb(229, 229, 234));
    if fill_width > 0.0 {
        ui.painter().rect_filled(fill_rect, radius, ios_blue());
    }
}

fn device_label(device: &AudioInputDevice) -> String {
    if device.is_default() {
        format!("{}（默认）", device.name())
    } else {
        device.name().to_owned()
    }
}

fn output_device_label(device: &AudioOutputDevice) -> String {
    if device.is_default() {
        format!("{}（默认）", device.name())
    } else {
        device.name().to_owned()
    }
}

fn output_target_label(target: OutputTargetSelection) -> &'static str {
    match target {
        OutputTargetSelection::ClearLineVirtualMicrophone => "ClearLine 虚拟麦克风",
        OutputTargetSelection::AudioDevice => "播放设备 / 虚拟音频线",
    }
}

fn selected_output_target_label(target: OutputTargetSelection, audio_device_label: &str) -> String {
    match target {
        OutputTargetSelection::ClearLineVirtualMicrophone => "ClearLine 虚拟麦克风".to_owned(),
        OutputTargetSelection::AudioDevice => audio_device_label.to_owned(),
    }
}

fn default_recording_device_title() -> &'static str {
    "Windows 默认录音设备"
}

fn default_recording_device_message() -> &'static str {
    "如需让 Discord、微信、QQ、浏览器会议等应用使用降噪后的声音，请在 Windows 中把 ClearLine Virtual Microphone 设为默认录音设备。"
}

fn open_sound_settings_button_label() -> &'static str {
    "打开声音设置"
}

fn sound_settings_opened_status() -> &'static str {
    "已打开 Windows 声音设置"
}

fn sound_settings_open_failed_status(error: impl std::fmt::Display) -> String {
    format!("打开 Windows 声音设置失败：{error}")
}

fn running_lock_hint() -> &'static str {
    "运行中需停止后修改"
}

fn mode_label(mode: SuppressorMode) -> &'static str {
    match mode {
        SuppressorMode::Bypass => "无降噪",
        SuppressorMode::LowLatency => "低延迟降噪",
        SuppressorMode::HighQuality => "高质量降噪",
    }
}

fn selected_strength_label(strength: SuppressionStrength) -> &'static str {
    strength_button_label(strength)
}

fn strength_button_label(strength: SuppressionStrength) -> &'static str {
    match strength {
        SuppressionStrength::Gentle => "柔和",
        SuppressionStrength::Balanced => "标准",
        SuppressionStrength::Strong => "强力",
    }
}

fn suppression_strength_label(runtime_info: Option<&PipelineRuntimeInfo>) -> String {
    let Some(info) = runtime_info else {
        return "未连接音频流".to_owned();
    };

    if info.suppressor().mode() == SuppressorMode::Bypass {
        return "不适用".to_owned();
    }

    info.suppressor()
        .strength()
        .map(selected_strength_label)
        .unwrap_or("标准")
        .to_owned()
}

fn tab_label(tab: AppTab) -> &'static str {
    match tab {
        AppTab::Device => "设备",
        AppTab::Status => "状态",
    }
}

fn pipeline_state_label(state: &PipelineState) -> String {
    match state {
        PipelineState::Stopped => "已停止".to_owned(),
        PipelineState::Starting => "启动中".to_owned(),
        PipelineState::Running => "运行中".to_owned(),
        PipelineState::Error(message) => format!("错误：{message}"),
    }
}

fn ios_background() -> Color32 {
    Color32::from_rgb(242, 242, 247)
}

fn ios_card() -> Color32 {
    Color32::WHITE
}

fn ios_control_fill() -> Color32 {
    Color32::from_rgb(242, 242, 247)
}

fn ios_separator() -> Color32 {
    Color32::from_rgb(224, 224, 230)
}

fn ios_text() -> Color32 {
    Color32::from_rgb(28, 28, 30)
}

fn ios_secondary_text() -> Color32 {
    Color32::from_rgb(99, 99, 102)
}

fn ios_blue() -> Color32 {
    Color32::from_rgb(0, 122, 255)
}

fn ios_red() -> Color32 {
    Color32::from_rgb(255, 59, 48)
}

fn ios_green() -> Color32 {
    Color32::from_rgb(52, 199, 89)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_mode_labels_are_chinese() {
        assert_eq!(mode_label(SuppressorMode::Bypass), "无降噪");
        assert_eq!(mode_label(SuppressorMode::LowLatency), "低延迟降噪");
        assert_eq!(mode_label(SuppressorMode::HighQuality), "高质量降噪");
    }

    #[test]
    fn user_selectable_modes_hide_bypass() {
        assert_eq!(
            user_selectable_suppressor_modes(),
            [SuppressorMode::LowLatency, SuppressorMode::HighQuality]
        );
    }

    #[test]
    fn default_suppressor_mode_is_low_latency() {
        assert_eq!(default_suppressor_mode(), SuppressorMode::LowLatency);
    }

    #[test]
    fn restore_input_device_prefers_id_then_name_then_default() {
        let devices = vec![
            AudioInputDevice::new("default-id", "Default Mic", true),
            AudioInputDevice::new("saved-id", "Saved Mic", false),
            AudioInputDevice::new("name-id", "Name Mic", false),
        ];

        assert_eq!(
            resolve_input_device_from_settings(Some("saved-id"), Some("Name Mic"), &devices)
                .unwrap()
                .as_str(),
            "saved-id"
        );
        assert_eq!(
            resolve_input_device_from_settings(Some("missing-id"), Some("Name Mic"), &devices)
                .unwrap()
                .as_str(),
            "name-id"
        );
        assert_eq!(
            resolve_input_device_from_settings(Some("missing-id"), Some("Missing Mic"), &devices)
                .unwrap()
                .as_str(),
            "default-id"
        );
    }

    #[test]
    fn restore_output_device_prefers_id_then_name_then_default() {
        let devices = vec![
            AudioOutputDevice::new("default-out", "Default Speaker", true),
            AudioOutputDevice::new("saved-out", "Saved Output", false),
            AudioOutputDevice::new("name-out", "Name Output", false),
        ];

        assert_eq!(
            resolve_output_device_from_settings(Some("saved-out"), Some("Name Output"), &devices)
                .unwrap()
                .as_str(),
            "saved-out"
        );
        assert_eq!(
            resolve_output_device_from_settings(Some("missing-out"), Some("Name Output"), &devices)
                .unwrap()
                .as_str(),
            "name-out"
        );
        assert_eq!(
            resolve_output_device_from_settings(
                Some("missing-out"),
                Some("Missing Output"),
                &devices
            )
            .unwrap()
            .as_str(),
            "default-out"
        );
    }

    #[test]
    fn app_settings_snapshot_includes_current_choices() {
        let mut app = ClearLineApp::new_without_loading_settings_for_tests();
        app.devices = vec![AudioInputDevice::new("mic-id", "Saved Mic", true)];
        app.output_devices = vec![AudioOutputDevice::new("out-id", "Saved Output", true)];
        app.selected_device_id = Some(DeviceId::new("mic-id"));
        app.selected_output_device_id = Some(DeviceId::new("out-id"));
        app.suppressor_mode = SuppressorModeSelection(SuppressorMode::HighQuality);
        app.suppression_strength = clearline_core::SuppressionStrength::Strong;
        app.wind_noise_reduction_enabled = true;
        app.deepfilter_model_dir = r"E:\Dev\模型onnx".to_owned();

        let settings = app.persisted_settings_snapshot();

        assert_eq!(settings.input_device_id.as_deref(), Some("mic-id"));
        assert_eq!(settings.input_device_name.as_deref(), Some("Saved Mic"));
        assert_eq!(settings.output_device_id.as_deref(), Some("out-id"));
        assert_eq!(settings.output_device_name.as_deref(), Some("Saved Output"));
        assert_eq!(settings.suppressor_mode, settings::MODE_HIGH_QUALITY);
        assert_eq!(settings.suppression_strength, settings::STRENGTH_STRONG);
        assert!(settings.wind_noise_reduction_enabled);
        assert_eq!(settings.deepfilter_model_dir, r"E:\Dev\模型onnx");
    }

    #[test]
    fn app_applies_loaded_settings_to_fields_and_devices() {
        let mut app = ClearLineApp::new_without_loading_settings_for_tests();
        app.devices = vec![
            AudioInputDevice::new("default-mic", "Default Mic", true),
            AudioInputDevice::new("saved-mic", "Saved Mic", false),
        ];
        app.output_devices = vec![
            AudioOutputDevice::new("default-out", "Default Output", true),
            AudioOutputDevice::new("saved-out", "Saved Output", false),
        ];
        app.pending_settings = Some(PersistedSettings {
            input_device_id: Some("saved-mic".to_owned()),
            input_device_name: Some("Saved Mic".to_owned()),
            output_device_id: Some("saved-out".to_owned()),
            output_device_name: Some("Saved Output".to_owned()),
            suppressor_mode: settings::MODE_HIGH_QUALITY.to_owned(),
            suppression_strength: settings::STRENGTH_GENTLE.to_owned(),
            wind_noise_reduction_enabled: true,
            deepfilter_model_dir: r"E:\Dev\模型onnx".to_owned(),
            ..PersistedSettings::default()
        });

        app.apply_pending_settings_after_refresh();

        assert_eq!(
            app.selected_device_id.as_ref().unwrap().as_str(),
            "saved-mic"
        );
        assert_eq!(
            app.selected_output_device_id.as_ref().unwrap().as_str(),
            "saved-out"
        );
        assert_eq!(app.suppressor_mode.value(), SuppressorMode::HighQuality);
        assert_eq!(
            app.suppression_strength,
            clearline_core::SuppressionStrength::Gentle
        );
        assert!(app.wind_noise_reduction_enabled);
        assert_eq!(app.deepfilter_model_dir, r"E:\Dev\模型onnx");
        assert!(app.pending_settings.is_none());
    }

    #[test]
    fn save_settings_writes_current_snapshot() {
        let path = unique_temp_settings_path("app-save");
        let store = SettingsStore::from_path(path.clone());
        let mut app = ClearLineApp::new_with_settings_for_tests(
            Some(store),
            None,
            "正在初始化设备列表".to_owned(),
            false,
        );
        app.devices = vec![AudioInputDevice::new("mic-id", "Saved Mic", true)];
        app.output_devices = vec![AudioOutputDevice::new("out-id", "Saved Output", true)];
        app.selected_device_id = Some(DeviceId::new("mic-id"));
        app.selected_output_device_id = Some(DeviceId::new("out-id"));
        app.deepfilter_model_dir = r"E:\Dev\模型onnx".to_owned();

        app.save_settings_after_user_change();

        let loaded = SettingsStore::from_path(path).load().unwrap().unwrap();
        assert_eq!(loaded.input_device_id.as_deref(), Some("mic-id"));
        assert_eq!(loaded.output_device_id.as_deref(), Some("out-id"));
        assert_eq!(loaded.deepfilter_model_dir, r"E:\Dev\模型onnx");
    }

    #[test]
    fn output_device_label_marks_default_device_in_chinese() {
        let device = AudioOutputDevice::new("out-1", "VB-CABLE Input", true);

        assert_eq!(output_device_label(&device), "VB-CABLE Input（默认）");
    }

    #[test]
    fn default_recording_device_prompt_labels_are_chinese() {
        assert_eq!(default_recording_device_title(), "Windows 默认录音设备");
        assert!(default_recording_device_message().contains("默认录音设备"));
        assert!(default_recording_device_message().contains("ClearLine Virtual Microphone"));
        assert_eq!(open_sound_settings_button_label(), "打开声音设置");
    }

    #[test]
    fn sound_settings_status_messages_are_chinese() {
        assert_eq!(sound_settings_opened_status(), "已打开 Windows 声音设置");
        assert_eq!(
            sound_settings_open_failed_status("仅 Windows 可用"),
            "打开 Windows 声音设置失败：仅 Windows 可用"
        );
    }

    #[test]
    fn running_lock_hint_is_chinese() {
        assert_eq!(running_lock_hint(), "运行中需停止后修改");
    }

    #[test]
    fn runtime_sensitive_controls_are_disabled_in_source() {
        let source = include_str!("main.rs");

        assert!(source.contains("ui.add_enabled_ui(!is_running, |ui|"));
        assert!(source.contains("ui.add_enabled(!is_running, button)"));
        assert!(source.contains("TextEdit::singleline(&mut self.deepfilter_model_dir)"));
        assert!(source.contains("运行中需停止后修改"));
    }

    #[test]
    fn localized_pipeline_state_labels_are_chinese() {
        assert_eq!(pipeline_state_label(&PipelineState::Stopped), "已停止");
        assert_eq!(pipeline_state_label(&PipelineState::Starting), "启动中");
        assert_eq!(pipeline_state_label(&PipelineState::Running), "运行中");
        assert_eq!(
            pipeline_state_label(&PipelineState::Error("没有输入设备".to_owned())),
            "错误：没有输入设备"
        );
    }

    #[test]
    fn app_tab_labels_are_chinese() {
        assert_eq!(tab_label(AppTab::Device), "设备");
        assert_eq!(tab_label(AppTab::Status), "状态");
    }

    #[test]
    fn visible_tabs_are_device_and_status_only() {
        assert_eq!(AppTab::ALL.as_slice(), &[AppTab::Device, AppTab::Status]);
    }

    #[test]
    fn default_tab_is_device_page() {
        assert_eq!(default_app_tab(), AppTab::Device);
    }

    #[test]
    fn window_sizes_are_scaled_for_desktop_layout() {
        assert_eq!(initial_window_size(), [1196.0, 728.0]);
        assert_eq!(minimum_window_size(), [988.0, 624.0]);
    }

    #[test]
    fn start_button_requires_input_and_output_devices() {
        assert!(can_start_pipeline(&PipelineState::Stopped, true, true));
        assert!(!can_start_pipeline(&PipelineState::Stopped, true, false));
        assert!(!can_start_pipeline(&PipelineState::Stopped, false, true));
        assert!(!can_start_pipeline(&PipelineState::Running, true, true));
    }

    #[test]
    fn start_button_allows_virtual_microphone_without_playback_output() {
        assert!(can_start_pipeline_for_target(
            &PipelineState::Stopped,
            true,
            OutputTargetSelection::ClearLineVirtualMicrophone,
            false
        ));
        assert!(!can_start_pipeline_for_target(
            &PipelineState::Stopped,
            false,
            OutputTargetSelection::ClearLineVirtualMicrophone,
            false
        ));
        assert!(!can_start_pipeline_for_target(
            &PipelineState::Stopped,
            true,
            OutputTargetSelection::AudioDevice,
            false
        ));
    }

    #[test]
    fn output_target_labels_are_chinese() {
        assert_eq!(
            output_target_label(OutputTargetSelection::ClearLineVirtualMicrophone),
            "ClearLine 虚拟麦克风"
        );
        assert_eq!(
            output_target_label(OutputTargetSelection::AudioDevice),
            "播放设备 / 虚拟音频线"
        );
        assert_eq!(
            selected_output_target_label(
                OutputTargetSelection::ClearLineVirtualMicrophone,
                "扬声器"
            ),
            "ClearLine 虚拟麦克风"
        );
        assert_eq!(
            selected_output_target_label(OutputTargetSelection::AudioDevice, "扬声器"),
            "扬声器"
        );
    }

    #[test]
    fn buffer_health_labels_are_chinese() {
        assert_eq!(buffer_health_label(0, 0), "稳定");
        assert_eq!(buffer_health_label(1, 0), "曾发生欠载");
        assert_eq!(buffer_health_label(0, 1), "曾发生溢出");
    }

    #[test]
    fn latency_diagnostic_labels_are_chinese() {
        let runtime_info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::LowLatency,
                "nnnoiseless-rnnoise",
                480,
                true,
            ),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );
        let metrics = PipelineMetrics::new(960, 96_000, 0, 0);

        assert_eq!(
            buffer_latency_label(metrics, Some(&runtime_info)),
            "约 10ms / 上限 1000ms"
        );
        assert_eq!(
            algorithm_latency_label(Some(&runtime_info)),
            "约 10ms（低延迟降噪）"
        );
        assert_eq!(
            buffer_diagnostic_label(metrics, Some(&runtime_info)),
            "稳定：延迟和缓冲正常"
        );
        assert_eq!(
            buffer_latency_label(PipelineMetrics::default(), None),
            "未运行"
        );
    }

    #[test]
    fn processing_status_labels_are_chinese() {
        let info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::LowLatency,
                "nnnoiseless-rnnoise",
                480,
                true,
            )
            .with_strength(clearline_core::SuppressionStrength::Balanced),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );

        assert_eq!(
            noise_suppression_status_label(Some(&info)),
            "低延迟降噪（RNNoise）已启用"
        );
        assert_eq!(suppression_strength_label(Some(&info)), "标准");
        assert_eq!(
            runtime_format_label(info.input_format()),
            "48000 Hz / 1 声道"
        );
        assert_eq!(frame_size_label(Some(&info)), "480 samples");
        assert_eq!(noise_suppression_status_label(None), "未连接音频流");
    }

    #[test]
    fn fallback_status_labels_do_not_show_passthrough_word() {
        for mode in [
            SuppressorMode::Bypass,
            SuppressorMode::LowLatency,
            SuppressorMode::HighQuality,
        ] {
            let info = PipelineRuntimeInfo::new(
                clearline_core::AudioFrameFormat::new(44_100, 1),
                clearline_core::AudioFrameFormat::new(44_100, 2),
                clearline_core::SuppressorRuntimeInfo::new(mode, "bypass-placeholder", 0, false),
                AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
            );
            let label = noise_suppression_status_label(Some(&info));

            assert!(
                !label.contains("直通"),
                "fallback label should not expose passthrough wording: {label}"
            );
        }
    }

    #[test]
    fn rnnoise_format_fallback_status_is_explicit() {
        let info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(44_100, 1),
            clearline_core::AudioFrameFormat::new(44_100, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::LowLatency,
                "bypass-placeholder",
                441,
                false,
            ),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );

        assert_eq!(
            noise_suppression_status_label(Some(&info)),
            "RNNoise 不支持当前格式，已使用安全回退"
        );
    }

    #[test]
    fn high_quality_processing_status_label_is_not_placeholder() {
        let info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::HighQuality,
                "adaptive-quality-v1",
                960,
                true,
            )
            .with_strength(clearline_core::SuppressionStrength::Strong),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );

        assert_eq!(
            noise_suppression_status_label(Some(&info)),
            "实验降噪后端已启用"
        );
        assert_eq!(suppression_strength_label(Some(&info)), "强力");
        assert_eq!(
            strength_button_label(clearline_core::SuppressionStrength::Gentle),
            "柔和"
        );
        assert_eq!(
            strength_button_label(clearline_core::SuppressionStrength::Balanced),
            "标准"
        );
        assert_eq!(
            strength_button_label(clearline_core::SuppressionStrength::Strong),
            "强力"
        );
    }

    #[test]
    fn wind_reduction_status_labels_are_chinese() {
        assert_eq!(wind_reduction_config_label(true), "抗风噪增强：开启");
        assert_eq!(wind_reduction_config_label(false), "抗风噪增强：关闭");
        assert_eq!(wind_reduction_runtime_label(None), "未连接音频流");
    }

    #[test]
    fn top_control_labels_are_chinese_and_tab_independent() {
        assert_eq!(top_control_label(false, true), "开始降噪");
        assert_eq!(top_control_label(true, true), "停止降噪");
    }

    #[test]
    fn top_control_label_explains_not_ready_state() {
        assert_eq!(top_control_label(true, true), "停止降噪");
        assert_eq!(top_control_label(false, true), "开始降噪");
        assert_eq!(top_control_label(false, false), "选择设备后开始");
    }

    #[test]
    fn deepfilter_startup_warning_only_reports_invalid_non_empty_high_quality_path() {
        assert_eq!(
            deepfilter_startup_warning(SuppressorMode::LowLatency, "missing"),
            None
        );
        assert_eq!(
            deepfilter_startup_warning(SuppressorMode::HighQuality, ""),
            None
        );
        assert_eq!(
            deepfilter_startup_warning(SuppressorMode::HighQuality, "   "),
            None
        );

        let warning = deepfilter_startup_warning(SuppressorMode::HighQuality, "missing-model-dir")
            .expect("invalid non-empty model path should produce a warning");

        assert!(warning.contains("高质量模型不可用"));
        assert!(warning.contains("回退到 RNNoise"));
        assert!(!warning.contains("内置高质量"));
    }

    #[test]
    fn header_does_not_duplicate_state_badge_next_to_top_control() {
        let source = include_str!("main.rs");
        let duplicated_badge_call = ["state_", "badge(ui, &state);"].concat();

        assert!(
            !source.contains(&duplicated_badge_call),
            "顶部主按钮已经表达开始/停止状态，不应再并排显示运行/停止状态徽标"
        );
    }

    #[test]
    fn build_info_label_contains_version_profile_and_commit() {
        let info = BuildInfo::new("0.1.0", "release", "d527159");

        assert_eq!(build_info_label(info), "v0.1.0 · release · d527159");
    }

    #[test]
    fn build_info_uses_unknown_commit_when_git_metadata_is_missing() {
        let info = BuildInfo::new("0.1.0", "debug", "");

        assert_eq!(build_info_label(info), "v0.1.0 · debug · unknown");
    }

    #[test]
    fn deepfilter_model_status_is_not_configured_for_empty_path() {
        assert_eq!(deepfilter_model_status_label(""), "未配置模型目录");
        assert_eq!(deepfilter_model_status_label("   "), "未配置模型目录");
    }

    #[test]
    fn deepfilter_model_status_accepts_required_onnx_bundle() {
        let model_dir = unique_temp_model_dir("app-deepfilter-valid");
        std::fs::write(model_dir.join("enc.onnx"), []).unwrap();
        std::fs::write(model_dir.join("erb_dec.onnx"), []).unwrap();
        std::fs::write(model_dir.join("df_dec.onnx"), []).unwrap();
        std::fs::write(model_dir.join("config.ini"), []).unwrap();

        assert_eq!(
            deepfilter_model_status_label(model_dir.to_str().unwrap()),
            "模型包有效：3 个 ONNX 文件和 config.ini 已找到"
        );
    }

    #[test]
    fn deepfilter_model_status_reports_missing_asset_filename() {
        let model_dir = unique_temp_model_dir("app-deepfilter-missing");
        std::fs::write(model_dir.join("enc.onnx"), []).unwrap();
        std::fs::write(model_dir.join("erb_dec.onnx"), []).unwrap();

        assert_eq!(
            deepfilter_model_status_label(model_dir.to_str().unwrap()),
            "缺少模型文件：df_dec.onnx"
        );
    }

    #[test]
    fn deepfilter_model_bundle_for_pipeline_only_returns_valid_bundle() {
        let model_dir = unique_temp_model_dir("app-deepfilter-pipeline-bundle");
        std::fs::write(model_dir.join("enc.onnx"), []).unwrap();
        std::fs::write(model_dir.join("erb_dec.onnx"), []).unwrap();
        std::fs::write(model_dir.join("df_dec.onnx"), []).unwrap();
        std::fs::write(model_dir.join("config.ini"), []).unwrap();

        let bundle = deepfilter_model_bundle_for_pipeline(model_dir.to_str().unwrap()).unwrap();

        assert_eq!(bundle.root_dir(), model_dir.as_path());
        assert_eq!(deepfilter_model_bundle_for_pipeline(""), None);
        assert_eq!(
            deepfilter_model_bundle_for_pipeline(model_dir.join("missing").to_str().unwrap()),
            None
        );
    }

    #[test]
    fn deepfilternet_status_reports_real_backend() {
        let info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::HighQuality,
                "deepfilternet-tract",
                480,
                true,
            )
            .with_strength(clearline_core::SuppressionStrength::Balanced),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );

        assert_eq!(
            noise_suppression_status_label(Some(&info)),
            "高质量降噪（DeepFilterNet 模型）已启用"
        );
    }

    #[test]
    fn deepfilternet_worker_status_reports_real_backend() {
        let info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::HighQuality,
                "deepfilternet-tract-worker",
                480,
                true,
            )
            .with_strength(clearline_core::SuppressionStrength::Balanced)
            .with_worker_diagnostics(
                clearline_core::SuppressorWorkerDiagnostics::new(3, 1, 3, 0)
                    .with_last_inference_time_ms(7)
                    .with_max_inference_time_ms(11),
            ),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );

        assert_eq!(
            noise_suppression_status_label(Some(&info)),
            "高质量降噪（DeepFilterNet 模型）已启用"
        );
        assert_eq!(inference_health_label(Some(&info)), "稳定");
        assert_eq!(inference_latency_label(Some(&info)), "最近 7ms / 最大 11ms");
        assert_eq!(inference_queue_label(Some(&info)), "输入 1/3 · 输出 0/3");
        assert_eq!(
            inference_drop_label(Some(&info)),
            "输入丢弃 0 · 输出丢弃 0 · 迟到 0"
        );
    }

    #[test]
    fn deepfilternet_worker_status_reports_slow_or_degraded_state() {
        let slow_info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::HighQuality,
                "deepfilternet-tract-worker",
                480,
                true,
            )
            .with_worker_diagnostics(
                clearline_core::SuppressorWorkerDiagnostics::new(3, 3, 3, 2)
                    .with_late_output_frames(4)
                    .with_last_inference_time_ms(35)
                    .with_max_inference_time_ms(42),
            ),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );
        assert_eq!(inference_health_label(Some(&slow_info)), "推理偏慢");

        let degraded_info = PipelineRuntimeInfo::new(
            clearline_core::AudioFrameFormat::new(48_000, 1),
            clearline_core::AudioFrameFormat::new(48_000, 2),
            clearline_core::SuppressorRuntimeInfo::new(
                SuppressorMode::HighQuality,
                "deepfilternet-tract-worker",
                480,
                true,
            )
            .with_worker_diagnostics(
                clearline_core::SuppressorWorkerDiagnostics::new(3, 0, 3, 0)
                    .with_inference_errors(1)
                    .with_degraded(true),
            ),
            AudioOutputTarget::AudioDevice(DeviceId::new("out-1")),
        );
        assert_eq!(inference_health_label(Some(&degraded_info)), "已降级");
    }

    #[test]
    fn app_default_features_enable_deepfilternet_backend() {
        let manifest = include_str!("../Cargo.toml");

        assert!(
            manifest.contains("default = [\"deepfilternet\"]"),
            "默认 exe 应包含 DeepFilterNet 后端，避免 UI 配置后仍只能使用 adaptive 后端"
        );
    }

    fn unique_temp_model_dir(prefix: &str) -> std::path::PathBuf {
        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "clearline-{prefix}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn unique_temp_settings_path(prefix: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "clearline-app-settings-{prefix}-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        path
    }
}
