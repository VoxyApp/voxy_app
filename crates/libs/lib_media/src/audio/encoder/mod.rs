use crate::Result;

pub mod opus;

pub trait AudioEncoder {
    fn encode(&mut self, pcm_data: &[f32], output: &mut [u8]) -> Result<usize>;

    fn set_bitrate(&mut self, bitrate: u32) -> Result<()>;

    fn reset_state(&mut self) -> Result<()>;

    fn bitrate(&self) -> u32;

    fn sample_rate(&self) -> u32;

    fn channels(&self) -> u16;
}
