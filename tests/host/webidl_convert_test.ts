function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function detach(): ArrayBuffer {
  const buffer = new ArrayBuffer(4);
  structuredClone(buffer, { transfer: [buffer] });
  return buffer;
}

function assertType(error: unknown, message: string, label: string): void {
  assert(error instanceof TypeError, `${label}: ${String(error)}`);
  assert(error.message === message, `${label}: ${error.message}`);
}

const OUT_OF_RANGE = "The provided value is out of range";
const data = new Uint8Array([1]);

Yuzuko.test("dictionary conversion rethrows and accepts null", () => {
  const getter = new Error("timestamp getter");
  const init: EncodedVideoChunkInit = {
    type: "key",
    get timestamp(): number {
      throw getter;
    },
    data,
  };
  let caught: unknown;
  try {
    new EncodedVideoChunk(init);
  } catch (error) {
    caught = error;
  }
  assert(caught === getter, "timestamp getter");

  const valueOf = new Error("valueOf threw");
  const badNumber = {
    valueOf(): number {
      throw valueOf;
    },
  };
  let converted: unknown;
  try {
    new EncodedVideoChunk({
      type: "key",
      // @ts-expect-error valueOf runs at the WebIDL boundary.
      timestamp: badNumber,
      data,
    });
  } catch (error) {
    converted = error;
  }
  assert(converted === valueOf, "timestamp valueOf");

  const stringified = new Error("toString threw");
  let named: unknown;
  try {
    new EncodedVideoChunk({
      // @ts-expect-error ToString runs at the WebIDL boundary.
      type: {
        toString(): string {
          throw stringified;
        },
      },
      timestamp: 0,
      data,
    });
  } catch (error) {
    named = error;
  }
  assert(named === stringified, "type toString");

  const chunk = new EncodedVideoChunk({
    type: "key",
    timestamp: -0.9,
    // @ts-expect-error null converts with ToNumber.
    duration: null,
    data,
  });
  assert(chunk.timestamp === 0, `timestamp ${chunk.timestamp}`);
  assert(chunk.duration === 0, `duration ${chunk.duration}`);

  const truncated = new EncodedVideoChunk({
    type: "key",
    timestamp: 0,
    duration: -0.9,
    data,
  });
  assert(truncated.duration === 0, `fraction ${truncated.duration}`);
  const limit = new EncodedVideoChunk({
    type: "key",
    timestamp: Number.MAX_SAFE_INTEGER,
    duration: Number.MAX_SAFE_INTEGER,
    data,
  });
  assert(limit.timestamp === Number.MAX_SAFE_INTEGER, "max timestamp");
  assert(limit.duration === Number.MAX_SAFE_INTEGER, "max duration");
});

Yuzuko.test("encoded chunk ranges reject after truncation", () => {
  const cases: Array<{ run: () => void; message: string }> = [
    {
      run: () => new EncodedVideoChunk({ type: "key", timestamp: NaN, data }),
      message: "The timestamp is out of range",
    },
    {
      run: () =>
        new EncodedVideoChunk({ type: "key", timestamp: 2 ** 53, data }),
      message: "The timestamp is out of range",
    },
    {
      run: () =>
        new EncodedVideoChunk({
          type: "key",
          timestamp: 0,
          duration: -1,
          data,
        }),
      message: "duration is out of range",
    },
    {
      run: () =>
        new EncodedVideoChunk({
          type: "key",
          timestamp: 0,
          duration: NaN,
          data,
        }),
      message: "duration is out of range",
    },
    {
      run: () =>
        new EncodedVideoChunk({
          type: "key",
          timestamp: 0,
          duration: 2 ** 53,
          data,
        }),
      message: "duration is out of range",
    },
  ];
  for (const item of cases) {
    let error: unknown;
    try {
      item.run();
    } catch (caught) {
      error = caught;
    }
    assertType(error, item.message, item.message);
  }
});

Yuzuko.test("VideoFrameInit uses modulo and buffer init uses EnforceRange", () => {
  const canvas = new OffscreenCanvas(1, 1);
  const imageInit: VideoFrameInit = {
    timestamp: NaN,
    // @ts-expect-error null converts with ToNumber.
    duration: null,
  };
  const fromImage = new VideoFrame(canvas, imageInit);
  assert(fromImage.timestamp === 0, `image timestamp ${fromImage.timestamp}`);
  assert(fromImage.duration === 0, `image duration ${fromImage.duration}`);
  fromImage.close();

  const wrapped = new VideoFrame(canvas, { timestamp: 0, duration: -1 });
  assert(wrapped.duration === 2 ** 64, `modulo duration ${wrapped.duration}`);
  wrapped.close();

  const rgba = new Uint8Array([1, 2, 3, 255]);
  const bufferFrame = new VideoFrame(rgba, {
    format: "RGBA",
    codedWidth: 1.9,
    codedHeight: 1,
    timestamp: -0.9,
    // @ts-expect-error null converts with ToNumber.
    duration: null,
  });
  assert(bufferFrame.codedWidth === 1, `codedWidth ${bufferFrame.codedWidth}`);
  assert(
    bufferFrame.timestamp === 0,
    `buffer timestamp ${bufferFrame.timestamp}`,
  );
  assert(bufferFrame.duration === 0, `buffer duration ${bufferFrame.duration}`);
  bufferFrame.close();

  let error: unknown;
  try {
    new VideoFrame(rgba, {
      format: "RGBA",
      codedWidth: 1,
      codedHeight: 1,
      timestamp: NaN,
    });
  } catch (caught) {
    error = caught;
  }
  assertType(error, "The timestamp is out of range", "buffer timestamp");
});

