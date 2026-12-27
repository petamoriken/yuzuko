// Every class is created, made to refer back to itself through what it holds,
// dropped, and expected to be collected. A new class needs a row here.

declare const gc: () => void;

// deno-lint-ignore no-explicit-any
type Any = any;

const scope = globalThis as Any;
const yuzuko = Yuzuko as Any;

/** Creates one instance, or `undefined` where the host has no device. */
type Create = () => unknown;

const canvas2d = () => new OffscreenCanvas(4, 4).getContext("2d")!;
const audio = () => new OfflineAudioContext(1, 128, 8000);
const gl = () => new OffscreenCanvas(4, 4).getContext("webgl2") as Any;
const webgl = (create: (context: Any) => unknown): Create => () => {
  const context = gl();
  return context === null ? undefined : create(context);
};
const gpu = (create: (device: Any) => unknown): Create => async () => {
  const adapter = await (navigator as Any).gpu.requestAdapter();
  return adapter === null ? undefined : create(await adapter.requestDevice());
};
const texture = (device: Any) =>
  device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: 0x10 | 0x04,
  });
const buffer = (device: Any) => device.createBuffer({ size: 16, usage: 0x08 });
const shader = (device: Any) =>
  device.createShaderModule({
    code: "@compute @workgroup_size(1) fn main() {}",
  });
const video = () =>
  new VideoFrame(new Uint8Array(16), {
    format: "RGBA",
    codedWidth: 2,
    codedHeight: 2,
    timestamp: 0,
  });
const failed = async (object: Any, ...promises: string[]) => {
  await Promise.allSettled(promises.map((name) => object[name]));
  return object;
};
const reader = () => new ReadableStream({ pull() {} });
const bytes = () => new ReadableStream({ type: "bytes", pull() {} });
const event = (name: string): Create => () => new scope[name]("leak");

