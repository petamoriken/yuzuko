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

const thrown = new Error("user exception");

function fail(): never {
  throw thrown;
}

/** Iterables that throw at each step of the iterator protocol. */
function failingIterables(): [string, unknown][] {
  const step = (result: unknown) => ({
    [Symbol.iterator]: () => ({ next: () => result }),
  });
  return [
    ["@@iterator getter", {
      get [Symbol.iterator]() {
        return fail();
      },
    }],
    ["@@iterator call", { [Symbol.iterator]: fail }],
    ["next getter", {
      [Symbol.iterator]: () => ({
        get next() {
          return fail();
        },
      }),
    }],
    ["next call", { [Symbol.iterator]: () => ({ next: fail }) }],
    [
      "done getter",
      step({
        get done() {
          return fail();
        },
      }),
    ],
    [
      "value getter",
      step({
        done: false,
        get value() {
          return fail();
        },
      }),
    ],
  ];
}

const failingString = { toString: fail };
const failingNumber = { valueOf: fail };

async function assertRethrows(
  label: string,
  convert: () => unknown,
): Promise<void> {
  let caught: unknown;
  try {
    await convert();
  } catch (error) {
    caught = error;
  }
  assert(caught === thrown, `${label}: ${String(caught)}`);
}

function getter(name: string): object {
  return Object.defineProperty({}, name, { get: fail, enumerable: true });
}

Yuzuko.test("fetch conversions rethrow user exceptions", async () => {
  const headers = (init: unknown) => new Headers(init as HeadersInit);
  for (const [step, value] of failingIterables()) {
    await assertRethrows(`Headers ${step}`, () => headers(value));
    await assertRethrows(`Headers pair ${step}`, () => headers([value]));
    await assertRethrows(
      `fetch headers ${step}`,
      () =>
        fetch("https://example.invalid/", { headers: value as HeadersInit }),
    );
  }
  await assertRethrows("name", () => headers([[failingString, "a"]]));
  await assertRethrows("value", () => headers([["a", failingString]]));

  const request = (init: unknown) =>
    new Request("https://example.com/", init as RequestInit);
  const send = (init: unknown, url = "https://example.invalid/") =>
    fetch(url, init as RequestInit);
  for (
    const name of [
      "method",
      "headers",
      "body",
      "redirect",
      "cache",
      "priority",
      "signal",
    ]
  ) {
    await assertRethrows(`Request ${name}`, () => request(getter(name)));
    // The promise rejects. `fetch` itself does not throw.
    const promise = send(getter(name));
    await assertRethrows(`fetch ${name}`, () => promise);
    await assertRethrows(`data: ${name}`, () => send(getter(name), "data:,"));
  }
  await assertRethrows(
    "URL",
    () => fetch(failingString as unknown as string),
  );
  await assertRethrows("method", () => send({ method: failingString }));
  await assertRethrows(
    "body",
    () => send({ method: "POST", body: failingString }),
  );

  const response = (init: unknown) => new Response(null, init as ResponseInit);
  await assertRethrows("status", () => response({ status: failingNumber }));
  await assertRethrows(
    "statusText",
    () => response({ statusText: failingString }),
  );
  await assertRethrows(
    "FormData",
    () => new FormData().append("a", failingString as unknown as string),
  );
});

Yuzuko.test("header pairs convert as sequences of ByteString", () => {
  const pair = new Set(["a", "b"]);
  const headers = new Headers([pair] as unknown as HeadersInit);
  assert(headers.get("a") === "b", "a Set is a pair");
  const invalid: unknown[] = [
    [{ 0: "a", 1: "b", length: 2 }],
    [["a"]],
    [["a", "b", "c"]],
    [["a", "\u0100"]],
    { [Symbol.iterator]: 1 },
  ];
  for (const [index, init] of invalid.entries()) {
    let caught: unknown;
    try {
      new Headers(init as HeadersInit);
    } catch (error) {
      caught = error;
    }
    assert(caught instanceof TypeError, `invalid ${index}`);
  }
});

