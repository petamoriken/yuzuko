// Plays examples/assets/bipbop-av1.mp4 once. The picture is AV1 and the
// sound is AAC, from https://github.com/SPBTV/video_av1_samples
// (spbtv_sample_bipbop_av1_960x540_25fps.mp4).
//
// Encoded packets stay packed. Each animation frame decodes a stretch of
// audio and video ahead of the clock. The clock stays suspended until the
// first picture, so that picture meets the clock. One AudioData plays as
// its own AudioBufferSourceNode. A changed picture is transferred to the
// bitmaprenderer. decodeAudioData does not accept the AAC packets in this
// file.

const window = new Yuzuko.Window({
  title: "Player",
  width: 960,
  height: 540,
});
const ctx = window.surface.getContext("bitmaprenderer")!;
// The video bitmap is smaller than the window backing store. "contain"
// resamples that gap on the CPU for every present, which keeps the first
// frame from reaching the screen. "fill" stretches in the GPU blit. The
// window and this sample share one aspect ratio.
window.surface.objectFit = "fill";
// A transparent bitmap the size of the window presents as no window.
ctx.transferFromImageBitmap(opaqueBitmap());
const sampleUrl = new URL("./assets/bipbop-av1.mp4", import.meta.url);
const LOOKAHEAD = 1.2;
const AUDIO_BURST = 8;
const VIDEO_BURST = 6;
// An unclosed frame holds a decoder surface. Stop feeding packets before
// that pool runs out.
const MAX_WAITING_FRAMES = 32;

let note = "Loading";
let closed = false;
let videoPackets: EncodedVideoChunk[] = [];
let audioPackets: EncodedAudioChunk[] = [];
let nextVideo = 0;
let nextAudio = 0;
let videoDone = false;
let audioDone = false;
let videoDecoder: VideoDecoder | null = null;
let audioDecoder: AudioDecoder | null = null;
let shown: VideoFrame | null = null;
let posted: VideoFrame | null = null;
let presentGeneration = 0;
let shownTitle = "Player";
let waiting: VideoFrame[] = [];
let clock: AudioContext | null = null;
let origin = 0;
let started = false;

window.addEventListener("close", () => {
  shutdown();
});

window.addEventListener("keydown", (event) => {
  if (event.code === "Escape") {
    window.close();
  }
});

window.requestAnimationFrame(function frame() {
  if (closed) {
    return;
  }
  window.requestAnimationFrame(frame);
  pumpAudio();
  pumpVideo();
  take();
  paint();
});

void main().catch((error: unknown) => {
  note = message(error);
});

async function main(): Promise<void> {
  const response = await fetch(sampleUrl);
  if (!response.ok) {
    note = `The sample could not be read (${response.status}).`;
    return;
  }
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (closed) {
    return;
  }
  const demuxer = Yuzuko.demux(bytes);
  const videoConfig = demuxer.getDecoderConfig("video");
  const audioConfig = demuxer.getDecoderConfig("audio");
  for await (const chunk of demuxer.read("video")) {
    videoPackets.push(chunk);
  }
  for await (const packet of demuxer.read("audio")) {
    audioPackets.push(packet);
  }
  if (closed) {
    return;
  }
  if (videoPackets.length === 0) {
    note = "The file has no video samples.";
    return;
  }
  if (audioPackets.length === 0) {
    note = "The file has no audio samples.";
    return;
  }
  clock = new AudioContext({ sampleRate: audioConfig.sampleRate });
  await clock.suspend();
  if (closed) {
    void clock.close().catch(() => {});
    return;
  }
  videoDecoder = new VideoDecoder({
    output: (frame) => {
      if (closed) {
        frame.close();
        return;
      }
      waiting.push(frame);
      resumeClock();
    },
    error: (error) => {
      note = error.message;
      resumeClock();
    },
  });
  videoDecoder.configure(videoConfig);
  audioDecoder = new AudioDecoder({
    output: schedule,
    error: (error) => {
      note = error.message;
    },
  });
  audioDecoder.configure(audioConfig);
  if (
    videoDecoder.state !== "configured"
    || audioDecoder.state !== "configured"
  ) {
    note = "A decoder rejected the configuration.";
    return;
  }
  note = "";
}

function opaqueBitmap(): ImageBitmap {
  const canvas = new OffscreenCanvas(1, 1);
  const pixels = canvas.getContext("2d")!;
  pixels.fillStyle = "#141820";
  pixels.fillRect(0, 0, 1, 1);
  return canvas.transferToImageBitmap();
}

function message(error: unknown): string {
  if (error instanceof Yuzuko.errors.NotCapable) {
    return "Run with --allow-read=examples/assets/bipbop-av1.mp4.";
  }
  if (error instanceof Error && error.message !== "") {
    return error.message;
  }
  return "The sample could not be read.";
}

function seconds(timestamp: number): number {
  return timestamp / 1_000_000;
}

function resumeClock(): void {
  if (clock && clock.state === "suspended") {
    void clock.resume();
  }
}

function mediaTime(): number {
  if (!started || !clock) {
    return 0;
  }
  return Math.max(0, clock.currentTime - origin);
}

