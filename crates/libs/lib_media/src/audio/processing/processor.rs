use nnnoiseless::DenoiseState;

use crate::audio::OPUS_SAMPLE_RATE;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    /// High-Pass фильтр (обрезает низкие частоты)
    HighPass {
        cutoff_hz: f32,
    },
    /// Transient Suppressor (сглаживает резкие скачки)
    Transient {
        threshold: f32,
        reduction: f32,
    },
    /// Peak Limiter (давит удары по микрофону)
    Limiter {
        threshold: f32,
    },
    /// Noise Gate (отсекает тихие шумы)
    NoiseGate {
        threshold: f32,
        attack: f32,
        release: f32,
    },
    Denoise(f32),
    Compressor {
        threshold: f32,
        ratio: f32,
        attack: f32,
        release: f32,
        makeup_gain: f32,
    },
}

pub struct MicrophoneProcessor {
    sample_rate: f32,
    effects: Vec<Effect>,

    // High-Pass состояние
    hp_prev_input: f32,
    hp_prev_output: f32,
    hp_alpha: f32,

    // Transient состояние
    prev_sample: f32,

    // Noise Gate состояние
    current_gain: f32,

    // Denoise (RNNoise)
    rnnoise: Option<Box<DenoiseState<'static>>>,
    rnnoise_out: [f32; DenoiseState::FRAME_SIZE],
    rnnoise_scaled: [f32; DenoiseState::FRAME_SIZE],

    compressor_envelope: f32,
}

impl MicrophoneProcessor {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            effects: Vec::new(),

            hp_prev_input: 0.0,
            hp_prev_output: 0.0,
            hp_alpha: 0.0,

            prev_sample: 0.0,

            current_gain: 1.0,

            rnnoise: None,
            rnnoise_out: [0_f32; DenoiseState::FRAME_SIZE],
            rnnoise_scaled: [0_f32; DenoiseState::FRAME_SIZE],

