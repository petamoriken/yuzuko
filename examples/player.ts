// Plays examples/assets/bipbop-av1.mp4 once. The picture is AV1 and the
// sound is AAC, from https://github.com/SPBTV/video_av1_samples

const window = new Yuzuko.Window({
  title: "Player",
  width: 960,
  height: 540,
});

const ctx = window.surface.getContext("bitmaprenderer")!;

window.surface.objectFit = "fill";
ctx.transferFromImageBitmap(opaqueBitmap());

const sampleUrl = new URL("./assets/bipbop-av1.mp4", import.meta.url);
const LOOKAHEAD = 1.2;
const AUDIO_BURST = 8;
const VIDEO_BURST = 6;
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
// End of the last scheduled slice, in media seconds.
let audioEnd = -1;
let silentOrigin: number | null = null;
let prepared: ImageBitmap | null = null;
let lastFrameAt = 0;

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

// Container timestamps step by whole milliseconds, and codec delay makes
// the first packet shorter than the step to the next one. A slice that
// lands within 30 ms of the previous end continues from that end.
function placeSlice(
  at: number,
  duration: number,
): { start: number; skip: number } | null {
  let start = at;
  let skip = 0;
  if (audioEnd >= 0 && Math.abs(at - audioEnd) < 0.03) {
    if (at < audioEnd) {
      skip = audioEnd - at;
    }
    start = audioEnd;
  }
  if (skip >= duration) {
    return null;
  }
  audioEnd = start + duration - skip;
  return { start, skip };
}

function resumeClock(): void {
  if (clock && clock.state === "suspended") {
    void clock.resume();
  }
}

function mediaTime(): number {
  if (silentOrigin !== null) {
    return (performance.now() - silentOrigin) / 1000;
  }
  if (!started || !clock) {
    return 0;
  }
  return Math.max(0, clock.currentTime - origin);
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

function take(gap: number): void {
  // This bitmap is transferred on the next callback, and that present is
  // scanned out one callback after that. `gap` is the time since the previous
  // callback.
  const time = mediaTime() + gap * 2 + 0.0005;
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
  if (prepared) {
    ctx.transferFromImageBitmap(prepared);
    prepared = null;
  }
  const frame = shown;
  if (!frame || frame === posted) {
    return;
  }
  posted = frame;
  const generation = ++presentGeneration;
  void createImageBitmap(frame).then(
    (bitmap) => {
      if (closed || generation !== presentGeneration) {
        bitmap.close();
        return;
      }
      prepared?.close();
      prepared = bitmap;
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
  prepared?.close();
  prepared = null;
  for (const frame of waiting) {
    frame.close();
  }
  waiting = [];
}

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

  const demuxer = await Yuzuko.demux(bytes);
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

  // 48000 Hz is the Opus playback rate. The container rate is not: an Opus
  // track can say 24000 while every packet decodes at 48000. Opening the
  // context at that container rate underruns a 48000 Hz device and steps
  // through those packets two samples at a time. Other PCM rates are
  // resampled.
  clock = new AudioContext({ sampleRate: 48_000 });
  await clock.suspend();
  if (closed) {
    void clock.close().catch(() => {});
    return;
  }

  // Linux has no AAC decoder. The picture then plays without sound, and an
  // AudioContext clock stays at 0 until a source starts.
  const audible = (await AudioDecoder.isConfigSupported(audioConfig)).supported;
  if (closed) {
    return;
  }

  videoDecoder = new VideoDecoder({
    output: (frame) => {
      if (closed) {
        frame.close();
        return;
      }
      waiting.push(frame);
      if (!audible) {
        silentOrigin ??= performance.now() - frame.timestamp / 1000;
      }
      resumeClock();
    },
    error: (error) => {
      note = error.message;
      resumeClock();
    },
  });
  videoDecoder.configure(videoConfig);

  if (audible) {
    audioDecoder = new AudioDecoder({
      output: (data) => {
        using disposer = new DisposableStack();
        disposer.defer(() => data.close());

        const context = clock;
        if (!context || closed || data.sampleRate === 0) {
          return;
        }

        const at = Math.max(0, seconds(data.timestamp));
        const duration = data.numberOfFrames / data.sampleRate;
        const placed = placeSlice(at, duration);
        if (!placed) {
          return;
        }
        if (!started) {
          started = true;
          origin = context.currentTime - placed.start;
        }
        const when = origin + placed.start;
        const now = context.currentTime;
        if (when + duration - placed.skip <= now) {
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
        let offset = placed.skip;
        if (when < now) {
          offset += now - when;
          startAt = now;
        }
        if (offset >= duration) {
          return;
        }

        const source = new AudioBufferSourceNode(context, { buffer });
        source.connect(context.destination);
        source.onended = () => {
          source.disconnect();
        };
        source.start(startAt, offset);
      },
      error: (error) => {
        note = error.message;
      },
    });
    audioDecoder.configure(audioConfig);
  }

  if (videoDecoder.state !== "configured") {
    note = "A decoder rejected the configuration.";
    return;
  }
  note = "";
}

void main().catch((error: unknown) => {
  note = message(error);
});

window.addEventListener("close", () => {
  shutdown();
});

window.addEventListener("keydown", (event) => {
  if (event.code === "Escape") {
    window.close();
  }
});

window.requestAnimationFrame(function frame(now: number) {
  if (closed) {
    return;
  }
  window.requestAnimationFrame(frame);
  const gap = lastFrameAt === 0 ? 0 : (now - lastFrameAt) / 1000;
  lastFrameAt = now;
  pumpAudio();
  pumpVideo();
  take(gap > 0 && Number.isFinite(gap) ? gap : 0);
  paint();
});
