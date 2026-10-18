use crate::audio::{codec::OPUS_FRAME_SIZE, kind::AudioStream};
use lib_protocol::Identity;
use lib_utils::thread;
use std::collections::HashMap;
use vibraudio::ringbuffer::{BufferReader, BufferWriter};

pub const TRACK_BUFFER_SIZE: usize = OPUS_FRAME_SIZE * 4;

pub struct MixerReceiverHandle {
    #[allow(unused)]
    identity: Identity,
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

pub struct MixerReceiver {
    identity: Identity,
    writer: BufferWriter<TRACK_BUFFER_SIZE, f32>,
    receiver: AudioStream,
}

impl MixerReceiver {
    pub fn new(
        identity: Identity,
        writer: BufferWriter<TRACK_BUFFER_SIZE, f32>,
        receiver: AudioStream,
    ) -> Self {
        Self {
            identity,
            writer,
            receiver,
        }
    }

    pub fn spawn(self) -> MixerReceiverHandle {
        let handle = thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                vibraudio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibraudio::thread::MmcssValue::Audio,
            );

            let mut f32_buffer = [0.0f32; TRACK_BUFFER_SIZE];

            while let Ok(frame) = self.receiver.recv() {
                let samples = frame
                    .write_f32_into(&mut f32_buffer[..OPUS_FRAME_SIZE * frame.channels as usize]);

                // 48kHz@2ch -> 48kHz@1ch

                // pipeline (конвертируем в ожидаемый формат миксера)

                if samples > 0 {
                    let _ = self.writer.write(&f32_buffer[..samples]);
                }
            }
        });

        MixerReceiverHandle {
            identity: self.identity,
            handle,
        }
    }
}

pub struct SubMixerTrack {
    pub identity: Identity,
    pub reader: BufferReader<TRACK_BUFFER_SIZE, f32>,
    pub volume: f32,
}

pub struct SubMixer {
    pub tracks: HashMap<Identity, SubMixerTrack>,
}

impl SubMixer {
    pub fn new() -> Self {
        Self {
            tracks: HashMap::new(),
        }
    }

    pub fn mix(&self, output: &mut [f32; TRACK_BUFFER_SIZE]) {
        for track in self.tracks.values() {
            _ = track.reader.read_add(output, track.volume);
        }
    }

    pub fn add_track(&mut self, track: SubMixerTrack) {
        self.tracks.insert(track.identity, track);
    }
}

pub struct Mixer {
    pub mic_mixer: SubMixer,
    // audio_mixer: SubMixer,
    // sfx_mixer: SubMixer,
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            mic_mixer: SubMixer::new(),
        }
    }

    pub fn add_mic(&mut self, track: SubMixerTrack) {
        self.mic_mixer.add_track(track);
    }

    pub fn mix(&self, output: &mut [f32; TRACK_BUFFER_SIZE]) {
        output.fill(0.0);

        self.mic_mixer.mix(output);
        // self.audio_mixer.mix();
        // self.sfx_mixer.mix();
    }
}
