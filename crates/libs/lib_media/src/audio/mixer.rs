use crate::audio::{AudioComponent, codec::OPUS_FRAME_SIZE, kind::AudioStream};
use crate::{Error, Result};
use lib_protocol::Identity;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use vibraudio::ringbuffer::{BufferReader, BufferWriter, create_pair};

pub const TRACK_BUFFER_SIZE: usize = OPUS_FRAME_SIZE * 4;

pub struct MixerTrack {
    #[allow(unused)]
    identity: Identity,
    receiver: AudioStream,
    writer: BufferWriter<TRACK_BUFFER_SIZE, f32>,
    running: Arc<AtomicBool>,
}

impl MixerTrack {
    pub fn new(
        receiver: AudioStream,
        identity: Identity,
        writer: BufferWriter<TRACK_BUFFER_SIZE, f32>,
    ) -> Result<Self> {
        Ok(Self {
            identity,
            receiver,
            writer,
            running: Arc::new(AtomicBool::new(false)),
        })
    }
}

impl AudioComponent for MixerTrack {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        self.running.store(true, Ordering::Relaxed);

        let mut f32_buffer = [0.0f32; TRACK_BUFFER_SIZE];
        while self.running.load(Ordering::Relaxed) {
            if let Ok(frame) = self.receiver.recv() {
                let samples = frame
                    .write_f32_into(&mut f32_buffer[..OPUS_FRAME_SIZE * frame.channels as usize]);

                if samples > 0 {
                    let _ = self.writer.write(&f32_buffer[..samples]);
                }
            }
        }

        self.running.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    fn display_name() -> &'static str {
        "Mixer Track"
    }
}

pub struct IncomingTrack {
    #[allow(unused)]
    identity: Identity,
    reader: BufferReader<TRACK_BUFFER_SIZE, f32>,
    volume: f32,
}

pub struct Mixer {
    tracks: HashMap<Identity, IncomingTrack>,
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            tracks: HashMap::new(),
        }
    }

    pub fn add_track(
        &mut self,
        identity: Identity,
        volume: f32,
    ) -> BufferWriter<TRACK_BUFFER_SIZE, f32> {
        let (writer, reader) = create_pair::<TRACK_BUFFER_SIZE, f32>();

        self.tracks.insert(
            identity,
            IncomingTrack {
                identity,
                reader,
                volume,
            },
        );

        writer
    }

    pub fn remove_track(&mut self, identity: Identity) {
        self.tracks.remove(&identity);
    }

    pub fn mix(&mut self, output: &mut [f32; TRACK_BUFFER_SIZE]) {
        output.fill(0.0);

        for track in self.tracks.values() {
            track.reader.read_add(output, track.volume);
        }
    }
}