function schedule(data: AudioData): void {
  const context = clock;
  try {
    if (!context || closed || data.sampleRate === 0) {
      return;
    }
    const at = Math.max(0, seconds(data.timestamp));
    const duration = data.numberOfFrames / data.sampleRate;
    if (!started) {
      started = true;
      origin = context.currentTime - at;
    }
    const when = origin + at;
    const now = context.currentTime;
    // A slice that has already ended must not start at "now". Every late
    // slice would overlap, and that graph stops the window.
    if (when + duration <= now) {
      return;
    }
    const buffer = new AudioBuffer({
      length: data.numberOfFrames,
      numberOfChannels: data.numberOfChannels,
      sampleRate: data.sampleRate,
    });
    for (let channel = 0; channel < data.numberOfChannels; channel++) {
      const samples = new Float32Array(data.numberOfFrames);
      data.copyTo(samples, { planeIndex: channel });
      buffer.copyToChannel(samples, channel);
    }
    let startAt = when;
    let offset = 0;
    if (when < now) {
      offset = now - when;
      startAt = now;
    }
    const source = new AudioBufferSourceNode(context, { buffer });
    source.connect(context.destination);
    source.onended = () => {
      source.disconnect();
    };
    source.start(startAt, offset);
  } finally {
    data.close();
  }
}

function pumpAudio(): void {
  const decoder = audioDecoder;
  if (!decoder || decoder.state !== "configured" || audioDone) {
    return;
  }
  const now = mediaTime();
  const horizon = now + LOOKAHEAD;
  while (
    decoder.decodeQueueSize < AUDIO_BURST && nextAudio < audioPackets.length
  ) {
    const packet = audioPackets[nextAudio];
    if (!packet) {
      break;
    }
    const start = seconds(packet.timestamp);
    const duration = packet.duration;
    if (duration != null && start + seconds(duration) <= now) {
      nextAudio += 1;
      continue;
    }
    if (start > horizon) {
      break;
    }
    try {
      decoder.decode(packet);
    } catch (error) {
      note = message(error);
      audioDone = true;
      return;
    }
    nextAudio += 1;
  }
  if (nextAudio < audioPackets.length) {
    return;
  }
  audioDone = true;
  void decoder.flush().catch((error: unknown) => {
    if (!closed) {
      note = message(error);
    }
  });
}

function pumpVideo(): void {
  const decoder = videoDecoder;
  if (!decoder || decoder.state !== "configured" || videoDone) {
    return;
  }
  const horizon = mediaTime() + LOOKAHEAD;
  while (
    decoder.decodeQueueSize < VIDEO_BURST
    && waiting.length + decoder.decodeQueueSize < MAX_WAITING_FRAMES
    && nextVideo < videoPackets.length
  ) {
    const packet = videoPackets[nextVideo];
    if (!packet || seconds(packet.timestamp) > horizon) {
      break;
    }
    try {
      decoder.decode(packet);
    } catch (error) {
      note = message(error);
      videoDone = true;
      resumeClock();
      return;
    }
    nextVideo += 1;
  }
  if (nextVideo < videoPackets.length) {
    return;
  }
  videoDone = true;
  // flush() needs the next chunk to be a keyframe, so this is the only call.
  // A stream that never produces a picture must still let the clock run.
  void decoder.flush().then(
    () => {
      if (!shown && waiting.length === 0) {
        resumeClock();
      }
    },
    (error: unknown) => {
      if (!closed) {
        note = message(error);
      }
      resumeClock();
    },
  );
}

function take(): void {
  const time = mediaTime() + 0.0005;
  const later: VideoFrame[] = [];
  let chosen: VideoFrame | null = null;
  for (const frame of waiting) {
    if (seconds(frame.timestamp) <= time) {
      chosen?.close();
      chosen = frame;
    } else {
      later.push(frame);
    }
  }
  waiting = later;
  if (!chosen) {
    return;
  }
  shown?.close();
  shown = chosen;
}

function paint(): void {
  const nextTitle = note === "" ? "Player" : note;
  if (nextTitle !== shownTitle) {
    shownTitle = nextTitle;
    window.surface.title = nextTitle;
  }
  const frame = shown;
  if (!frame || frame === posted) {
    return;
  }
  posted = frame;
  const generation = ++presentGeneration;
  // Pixels are copied before this promise settles, so a later close of
  // `frame` does not blank the bitmap.
  void createImageBitmap(frame).then(
    (bitmap) => {
      if (closed || generation !== presentGeneration) {
        bitmap.close();
        return;
      }
      ctx.transferFromImageBitmap(bitmap);
    },
    (error: unknown) => {
      if (closed || generation !== presentGeneration) {
        return;
      }
      note = message(error);
    },
  );
}

function shutdown(): void {
  if (closed) {
    return;
  }
  closed = true;
  if (clock && clock.state !== "closed") {
    void clock.close().catch(() => {});
  }
  if (videoDecoder && videoDecoder.state !== "closed") {
    videoDecoder.close();
  }
  if (audioDecoder && audioDecoder.state !== "closed") {
    audioDecoder.close();
  }
  shown?.close();
  shown = null;
  for (const frame of waiting) {
    frame.close();
  }
  waiting = [];
}
