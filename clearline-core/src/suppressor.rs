use std::{collections::VecDeque, fmt};

use crate::FrameChunker;
use crate::{ClearLineError, ClearLineResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppressorMode {
    Bypass,
    LowLatency,
    HighQuality,
}

impl SuppressorMode {
    pub const ALL: [SuppressorMode; 3] = [
        SuppressorMode::Bypass,
        SuppressorMode::LowLatency,
        SuppressorMode::HighQuality,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SuppressorMode::Bypass => "Bypass",
            SuppressorMode::LowLatency => "Low latency",
            SuppressorMode::HighQuality => "High quality",
        }
    }
}

impl fmt::Display for SuppressorMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioFrameFormat {
    sample_rate_hz: u32,
    channels: u16,
}

impl AudioFrameFormat {
    pub fn new(sample_rate_hz: u32, channels: u16) -> Self {
        Self {
            sample_rate_hz,
            channels,
        }
    }

    pub fn sample_rate_hz(self) -> u32 {
        self.sample_rate_hz
    }

    pub fn channels(self) -> u16 {
        self.channels
    }
}

impl Default for AudioFrameFormat {
    fn default() -> Self {
        Self::new(48_000, 1)
    }
}

pub trait NoiseSuppressor: Send {
    fn mode(&self) -> SuppressorMode;

    fn format(&self) -> AudioFrameFormat;

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> ClearLineResult<()>;

    fn reset(&mut self) {}
}

#[derive(Debug, Clone)]
pub struct BypassSuppressor {
    format: AudioFrameFormat,
}

impl BypassSuppressor {
    pub fn new(format: AudioFrameFormat) -> Self {
        Self { format }
    }
}

impl NoiseSuppressor for BypassSuppressor {
    fn mode(&self) -> SuppressorMode {
        SuppressorMode::Bypass
    }

    fn format(&self) -> AudioFrameFormat {
        self.format
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> ClearLineResult<()> {
        copy_samples(input, output)
    }
}

#[derive(Debug, Clone)]
pub struct LowLatencySuppressor {
    format: AudioFrameFormat,
    chunker: FrameChunker,
    frame_input: Vec<f32>,
    frame_output: Vec<f32>,
    pending_output: VecDeque<f32>,
}

impl LowLatencySuppressor {
    pub fn new(format: AudioFrameFormat) -> Self {
        let frame_size_samples = low_latency_frame_size_samples(format);
        Self {
            format,
            chunker: FrameChunker::new(frame_size_samples),
            frame_input: vec![0.0; frame_size_samples],
            frame_output: vec![0.0; frame_size_samples],
            pending_output: VecDeque::with_capacity(frame_size_samples * 2),
        }
    }

    pub fn backend_name(&self) -> &'static str {
        #[cfg(feature = "rnnoise")]
        {
            "rnnoise-placeholder"
        }

        #[cfg(not(feature = "rnnoise"))]
        {
            "bypass-placeholder"
        }
    }

    pub fn frame_size_samples(&self) -> usize {
        self.chunker.frame_size_samples()
    }
}

impl NoiseSuppressor for LowLatencySuppressor {
    fn mode(&self) -> SuppressorMode {
        SuppressorMode::LowLatency
    }

    fn format(&self) -> AudioFrameFormat {
        self.format
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> ClearLineResult<()> {
        if input.len() != output.len() {
            return Err(ClearLineError::BufferSizeMismatch {
                input: input.len(),
                output: output.len(),
            });
        }

        self.chunker.push_samples(input);
        while self.chunker.pop_frame(&mut self.frame_input) {
            // TODO: Replace this frame copy with an RNNoise or RNNoise-like backend.
            copy_samples(&self.frame_input, &mut self.frame_output)?;
            self.pending_output
                .extend(self.frame_output.iter().copied());
        }

        for sample in output {
            *sample = self.pending_output.pop_front().unwrap_or(0.0);
        }

        Ok(())
    }

    fn reset(&mut self) {
        self.chunker.reset();
        self.pending_output.clear();
        self.frame_input.fill(0.0);
        self.frame_output.fill(0.0);
    }
}

#[derive(Debug, Clone)]
pub struct HighQualitySuppressor {
    format: AudioFrameFormat,
}

impl HighQualitySuppressor {
    pub fn new(format: AudioFrameFormat) -> Self {
        Self { format }
    }

    pub fn backend_name(&self) -> &'static str {
        #[cfg(feature = "deepfilternet")]
        {
            "deepfilternet-placeholder"
        }

        #[cfg(not(feature = "deepfilternet"))]
        {
            "bypass-placeholder"
        }
    }
}