            compressor_envelope: 0.0,
        }
    }

    /// Добавить эффект
    pub fn with_effect(mut self, effect: Effect) -> Self {
        self.add_effect(effect);
        self
    }

    /// Добавить несколько эффектов
    pub fn with_effects(mut self, effects: &[Effect]) -> Self {
        for &effect in effects {
            self.add_effect(effect);
        }
        self
    }

    fn add_effect(&mut self, effect: Effect) {
        match effect {
            Effect::Denoise(wet) if wet < 0.0 || wet > 1.0 => {
                panic!("WET must be in range [0.0, 1.0], got {}", wet);
            }
            Effect::HighPass { cutoff_hz } => {
                let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff_hz);
                let dt = 1.0 / self.sample_rate;
                self.hp_alpha = rc / (rc + dt);
            }
            _ => {}
        }
        self.effects.push(effect);
    }

    /// Готовые пресеты
    pub fn disabled() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32)
    }

    pub fn light() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effects(&[
            Effect::HighPass { cutoff_hz: 100.0 },
            Effect::Limiter { threshold: 0.95 },
            Effect::NoiseGate {
                threshold: 0.003,
                attack: 0.1,
                release: 0.05,
            },
        ])
    }

    pub fn medium() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effects(&[
            Effect::HighPass { cutoff_hz: 120.0 },
            Effect::Transient {
                threshold: 0.25,
                reduction: 0.3,
            },
            Effect::Limiter { threshold: 0.85 },
            Effect::NoiseGate {
                threshold: 0.005,
                attack: 0.05,
                release: 0.02,
            },
        ])
    }

    pub fn aggressive() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effects(&[
            Effect::HighPass { cutoff_hz: 150.0 },
            Effect::Transient {
                threshold: 0.15,
                reduction: 0.2,
            },
            Effect::Limiter { threshold: 0.7 },
            Effect::NoiseGate {
                threshold: 0.01,
                attack: 0.03,
                release: 0.01,
            },
        ])
    }

    pub fn anti_knock() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effects(&[
            Effect::HighPass { cutoff_hz: 130.0 },
            Effect::Limiter { threshold: 0.75 },
        ])
    }

    pub fn denoise_only() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effect(Effect::Denoise(0.7))
    }

    pub fn voice_optimized() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effects(&[
            Effect::HighPass { cutoff_hz: 80.0 },
            Effect::Denoise(0.5),
            Effect::Compressor {
                threshold: 0.15,
                ratio: 4.0,
                attack: 0.01,
                release: 0.1,
                makeup_gain: 2.0,
            },
            Effect::Limiter { threshold: 0.95 },
        ])
    }

    pub fn denoise_plus() -> Self {
        Self::new(OPUS_SAMPLE_RATE as f32).with_effects(&[
            Effect::HighPass { cutoff_hz: 80.0 },
            Effect::Denoise(0.5),
            Effect::Limiter { threshold: 0.95 },
        ])
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for i in 0..self.effects.len() {
            match self.effects[i] {
                Effect::Denoise(wet) => self.process_denoise(samples, wet),
                Effect::Compressor {
                    threshold,
                    ratio,
                    attack,
                    release,
                    makeup_gain,
                } => {
                    self.process_compressor(samples, threshold, ratio, attack, release, makeup_gain)
                }
                Effect::HighPass { .. } => self.process_high_pass(samples),
                Effect::Transient {
                    threshold,
                    reduction,
                } => self.process_transient(samples, threshold, reduction),
                Effect::Limiter { threshold } => self.process_limiter(samples, threshold),
                Effect::NoiseGate {
                    threshold,
                    attack,
                    release,
                } => self.process_noise_gate(samples, threshold, attack, release),
            }
        }
    }

    fn process_compressor(
        &mut self,
        samples: &mut [f32],
        threshold: f32,   // Порог сжатия (0.0-1.0), например 0.3
        ratio: f32,       // Степень сжатия, например 4.0
        attack: f32,      // Время атаки, например 0.01
        release: f32,     // Время восстановления, например 0.1
        makeup_gain: f32, // Усиление после сжатия, например 2.0
    ) {
        for sample in samples.iter_mut() {
            let level = sample.abs();

            if level > threshold {
                // Сжимаем: всё что выше порога — делим на ratio
                let above = level - threshold;
                let compressed = threshold + above / ratio;
                let gain = compressed / level;

                // Плавная атака/релиз
                if gain < self.compressor_envelope {
                    self.compressor_envelope += attack * (gain - self.compressor_envelope);
                } else {
                    self.compressor_envelope += release * (gain - self.compressor_envelope);
                }
            } else {
                // Ниже порога — не сжимаем, но применяем makeup gain
                self.compressor_envelope += release * (1.0 - self.compressor_envelope);
            }

            *sample *= self.compressor_envelope * makeup_gain;
        }
    }

    fn process_denoise(&mut self, samples: &mut [f32], wet: f32) {
        let rnnoise = self.rnnoise.get_or_insert_with(|| DenoiseState::new());

        // RNNoise ожидает ровно FRAME_SIZE (480) семплов
        // Подаём по 480, сохраняя состояние между вызовами
        for chunk in samples.chunks_exact_mut(DenoiseState::FRAME_SIZE) {
            for (i, &sample) in chunk.iter().enumerate() {
                self.rnnoise_scaled[i] = sample * 32768.0;
            }

            rnnoise.process_frame(&mut self.rnnoise_out, &self.rnnoise_scaled);

            for (i, sample) in chunk.iter_mut().enumerate() {
                let denoised = self.rnnoise_out[i] / 32768.0;
                *sample = (*sample * (1.0 - wet)) + (denoised * wet);
            }
        }
    }

    fn process_high_pass(&mut self, samples: &mut [f32]) {
        for sample in samples.iter_mut() {
            let input = *sample;
            *sample = self.hp_alpha * (self.hp_prev_output + input - self.hp_prev_input);
            self.hp_prev_input = input;
            self.hp_prev_output = *sample;
        }
    }

    fn process_transient(&mut self, samples: &mut [f32], threshold: f32, reduction: f32) {
        for sample in samples.iter_mut() {
            let diff = *sample - self.prev_sample;
            if diff.abs() > threshold {
                *sample = self.prev_sample + diff * reduction;
            }
            self.prev_sample = *sample;
        }
    }

    fn process_limiter(&mut self, samples: &mut [f32], threshold: f32) {
        for sample in samples.iter_mut() {
            if sample.abs() > threshold {
                *sample = sample.signum() * threshold;
            }
        }
    }

    fn process_noise_gate(
        &mut self,
        samples: &mut [f32],
        threshold: f32,
        attack: f32,
        release: f32,
    ) {
        let rms = (samples.iter().map(|&x| x * x).sum::<f32>() / samples.len() as f32).sqrt();

        if rms > threshold {
            self.current_gain = (self.current_gain + attack).min(1.0);
        } else {
            self.current_gain = (self.current_gain - release).max(0.0);
        }

        for sample in samples.iter_mut() {
            *sample *= self.current_gain;
        }
    }
}
