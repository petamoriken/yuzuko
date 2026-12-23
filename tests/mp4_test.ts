function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

const NOT_BUFFER = "The media data is not a BufferSource";
const DETACHED = "The media data is detached";
const EMPTY = "The media data is empty";
const INVALID = "The MP4 file is not a valid container";
const NO_MOVIE = "The MP4 file has no movie";
const BAD_TYPE = "The media type is not video or audio";
const NO_AUDIO = "The file has no audio track";
const NO_SAMPLES = "The track has no samples";
const NOT_FINITE = "The time is not a finite number";
const NEGATIVE = "The time is negative";
const OUT_OF_RANGE = "The time is out of range";
const WEBM_INVALID = "The WebM file is not a valid container";
const WEBM_LACED = "Laced WebM blocks are not supported";
const WEBM_NO_TRACK = "The WebM file has no VP9, AV1, Opus, or Vorbis track";
const WEBM_NO_AV1C = "The WebM AV1 track has no av1C";

function thrown(run: () => unknown): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }
  throw new Error("expected a throw");
}

function throws(run: () => unknown, name: string, message: string): void {
  const error = thrown(run);
  assert(error instanceof Error, "error");
  assert(error.name === name, error.name);
  assert(error.message === message, error.message);
}

async function rejects(
  run: () => Promise<unknown>,
  name: string,
  message: string,
): Promise<void> {
  const error = await run().then(
    () => {
      throw new Error("expected a rejection");
    },
    (error: unknown) => error,
  );
  assert(error instanceof Error, "error");
  assert(error.name === name, error.name);
  assert(error.message === message, error.message);
}

async function readChunks<T>(stream: ReadableStream<T>): Promise<T[]> {
  const reader = stream.getReader();
  const chunks: T[] = [];
  for (;;) {
    const step = await reader.read();
    if (step.done) {
      return chunks;
    }
    chunks.push(step.value);
  }
}

async function progressive(): Promise<Uint8Array> {
  const url = new URL("./fixtures/media/progressive.mp4", import.meta.url);
  return new Uint8Array(await (await fetch(url)).arrayBuffer());
}

function bytes(chunk: EncodedVideoChunk | EncodedAudioChunk): number[] {
  const copy = new Uint8Array(chunk.byteLength);
  chunk.copyTo(copy);
  return [...copy];
}

function descriptionBytes(
  description: AllowSharedBufferSource | undefined,
): Uint8Array {
  assert(description instanceof Uint8Array, "description");
  return description;
}

Yuzuko.test("demux is installed on Yuzuko", async () => {
  assert(Yuzuko.demux.length === 1, "demux length");
  assert(Yuzuko.Demuxer.prototype.getDecoderConfig.length === 1, "config");
  assert(Yuzuko.Demuxer.prototype.seek.length === 2, "seek length");
  assert(Yuzuko.Demuxer.prototype.read.length === 1, "read length");
  // @ts-expect-error Demuxer is not a global.
  assert(globalThis.Demuxer === undefined, "not global");
  // @ts-expect-error demux is not a global.
  assert(globalThis.demux === undefined, "demux not global");
  // @ts-expect-error there is no constructor
  throws(() => new Yuzuko.Demuxer(), "TypeError", "Illegal constructor");
  throws(
    () => Yuzuko.Demuxer.prototype.seek.call({}, "audio", 0),
    "TypeError",
    "illegal invocation",
  );
  throws(
    () => Yuzuko.Demuxer.prototype.getDecoderConfig.call({}, "audio"),
    "TypeError",
    "illegal invocation",
  );
});

