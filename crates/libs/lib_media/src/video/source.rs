//! Привязка `vibravidio::devices::Camera` к шине `VideoBus`.
//! По образцу `audio::MicSource`.

use lib_protocol::Identity;
use lib_utils::time::Timestamp;
use vibravidio::core::OwnedFrame;
use vibravidio::ringbuffer::BufferReader;

use super::frame::{ColorSpace, VideoFormat, VideoFrame};
use super::kind::VideoPublisher;

#[cfg(target_arch = "wasm32")]
use lib_utils::runtime::tokio;
#[cfg(not(target_arch = "wasm32"))]
use lib_utils::thread;

use crate::clock::ClockWaiter;

pub struct VideoSourceHandle {
    #[allow(unused)]
    #[cfg(not(target_arch = "wasm32"))]
    handle: thread::JoinHandle<()>,
    #[allow(unused)]
    #[cfg(target_arch = "wasm32")]
    handle: tokio::task::JoinHandle<()>,
}

pub struct VideoSource<const SIZE: usize> {
    identity: Identity,
    waiter: ClockWaiter,
    reader: BufferReader<SIZE, OwnedFrame>,
    sender: VideoPublisher,
}

impl<const SIZE: usize> VideoSource<SIZE> {
    pub fn new(
        identity: Identity,
        waiter: ClockWaiter,
        reader: BufferReader<SIZE, OwnedFrame>,
        sender: VideoPublisher,
    ) -> Self {
        Self {
            identity,
            waiter,
            reader,
            sender,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn(self) -> VideoSourceHandle {
        let handle = thread::spawn(move || {
            let _handle = vibravidio::thread::configure_thread(
                vibravidio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibravidio::thread::MmcssValue::Video,
            );

            let mut seq = 0u32;

            loop {
                if !self.waiter.wait_for_tick() {
                    break;
                }

                let Some(owned) = self.reader.drain_latest() else {
                    continue;
                };

                let frame = VideoFrame {
                    pixels: owned.data,
                    width: owned.info.width,
                    height: owned.info.height,
                    stride: owned.info.stride,
                    format: VideoFormat::from_core(owned.info.format),
                    color: ColorSpace::from_core(owned.info.color),
                    timestamp: Timestamp::unix_micros(),
                    seq,
                    identity: self.identity,
                };
                seq = seq.wrapping_add(1);

                if let Err(e) = self.sender.publish(frame) {
                    tracing::error!("CameraSource: failed to publish: {:?}", e);
                }
            }
        });

        VideoSourceHandle { handle }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn spawn(self) -> VideoSourceHandle {
        let handle = tokio::spawn(async move {
            let mut seq = 0u32;

            loop {
                if !self.waiter.wait_for_tick_async().await {
                    break;
                }

                let Some(owned) = self.reader.read_frame() else {
                    continue;
                };

                let frame = VideoFrame {
                    pixels: owned.data,
                    width: owned.info.width,
                    height: owned.info.height,
                    stride: owned.info.stride,
                    format: VideoFormat::from_core(owned.info.format),
                    color: ColorSpace::from_core(owned.info.color),
                    timestamp: Timestamp::unix_micros(),
                    seq,
                    identity: self.identity,
                };
                seq = seq.wrapping_add(1);

                if let Err(e) = self.sender.publish(frame) {
                    tracing::error!("CameraSource: failed to publish: {:?}", e);
                }
            }
        });

        VideoSourceHandle { handle }
    }
}
