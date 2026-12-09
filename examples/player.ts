// Plays examples/assets/bipbop-av1.mp4 once. The picture is AV1 and the
// sound is AAC, from https://github.com/SPBTV/video_av1_samples
// (spbtv_sample_bipbop_av1_960x540_25fps.mp4).
//
// The audio context's currentTime is the clock. The decoder follows it,
// and the sound starts when the first frame is on screen.

const window = new Yuzuko.Window({
  title: "Player",
  width: 960,
  height: 540,
});
const ctx = window.surface.getContext("2d")!;
const sampleUrl = new URL("./assets/bipbop-av1.mp4", import.meta.url);

let note = "Loading";
let closed = false;
let chunks: EncodedVideoChunk[] = [];
let nextChunk = 0;
let flushed = false;
let decoder: VideoDecoder | null = null;
let shown: VideoFrame | null = null;
let waiting: VideoFrame[] = [];
let clock: AudioContext | null = null;
let buffer: AudioBuffer | null = null;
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
  pump();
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
  const config = demuxer.getDecoderConfig("video");
  for await (const chunk of demuxer.read("video")) {
    chunks.push(chunk);
  }
  if (closed) {
    return;
  }
  if (chunks.length === 0) {
    note = "The file has no video samples.";
    return;
  }
  buffer = await decodeAudio(demuxer);
  if (closed) {
    return;
  }
  clock = new AudioContext({ sampleRate: buffer.sampleRate });
  if (closed) {
    void clock.close().catch(() => {});
    return;
  }
  decoder = new VideoDecoder({
    output: (frame) => {
      if (closed) {
        frame.close();
        return;
      }
      waiting.push(frame);
    },
    error: (error) => {
      note = error.message;
    },
  });
  decoder.configure(config);
  if (decoder.state !== "configured") {
    note = "The video decoder rejected the configuration.";
    return;
  }
  note = "";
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

// decodeAudioData does not accept the AAC packets in this file.
async function decodeAudio(demuxer: Yuzuko.Demuxer): Promise<AudioBuffer> {
  const config = demuxer.getDecoderConfig("audio");
  const packets: EncodedAudioChunk[] = [];
  for await (const packet of demuxer.read("audio")) {
    packets.push(packet);
  }
  const parts: AudioData[] = [];
  let failed = "";
  const audio = new AudioDecoder({
    output: (data) => {
      parts.push(data);
    },
    error: (error) => {
      failed = error.message;
    },
  });
  try {
    audio.configure(config);
    for (const packet of packets) {
      audio.decode(packet);
    }
    await audio.flush();
  } finally {
    if (audio.state !== "closed") {
      audio.close();
    }
  }
  if (failed !== "" || parts.length === 0) {
    for (const data of parts) {
      data.close();
    }
    throw new Error(failed !== "" ? failed : "The file has no audio samples.");
  }
  const rate = config.sampleRate;
  const channels = Math.max(1, config.numberOfChannels);
  let length = 1;
  for (const data of parts) {
    const at = Math.round(seconds(data.timestamp) * rate);
    length = Math.max(length, Math.max(at, 0) + data.numberOfFrames);
  }
  const decoded = new AudioBuffer({
    length,
    numberOfChannels: channels,
    sampleRate: rate,
  });
  for (const data of parts) {
    const at = Math.max(0, Math.round(seconds(data.timestamp) * rate));
    const count = Math.min(data.numberOfChannels, channels);
    for (let channel = 0; channel < count; channel++) {
      const samples = new Float32Array(data.numberOfFrames);
      data.copyTo(samples, { planeIndex: channel });
      decoded.copyToChannel(samples, channel, at);
    }
    data.close();
  }
  return decoded;
}

function seconds(timestamp: number): number {
  return timestamp / 1_000_000;
}

function mediaTime(): number {
  if (!started || !clock) {
    return 0;
  }
  return Math.max(0, clock.currentTime - origin);
}

function pump(): void {
  if (!decoder || decoder.state !== "configured" || flushed) {
    return;
  }
  // A few frames ahead of the clock. Decoding the whole file here would
  // stall the picture.
  const horizon = mediaTime() + 0.5;
  while (decoder.decodeQueueSize < 8 && nextChunk < chunks.length) {
    const chunk = chunks[nextChunk];
    if (!chunk || seconds(chunk.timestamp) > horizon) {
      break;
    }
    try {
      decoder.decode(chunk);
    } catch (error) {
      note = message(error);
      flushed = true;
      return;
    }
    nextChunk += 1;
  }
  if (nextChunk < chunks.length) {
    return;
  }
  flushed = true;
  // flush() needs the next chunk to be a keyframe, so this is the only call.
  void decoder.flush().catch((error: unknown) => {
    if (closed) {
      return;
    }
    note = message(error);
  });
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
  play();
}

function play(): void {
  if (started || !clock || !buffer) {
    return;
  }
  started = true;
  origin = clock.currentTime;
  const source = new AudioBufferSourceNode(clock, { buffer });
  source.connect(clock.destination);
  source.start();
}

function paint(): void {
  const width = window.clientWidth;
  const height = window.clientHeight;
  ctx.reset();
  ctx.setTransform(
    window.devicePixelRatio,
    0,
    0,
    window.devicePixelRatio,
    0,
    0,
  );
  ctx.fillStyle = "#141820";
  ctx.fillRect(0, 0, width, height);
  const frame = shown;
  if (frame) {
    const scale = Math.min(
      width / frame.displayWidth,
      height / frame.displayHeight,
    );
    const dw = frame.displayWidth * scale;
    const dh = frame.displayHeight * scale;
    ctx.drawImage(frame, (width - dw) / 2, (height - dh) / 2, dw, dh);
    return;
  }
  if (note === "") {
    return;
  }
  ctx.fillStyle = "#f4f0e6";
  ctx.font = "20px sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(note, width / 2, height / 2);
}

function shutdown(): void {
  if (closed) {
    return;
  }
  closed = true;
  if (clock && clock.state !== "closed") {
    void clock.close().catch(() => {});
  }
  if (decoder && decoder.state !== "closed") {
    decoder.close();
  }
  shown?.close();
  shown = null;
  for (const frame of waiting) {
    frame.close();
  }
  waiting = [];
}
