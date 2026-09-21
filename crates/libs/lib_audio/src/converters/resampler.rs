use rubato::{Fft, FixedSync, Resampler as _};

pub trait ResamplerTrait: Send {
    fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize;
    fn chunk_size(&self) -> usize;
    fn reset(&mut self);
}

pub struct Resampler {
    inner: Option<Fft<f32>>,
    channels: usize,
    chunk_size: usize,
    in_rate: usize,
    out_rate: usize,
}

impl Resampler {
    pub fn new_with_channels(
        in_rate: usize,
        out_rate: usize,
        channels: usize,
        chunk_size: usize,
    ) -> Self {
        let inner = if in_rate == out_rate {
            None
        } else {
            let r = Fft::<f32>::new(in_rate, out_rate, chunk_size, 8, channels, FixedSync::Input)
                .expect("Fft new failed");
            Some(r)
        };

        Self {
            inner,
            channels,
            chunk_size,
            in_rate,
            out_rate,
        }
    }
}

impl ResamplerTrait for Resampler {
    fn chunk_size(&self) -> usize {
        self.chunk_size
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize {
        if self.in_rate == self.out_rate {
            let len = input.len().min(output.len());
            output[..len].copy_from_slice(&input[..len]);
            return len;
        }

        let resampler = self.inner.as_mut().unwrap();
        let frames = self.chunk_size.min(input.len() / self.channels);
        let out_max = resampler.output_frames_max();

        let in_adapter =
            audioadapter_buffers::direct::InterleavedSlice::new(input, self.channels, frames)
                .unwrap();

        let mut out_adapter =
            audioadapter_buffers::direct::InterleavedSlice::new_mut(output, self.channels, out_max)
                .unwrap();

        let (_, out_frames) = resampler
            .process_into_buffer(&in_adapter, &mut out_adapter, None)
            .unwrap();

        out_frames * self.channels
    }

    fn reset(&mut self) {
        if let Some(r) = self.inner.as_mut() {
            r.reset();
        }
    }
}