const rows: Record<string, Create> = {
  AbortController: () => new AbortController(),
  AbortSignal: () => AbortSignal.any([new AbortController().signal]),
  AnalyserNode: () => audio().createAnalyser(),
  AudioBuffer: () => audio().createBuffer(1, 16, 8000),
  AudioBufferSourceNode: () => audio().createBufferSource(),
  AudioContext: () => new AudioContext({ sinkId: { type: "none" } } as Any),
  AudioDecoder: () => new AudioDecoder({ output() {}, error() {} }),
  AudioDestinationNode: () => audio().destination,
  AudioListener: () => audio().listener,
  AudioParam: () => audio().createGain().gain,
  AudioWorklet: () => audio().audioWorklet,
  BiquadFilterNode: () => audio().createBiquadFilter(),
  Blob: () => new Blob(["a"]),
  ByteLengthQueuingStrategy: () =>
    new ByteLengthQueuingStrategy({ highWaterMark: 1 }),
  CanvasGradient: () => canvas2d().createLinearGradient(0, 0, 1, 1),
  CanvasPattern: () =>
    canvas2d().createPattern(new OffscreenCanvas(1, 1), "repeat"),
  ChannelMergerNode: () => audio().createChannelMerger(),
  ChannelSplitterNode: () => audio().createChannelSplitter(),
  ClipboardItem: () => new ClipboardItem({ "text/plain": "a" }),
  CompressionStream: () => new CompressionStream("gzip"),
  ConstantSourceNode: () => audio().createConstantSource(),
  ConvolverNode: () => audio().createConvolver(),
  CountQueuingStrategy: () => new CountQueuingStrategy({ highWaterMark: 1 }),
  DOMException: () => new DOMException("a"),
  DOMMatrix: () => new DOMMatrix(),
  DOMMatrixReadOnly: () => new DOMMatrixReadOnly(),
  DOMPoint: () => new DOMPoint(),
  DOMPointReadOnly: () => new DOMPointReadOnly(),
  DOMQuad: () => new DOMQuad(),
  DOMRect: () => new DOMRect(),
  DOMRectReadOnly: () => new DOMRectReadOnly(),
  DataTransfer: () => new scope.DataTransfer(),
  DecompressionStream: () => new DecompressionStream("gzip"),
  DelayNode: () => audio().createDelay(),
  DynamicsCompressorNode: () => audio().createDynamicsCompressor(),
  EncodedAudioChunk: () =>
    new EncodedAudioChunk({
      type: "key",
      timestamp: 0,
      data: new Uint8Array(1),
    }),
  EncodedVideoChunk: () =>
    new EncodedVideoChunk({
      type: "key",
      timestamp: 0,
      data: new Uint8Array(1),
    }),
  EventSource: () => {
    const source = new EventSource("http://127.0.0.1:1/");
    source.close();
    return source;
  },
  EventTarget: () => new EventTarget(),
  File: () => new File(["a"], "a"),
  FileReader: () => new FileReader(),
  FontFace: () => new FontFace("a", "local(a)"),
  FormData: () => new FormData(),
  GPUAdapter: async () =>
    await (navigator as Any).gpu.requestAdapter() ?? undefined,
  GPUAdapterInfo: gpu((device) => device.adapterInfo),
  GPUBindGroup: gpu((device) =>
    device.createBindGroup({
      layout: device.createBindGroupLayout({ entries: [] }),
      entries: [],
    })
  ),
  GPUBindGroupLayout: gpu((device) =>
    device.createBindGroupLayout({ entries: [] })
  ),
  GPUBuffer: gpu(buffer),
  GPUCanvasContext: () => new OffscreenCanvas(4, 4).getContext("webgpu"),
  GPUCommandBuffer: gpu((device) => device.createCommandEncoder().finish()),
  GPUCommandEncoder: gpu((device) => device.createCommandEncoder()),
  GPUComputePassEncoder: gpu((device) =>
    device.createCommandEncoder().beginComputePass()
  ),
  GPUComputePipeline: gpu((device) =>
    device.createComputePipeline({
      layout: "auto",
      compute: { module: shader(device) },
    })
  ),
  GPUDevice: gpu((device) => device),
  GPUPipelineLayout: gpu((device) =>
    device.createPipelineLayout({ bindGroupLayouts: [] })
  ),
  GPUQuerySet: gpu((device) =>
    device.createQuerySet({ type: "occlusion", count: 1 })
  ),
  GPUQueue: gpu((device) => device.queue),
  GPURenderBundleEncoder: gpu((device) =>
    device.createRenderBundleEncoder({ colorFormats: ["rgba8unorm"] })
  ),
  GPURenderBundle: gpu((device) =>
    device.createRenderBundleEncoder({ colorFormats: ["rgba8unorm"] })
      .finish()
  ),
  GPUSampler: gpu((device) => device.createSampler()),
  GPUShaderModule: gpu(shader),
  GPUSupportedFeatures: gpu((device) => device.features),
  GPUSupportedLimits: gpu((device) => device.limits),
  GPUTexture: gpu(texture),
  GPUTextureView: gpu((device) => texture(device).createView()),
  GainNode: () => audio().createGain(),
  Headers: () => new Headers(),
  IIRFilterNode: () => audio().createIIRFilter([1], [1]),
  ImageBitmap: () => createImageBitmap(new ImageData(1, 1)),
  ImageBitmapRenderingContext: () =>
    new OffscreenCanvas(1, 1).getContext("bitmaprenderer"),
  ImageData: () => new ImageData(1, 1),
  MediaStreamAudioDestinationNode: () =>
    new AudioContext({ sinkId: { type: "none" } } as Any)
      .createMediaStreamDestination(),
  MessageChannel: () => new MessageChannel(),
  MessagePort: () => new MessageChannel().port1,
  OfflineAudioContext: audio,
  OffscreenCanvas: () => new OffscreenCanvas(1, 1),
  OffscreenCanvasRenderingContext2D: canvas2d,
  OscillatorNode: () => audio().createOscillator(),
  PannerNode: () => audio().createPanner(),
  Path2D: () => new Path2D(),
  PerformanceObserver: () => new PerformanceObserver(() => {}),
  PeriodicWave: () =>
    audio().createPeriodicWave(
      new Float32Array([0, 0]),
      new Float32Array([0, 1]),
    ),
  QuotaExceededError: () => new scope.QuotaExceededError("a"),
  ReadableByteStreamController: () => {
    let controller;
    new ReadableStream({
      type: "bytes",
      start(c) {
        controller = c;
      },
    });
    return controller;
  },
  ReadableStream: reader,
  ReadableStreamBYOBReader: () => bytes().getReader({ mode: "byob" }),
  ReadableStreamDefaultController: () => {
    let controller;
    new ReadableStream({
      start(c) {
        controller = c;
      },
    });
    return controller;
  },
  ReadableStreamDefaultReader: () => reader().getReader(),
  Request: () => new Request("http://a/", { method: "POST", body: "a" }),
  Response: () => new Response("a"),
  StereoPannerNode: () => audio().createStereoPanner(),
  TextDecoder: () => new TextDecoder(),
  TextDecoderStream: () => new TextDecoderStream(),
  TextEncoder: () => new TextEncoder(),
  TextEncoderStream: () => new TextEncoderStream(),
  TextMetrics: () => canvas2d().measureText("a"),
  TransformStream: () => new TransformStream(),
  TransformStreamDefaultController: () => {
    let controller;
    new TransformStream({
      start(c) {
        controller = c;
      },
    });
    return controller;
  },
  URL: () => new URL("http://a/?b=1"),
  URLPattern: () => new URLPattern({ pathname: "/a" }),
  URLSearchParams: () => new URLSearchParams("a=1"),
  VideoColorSpace: () => new VideoColorSpace(),
  VideoDecoder: () => new VideoDecoder({ output() {}, error() {} }),
  VideoFrame: video,
  WaveShaperNode: () => audio().createWaveShaper(),
  WebGL2RenderingContext: () => gl() ?? undefined,
  WebGLRenderingContext: () =>
    new OffscreenCanvas(4, 4).getContext("webgl") ?? undefined,
  WebGLBuffer: webgl((context) => context.createBuffer()),
  WebGLFramebuffer: webgl((context) => context.createFramebuffer()),
  WebGLProgram: webgl((context) => context.createProgram()),
  WebGLQuery: webgl((context) => context.createQuery()),
  WebGLRenderbuffer: webgl((context) => context.createRenderbuffer()),
  WebGLSampler: webgl((context) => context.createSampler()),
  WebGLShader: webgl((context) => context.createShader(context.VERTEX_SHADER)),
  WebGLTexture: webgl((context) => context.createTexture()),
  WebGLTransformFeedback: webgl((context) => context.createTransformFeedback()),
  WebGLVertexArrayObject: webgl((context) => context.createVertexArray()),
  WebSocket: async () => {
    const socket = new WebSocket("ws://127.0.0.1:1/");
    await new Promise((resolve) => socket.onclose = resolve);
    return socket;
  },
  WebSocketError: () => new scope.WebSocketError("a"),
  WebSocketStream: () =>
    failed(new scope.WebSocketStream("ws://127.0.0.1:1/"), "opened", "closed"),
  WebTransport: () =>
    failed(
      new scope.WebTransport("https://127.0.0.1:1/"),
      "ready",
      "closed",
    ),
  WebTransportError: () => new scope.WebTransportError("a"),
  Worker: () => {
    const worker = new Worker(URL.createObjectURL(new Blob([""])));
    worker.terminate();
    return worker;
  },
  WritableStream: () => new WritableStream({ write() {} }),
  WritableStreamDefaultController: () => {
    let controller;
    new WritableStream({
      start(c) {
        controller = c;
      },
    });
    return controller;
  },
  WritableStreamDefaultWriter: () => new WritableStream().getWriter(),
  XMLHttpRequest: () => new scope.XMLHttpRequest(),
  AudioData: () =>
    new scope.AudioData({
      format: "f32",
      sampleRate: 8000,
      numberOfFrames: 1,
      numberOfChannels: 1,
      timestamp: 0,
      data: new Float32Array(1),
    }),
  Cache: () => caches.open("leak"),
  CryptoKey: () =>
    crypto.subtle.generateKey(
      { name: "AES-GCM", length: 128 } as Any,
      false,
      ["encrypt"],
    ),
  GPURenderPipeline: gpu((device) => {
    const module = device.createShaderModule({
      code: "@vertex fn v() -> @builtin(position) vec4f { return vec4f(); }",
    });
    return device.createRenderPipeline({
      layout: "auto",
      vertex: { module },
    });
  }),
  ImageDecoder: async () => {
    const canvas = new OffscreenCanvas(1, 1);
    canvas.getContext("2d");
    const data = await (await canvas.convertToBlob()).arrayBuffer();
    return new ImageDecoder({ type: "image/png", data });
  },
  MediaQueryList: () => {
    const window = new yuzuko.Window();
    const list = window.matchMedia("(width > 0px)");
    window.close();
    return list;
  },
  ReadableStreamBYOBRequest: () => {
    let request;
    new ReadableStream({
      type: "bytes",
      autoAllocateChunkSize: 16,
      pull(controller) {
        request = (controller as ReadableByteStreamController).byobRequest;
      },
    }).getReader().read();
    return request;
  },
  "Yuzuko.Child": async () => {
    const child = yuzuko.spawn(yuzuko.execPath(), { args: ["help"] });
    await child.status;
    return child;
  },
  "Yuzuko.Datagram": () => {
    const socket = yuzuko.listenDatagram({ hostname: "127.0.0.1", port: 0 });
    socket.close();
    return socket;
  },
  "Yuzuko.FsFile": async () => {
    const file = await yuzuko.open(import.meta.filename);
    file.close();
    return file;
  },
  "Yuzuko.FsWatcher": () => {
    const watcher = yuzuko.watchFs(import.meta.dirname);
    watcher.close();
    return watcher;
  },
  "Yuzuko.HttpServer": () => {
    const server = yuzuko.listenHttp({ hostname: "127.0.0.1", port: 0 });
    server.close();
    return server;
  },
  "Yuzuko.TcpListener": () => {
    const listener = yuzuko.listenTcp({ hostname: "127.0.0.1", port: 0 });
    listener.close();
    return listener;
  },
  "Yuzuko.Menu": () => new yuzuko.Menu([]),
  "Yuzuko.Window": () => {
    const window = new yuzuko.Window();
    window.close();
    return window;
  },
};