impl NoiseSuppressor for HighQualitySuppressor {
    fn mode(&self) -> SuppressorMode {
        SuppressorMode::HighQuality
    }

    fn format(&self) -> AudioFrameFormat {
        self.format
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> ClearLineResult<()> {
        // TODO: Replace with a DeepFilterNet or DeepFilterNet-like high-quality backend.
        copy_samples(input, output)
    }
}

pub fn create_suppressor(
    mode: SuppressorMode,
    format: AudioFrameFormat,
) -> Box<dyn NoiseSuppressor> {
    match mode {
        SuppressorMode::Bypass => Box::new(BypassSuppressor::new(format)),
        SuppressorMode::LowLatency => Box::new(LowLatencySuppressor::new(format)),
        SuppressorMode::HighQuality => Box::new(HighQualitySuppressor::new(format)),
    }
}

fn copy_samples(input: &[f32], output: &mut [f32]) -> ClearLineResult<()> {
    if input.len() != output.len() {
        return Err(ClearLineError::BufferSizeMismatch {
            input: input.len(),
            output: output.len(),
        });
    }

    output.copy_from_slice(input);
    Ok(())
}

fn low_latency_frame_size_samples(format: AudioFrameFormat) -> usize {
    let samples_per_channel = (format.sample_rate_hz() / 100).max(1) as usize;
    samples_per_channel * usize::from(format.channels().max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClearLineError;

    #[test]
    fn bypass_suppressor_copies_samples() {
        let format = AudioFrameFormat::new(48_000, 1);
        let mut suppressor = BypassSuppressor::new(format);
        let input = [0.0, 0.25, -0.5, 1.0];
        let mut output = [0.0; 4];

        suppressor.process(&input, &mut output).unwrap();

        assert_eq!(output, input);
        assert_eq!(suppressor.mode(), SuppressorMode::Bypass);
    }

    #[test]
    fn bypass_suppressor_rejects_mismatched_buffer_lengths() {
        let format = AudioFrameFormat::new(48_000, 1);
        let mut suppressor = BypassSuppressor::new(format);
        let input = [0.0, 0.25];
        let mut output = [0.0; 1];

        let error = suppressor.process(&input, &mut output).unwrap_err();

        assert_eq!(
            error,
            ClearLineError::BufferSizeMismatch {
                input: 2,
                output: 1
            }
        );
    }

    #[test]
    fn placeholder_suppressors_preserve_samples_and_report_modes() {
        let input = [0.1, -0.2, 0.3];

        let mut low_latency = LowLatencySuppressor::new(AudioFrameFormat::new(300, 1));
        let mut low_output = [0.0; 3];
        low_latency.process(&input, &mut low_output).unwrap();
        assert_eq!(low_output, input);
        assert_eq!(low_latency.mode(), SuppressorMode::LowLatency);

        let mut high_quality = HighQualitySuppressor::new(AudioFrameFormat::new(48_000, 1));
        let mut high_output = [0.0; 3];
        high_quality.process(&input, &mut high_output).unwrap();
        assert_eq!(high_output, input);
        assert_eq!(high_quality.mode(), SuppressorMode::HighQuality);
    }

    #[test]
    fn low_latency_suppressor_uses_fixed_frames_with_stable_latency() {
        let format = AudioFrameFormat::new(400, 1);
        let mut suppressor = LowLatencySuppressor::new(format);

        assert_eq!(suppressor.frame_size_samples(), 4);

        let mut first_output = [1.0; 2];
        suppressor.process(&[0.1, 0.2], &mut first_output).unwrap();
        assert_eq!(first_output, [0.0, 0.0]);

        let mut second_output = [0.0; 2];
        suppressor.process(&[0.3, 0.4], &mut second_output).unwrap();
        assert_eq!(second_output, [0.1, 0.2]);

        let mut third_output = [0.0; 2];
        suppressor.process(&[0.5, 0.6], &mut third_output).unwrap();
        assert_eq!(third_output, [0.3, 0.4]);
    }

    #[test]
    fn low_latency_suppressor_reset_clears_pending_frame_state() {
        let format = AudioFrameFormat::new(400, 1);
        let mut suppressor = LowLatencySuppressor::new(format);
        let mut output = [0.0; 2];

        suppressor.process(&[0.1, 0.2], &mut output).unwrap();
        suppressor.process(&[0.3, 0.4], &mut output).unwrap();
        assert_eq!(output, [0.1, 0.2]);

        suppressor.reset();
        suppressor.process(&[0.5, 0.6], &mut output).unwrap();

        assert_eq!(output, [0.0, 0.0]);
    }
}