Yuzuko.test("demux reads a progressive MP4 file", async () => {
  const encoded = await progressive();
  const source = encoded.slice();
  const demuxer = await Yuzuko.demux(source);
  assert(demuxer instanceof Yuzuko.Demuxer, "demuxer");

  const video = demuxer.getDecoderConfig("video");
  assert(video.codec === "avc1.42E01E", video.codec);
  assert(video.codedWidth === 16, "width");
  assert(video.codedHeight === 32, "height");
  const avcC = descriptionBytes(video.description);
  assert(
    [...avcC].join() === "1,66,224,30,255,225,0,1,103,1,0,1,104",
    "avcC",
  );
  avcC[0] = 0;
  const fresh = descriptionBytes(
    demuxer.getDecoderConfig("video").description,
  );
  assert(fresh[0] === 1, "fresh avcC");
  assert(demuxer.getDecoderConfig("video") !== video, "new config");

  const videoChunks = await readChunks(demuxer.read("video"));
  assert(videoChunks.length === 2, "video samples");
  assert(videoChunks[0] instanceof EncodedVideoChunk, "video chunk");
  assert(videoChunks[0]!.type === "key", "key");
  assert(videoChunks[1]!.type === "delta", "delta");
  assert(videoChunks[0]!.timestamp === 0, "video timestamp 0");
  assert(videoChunks[1]!.timestamp === 40000, "video timestamp 1");
  assert(videoChunks[0]!.duration === 40000, "video duration 0");
  assert(videoChunks[1]!.duration === 40000, "video duration 1");
  assert(bytes(videoChunks[0]!).join() === "0,0,0,1,101", "key bytes");
  assert(bytes(videoChunks[1]!).join() === "0,0,0,1,65", "delta bytes");
  const again = await readChunks(demuxer.read("video"));
  assert(again[0] !== videoChunks[0], "new chunk");
  assert(bytes(again[0]!).join() === "0,0,0,1,101", "same key");

  const audio = demuxer.getDecoderConfig("audio");
  assert(audio.codec === "mp4a.40.2", audio.codec);
  assert(audio.sampleRate === 44100, "rate");
  assert(audio.numberOfChannels === 2, "channels");
  assert([...descriptionBytes(audio.description)].join() === "18,16", "asc");
  const audioChunks = await readChunks(demuxer.read("audio"));
  assert(audioChunks.length === 3, "audio samples");
  for (const chunk of audioChunks) {
    assert(
      chunk instanceof EncodedAudioChunk && chunk.type === "key",
      "audio key",
    );
  }
  assert(audioChunks[0]!.timestamp === 0, "audio timestamp 0");
  assert(audioChunks[1]!.timestamp === 23219, "audio timestamp 1");
  assert(audioChunks[2]!.timestamp === 46439, "audio timestamp 2");
  assert(audioChunks[0]!.duration === 23219, "audio duration 0");
  assert(audioChunks[1]!.duration === 23219, "audio duration 1");
  assert(audioChunks[2]!.duration === 23219, "audio duration 2");
  assert(bytes(audioChunks[0]!).join() === "17,34", "aac 0");
  assert(bytes(audioChunks[1]!).join() === "51,68,85", "aac 1");
  assert(bytes(audioChunks[2]!).join() === "102", "aac 2");

  source.fill(0);
  assert(bytes(videoChunks[0]!).join() === "0,0,0,1,101", "kept");
  assert(bytes(demuxer.seek("video", 0)).join() === "0,0,0,1,101", "kept seek");

  const wrapped = new Uint8Array(encoded.byteLength + 4);
  wrapped.set(encoded, 4);
  const view = new DataView(wrapped.buffer, 4, encoded.byteLength);
  const fromView = await Yuzuko.demux(view);
  const viewAudio = await readChunks(fromView.read("audio"));
  assert(viewAudio[2]!.timestamp === 46439, "dataview");

  const shared = new SharedArrayBuffer(encoded.byteLength);
  new Uint8Array(shared).set(encoded);
  const fromShared = await readChunks(
    (await Yuzuko.demux(shared)).read("video"),
  );
  assert(fromShared.length === 2, "shared");

  const named = { toString: () => "audio" };
  assert(
    demuxer.getDecoderConfig(named as "audio").codec === "mp4a.40.2",
    "toString",
  );
  const hook = {
    toString() {
      throw new TypeError("hook");
    },
  };
  const hooked = thrown(() =>
    demuxer.getDecoderConfig(hook as unknown as "video")
  );
  assert(hooked instanceof TypeError && hooked.message === "hook", "thrown");

  // @ts-expect-error demux requires a buffer.
  await rejects(() => Yuzuko.demux(), "TypeError", NOT_BUFFER);
  // @ts-expect-error null is not a buffer.
  await rejects(() => Yuzuko.demux(null), "TypeError", NOT_BUFFER);
  // @ts-expect-error a number is not a buffer.
  await rejects(() => Yuzuko.demux(1), "TypeError", NOT_BUFFER);
  // @ts-expect-error a string is not a buffer.
  await rejects(() => Yuzuko.demux("mp4"), "TypeError", NOT_BUFFER);
  const empty = await Yuzuko.demux(new Uint8Array()).catch(
    (error: unknown) => error,
  );
  assert(empty instanceof DOMException, "empty type");
  await rejects(() => Yuzuko.demux(new Uint8Array()), "EncodingError", EMPTY);
  await rejects(
    () => Yuzuko.demux(new Uint8Array([0, 0, 0, 1])),
    "EncodingError",
    INVALID,
  );
  const copy = encoded.slice();
  structuredClone(copy.buffer, { transfer: [copy.buffer] });
  await rejects(() => Yuzuko.demux(copy), "TypeError", DETACHED);
  await rejects(
    () => Yuzuko.demux(Uint8Array.of(0x1a, 0x45, 0xdf, 0xa3)),
    "EncodingError",
    WEBM_INVALID,
  );
});