for (
  const name of [
    "ClipboardChangeEvent",
    "ClipboardEvent",
    "CloseEvent",
    "CompositionEvent",
    "CustomEvent",
    "DragEvent",
    "ErrorEvent",
    "Event",
    "FocusEvent",
    "InputEvent",
    "KeyboardEvent",
    "MessageEvent",
    "MouseEvent",
    "PointerEvent",
    "ProgressEvent",
    "TouchEvent",
    "UIEvent",
    "WheelEvent",
  ]
) {
  rows[name] = event(name);
}

// Classes without a row, and why.
const skipped: Record<string, string> = {
  "one per realm, which keeps it":
    "CacheStorage Clipboard Crypto EventCounts FontFaceSet GPU Keyboard "
    + "Navigator Performance Screen SubtleCrypto WakeLock WGSLLanguageFeatures",
  "never constructed on its own":
    "AudioNode AudioScheduledSourceNode BaseAudioContext GPUError "
    + "WebGLObject DedicatedWorkerGlobalScope WorkerGlobalScope",
  "exists only inside a worker": "WorkerLocation WorkerNavigator",
  "a WebGL extension, which its context keeps":
    "ANGLE_instanced_arrays EXT_blend_minmax EXT_color_buffer_float "
    + "EXT_color_buffer_half_float EXT_float_blend EXT_frag_depth EXT_sRGB "
    + "EXT_shader_texture_lod EXT_texture_compression_bptc "
    + "EXT_texture_compression_rgtc EXT_texture_filter_anisotropic "
    + "KHR_parallel_shader_compile OES_element_index_uint "
    + "OES_fbo_render_mipmap OES_standard_derivatives OES_texture_float "
    + "OES_texture_float_linear OES_texture_half_float "
    + "OES_texture_half_float_linear OES_vertex_array_object "
    + "WEBGL_color_buffer_float WEBGL_compressed_texture_astc "
    + "WEBGL_compressed_texture_etc WEBGL_compressed_texture_etc1 "
    + "WEBGL_compressed_texture_s3tc WEBGL_compressed_texture_s3tc_srgb "
    + "WEBGL_debug_renderer_info WEBGL_debug_shaders WEBGL_depth_texture "
    + "WEBGL_draw_buffers WEBGL_lose_context WEBGL_multi_draw "
    + "WebGLVertexArrayObjectOES",
  "not covered yet":
    "AudioParamMap AudioPlaybackStats AudioWorkletNode DOMRectList "
    + "DataTransferItem DataTransferItemList FileList FontData "
    + "FontFaceSetLoadEvent GPUCompilationInfo GPUCompilationMessage "
    + "GPUExternalTexture GPUInternalError GPUOutOfMemoryError "
    + "GPUPipelineError GPURenderPassEncoder GPUUncapturedErrorEvent "
    + "GPUValidationError Gamepad GamepadButton GamepadEvent "
    + "GamepadHapticActuator GamepadPose GamepadTouch IdleDeadline "
    + "ImageTrack ImageTrackList KeyboardLayoutMap MediaQueryListEvent "
    + "MediaStream MediaStreamAudioSourceNode MediaStreamTrack "
    + "OfflineAudioCompletionEvent PerformanceEntry "
    + "PerformanceEventTiming PerformanceMark PerformanceMeasure "
    + "PerformanceNavigationTiming PerformanceObserverEntryList "
    + "PerformanceResourceTiming PerformanceServerTiming "
    + "PromiseRejectionEvent Touch TouchList WakeLockSentinel "
    + "WebGLActiveInfo WebGLContextEvent WebGLShaderPrecisionFormat "
    + "WebGLSync WebGLUniformLocation Yuzuko.AccessibleNode "
    + "Yuzuko.ComputedAccessibleNode Yuzuko.Demuxer Yuzuko.HttpRequest "
    + "Yuzuko.Library Yuzuko.TcpConn Yuzuko.TlsConn Yuzuko.Tray "
    + "Yuzuko.WindowSurface",
};

