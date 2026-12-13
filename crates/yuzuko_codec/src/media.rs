//! One video track and one audio track from a container.
//!
//! `Yuzuko.demux` exposes the first supported track of each kind. Sample
//! bytes stay where the caller stored them. A `Sample` only stores the range.

use crate::mp4::{AudioTrack, Movie, Sample, VideoTrack};

pub(crate) struct Media {
  pub(crate) video: Option<Track>,
  pub(crate) audio: Option<Track>,
}

pub(crate) struct Track {
  pub(crate) codec: String,
  pub(crate) description: Vec<u8>,
  pub(crate) coded_width: u32,
  pub(crate) coded_height: u32,
  pub(crate) sample_rate: u32,
  pub(crate) channels: u32,
  pub(crate) samples: Vec<Sample>,
}

pub(crate) fn from_movie(movie: Movie) -> Media {
  Media {
    video: movie.video.into_iter().next().map(video_track),
    audio: movie.audio.into_iter().next().map(audio_track),
  }
}

fn video_track(track: VideoTrack) -> Track {
  Track {
    codec: track.codec,
    description: track.description,
    coded_width: track.coded_width,
    coded_height: track.coded_height,
    sample_rate: 0,
    channels: 0,
    samples: track.samples,
  }
}

fn audio_track(track: AudioTrack) -> Track {
  Track {
    codec: track.codec,
    description: track.description,
    coded_width: 0,
    coded_height: 0,
    sample_rate: track.sample_rate,
    channels: track.channels,
    samples: track.samples,
  }
}