Yuzuko.test("demux seek and read select samples by time", async () => {
  const demuxer = await Yuzuko.demux(await progressive());
  // @ts-expect-error seek requires a time.
  throws(() => demuxer.seek("video"), "TypeError", "Not enough arguments");
  // @ts-expect-error getDecoderConfig requires a type.
  throws(() => demuxer.getDecoderConfig(), "TypeError", "Not enough arguments");
  // @ts-expect-error the type is video or audio.
  throws(() => demuxer.getDecoderConfig("text"), "TypeError", BAD_TYPE);
  // @ts-expect-error the type is video or audio.
  throws(() => demuxer.seek("text", 0), "TypeError", BAD_TYPE);
  throws(() => demuxer.seek("video", Number.NaN), "TypeError", NOT_FINITE);
  throws(() => demuxer.seek("video", -1), "RangeError", NEGATIVE);
  throws(() => demuxer.seek("video", 1e20), "RangeError", OUT_OF_RANGE);
  throws(() => demuxer.read("audio", -0.1), "RangeError", NEGATIVE);
  const timeHook = {
    valueOf() {
      throw new TypeError("time hook");
    },
  };
  const thrownTime = thrown(() =>
    demuxer.seek("video", timeHook as unknown as number)
  );
  assert(
    thrownTime instanceof TypeError && thrownTime.message === "time hook",
    "valueOf",
  );

  const atDelta = demuxer.seek("video", 0.04);
  assert(atDelta.type === "key" && atDelta.timestamp === 0, "video key");
  const atAudio = demuxer.seek("audio", 0.03);
  assert(atAudio.timestamp === 23219, "audio before");
  const pastVideo = demuxer.seek("video", 10);
  assert(pastVideo.timestamp === 0 && pastVideo.type === "key", "past video");
  const pastAudio = demuxer.seek("audio", 10);
  assert(pastAudio.timestamp === 46439, "past audio");
  assert(demuxer.seek("video", -0).timestamp === 0, "negative zero");
  const hookedTime = { valueOf: () => 0.04 };
  assert(demuxer.seek("video", hookedTime as number).timestamp === 0, "hooked");

  const opened = await readChunks(demuxer.read("video", 0, 0.03));
  assert(opened.length === 1 && opened[0]!.timestamp === 0, "video end");
  const fromDelta = await readChunks(demuxer.read("video", 0.03));
  assert(
    fromDelta.map((chunk) => chunk.timestamp).join() === "0,40000",
    "video preroll",
  );
  const exact = await readChunks(demuxer.read("video", 0.04, 0.04));
  assert(exact.length === 1 && exact[0]!.type === "key", "end excludes");
  const audioFrom = await readChunks(demuxer.read("audio", 0.03));
  assert(
    audioFrom.map((chunk) => chunk.timestamp).join() === "23219,46439",
    "audio start",
  );
  const audioUntil = await readChunks(demuxer.read("audio", 0.03, 0.04));
  assert(
    audioUntil.length === 1 && audioUntil[0]!.timestamp === 23219,
    "audio end",
  );
  const throughZero = await readChunks(demuxer.read("video", 0, 0));
  assert(throughZero.length === 2, "end zero");
  const throughNull = await readChunks(
    demuxer.read("video", undefined, null as unknown as number),
  );
  assert(throughNull.length === 2, "end null");
});

function u16(value: number): Uint8Array {
  const out = new Uint8Array(2);
  new DataView(out.buffer).setUint16(0, value);
  return out;
}

function u32(value: number): Uint8Array {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, value);
  return out;
}

function i32(value: number): Uint8Array {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setInt32(0, value);
  return out;
}

function ascii(text: string): Uint8Array {
  const out = new Uint8Array(text.length);
  for (let index = 0; index < text.length; index++) {
    out[index] = text.charCodeAt(index);
  }
  return out;
}

function concat(...parts: Uint8Array[]): Uint8Array {
  let size = 0;
  for (const part of parts) {
    size += part.length;
  }
  const out = new Uint8Array(size);
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}

function box(type: string, payload: Uint8Array): Uint8Array {
  const out = new Uint8Array(8 + payload.length);
  new DataView(out.buffer).setUint32(0, out.length);
  out.set(ascii(type), 4);
  out.set(payload, 8);
  return out;
}

function full(type: string, body: Uint8Array): Uint8Array {
  return box(type, concat(new Uint8Array(4), body));
}

function fullFlags(
  type: string,
  flags: number,
  body: Uint8Array,
): Uint8Array {
  const head = new Uint8Array(4);
  head[1] = (flags >> 16) & 0xff;
  head[2] = (flags >> 8) & 0xff;
  head[3] = flags & 0xff;
  return box(type, concat(head, body));
}

function emptyVideo(id: number): Uint8Array {
  const visual = new Uint8Array(78);
  visual[7] = 1;
  const view = new DataView(visual.buffer);
  view.setUint16(24, 16);
  view.setUint16(26, 32);
  const avcc = Uint8Array.of(
    1,
    0x42,
    0xe0,
    0x1e,
    0xff,
    0xe1,
    0,
    1,
    0x67,
    1,
    0,
    1,
    0x68,
  );
  const entry = box("avc1", concat(visual, box("avcC", avcc)));
  const tables = concat(
    full("stsd", concat(u32(1), entry)),
    full("stsz", concat(u32(0), u32(0))),
  );
  const handler = new Uint8Array(21);
  handler.set(ascii("vide"), 4);
  const mdia = concat(
    full("mdhd", concat(u32(0), u32(0), u32(1000), u32(0), u16(0), u16(0))),
    full("hdlr", handler),
    box("minf", box("stbl", tables)),
  );
  return box(
    "trak",
    concat(full("tkhd", concat(new Uint8Array(8), u32(id))), box("mdia", mdia)),
  );
}