// Rows that are still kept alive. Remove a name once it is fixed.
const known = [
  // The worklet record holds its port by a strong handle.
  "AudioWorklet",
  // The stream it feeds keeps the context.
  "MediaStreamAudioDestinationNode",
  // The device record holds its child objects and `lost` by strong handles.
  "GPUAdapterInfo",
  "GPUDevice",
  "GPUQueue",
  "GPUSupportedFeatures",
  "GPUSupportedLimits",
  // The pending `closed` promise is held by a strong handle, and here its
  // reactions refer to the reader or writer.
  "ReadableStreamBYOBReader",
  "ReadableStreamDefaultReader",
  "WritableStreamDefaultWriter",
];

const builtins = new Set(
  ("AggregateError Array ArrayBuffer AsyncDisposableStack AsyncIterator "
    + "BigInt BigInt64Array BigUint64Array Boolean DataView Date "
    + "DisposableStack Error EvalError FinalizationRegistry Float16Array "
    + "Float32Array Float64Array Function Int16Array Int32Array Int8Array "
    + "Iterator Map Number Object Promise Proxy RangeError ReferenceError "
    + "RegExp Set SharedArrayBuffer String SuppressedError Symbol SyntaxError "
    + "TypeError URIError Uint16Array Uint32Array Uint8Array "
    + "Uint8ClampedArray WeakMap WeakRef WeakSet").split(" "),
);

