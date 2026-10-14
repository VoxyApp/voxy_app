use crate::ext::bytes::BytesExt;
use lib_protocol::{Identity, bytes::Bytes};
use vibraudio::core::Channels;

#[derive(Debug, Clone, Copy)]
pub enum AudioFormat {
    F32,
    U8,
}

#[derive(Debug, Clone)]
pub struct AudioFrame {
    pub samples: Bytes,
    pub sample_rate: usize,
    pub channels: Channels,
    pub timestamp: u64,
    pub seq: u32,
    pub typ: AudioFormat,
    pub identity: Identity,
}

impl AudioFrame {
    #[inline(always)]
    pub fn as_f32_slice(&self) -> &[f32] {
        self.samples.as_f32_slice()
    }

    pub fn write_f32_into(&self, buf: &mut [f32]) -> usize {
        assert!(
            matches!(self.typ, AudioFormat::F32),
            "expected f32 audio frame"
        );

        let f32_slice = self.as_f32_slice();
        let copy_len = f32_slice.len().min(buf.len());
        buf[..copy_len].copy_from_slice(&f32_slice[..copy_len]);
        copy_len
    }

    pub const fn sample_count(&self) -> usize {
        match self.typ {
            AudioFormat::F32 => self.samples.len() / 4,
            AudioFormat::U8 => self.samples.len(),
        }
    }
}
