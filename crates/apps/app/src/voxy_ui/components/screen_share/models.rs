//! Data models for the screen-share dialog.
//!
//! Extracted from `dialog.rs` (Step 2.3 of the deslop-modules plan).
//! Pure data types — no egui dependency.

use crate::voxy_ui::components::video::VideoView;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Native60,
    Native30,
    P1080_60,
    P1080_30,
    P720_60,
    P720_30,
}

impl Quality {
    pub const ALL: [Quality; 6] = [
        Quality::Native60,
        Quality::Native30,
        Quality::P1080_60,
        Quality::P1080_30,
        Quality::P720_60,
        Quality::P720_30,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Quality::Native60 => "Native @ 60",
            Quality::Native30 => "Native @ 30",
            Quality::P1080_60 => "1080p @ 60",
            Quality::P1080_30 => "1080p @ 30",
            Quality::P720_60 => "720p @ 60",
            Quality::P720_30 => "720p @ 30",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoSourceKind {
    Monitor,
    Window,
}

impl VideoSourceKind {
    pub fn icon(self) -> &'static str {
        match self {
            VideoSourceKind::Monitor => "MON",
            VideoSourceKind::Window => "WIN",
        }
    }
    pub(crate) fn default_quality(self) -> Quality {
        match self {
            VideoSourceKind::Monitor => Quality::P1080_30,
            VideoSourceKind::Window => Quality::Native30,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VideoSourceEntry {
    pub id: String,
    pub name: String,
    pub kind: VideoSourceKind,
    pub title: String,
    pub quality: Quality,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioTrack {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub gain: f32,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    All,
    Selected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMix {
    Merged,
    Separate,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenAudioSettings {
    pub mode: AudioMode,
    pub mix: AudioMix,
    pub merged_title: String,
    pub merged_gain: f32,
    pub tracks: Vec<AudioTrack>,
}

impl ScreenAudioSettings {
    pub fn new_stub() -> Self {
        Self {
            mode: AudioMode::All,
            mix: AudioMix::Merged,
            merged_title: "Screen Audio".into(),
            merged_gain: 1.0,
            tracks: vec![
                AudioTrack {
                    id: "mic".into(),
                    name: "Микрофон".into(),
                    enabled: true,
                    gain: 1.0,
                    title: "Микрофон".into(),
                },
                AudioTrack {
                    id: "app:spotify".into(),
                    name: "Spotify".into(),
                    enabled: true,
                    gain: 1.0,
                    title: "Spotify".into(),
                },
                AudioTrack {
                    id: "app:chrome".into(),
                    name: "Chrome — YouTube".into(),
                    enabled: false,
                    gain: 1.0,
                    title: "Chrome".into(),
                },
                AudioTrack {
                    id: "app:firefox".into(),
                    name: "Firefox".into(),
                    enabled: false,
                    gain: 1.0,
                    title: "Firefox".into(),
                },
            ],
        }
    }
}

pub struct VideoPlan {
    pub source_id: String,
    pub source_kind: VideoSourceKind,
    pub title: String,
    pub quality: Quality,
}

pub struct ScreenSharePlan {
    pub videos: Vec<VideoPlan>,
    pub audio: ScreenAudioSettings,
}
