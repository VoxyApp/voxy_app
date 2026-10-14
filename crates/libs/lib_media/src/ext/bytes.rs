use lib_protocol::bytes::{BufMut, Bytes, BytesMut};

#[inline(always)]
pub const fn f32_slice_to_bytes(samples: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(samples.as_ptr() as *const u8, samples.len() * 4) }
}

#[inline(always)]
pub const fn bytes_to_f32_slice(bytes: &[u8]) -> &[f32] {
    unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const f32, bytes.len() / 4) }
}

pub trait BytesExt {
    fn as_f32_slice(&self) -> &[f32];
}

impl BytesExt for Bytes {
    #[inline(always)]
    fn as_f32_slice(&self) -> &[f32] {
        bytes_to_f32_slice(self.as_ref())
    }
}

impl BytesExt for BytesMut {
    #[inline(always)]
    fn as_f32_slice(&self) -> &[f32] {
        bytes_to_f32_slice(self.as_ref())
    }
}

pub trait BytesMutExt: BytesExt {
    fn put_f32_slice(&mut self, samples: &[f32]);
}

impl BytesMutExt for BytesMut {
    #[inline(always)]
    fn put_f32_slice(&mut self, samples: &[f32]) {
        self.put_slice(f32_slice_to_bytes(samples));
    }
}