function fragmentedMovie(): {
  moov: Uint8Array;
  moof: Uint8Array;
  media: Uint8Array;
} {
  const tfhd = fullFlags("tfhd", 0x020000, u32(1));
  const flags = 0x000001 | 0x000004 | 0x000200 | 0x000400;
  const trunBody = (dataOffset: number) => {
    const body = concat(
      u32(2),
      i32(0),
      u32(0),
      u32(5),
      u32(0),
      u32(5),
      u32(0x00010000),
    );
    new DataView(body.buffer).setInt32(4, dataOffset);
    return body;
  };
  const trunLength = fullFlags("trun", flags, trunBody(0)).length;
  const moofLength = 16 + tfhd.length + trunLength;
  const trun = fullFlags("trun", flags, trunBody(moofLength + 8));
  const moof = box("moof", box("traf", concat(tfhd, trun)));
  assert(moof.length === moofLength, "moof length");
  const moov = box(
    "moov",
    concat(
      emptyVideo(1),
      box(
        "mvex",
        full("trex", concat(u32(1), u32(1), u32(40), u32(0), u32(0))),
      ),
    ),
  );
  const media = Uint8Array.of(0, 0, 0, 1, 0x65, 0, 0, 0, 1, 0x41);
  return { moov, moof, media };
}

Yuzuko.test("demux reads samples from a fragmented MP4 file", async () => {
  await rejects(
    () => Yuzuko.demux(box("moof", new Uint8Array())),
    "EncodingError",
    NO_MOVIE,
  );
  const { moov, moof, media } = fragmentedMovie();
  const file = concat(moov, moof, box("mdat", media));
  const demuxer = await Yuzuko.demux(file);
  const chunks = await readChunks(demuxer.read("video"));
  assert(chunks.length === 2, "samples");
  assert(chunks[1]!.type === "delta", "delta");
  assert(chunks[0]!.type === "key", "key");
  assert(chunks[0]!.timestamp === 0, "timestamp 0");
  assert(chunks[1]!.timestamp === 40000, "timestamp 1");
  assert(chunks[0]!.duration === 40000, "duration");
  assert(bytes(chunks[0]!).join() === "0,0,0,1,101", "key bytes");
  assert(bytes(chunks[1]!).join() === "0,0,0,1,65", "delta bytes");
  assert(demuxer.seek("video", 0) !== demuxer.seek("video", 0), "new seek");

  const early = concat(moof, box("mdat", media), moov);
  const earlyChunks = await readChunks(
    (await Yuzuko.demux(early)).read("video"),
  );
  assert(bytes(earlyChunks[0]!).join() === "0,0,0,1,101", "early key");
  assert(bytes(earlyChunks[1]!).join() === "0,0,0,1,65", "early delta");
});

Yuzuko.test("an empty track can be configured and read", async () => {
  const demuxer = await Yuzuko.demux(box("moov", emptyVideo(1)));
  const video = demuxer.getDecoderConfig("video");
  assert(video.codec === "avc1.42E01E", video.codec);
  assert(video.codedWidth === 16 && video.codedHeight === 32, "size");
  throws(() => demuxer.seek("video", 0), "EncodingError", NO_SAMPLES);
  throws(() => demuxer.getDecoderConfig("audio"), "EncodingError", NO_AUDIO);
  throws(() => demuxer.seek("audio", 0), "EncodingError", NO_AUDIO);
  throws(() => demuxer.read("audio"), "EncodingError", NO_AUDIO);
  const chunks = await readChunks(demuxer.read("video"));
  assert(chunks.length === 0, "empty read");
});

function vint(value: number): Uint8Array {
  for (let width = 1; width <= 8; width++) {
    const max = 2 ** (7 * width) - 1;
    if (value >= max) {
      continue;
    }
    const out = new Uint8Array(width);
    let rest = value;
    for (let index = width - 1; index >= 1; index--) {
      out[index] = rest & 0xff;
      rest = Math.floor(rest / 256);
    }
    out[0] = (rest & 0xff) | (1 << (8 - width));
    return out;
  }
  throw new Error(`vint ${value}`);
}

function element(id: Uint8Array, payload: Uint8Array): Uint8Array {
  return concat(id, vint(payload.length), payload);
}

function master(id: Uint8Array, children: Uint8Array[]): Uint8Array {
  return element(id, concat(...children));
}

function ebmlUint(id: Uint8Array, value: number): Uint8Array {
  if (value <= 0) {
    return element(id, Uint8Array.of(0));
  }
  const bytes = new Uint8Array(8);
  let rest = value;
  for (let index = 7; index >= 0; index--) {
    bytes[index] = rest & 0xff;
    rest = Math.floor(rest / 256);
  }
  let start = 0;
  while (start < 7 && bytes[start] === 0) {
    start += 1;
  }
  return element(id, bytes.subarray(start));
}

