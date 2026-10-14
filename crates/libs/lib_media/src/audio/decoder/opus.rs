use crate::audio::OPUS_SAMPLE_RATE;
use crate::audio::decoder::AudioDecoder;
use crate::ext::bytes::BytesMutExt;
use crate::{Error, Result};
use lib_protocol::bytes::{Bytes, BytesMut};
use opus_rs::OpusDecoder as OpusRsDecoder;

pub struct OpusDecoderConfig {
    pub sample_rate: i32,
    pub channels: usize,
}

impl OpusDecoderConfig {
    pub fn mono_48khz() -> Self {
        Self {
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 1,
        }
    }

    pub fn stereo_48khz() -> Self {
        Self {
            sample_rate: OPUS_SAMPLE_RATE as i32,
            channels: 2,
        }
    }
}

pub struct OpusDecoder {
    decoder: OpusRsDecoder,
    sample_rate: i32,
    channels: u16,
}

impl AudioDecoder for OpusDecoder {
    fn decode_bytes<const SIZE: usize>(
        &mut self,
        data: &[u8],
        bytes_output: &mut BytesMut,
    ) -> Result<(usize, Bytes)> {
        let mut pcm_output = [0.0; SIZE];

        let decoded = self.decode(data, &mut pcm_output)?;

        bytes_output.clear();
        bytes_output.put_f32_slice(&pcm_output[..decoded]);

        Ok((decoded, bytes_output.split().freeze()))
    }

    fn decode(&mut self, data: &[u8], pcm_output: &mut [f32]) -> Result<usize> {
        let frame_size = pcm_output.len() / self.channels as usize;
        self.decoder
            .decode(data, frame_size, pcm_output)
            .map_err(|e| Error::Opus(e))
            .map(|v| v * self.channels as usize)
    }

    #[inline(always)]
    fn reset_state(&mut self) -> Result<()> {
        // OpusDecoder из opus-rs не имеет reset_state, пересоздаём
        self.decoder = OpusRsDecoder::new(self.sample_rate, if self.channels == 2 { 2 } else { 1 })
            .map_err(|e| Error::Opus(e))?;
        Ok(())
    }

    #[inline(always)]
    fn sample_rate(&self) -> i32 {
        self.sample_rate
    }

    #[inline(always)]
    fn channels(&self) -> u16 {
        self.channels
    }
}

impl OpusDecoder {
    pub fn new(config: &OpusDecoderConfig) -> Result<Self> {
        let decoder =
            OpusRsDecoder::new(config.sample_rate, config.channels).map_err(|e| Error::Opus(e))?;

        Ok(Self {
            decoder,
            sample_rate: config.sample_rate,
            channels: config.channels as u16,
        })
    }

    pub fn default() -> Result<Self> {
        Self::new(&OpusDecoderConfig::mono_48khz())
    }
}