function classes(object: Any, prefix: string): string[] {
  return Object.getOwnPropertyNames(object)
    .filter((name) =>
      /^[A-Z]/.test(name) && !builtins.has(name)
      && typeof object[name] === "function" && object[name].prototype
    )
    .map((name) => prefix + name);
}

Yuzuko.test("every class has a row", () => {
  const listed = new Set([
    ...Object.keys(rows),
    ...Object.values(skipped).flatMap((names) => names.split(" ")),
  ]);
  const missing = [...classes(scope, ""), ...classes(yuzuko, "Yuzuko.")]
    .filter((name) => !listed.has(name));
  if (missing.length > 0) {
    throw new Error(`no row for ${missing.join(" ")}`);
  }
});

// Makes what `object` holds refer back to it.
function refer(object: Any): void {
  const back = () => object;
  const hold = (value: unknown) => {
    if (value instanceof Promise) {
      value.then(back, back);
    } else if (typeof value === "object" && value !== null) {
      Reflect.set(value, "__owner", object);
    }
  };
  Reflect.set(object, "__self", object);
  for (
    let prototype = Object.getPrototypeOf(object);
    prototype !== null && prototype !== Object.prototype;
    prototype = Object.getPrototypeOf(prototype)
  ) {
    for (const name of Object.getOwnPropertyNames(prototype)) {
      try {
        // Reading the descriptor of some `DOMException` members throws.
        const property = Object.getOwnPropertyDescriptor(prototype, name)!;
        if (property.get === undefined) {
          continue;
        }
        if (name.startsWith("on") && property.set !== undefined) {
          property.set.call(object, back);
        } else {
          hold(property.get.call(object));
        }
      } catch {
        // Not every getter applies to every instance.
      }
    }
  }
  if (object instanceof EventTarget) {
    object.addEventListener("leak", back);
  }
}