Yuzuko.test("audio conversions rethrow user exceptions", async () => {
  const context = new OfflineAudioContext(1, 128, 44100);
  const floats = (value: unknown) =>
    value as number[] & Float32Array<ArrayBuffer>;
  const param = () => context.createGain().gain;
  const failing = failingIterables();
  failing.push(["item valueOf", [failingNumber]]);
  for (const [step, value] of failing) {
    await assertRethrows(
      `createIIRFilter ${step}`,
      () => context.createIIRFilter(floats(value), [1]),
    );
    await assertRethrows(
      `createPeriodicWave ${step}`,
      () => context.createPeriodicWave(floats(value), new Float32Array(2)),
    );
    await assertRethrows(
      `setValueCurveAtTime ${step}`,
      () => param().setValueCurveAtTime(floats(value), 0, 1),
    );
  }
  for (const [step, value] of failingIterables()) {
    await assertRethrows(
      `MediaStream ${step}`,
      () => new MediaStream(value as MediaStreamTrack[]),
    );
  }
  // An iterable that is not an array converts.
  param().setValueCurveAtTime(floats(new Set([0, 1])), 0, 1);
  const wave = context.createPeriodicWave(
    floats(new Set([0, 1])),
    floats(new Float64Array(2)),
  );
  assert(wave instanceof PeriodicWave, "iterable coefficients");

  // `addModule` rejects when an assertion in the module fails.
  const module = `
    const thrown = new Error("user exception");
    const fail = () => { throw thrown; };
    const lists = [
      { [Symbol.iterator]: fail },
      { [Symbol.iterator]: () => ({ next: fail }) },
      { [Symbol.iterator]: () => ({ next: () => ({ get done() { fail(); } }) }) },
      [{ get name() { fail(); } }],
    ];
    for (const [index, list] of lists.entries()) {
      let caught;
      try {
        registerProcessor("p" + index, class extends AudioWorkletProcessor {
          static get parameterDescriptors() { return list; }
        });
      } catch (error) {
        caught = error;
      }
      if (caught !== thrown) throw new Error(index + ": " + caught);
    }`;
  await context.audioWorklet.addModule(
    `data:text/javascript,${encodeURIComponent(module)}`,
  );
});

Yuzuko.test("WebGPU conversions rethrow user exceptions", async () => {
  const adapter = await navigator.gpu.requestAdapter();
  assert(adapter !== null, "adapter");
  for (const [step, value] of failingIterables()) {
    const requiredFeatures = value as GPUFeatureName[];
    // The promise rejects. `requestDevice` itself does not throw.
    const promise = adapter.requestDevice({ requiredFeatures });
    await assertRethrows(`requiredFeatures ${step}`, () => promise);
  }
  const limits = new Proxy({}, { getOwnPropertyDescriptor: fail });
  const promise = adapter.requestDevice({ requiredLimits: limits });
  await assertRethrows("requiredLimits", () => promise);

  const device = await adapter.requestDevice({
    // An iterable that is not an array converts.
    requiredFeatures: new Set() as unknown as GPUFeatureName[],
  });
  const view = device.createTexture({
    size: [1, 1],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  }).createView();
  await assertRethrows(
    "depthClearValue",
    () =>
      device.createCommandEncoder().beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view,
          depthLoadOp: "clear",
          depthStoreOp: "store",
          depthClearValue: failingNumber as unknown as number,
        },
      }),
  );
  device.destroy();
});

