//! WebCodecs decoders. H.264 stays on the platform hardware decoder.
//! AV1 uses that hardware decoder when it accepts the configuration.

// DIAG: diagnosis branch only.
pub(crate) fn diag(message: std::fmt::Arguments<'_>) {
  let time = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis() % 1_000_000)
    .unwrap_or(0);
  eprintln!("DIAG t={time} {:?} {message}", std::thread::current().id());
}

mod audio;
mod classes;
mod clone;
mod demuxer;
mod error;
mod image_decoder;
mod media;
mod mp4;
mod platform;
mod source;
mod store;
mod video;
mod webm;
mod worker;

use std::sync::Once;

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    clone::register();
    yuzuko_image::install_frame_lookup(classes::lookup_frame);
    yuzuko_core::add_extension(&install);
  });
}

fn install(scope: &mut v8::PinScope) {
  yuzuko_core::brand::register::<classes::VideoFrame>("VideoFrame");
  classes::EncodedVideoChunk::install(scope);
  classes::VideoFrame::install(scope);
  classes::VideoColorSpace::install(scope);
  classes::VideoDecoder::install(scope);
  let video = classes::VideoDecoder::template(scope)
    .get_function(scope)
    .expect("VideoDecoder");
  yuzuko_dom::define_prototype_event_handlers(scope, video, &["dequeue"]);
  classes::EncodedAudioChunk::install(scope);
  classes::AudioData::install(scope);
  classes::AudioDecoder::install(scope);
  let audio = classes::AudioDecoder::template(scope)
    .get_function(scope)
    .expect("AudioDecoder");
  yuzuko_dom::define_prototype_event_handlers(scope, audio, &["dequeue"]);
  image_decoder::ImageDecoder::install(scope);
  image_decoder::install_image_track_list(scope);
  image_decoder::ImageTrack::install(scope);
  demuxer::install(scope);
}
