use crate::bus::kind::AudioPublisher;
use crate::bus::{
    AudioClockWaiter, AudioComponent, AudioPublisherTrait, BaseAudioPublisher, Error, Result,
};
use crate::bus::{AudioFormat, AudioFrame};
use crate::converters::AudioPipeline;
use crate::ext::BytesMutExt;
use lib_protocol::Identity;
use lib_protocol::bytes::BytesMut;
use std::{
    fs::File,
    io::BufReader,
    time::{SystemTime, UNIX_EPOCH},
};
use vibraudio::core::Channels;
use vibraudio::core::Error as CoreError;
use vibraudio::core::sample::Sample;
use vibraudio::mp3::decoder::Mp3StreamDecoder;

pub struct Mp3Publisher {
    base: BaseAudioPublisher,
    decoder: Mp3StreamDecoder<BufReader<File>>,
    sender: AudioPublisher,
    clock: AudioClockWaiter,
    identity: Identity,
}

impl Mp3Publisher {
    pub fn new(
        file: File,
        sender: AudioPublisher,
        clock: AudioClockWaiter,
        identity: Identity,
    ) -> Self {
        Self {
            base: BaseAudioPublisher::new(OPUS_SAMPLE_RATE, Channels::Stereo),
            decoder: Mp3StreamDecoder::new(BufReader::new(file)),
            sender,
            clock,
            identity,
        }
    }
}

impl AudioPublisherTrait for Mp3Publisher {
    fn sample_rate(&self) -> u32 {
        self.base.sample_rate()
    }

    fn channels(&self) -> Channels {
        self.base.channels()
    }
}

impl AudioComponent for Mp3Publisher {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        let samples_per_channel = (self.base.sample_rate() * 20 / 1000) as usize; // 960
        let capture_frame_size = samples_per_channel * self.base.channels() as usize; // 1920

        let mut accumulator = BytesMut::with_capacity(capture_frame_size * 4 * 3);
        let mut seq = 0u32;
        let mut output = [0.0f32; 8192];

        let mut input_buffer = [0.0f32; 4096];
        let mut input_len = 0;

        let mut pipeline: Option<AudioPipeline> = None;
        let mut input_frame_size = 0;

        let mut pcm_buffer = [0i16; 1152 * 2];

        self.base.set_running(true);

        while self.base.is_running() {
            match self.decoder.decode_next_frame(&mut pcm_buffer) {
                Ok(info) => {
                    if pipeline.is_none() {
                        let channels = info.channels;
                        let sample_rate = info.sample_rate as usize;

                        if sample_rate != OPUS_SAMPLE_RATE {
                            pipeline = Some(
                                AudioPipeline::new(sample_rate, channels)
                                    .to_channel(Channels::Stereo)
                                    .to_sample_rate(OPUS_SAMPLE_RATE),
                            );
                        }

                        input_frame_size = (sample_rate as usize * 20 / 1000) * channels.as_usize();
                    }

                    let samples_count = info.samples * info.channels as usize;
                    for i in 0..samples_count {
                        if input_len < input_buffer.len() {
                            input_buffer[input_len] = pcm_buffer[i].to_f32();
                            input_len += 1;
                        }
                    }

                    while input_len >= input_frame_size {
                        if !self.clock.wait_for_tick() {
                            break;
                        }

                        if let Some(ref mut p) = pipeline {
                            if let Some(resampled) =
                                p.process(&input_buffer[..input_frame_size], &mut output)
                            {
                                accumulator.put_f32_slice(resampled);
                            }
                        } else {
                            accumulator.put_f32_slice(&input_buffer[..input_frame_size]);
                        }

                        // Сдвигаем остаток
                        let remaining = input_len - input_frame_size;
                        input_buffer.copy_within(input_frame_size..input_len, 0);
                        input_len = remaining;

                        while accumulator.len() >= capture_frame_size * 4 {
                            let frame_data = accumulator.split_to(capture_frame_size * 4).freeze();

                            let audio_frame = AudioFrame {
                                samples: frame_data,
                                sample_rate: self.base.sample_rate(),
                                channels: self.base.channels(),
                                timestamp: SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .unwrap()
                                    .as_micros() as u64,
                                seq,
                                typ: AudioFormat::F32,
                                identity: self.identity,
                            };
                            seq += 1;

                            let _ = self.sender.publish(audio_frame);
                        }
                    }
                }
                Err(CoreError::EndOfInput) => {
                    self.base.set_running(false);
                    break;
                }
                Err(CoreError::DecodeFailed) => continue,
                Err(e) => return Err(Error::Runtime(format!("decode error: {:?}", e))),
            }
        }

        self.base.set_running(false);
        Ok(())
    }

    fn stop(&mut self) {
        self.base.set_running(false);
    }

    fn is_running(&self) -> bool {
        self.base.is_running()
    }

    fn display_name() -> &'static str {
        "MP3 Publisher"
    }
}