Yuzuko.test("WebGPU sequences accept any iterable", async () => {
  /** An iterable that is not an array. */
  const list = <T>(...items: T[]): T[] =>
    ({ [Symbol.iterator]: () => items[Symbol.iterator]() }) as unknown as T[];
  const assertThrows = (label: string, convert: () => unknown) => {
    let caught: unknown;
    try {
      convert();
    } catch (error) {
      caught = error;
    }
    assert(caught instanceof TypeError, `${label}: ${String(caught)}`);
  };

  const adapter = await navigator.gpu.requestAdapter();
  assert(adapter !== null, "adapter");
  const device = await adapter.requestDevice();
  device.pushErrorScope("validation");
  const usage = GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC
    | GPUTextureUsage.COPY_DST;
  const format = "rgba8unorm";
  const texture = device.createTexture({
    size: list(4, 2),
    format,
    usage,
    viewFormats: list<GPUTextureFormat>("rgba8unorm-srgb"),
  });
  assert(texture.width === 4 && texture.height === 2, "size");

  const layout = device.createBindGroupLayout({
    entries: list<GPUBindGroupLayoutEntry>({
      binding: 0,
      visibility: GPUShaderStage.FRAGMENT,
      buffer: { hasDynamicOffset: true },
    }),
  });
  const uniform = device.createBuffer({
    size: 512,
    usage: GPUBufferUsage.UNIFORM,
  });
  const group = device.createBindGroup({
    layout,
    entries: list<GPUBindGroupEntry>({
      binding: 0,
      resource: { buffer: uniform, size: 16 },
    }),
  });
  const module = device.createShaderModule({
    code: `
      @group(0) @binding(0) var<uniform> color: vec4f;
      @vertex fn vs(@location(0) at: vec4f) -> @builtin(position) vec4f {
        return at;
      }
      @fragment fn fs() -> @location(0) vec4f { return color; }`,
  });
  const pipeline = device.createRenderPipeline({
    layout: device.createPipelineLayout({ bindGroupLayouts: list(layout) }),
    vertex: {
      module,
      buffers: list<GPUVertexBufferLayout>({
        arrayStride: 16,
        attributes: list<GPUVertexAttribute>({
          format: "float32x4",
          offset: 0,
          shaderLocation: 0,
        }),
      }),
    },
    fragment: { module, targets: list<GPUColorTargetState>({ format }) },
  });
  const bundles = device.createRenderBundleEncoder({
    colorFormats: list<GPUTextureFormat>(format),
  });
  bundles.setPipeline(pipeline);
  const bundle = bundles.finish();

  const encoder = device.createCommandEncoder();
  const attachment = {
    view: texture.createView(),
    loadOp: "clear",
    storeOp: "store",
  } as const;
  const pass = encoder.beginRenderPass({
    colorAttachments: list<GPURenderPassColorAttachment>({
      ...attachment,
      clearValue: list(0, 1, 0, 1),
    }),
  });
  pass.setBlendConstant(list(0, 0, 0, 1));
  pass.setBindGroup(0, group, list(256));
  pass.setBindGroup(0, group, new Uint32Array([0, 256]), 1, 1);
  pass.executeBundles(list(bundle));
  assertThrows(
    "a range needs a Uint32Array",
    () => pass.setBindGroup(0, group, [0] as unknown as Uint32Array, 0, 1),
  );
  assertThrows(
    "bundles",
    () => pass.executeBundles({} as unknown as GPURenderBundle[]),
  );
  pass.end();

  const readback = device.createBuffer({
    size: 256,
    usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
  });
  const copy = (origin: number[], size: number[]) =>
    encoder.copyTextureToBuffer(
      { texture, origin },
      { buffer: readback, bytesPerRow: 256 },
      size,
    );
  copy(list(3, 1), list(1));
  assertThrows("empty size", () => copy([], []));
  assertThrows("long size", () => copy([], [1, 1, 1, 1]));
  assertThrows("long origin", () => copy([0, 0, 0, 0], [1]));
  for (const clearValue of [[0, 0, 0], { r: 0, g: 0, b: 0 }]) {
    assertThrows(
      "clearValue",
      () =>
        device.createCommandEncoder().beginRenderPass({
          colorAttachments: [
            { ...attachment, clearValue: clearValue as GPUColor },
          ],
        }),
    );
  }

  // A rejected list does not consume the command buffer before it.
  const commands = encoder.finish();
  assertThrows(
    "submit",
    () => device.queue.submit([commands, {} as GPUCommandBuffer]),
  );
  device.queue.submit(list(commands));
  const error = await device.popErrorScope();
  assert(error === null, String(error?.message));
  await readback.mapAsync(GPUMapMode.READ);
  const pixel = new Uint8Array(readback.getMappedRange(0, 4));
  assert(pixel.join() === "0,255,0,255", `pixel ${pixel.join()}`);
  device.destroy();
});

Yuzuko.test("fetch observes its signal for every scheme", async () => {
  const blob = URL.createObjectURL(new Blob(["a"]));
  for (const url of ["data:,a", blob, import.meta.url]) {
    const scheme = new URL(url).protocol;
    const signal = AbortSignal.abort(thrown);
    await assertRethrows(`${scheme} aborted`, () => fetch(url, { signal }));
    await assertRethrows(
      `${scheme} aborted Request`,
      () => fetch(new Request(url, { signal })),
    );
    const controller = new AbortController();
    const pending = fetch(url, { signal: controller.signal });
    controller.abort(thrown);
    await assertRethrows(`${scheme} pending`, () => pending);

    const live = new AbortController();
    const response = await fetch(url, { signal: live.signal });
    live.abort(thrown);
    assert((await response.text()).length > 0, `${scheme} body`);
  }
  URL.revokeObjectURL(blob);
});