function textElement(id: Uint8Array, value: string): Uint8Array {
  return element(id, ascii(value));
}

function ebmlHeader(doctype: string): Uint8Array {
  return master(
    Uint8Array.of(0x1a, 0x45, 0xdf, 0xa3),
    [textElement(Uint8Array.of(0x42, 0x82), doctype)],
  );
}

function av1Track(width: number, number: number): Uint8Array {
  return master(Uint8Array.of(0xae), [
    ebmlUint(Uint8Array.of(0xd7), number),
    ebmlUint(Uint8Array.of(0x83), 1),
    textElement(Uint8Array.of(0x86), "V_AV1"),
    element(Uint8Array.of(0x63, 0xa2), Uint8Array.of(0x81, 0x00, 0x00, 0x00)),
    master(Uint8Array.of(0xe0), [
      ebmlUint(Uint8Array.of(0xb0), width),
      ebmlUint(Uint8Array.of(0xba), 16),
    ]),
  ]);
}

function simpleBlock(
  track: number,
  timecode: number,
  flags: number,
  payload: Uint8Array,
): Uint8Array {
  return element(
    Uint8Array.of(0xa3),
    concat(
      Uint8Array.of(
        0x80 | track,
        (timecode >> 8) & 0xff,
        timecode & 0xff,
        flags,
      ),
      payload,
    ),
  );
}

function webmFile(doctype: string, children: Uint8Array[]): Uint8Array {
  return concat(
    ebmlHeader(doctype),
    master(Uint8Array.of(0x18, 0x53, 0x80, 0x67), children),
  );
}

Yuzuko.test("demux reads AV1 and Opus from WebM", async () => {
  const vp8 = master(Uint8Array.of(0xae), [
    ebmlUint(Uint8Array.of(0xd7), 7),
    ebmlUint(Uint8Array.of(0x83), 1),
    textElement(Uint8Array.of(0x86), "V_VP8"),
  ]);
  const opus = master(Uint8Array.of(0xae), [
    ebmlUint(Uint8Array.of(0xd7), 2),
    ebmlUint(Uint8Array.of(0x83), 2),
    textElement(Uint8Array.of(0x86), "A_OPUS"),
    element(Uint8Array.of(0x63, 0xa2), Uint8Array.of(0x4f, 0x70)),
  ]);
  const vorbis = master(Uint8Array.of(0xae), [
    ebmlUint(Uint8Array.of(0xd7), 4),
    ebmlUint(Uint8Array.of(0x83), 2),
    textElement(Uint8Array.of(0x86), "A_VORBIS"),
    element(Uint8Array.of(0x63, 0xa2), Uint8Array.of(0x01)),
  ]);
  const file = webmFile("webm", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [
      vp8,
      av1Track(16, 1),
      av1Track(32, 3),
      opus,
      vorbis,
    ]),
    master(Uint8Array.of(0x15, 0x49, 0xa9, 0x66), [
      ebmlUint(Uint8Array.of(0x2a, 0xd7, 0xb1), 1_000_000),
    ]),
    master(Uint8Array.of(0x1f, 0x43, 0xb6, 0x75), [
      ebmlUint(Uint8Array.of(0xe7), 0),
      simpleBlock(7, 0, 0x80, Uint8Array.of(4)),
      simpleBlock(1, 0, 0x80, Uint8Array.of(1, 2)),
      simpleBlock(1, 40, 0x00, Uint8Array.of(3)),
      simpleBlock(3, 0, 0x80, Uint8Array.of(6)),
      simpleBlock(2, 0, 0x80, Uint8Array.of(9)),
    ]),
  ]);
  const demuxer = await Yuzuko.demux(file);
  const video = demuxer.getDecoderConfig("video");
  assert(video.codec === "av01.0.00M.08", video.codec);
  assert(video.codedWidth === 16 && video.codedHeight === 16, "size");
  assert(
    [...descriptionBytes(video.description)].join() === "129,0,0,0",
    "av1C",
  );
  const chunks = await readChunks(demuxer.read("video"));
  assert(chunks.length === 2, "samples");
  assert(chunks[0]!.type === "key" && chunks[0]!.timestamp === 0, "key");
  assert(
    chunks[1]!.type === "delta" && chunks[1]!.timestamp === 40000,
    "delta",
  );
  assert(
    chunks[0]!.duration === 40000 && chunks[1]!.duration === 40000,
    "duration",
  );
  assert(bytes(chunks[0]!).join() === "1,2", "kept av1");
  assert(bytes(chunks[1]!).join() === "3", "delta bytes");
  assert(demuxer.seek("video", 0.04).timestamp === 0, "webm seek");
  const audio = demuxer.getDecoderConfig("audio");
  assert(audio.codec === "opus", audio.codec);
  assert(audio.sampleRate === 48000, "opus rate");
  assert(audio.numberOfChannels === 1, "opus channels");
  const audioChunks = await readChunks(demuxer.read("audio"));
  assert(audioChunks.length === 1, "opus samples");
  assert(bytes(audioChunks[0]!).join() === "9", "opus bytes");
  assert(audioChunks[0]!.duration === 0, "only sample");

  const matroska = webmFile("matroska", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [av1Track(8, 1)]),
    master(Uint8Array.of(0x1f, 0x43, 0xb6, 0x75), [
      simpleBlock(1, 0, 0x80, Uint8Array.of(5)),
    ]),
  ]);
  const matroskaVideo = (await Yuzuko.demux(matroska)).getDecoderConfig(
    "video",
  );
  assert(matroskaVideo.codedWidth === 8, "matroska");

  const laced = webmFile("webm", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [av1Track(16, 1)]),
    master(Uint8Array.of(0x1f, 0x43, 0xb6, 0x75), [
      simpleBlock(1, 0, 0x02, Uint8Array.of(1)),
    ]),
  ]);
  await rejects(() => Yuzuko.demux(laced), "EncodingError", WEBM_LACED);
  const onlyVp8 = webmFile("webm", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [vp8]),
  ]);
  await rejects(() => Yuzuko.demux(onlyVp8), "EncodingError", WEBM_NO_TRACK);
  await rejects(
    () => Yuzuko.demux(webmFile("WebM", [])),
    "EncodingError",
    WEBM_INVALID,
  );
  const bare = master(Uint8Array.of(0xae), [
    ebmlUint(Uint8Array.of(0xd7), 1),
    ebmlUint(Uint8Array.of(0x83), 1),
    textElement(Uint8Array.of(0x86), "V_AV1"),
    master(Uint8Array.of(0xe0), [
      ebmlUint(Uint8Array.of(0xb0), 16),
      ebmlUint(Uint8Array.of(0xba), 16),
    ]),
  ]);
  await rejects(
    () =>
      Yuzuko.demux(
        webmFile("webm", [
          master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [bare]),
        ]),
      ),
    "EncodingError",
    WEBM_NO_AV1C,
  );
});

