#![allow(unused)]

use crate::{
    Result,
    audio::{
        OPUS_CAPTURE_FRAME_SIZE,
        encoder::opus::OpusEncoder,
        kind::AudioPublisher,
        new::{
            mic::MicSource,
            mixer::{MixerReceiver, SubMixerTrack},
            net::{NetReceiver, NetSource, NetworkSender},
            speakers::SpeakersSink,
        },
    },
    clock::ClockWaiter,
};
use lib_bus::Bus;
use lib_protocol::{Identity, Slot, Ssrc, bytes::BytesMut};
use lib_quic::{client::QuicClient, datagram::Datagram, tls::TlsLoader};
use mixer::TRACK_BUFFER_SIZE;
use std::{env, fs::File, io::BufReader, path::Path, thread, time::Duration};
use tracing::info;
use vibraudio::{
    core::{AudioConfig, Channels},
    devices::{Mic, Speakers},
    mp3::decoder::Mp3StreamDecoder,
    ringbuffer::{self, create_pair},
    thread::Priority,
};

pub mod mic;
pub mod mixer;
pub mod net;
pub mod speakers;

pub struct Mp3SourceHandle {
    handle: thread::JoinHandle<Result<()>>,
}

pub struct Mp3Source {
    identity: Identity,
    waiter: ClockWaiter,
    decoder: Mp3StreamDecoder<BufReader<File>>,
    sender: AudioPublisher,
}

impl Mp3Source {
    pub fn new(
        identity: Identity,
        file: File,
        waiter: ClockWaiter,
        sender: AudioPublisher,
    ) -> Self {
        Self {
            identity,
            waiter,
            decoder: Mp3StreamDecoder::new(BufReader::new(file)),
            sender,
        }
    }

    pub fn spawn(mut self) -> Mp3SourceHandle {
        let handle = thread::spawn(move || {
            let capture_frame_size = OPUS_CAPTURE_FRAME_SIZE * Channels::Stereo.as_usize();

            let _accumulator = BytesMut::with_capacity(capture_frame_size * 4 * 3);
            let mut pcm_buffer = [0i16; 1152 * 2];

            loop {
                match self.decoder.decode_next_frame(&mut pcm_buffer) {
                    Ok(_info) => {}
                    Err(vibraudio::core::Error::EndOfInput) => {
                        break;
                    }
                    Err(vibraudio::core::Error::DecodeFailed) => continue,
                    Err(e) => {
                        return Err(crate::Error::Mp3(format!("decode error: {:?}", e)));
                    }
                }
            }

            Ok(())
        });

        Mp3SourceHandle { handle }
    }
}
