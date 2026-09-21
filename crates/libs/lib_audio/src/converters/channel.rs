use vibraudio::core::Channels;

pub trait ChannelConverterTrait: Send {
    fn in_channels(&self) -> Channels;
    fn out_channels(&self) -> Channels;

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize;
    fn reset(&mut self);
}

pub struct ChannelConverter {
    in_channels: Channels,
    out_channels: Channels,
}

impl ChannelConverter {
    pub const fn new(in_channels: Channels, out_channels: Channels) -> Self {
        Self {
            in_channels,
            out_channels,
        }
    }
}

impl ChannelConverterTrait for ChannelConverter {
    #[inline(always)]
    fn in_channels(&self) -> Channels {
        self.in_channels
    }

    #[inline(always)]
    fn out_channels(&self) -> Channels {
        self.out_channels
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize {
        match (self.in_channels, self.out_channels) {
            (Channels::Stereo, Channels::Mono) => {
                let len = (input.len() / 2).min(output.len());
                for i in 0..len {
                    // Use -3dB attenuation and add soft clipping
                    let mixed = (input[i * 2] + input[i * 2 + 1]) * 0.5;
                    output[i] = mixed.clamp(-1.0, 1.0);
                }
                len
            }
            (Channels::Mono, Channels::Stereo) => {
                let input_len = input.len();
                let output_len = (input_len * 2).min(output.len());

                // Дублируем моно в оба канала
                for i in 0..input_len {
                    if i * 2 + 1 < output_len {
                        output[i * 2] = input[i];
                        output[i * 2 + 1] = input[i];
                    }
                }
                output_len
            }
            (a, b) if a == b => {
                let len = input.len().min(output.len());
                output[..len].copy_from_slice(&input[..len]);
                len
            }
            _ => {
                let len = input.len().min(output.len());
                output[..len].copy_from_slice(&input[..len]);
                len
            }
        }
    }

    fn reset(&mut self) {}
}
