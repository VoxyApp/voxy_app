use crate::converters;
use lib_protocol::bytes::{BufMut, Bytes, BytesMut};

pub trait BytesExt {
    fn as_f32_slice(&self) -> &[f32];
}

impl BytesExt for Bytes {
    #[inline(always)]
    fn as_f32_slice(&self) -> &[f32] {
        converters::bytes_to_f32_slice(self.as_ref())
    }
}

impl BytesExt for BytesMut {
    #[inline(always)]
    fn as_f32_slice(&self) -> &[f32] {
        converters::bytes_to_f32_slice(self.as_ref())
    }
}

pub trait BytesMutExt: BytesExt {
    fn put_f32_slice(&mut self, samples: &[f32]);
}

impl BytesMutExt for BytesMut {
    #[inline(always)]
    fn put_f32_slice(&mut self, samples: &[f32]) {
        self.put_slice(converters::f32_slice_to_bytes(samples));
    }
}
