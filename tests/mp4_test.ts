function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

const NOT_BUFFER = "The MP4 data is not a BufferSource";
const DETACHED = "The MP4 data is detached";
const EMPTY = "The MP4 data is empty";
const INVALID = "The MP4 file is not a valid container";
const NO_MOVIE = "The MP4 file has no movie";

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

async function progressive(): Promise<Uint8Array> {
  const url = new URL("./fixtures/media/progressive.mp4", import.meta.url);
  return new Uint8Array(await (await fetch(url)).arrayBuffer());
}

function bytes(chunk: EncodedVideoChunk | EncodedAudioChunk): number[] {
  const copy = new Uint8Array(chunk.byteLength);
  chunk.copyTo(copy);
  return [...copy];
}

Yuzuko.test("demuxMp4 reads a progressive MP4 file", async () => {
  assert(Yuzuko.demuxMp4.length === 1, "length");
  const encoded = await progressive();
  const movie = Yuzuko.demuxMp4(encoded);
  assert(movie.video.length === 1, "video tracks");
  assert(movie.audio.length === 1, "audio tracks");

  const video = movie.video[0]!;
  assert(video.codec === "avc1.42E01E", video.codec);
  assert(video.codedWidth === 16, "width");
  assert(video.codedHeight === 32, "height");
  assert(
    [...video.description].join() === "1,66,224,30,255,225,0,1,103,1,0,1,104",
    "avcC",
  );
  assert(video.chunks.length === 2, "video samples");
  assert(video.chunks[0]! instanceof EncodedVideoChunk, "video chunk");
  assert(video.chunks[0]!.type === "key", "key");
  assert(video.chunks[1]!.type === "delta", "delta");
  assert(video.chunks[0]!.timestamp === 0, "video timestamp 0");
  assert(video.chunks[1]!.timestamp === 40000, "video timestamp 1");
  assert(video.chunks[0]!.duration === 40000, "video duration 0");
  assert(video.chunks[1]!.duration === 40000, "video duration 1");
  assert(bytes(video.chunks[0]!).join() === "0,0,0,1,101", "key bytes");
  assert(bytes(video.chunks[1]!).join() === "0,0,0,1,65", "delta bytes");
  video.description[0] = 0;
  assert(Yuzuko.demuxMp4(encoded).video[0]!.description[0] === 1, "fresh avcC");

  const audio = movie.audio[0]!;
  assert(audio.codec === "mp4a.40.2", audio.codec);
  assert(audio.sampleRate === 44100, "rate");
  assert(audio.numberOfChannels === 2, "channels");
  assert([...audio.description].join() === "18,16", "asc");
  assert(audio.chunks.length === 3, "audio samples");
  assert(
    audio.chunks.every(
      (chunk) => chunk instanceof EncodedAudioChunk && chunk.type === "key",
    ),
    "audio keys",
  );
  assert(audio.chunks[0]!.timestamp === 0, "audio timestamp 0");
  assert(audio.chunks[1]!.timestamp === 23219, "audio timestamp 1");
  assert(audio.chunks[2]!.timestamp === 46439, "audio timestamp 2");
  assert(audio.chunks[0]!.duration === 23219, "audio duration 0");
  assert(audio.chunks[1]!.duration === 23219, "audio duration 1");
  assert(audio.chunks[2]!.duration === 23219, "audio duration 2");
  assert(bytes(audio.chunks[0]!).join() === "17,34", "aac 0");
  assert(bytes(audio.chunks[1]!).join() === "51,68,85", "aac 1");
  assert(bytes(audio.chunks[2]!).join() === "102", "aac 2");

  const wrapped = new Uint8Array(encoded.byteLength + 4);
  wrapped.set(encoded, 4);
  const view = new DataView(wrapped.buffer, 4, encoded.byteLength);
  const fromView = Yuzuko.demuxMp4(view);
  assert(fromView.audio[0]!.chunks[2]!.timestamp === 46439, "dataview");

  const shared = new SharedArrayBuffer(encoded.byteLength);
  new Uint8Array(shared).set(encoded);
  const fromShared = Yuzuko.demuxMp4(shared);
  assert(fromShared.video[0]!.chunks.length === 2, "shared");

  // @ts-expect-error demuxMp4 requires a buffer.
  throws(() => Yuzuko.demuxMp4(), "TypeError", NOT_BUFFER);
  // @ts-expect-error null is not a buffer.
  throws(() => Yuzuko.demuxMp4(null), "TypeError", NOT_BUFFER);
  // @ts-expect-error a number is not a buffer.
  throws(() => Yuzuko.demuxMp4(1), "TypeError", NOT_BUFFER);
  // @ts-expect-error a string is not a buffer.
  throws(() => Yuzuko.demuxMp4("mp4"), "TypeError", NOT_BUFFER);
  const empty = thrown(() => Yuzuko.demuxMp4(new Uint8Array()));
  assert(empty instanceof DOMException, "empty type");
  throws(() => Yuzuko.demuxMp4(new Uint8Array()), "EncodingError", EMPTY);
  throws(
    () => Yuzuko.demuxMp4(new Uint8Array([0, 0, 0, 1])),
    "EncodingError",
    INVALID,
  );
  const copy = encoded.slice();
  structuredClone(copy.buffer, { transfer: [copy.buffer] });
  throws(() => Yuzuko.demuxMp4(copy), "TypeError", DETACHED);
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

Yuzuko.test("demuxMp4 creates a chunk when its index is read", async () => {
  const encoded = await progressive();
  const source = encoded.slice();
  const chunks = Yuzuko.demuxMp4(source).video[0]!.chunks;
  assert(Array.isArray(chunks), "array");
  assert(chunks.length === 2, "length");
  assert(0 in chunks, "has 0");
  assert(Object.hasOwn(chunks, "0") === false, "not own");
  assert(Object.keys(chunks).length === 0, "keys");
  assert(Reflect.get(chunks, "01") === undefined, "leading zero");
  const second = chunks[1]!;
  const first = chunks[0]!;
  assert(first !== second, "distinct");
  assert(chunks[0] === first, "stable 0");
  assert(chunks[1] === second, "stable 1");
  assert(first instanceof EncodedVideoChunk, "video chunk");
  assert(first.type === "key" && second.type === "delta", "types");

  const fresh = Yuzuko.demuxMp4(encoded).video[0]!.chunks;
  let seen = 0;
  assert(
    fresh.every((chunk) => {
      seen += 1;
      return chunk instanceof EncodedVideoChunk;
    }),
    "every",
  );
  assert(seen === fresh.length, "every visits");
  const mapped = fresh.map((chunk) => chunk.timestamp);
  assert(mapped.join() === "0,40000", "map");
  const stamps: number[] = [];
  for (const chunk of fresh) {
    stamps.push(chunk.timestamp);
  }
  assert(stamps.join() === "0,40000", "for-of");

  source.fill(0);
  assert(bytes(first).join() === "0,0,0,1,101", "kept");
  assert(bytes(second).join() === "0,0,0,1,65", "kept delta");
});

Yuzuko.test("demuxMp4 reads samples from a fragmented MP4 file", () => {
  throws(
    () => Yuzuko.demuxMp4(box("moof", new Uint8Array())),
    "EncodingError",
    NO_MOVIE,
  );
  const { moov, moof, media } = fragmentedMovie();
  const file = concat(moov, moof, box("mdat", media));
  const chunks = Yuzuko.demuxMp4(file).video[0]!.chunks;
  assert(chunks.length === 2, "samples");
  assert(chunks[1]!.type === "delta", "delta");
  assert(chunks[0]!.type === "key", "key");
  assert(chunks[0]!.timestamp === 0, "timestamp 0");
  assert(chunks[1]!.timestamp === 40000, "timestamp 1");
  assert(chunks[0]!.duration === 40000, "duration");
  assert(bytes(chunks[0]!).join() === "0,0,0,1,101", "key bytes");
  assert(bytes(chunks[1]!).join() === "0,0,0,1,65", "delta bytes");
  assert(chunks[0] === chunks[0], "stable");

  const early = concat(moof, box("mdat", media), moov);
  const earlyChunks = Yuzuko.demuxMp4(early).video[0]!.chunks;
  assert(bytes(earlyChunks[0]!).join() === "0,0,0,1,101", "early key");
  assert(bytes(earlyChunks[1]!).join() === "0,0,0,1,65", "early delta");
});

Yuzuko.test("a dedicated worker can demux MP4", async () => {
  const worker = new Worker(new URL("./workers/mp4.js", import.meta.url).href);
  const probe = await new Promise<{ demuxMp4: boolean }>((resolve, reject) => {
    worker.onmessage = (event: MessageEvent) => {
      resolve(event.data);
    };
    worker.onerror = (event: ErrorEvent) => {
      reject(new Error(event.message || "worker error"));
    };
  });
  worker.terminate();
  assert(probe.demuxMp4 === true, "worker demuxMp4");
});