Yuzuko.test("a detached buffer copies as empty", async () => {
  assert(new TextDecoder().decode(detach()) === "", "TextDecoder");

  const viewBuffer = new ArrayBuffer(4);
  const view = new Uint8Array(viewBuffer);
  view[0] = 65;
  structuredClone(view, { transfer: [viewBuffer] });
  assert(new TextDecoder().decode(view) === "", "TextDecoder view");

  const empty = new Uint8Array(
    await crypto.subtle.digest("SHA-256", new Uint8Array()),
  );
  const hashed = new Uint8Array(
    await crypto.subtle.digest("SHA-256", detach()),
  );
  assert(empty.length === hashed.length, "digest length");
  for (let index = 0; index < empty.length; index += 1) {
    assert(empty[index] === hashed[index], "digest");
  }

  const posted = new Request("http://127.0.0.1/", {
    method: "POST",
    body: detach(),
  });
  assert(await posted.text() === "", "Request body");

  const blob = new Blob([detach()]);
  assert(await blob.text() === "", "Blob");
});

Yuzuko.test("OscillatorNode.start accepts null", () => {
  const context = new OfflineAudioContext(1, 128, 48000);
  const oscillator = new OscillatorNode(context);
  oscillator.connect(context.destination);
  // @ts-expect-error null converts with ToNumber.
  oscillator.start(null);
});

async function adapterOrSkip() {
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) {
    console.log("webgpu-skipped");
    return null;
  }
  console.log("webgpu-ran");
  return adapter;
}

Yuzuko.test("WebGPU sizes are EnforceRange", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const usage = GPUBufferUsage.COPY_DST;
  const bytes = new Uint8Array(4);

  let usageError: unknown;
  try {
    device.createBuffer({ size: 4, usage: -1 });
  } catch (error) {
    usageError = error;
  }
  assertType(usageError, OUT_OF_RANGE, "usage");

  const truncated = device.createBuffer({ size: -0.9, usage });
  assert(truncated.size === 0, `truncated size ${truncated.size}`);

  const fromNull = device.createBuffer({
    // @ts-expect-error null converts with ToNumber.
    size: null,
    usage,
  });
  assert(fromNull.size === 0, `null size ${fromNull.size}`);

  const buffer = device.createBuffer({ size: 4.9, usage });
  assert(buffer.size === 4, `size ${buffer.size}`);
  device.queue.writeBuffer(buffer, -0.9, bytes);
  device.queue.writeBuffer(
    buffer,
    0,
    bytes,
    undefined,
    // @ts-expect-error null converts with ToNumber.
    null,
  );

  const offsets: Array<{ offset: number; message: string; name: string }> = [
    { offset: NaN, message: OUT_OF_RANGE, name: "TypeError" },
    { offset: -1, message: OUT_OF_RANGE, name: "TypeError" },
    { offset: 2 ** 53, message: OUT_OF_RANGE, name: "TypeError" },
  ];
  for (const item of offsets) {
    let error: unknown;
    try {
      device.queue.writeBuffer(buffer, item.offset, bytes);
    } catch (caught) {
      error = caught;
    }
    assert(error instanceof Error, `${item.offset}: ${String(error)}`);
    assert(error.name === item.name, `${item.offset}: ${error.name}`);
    assert(error.message === item.message, `${item.offset}: ${error.message}`);
  }

  device.pushErrorScope("validation");
  device.queue.writeBuffer(buffer, Number.MAX_SAFE_INTEGER, bytes);
  const offsetError = await device.popErrorScope();
  assert(offsetError instanceof GPUValidationError, "offset validation");

  buffer.destroy();
  device.destroy();
});

Yuzuko.test("sequence conversion reads next once and rethrows", () => {
  let reads = 0;
  let left = 3;
  const parts: Iterable<string> = {
    [Symbol.iterator](): Iterator<string> {
      return {
        get next(): () => IteratorResult<string> {
          reads++;
          return () => {
            left--;
            return left < 0
              ? { done: true, value: undefined }
              : { done: false, value: "a" };
          };
        },
      };
    },
  };
  // @ts-expect-error An iterable converts to a sequence.
  const blob = new Blob(parts);
  assert(blob.size === 3, "parts");
  assert(reads === 1, `next was read ${reads} times`);

  const thrown = new Error("next threw");
  const failing: Iterable<string> = {
    [Symbol.iterator](): Iterator<string> {
      return {
        next(): IteratorResult<string> {
          throw thrown;
        },
      };
    },
  };
  let caught: unknown;
  try {
    // @ts-expect-error An iterable converts to a sequence.
    new Blob(failing);
  } catch (error) {
    caught = error;
  }
  assert(caught === thrown, "next exception");
});