// Gives the runtime the chance to release what it releases lazily.
async function collect(): Promise<void> {
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  gc();
  for (let i = 0; i < 2000; i++) {
    new ReadableStream();
  }
  const context = audio();
  for (let i = 0; i < 400; i++) {
    context.createGain();
  }
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  gc();
}

// Four of each, as one value may stay held by a stale reference.
async function make(create: Create): Promise<WeakRef<object>[]> {
  const refs: WeakRef<object>[] = [];
  for (let i = 0; i < 4; i++) {
    const object = await create() as object | undefined | null;
    if (object === undefined || object === null) {
      break;
    }
    refer(object);
    refs.push(new WeakRef(object));
  }
  return refs;
}

function alive(refs: WeakRef<object>[]): number {
  return refs.filter((ref) => ref.deref() !== undefined).length;
}

Yuzuko.test("every dropped object is collected", async () => {
  const created: [string, WeakRef<object>[]][] = [];
  const broken: string[] = [];
  for (const [name, create] of Object.entries(rows)) {
    try {
      created.push([name, await make(create)]);
    } catch (error) {
      broken.push(`${name}: ${error}`);
    }
  }
  let kept = created;
  for (let round = 0; round < 8 && kept.length > 0; round++) {
    await collect();
    kept = kept.filter(([, refs]) => alive(refs) > 1);
  }
  const names = kept.map(([name]) => name);
  const leaked = names.filter((name) => !known.includes(name));
  const fixed = known.filter((name) =>
    !names.includes(name)
    && created.some(([row, refs]) => row === name && refs.length > 0)
  );
  if (broken.length + leaked.length + fixed.length > 0) {
    throw new Error(
      `kept alive: ${leaked.join(" ")}\nfreed but listed as known: ${
        fixed.join(" ")
      }\nnot created:\n${broken.join("\n")}`,
    );
  }
});
