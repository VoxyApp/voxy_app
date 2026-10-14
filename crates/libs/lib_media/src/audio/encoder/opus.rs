use crate::{
    Error, Result,
    audio::{OPUS_SAMPLE_RATE, encoder::AudioEncoder},
};
use opus_rs::{Application, OpusEncoder as RsOpusEncoder};

#[derive(Debug, Clone)]
pub struct OpusEncoderConfig {
    pub application: Application,
    pub sample_rate: i32,
    pub channels: usize,
}

impl OpusEncoderConfig {
    pub fn new(application: Application, sample_rate: i32, channels: usize) -> Self {
        Self {
            application,
            sample_rate,
            channels,
        }
    }

    pub fn voice_call() -> Self {
        Self {
            application: Application::Voip,
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 1,
        }
    }

    pub fn music_mono() -> Self {
        Self {
            application: Application::Audio,
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 1,
        }
    }

    pub fn music_2ch() -> Self {
        Self {
            application: Application::Audio,
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 2,
        }
    }
}

pub struct OpusEncoder {
    encoder: RsOpusEncoder,
    sample_rate: u32,
    channels: u16,
    bitrate: u32,
    application: Application,
}

impl AudioEncoder for OpusEncoder {
    fn encode(&mut self, pcm_data: &[f32], output: &mut [u8]) -> Result<usize> {
        let frame_size = pcm_data.len() / self.channels as usize;
        self.encoder
            .encode(pcm_data, frame_size, output)
            .map_err(|e| Error::Opus(e))
    }

    #[inline(always)]
    fn set_bitrate(&mut self, bitrate: u32) -> Result<()> {
        self.encoder.bitrate_bps = bitrate as i32;
        self.bitrate = bitrate;
        Ok(())
    }

    #[inline(always)]
    fn reset_state(&mut self) -> Result<()> {
        self.encoder = RsOpusEncoder::new(
            self.sample_rate as i32,
            self.channels as usize,
            self.application,
        )
        .map_err(|e| Error::Opus(e))?;

        self.encoder.bitrate_bps = self.bitrate as i32;
        self.encoder.complexity = 3;
        self.encoder.use_cbr = true;

        Ok(())
    }

    #[inline(always)]
    fn bitrate(&self) -> u32 {
        self.bitrate
    }

    #[inline(always)]
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline(always)]
    fn channels(&self) -> u16 {
        self.channels
    }
}

impl OpusEncoder {
    pub const BITRATE_AUDIO_MONO: i32 = 96000;
    pub const BITRATE_AUDIO_STEREO: i32 = 128000;
    pub const BITRATE_VOIP_MONO: i32 = 24000;
    pub const BITRATE_VOIP_STEREO: i32 = 48000;
    pub const BITRATE_LOWDELAY_MONO: i32 = 32000;
    pub const BITRATE_LOWDELAY_STEREO: i32 = 64000;

    fn determine_default_bitrate(config: &OpusEncoderConfig) -> i32 {
        match config.application {
            Application::Voip => match config.channels {
                1 => Self::BITRATE_VOIP_MONO,
                2 => Self::BITRATE_VOIP_STEREO,
                _ => Self::BITRATE_VOIP_MONO,
            },
            Application::Audio => match config.channels {
                1 => Self::BITRATE_AUDIO_MONO,
                2 => Self::BITRATE_AUDIO_STEREO,
                _ => Self::BITRATE_AUDIO_STEREO,
            },
            Application::RestrictedLowDelay => match config.channels {
                1 => Self::BITRATE_LOWDELAY_MONO,
                2 => Self::BITRATE_LOWDELAY_STEREO,
                _ => Self::BITRATE_LOWDELAY_MONO,
            },
        }
    }

    pub fn max_encoded_size(&self, pcm_samples: usize) -> usize {
        let frame_size = (self.sample_rate as usize * 20) / 1000 * self.channels as usize;
        let frames = (pcm_samples + frame_size - 1) / frame_size;
        frames * 1275
    }

    pub fn new(config: &OpusEncoderConfig) -> Result<Self> {
        let mut encoder =
            RsOpusEncoder::new(config.sample_rate, config.channels, config.application)
                .map_err(|e| Error::Opus(e))?;

        let bitrate = Self::determine_default_bitrate(config) as u32;
        encoder.bitrate_bps = bitrate as i32;
        encoder.complexity = 3;
        encoder.use_cbr = true;

        Ok(Self {
            encoder,
            sample_rate: config.sample_rate as u32,
            channels: config.channels as u16,
            bitrate,
            application: config.application,
        })
    }

    #[inline(always)]
    pub fn default() -> Result<Self> {
        Self::voice_optimized()
    }

    #[inline(always)]
    pub fn voice_optimized() -> Result<Self> {
        Self::new(&OpusEncoderConfig::voice_call())
    }

    #[inline(always)]
    /// FLAC
    pub fn music_high_quality() -> Result<Self> {
        // Создаём с правильным битрейтом сразу
        let config = OpusEncoderConfig {
            application: Application::Audio,
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 2,
        };

        let mut encoder =
            RsOpusEncoder::new(config.sample_rate, config.channels, config.application)
                .map_err(|e| Error::Opus(e))?;

        let bitrate = 160_000; // Музыкальный битрейт

        encoder.bitrate_bps = bitrate as i32;
        encoder.complexity = 10; // Выше качество (0-10)
        encoder.use_cbr = false; // VBR для музыки лучше

        Ok(Self {
            encoder,
            sample_rate: config.sample_rate as u32,
            channels: config.channels as u16,
            bitrate,
            application: config.application,
        })
    }

    /// для большинства audio
    #[inline(always)]
    pub fn music_optimized() -> Result<Self> {
        // Создаём с правильным битрейтом сразу
        let config = OpusEncoderConfig {
            application: Application::Audio,
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 2,
        };

        let mut encoder =
            RsOpusEncoder::new(config.sample_rate, config.channels, config.application)
                .map_err(|e| Error::Opus(e))?;

        let bitrate = 128_000; // Музыкальный битрейт

        encoder.bitrate_bps = bitrate as i32;
        encoder.use_cbr = false; // VBR для музыки лучше
        encoder.complexity = 3; // Выше качество (0-10)

        Ok(Self {
            encoder,
            sample_rate: config.sample_rate as u32,
            channels: config.channels as u16,
            bitrate,
            application: config.application,
        })
    }

    #[inline(always)]
    pub fn set_complexity(&mut self, complexity: u8) -> Result<()> {
        self.encoder.complexity = complexity as i32;
        Ok(())
    }

    #[inline(always)]
    pub fn set_vbr(&mut self, value: bool) -> Result<()> {
        self.encoder.use_cbr = !value;
        Ok(())
    }
}
