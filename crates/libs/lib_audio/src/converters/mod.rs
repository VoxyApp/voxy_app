use crate::converters::{
    channel::ChannelConverterTrait,
    resampler::{Resampler, ResamplerTrait},
};
use channel::ChannelConverter;
use vibraudio::core::Channels;

pub mod channel;
pub mod resampler;

#[inline(always)]
pub const fn f32_slice_to_bytes(samples: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(samples.as_ptr() as *const u8, samples.len() * 4) }
}

#[inline(always)]
pub const fn bytes_to_f32_slice(bytes: &[u8]) -> &[f32] {
    unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const f32, bytes.len() / 4) }
}

pub enum PipelineStep {
    Resample(Resampler),
    ChannelConvert(ChannelConverter),
}

impl PipelineStep {
    #[inline(always)]
    fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize {
        match self {
            PipelineStep::ChannelConvert(c) => c.process(input, output),
            PipelineStep::Resample(r) => r.process(input, output),
        }
    }
}

pub struct AudioPipeline {
    steps: Vec<PipelineStep>,
    current_channels: Channels,
    current_sample_rate: usize,
}

impl AudioPipeline {
    #[inline(always)]
    pub fn new(sample_rate: usize, channels: Channels) -> Self {
        Self {
            steps: Vec::new(),
            current_channels: channels,
            current_sample_rate: sample_rate,
        }
    }

    pub fn to_channel(mut self, to: Channels) -> Self {
        if self.current_channels == to {
            // no conversion needed
            return self;
        }

        self.steps
            .push(PipelineStep::ChannelConvert(ChannelConverter::new(
                self.current_channels,
                to,
            )));
        self.current_channels = to;

        self
    }

    pub fn to_sample_rate(mut self, to: usize) -> Self {
        if self.current_sample_rate == to {
            // no conversion needed
            return self;
        }

        let chunk_size = self.current_sample_rate * 20 / 1000;

        self.steps
            .push(PipelineStep::Resample(Resampler::new_with_channels(
                self.current_sample_rate,
                to,
                self.current_channels as usize,
                chunk_size,
            )));
        self.current_sample_rate = to;
        self
    }

    /// Обрабатывает вход через все шаги пайплайна
    /// Возвращает срез с результатом
    pub fn process<'a>(&mut self, input: &[f32], output: &'a mut [f32]) -> Option<&'a mut [f32]> {
        if self.steps.is_empty() {
            let len = input.len().min(output.len());
            output[..len].copy_from_slice(&input[..len]);
            return Some(&mut output[..len]);
        }

        let mut current_start = 0usize;
        let mut current_len = 0usize;
        let mut first = true;

        let steps_len = self.steps.len();
        for (i, step) in self.steps.iter_mut().enumerate() {
            let is_last = i == steps_len - 1;

            let (src_start, src_len, dst_start) = if first {
                (0, input.len(), 0)
            } else {
                (current_start, current_len, current_start + current_len)
            };

            if dst_start >= output.len() {
                tracing::warn!(
                    "[Pipeline] buffer overflow: dst_start={} >= output.len()={}",
                    dst_start,
                    output.len()
                );
                return None;
            }

            let data_ptr = output.as_mut_ptr();

            let src: &[f32] = if first {
                input
            } else {
                unsafe { std::slice::from_raw_parts(data_ptr.add(src_start), src_len) }
            };

            let dst: &mut [f32] = unsafe {
                std::slice::from_raw_parts_mut(data_ptr.add(dst_start), output.len() - dst_start)
            };

            current_len = step.process(src, dst);
            current_start = dst_start;
            first = false;

            if is_last {
                return Some(&mut output[current_start..current_start + current_len]);
            }
        }

        None
    }
}

#[test]
fn test_pipeline_process() {
    let mut pipeline = AudioPipeline::new(44_100, Channels::Stereo)
        .to_channel(Channels::Mono)
        .to_sample_rate(48_000);

    let input = [0.5f32; 1764];
    let mut output = [0.0f32; 8192];

    // Прогрев
    let _ = pipeline.process(&input, &mut output);

    // Реальный тест
    let result = pipeline.process(&input, &mut output).unwrap();
    assert_eq!(result.len(), 960);
    assert!((result[0] - 0.5).abs() < 0.001);
}