Yuzuko.test("demux reads VP9 from WebM", async () => {
  const vp9 = master(Uint8Array.of(0xae), [
    ebmlUint(Uint8Array.of(0xd7), 1),
    ebmlUint(Uint8Array.of(0x83), 1),
    textElement(Uint8Array.of(0x86), "V_VP9"),
    element(
      Uint8Array.of(0x63, 0xa2),
      Uint8Array.of(1, 1, 2, 2, 1, 31, 3, 1, 10, 4, 1, 0),
    ),
    master(Uint8Array.of(0xe0), [
      ebmlUint(Uint8Array.of(0xb0), 32),
      ebmlUint(Uint8Array.of(0xba), 16),
    ]),
  ]);
  const file = webmFile("matroska", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [vp9, av1Track(8, 2)]),
    master(Uint8Array.of(0x1f, 0x43, 0xb6, 0x75), [
      simpleBlock(1, 0, 0x80, Uint8Array.of(4, 5)),
      simpleBlock(2, 0, 0x80, Uint8Array.of(6)),
    ]),
  ]);
  const demuxer = await Yuzuko.demux(file);
  const video = demuxer.getDecoderConfig("video");
  assert(video.codec === "vp09.02.31.10.00", video.codec);
  assert(video.codedWidth === 32 && video.codedHeight === 16, "size");
  assert(
    [...descriptionBytes(video.description)].join() === "2,31,160,1,1,1,0,0",
    "vpcC",
  );
  const chunks = await readChunks(demuxer.read("video"));
  assert(chunks.length === 1, "samples");
  assert(chunks[0]!.type === "key", "key");
  assert(bytes(chunks[0]!).join() === "4,5", "vp9 bytes");
  const empty = webmFile("webm", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [
      master(Uint8Array.of(0xae), [
        ebmlUint(Uint8Array.of(0xd7), 1),
        ebmlUint(Uint8Array.of(0x83), 1),
        textElement(Uint8Array.of(0x86), "V_VP9"),
        master(Uint8Array.of(0xe0), [
          ebmlUint(Uint8Array.of(0xb0), 16),
          ebmlUint(Uint8Array.of(0xba), 16),
        ]),
      ]),
    ]),
  ]);
  const bare = (await Yuzuko.demux(empty)).getDecoderConfig("video");
  assert(bare.codec === "vp09.00.10.08.00", bare.codec);
  const unsized = webmFile("webm", [
    master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [
      master(Uint8Array.of(0xae), [
        ebmlUint(Uint8Array.of(0xd7), 1),
        ebmlUint(Uint8Array.of(0x83), 1),
        textElement(Uint8Array.of(0x86), "V_VP9"),
      ]),
    ]),
  ]);
  await rejects(() => Yuzuko.demux(unsized), "EncodingError", WEBM_INVALID);
});

Yuzuko.test("a dedicated worker can demux", async () => {
  const worker = new Worker(new URL("./workers/mp4.js", import.meta.url).href);
  const probe = await new Promise<{
    demux: boolean;
    Demuxer: boolean;
    globalDemuxer: boolean;
  }>((resolve, reject) => {
    worker.onmessage = (event: MessageEvent) => {
      resolve(event.data);
    };
    worker.onerror = (event: ErrorEvent) => {
      reject(new Error(event.message || "worker error"));
    };
  });
  worker.terminate();
  assert(probe.demux === true, "worker demux");
  assert(probe.Demuxer === true, "worker Demuxer");
  assert(probe.globalDemuxer === true, "worker global");
});

