use lib_protocol::bytes::{Bytes, BytesMut};

use crate::Result;

pub mod opus;

pub trait AudioDecoder {
    fn decode(&mut self, data: &[u8], pcm_output: &mut [f32]) -> Result<usize>;

    fn decode_bytes<const SIZE: usize>(
        &mut self,
        data: &[u8],
        bytes_output: &mut BytesMut,
    ) -> Result<(usize, Bytes)>;

    fn reset_state(&mut self) -> Result<()>;

    fn sample_rate(&self) -> i32;

    fn channels(&self) -> u16;
}