const FILE_METHODS = [
  "read",
  "readSync",
  "seek",
  "seekSync",
  "stat",
  "statSync",
] as const;

function defineThrow(target: object, name: string): void {
  Object.defineProperty(target, name, {
    configurable: true,
    value() {
      throw new Error(`poison ${name}`);
    },
  });
}

function poisonPrototype(): () => void {
  const proto = Yuzuko.FsFile.prototype;
  const saved = FILE_METHODS.map((name) => ({
    name,
    descriptor: Object.getOwnPropertyDescriptor(proto, name),
  }));
  for (const name of FILE_METHODS) {
    defineThrow(proto, name);
  }
  return () => {
    for (const item of saved) {
      if (item.descriptor) {
        Object.defineProperty(proto, item.name, item.descriptor);
      } else {
        Reflect.deleteProperty(proto, item.name);
      }
    }
  };
}

function poisonOwn(file: Yuzuko.FsFile): void {
  for (const name of FILE_METHODS) {
    defineThrow(file, name);
  }
}

async function sampleLines(demuxer: Yuzuko.Demuxer): Promise<string[]> {
  const lines: string[] = [];
  for (const type of ["video", "audio"] as const) {
    let chunks: Array<EncodedVideoChunk | EncodedAudioChunk>;
    try {
      chunks = type === "video"
        ? await readChunks(demuxer.read("video"))
        : await readChunks(demuxer.read("audio"));
    } catch (error) {
      assert(error instanceof Error, `${type} error`);
      lines.push(`${type}:error:${error.name}:${error.message}`);
      continue;
    }
    if (chunks.length === 0) {
      lines.push(`${type}:empty`);
      continue;
    }
    for (const chunk of chunks) {
      lines.push(
        `${type}:${chunk.type}:${chunk.timestamp}:${chunk.duration}:${
          bytes(chunk).join(",")
        }`,
      );
    }
  }
  return lines;
}

Yuzuko.test("demux reads a branded file without calling its methods", async () => {
  const savedSeek = Yuzuko.FsFile.prototype.seekSync;
  const savedWrite = Yuzuko.FsFile.prototype.writeSync;
  const savedClose = Yuzuko.FsFile.prototype.close;
  const restore = poisonPrototype();
  const paths: string[] = [];
  const files: Yuzuko.FsFile[] = [];
  const open = (
    data: Uint8Array,
    write = false,
  ): Yuzuko.FsFile => {
    const path = Yuzuko.makeTempFileSync({ prefix: "demux" });
    paths.push(path);
    Yuzuko.writeFileSync(path, data);
    const file = Yuzuko.openSync(path, { read: true, write });
    files.push(file);
    poisonOwn(file);
    assert(
      savedSeek.call(file, 3, Yuzuko.SeekMode.Start) === 3,
      "seek",
    );
    return file;
  };
  const position = (file: Yuzuko.FsFile): number =>
    savedSeek.call(file, 0, Yuzuko.SeekMode.Current);
  try {
    const progressiveBytes = await progressive();
    const progressiveFile = open(progressiveBytes);
    const progressiveDemux = await Yuzuko.demux(progressiveFile);
    assert(position(progressiveFile) === 3, "progressive position");
    assert(
      (await sampleLines(progressiveDemux)).join("\n")
        === (await sampleLines(await Yuzuko.demux(progressiveBytes))).join(
          "\n",
        ),
      "progressive samples",
    );

    const { moov, moof, media } = fragmentedMovie();
    const early = concat(moof, box("mdat", media), moov);
    const earlyFile = open(early, true);
    const earlyDemux = await Yuzuko.demux(earlyFile);
    assert(position(earlyFile) === 3, "fallback position");
    savedSeek.call(earlyFile, moof.length + 8, Yuzuko.SeekMode.Start);
    assert(
      savedWrite.call(earlyFile, Uint8Array.of(7, 7, 7, 7, 7)) === 5,
      "fallback write",
    );
    const earlyChunks = await readChunks(earlyDemux.read("video"));
    assert(bytes(earlyChunks[0]!).join() === "0,0,0,1,101", "copied");
    assert(bytes(earlyChunks[1]!).join() === "0,0,0,1,65", "copied delta");
    assert(
      earlyChunks[0]!.timestamp === 0 && earlyChunks[1]!.timestamp === 40000,
      "copied times",
    );

    const fast = concat(moov, moof, box("mdat", media));
    const fastFile = open(fast);
    Object.setPrototypeOf(fastFile, null);
    const fastDemux = await Yuzuko.demux(fastFile);
    assert(position(fastFile) === 3, "fast position");
    assert(
      (await sampleLines(fastDemux)).join("\n")
        === (await sampleLines(await Yuzuko.demux(fast))).join("\n"),
      "fast samples",
    );

    const streamFile = open(fast, true);
    Object.setPrototypeOf(streamFile, null);
    const stream = await Yuzuko.demux(streamFile);
    assert(position(streamFile) === 3, "stream position");
    savedSeek.call(
      streamFile,
      moov.length + moof.length + 8,
      Yuzuko.SeekMode.Start,
    );
    assert(
      savedWrite.call(streamFile, Uint8Array.of(9, 9, 9, 9, 9)) === 5,
      "stream write",
    );
    savedClose.call(streamFile);
    const streamed = await readChunks(stream.read("video"));
    assert(streamed.length === 2, "stream samples");
    assert(bytes(streamed[0]!).join() === "9,9,9,9,9", "reread");
    assert(bytes(streamed[1]!).join() === "0,0,0,1,65", "stream delta");
    assert(
      streamed[0]!.type === "key" && streamed[1]!.type === "delta",
      "stream types",
    );
    assert(
      streamed[0]!.timestamp === 0 && streamed[1]!.timestamp === 40000,
      "stream times",
    );
    assert(
      streamed[0]!.duration === 40000 && streamed[1]!.duration === 40000,
      "stream duration",
    );

    const webm = webmFile("webm", [
      master(Uint8Array.of(0x16, 0x54, 0xae, 0x6b), [av1Track(16, 1)]),
      master(Uint8Array.of(0x1f, 0x43, 0xb6, 0x75), [
        simpleBlock(1, 0, 0x80, Uint8Array.of(1, 2)),
        simpleBlock(1, 40, 0x00, Uint8Array.of(3)),
      ]),
    ]);
    const webmFileHandle = open(webm);
    const webmDemux = await Yuzuko.demux(webmFileHandle);
    assert(position(webmFileHandle) === 3, "webm position");
    savedClose.call(webmFileHandle);
    assert(
      (await sampleLines(webmDemux)).join("\n")
        === (await sampleLines(await Yuzuko.demux(webm))).join("\n"),
      "webm samples",
    );
  } finally {
    restore();
    for (const file of files) {
      try {
        savedClose.call(file);
      } catch {
        // The streaming case already closed its descriptor.
      }
    }
    for (const path of paths) {
      Yuzuko.removeSync(path);
    }
  }
});

Yuzuko.test("demux rejects a file that is not a branded FsFile", async () => {
  const fake = {
    read() {
      throw new Error("read");
    },
    readSync() {
      throw new Error("readSync");
    },
    seek() {
      throw new Error("seek");
    },
    seekSync() {
      throw new Error("seekSync");
    },
    stat() {
      throw new Error("stat");
    },
    statSync() {
      throw new Error("statSync");
    },
  };
  await rejects(
    () => Yuzuko.demux(fake as unknown as Yuzuko.FsFile),
    "TypeError",
    NOT_BUFFER,
  );
  await rejects(
    () =>
      Yuzuko.demux(
        Object.create(Yuzuko.FsFile.prototype) as Yuzuko.FsFile,
      ),
    "TypeError",
    NOT_BUFFER,
  );
  const hasInstance = Symbol.hasInstance;
  const previous = Object.getOwnPropertyDescriptor(Yuzuko.FsFile, hasInstance);
  Object.defineProperty(Yuzuko.FsFile, hasInstance, {
    configurable: true,
    value: () => true,
  });
  try {
    await rejects(
      () => Yuzuko.demux({} as Yuzuko.FsFile),
      "TypeError",
      NOT_BUFFER,
    );
  } finally {
    if (previous) {
      Object.defineProperty(Yuzuko.FsFile, hasInstance, previous);
    } else {
      Reflect.deleteProperty(Yuzuko.FsFile, hasInstance);
    }
  }

  const closedPath = Yuzuko.makeTempFileSync({ prefix: "demux" });
  const emptyPath = Yuzuko.makeTempFileSync({ prefix: "demux" });
  const dir = Yuzuko.makeTempDirSync({ prefix: "demux" });
  try {
    Yuzuko.writeFileSync(closedPath, Uint8Array.of(1));
    const closed = Yuzuko.openSync(closedPath);
    closed.close();
    await rejects(
      () => Yuzuko.demux(closed),
      "BadResource",
      "The file is closed.",
    );
    const empty = Yuzuko.openSync(emptyPath);
    try {
      await rejects(() => Yuzuko.demux(empty), "EncodingError", EMPTY);
    } finally {
      empty.close();
    }
    // Windows refuses to open a directory. The demux check runs only when
    // the descriptor exists.
    let opened: Yuzuko.FsFile | undefined;
    try {
      opened = Yuzuko.openSync(dir);
    } catch {
      opened = undefined;
    }
    if (opened) {
      const directory = opened;
      try {
        await rejects(
          () => Yuzuko.demux(directory),
          "IsADirectory",
          "The path is a directory.",
        );
      } finally {
        directory.close();
      }
    }
  } finally {
    Yuzuko.removeSync(closedPath);
    Yuzuko.removeSync(emptyPath);
    Yuzuko.removeSync(dir, { recursive: true });
  }
});
