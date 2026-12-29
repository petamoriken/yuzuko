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
const program = (context: Any) => {
  const linked = context.createProgram();
  for (
    const [type, source] of [
      [
        context.VERTEX_SHADER,
        "attribute vec4 p; void main() { gl_Position = p; }",
      ],
      [
        context.FRAGMENT_SHADER,
        "uniform lowp vec4 u; void main() { gl_FragColor = u; }",
      ],
    ]
  ) {
    const compiled = context.createShader(type);
    context.shaderSource(compiled, source);
    context.compileShader(compiled);
    context.attachShader(linked, compiled);
  }
  context.linkProgram(linked);
  return linked;
};
const image = async () => {
  const canvas = new OffscreenCanvas(1, 1);
  canvas.getContext("2d");
  const data = await (await canvas.convertToBlob()).arrayBuffer();
  const decoder = new ImageDecoder({ type: "image/png", data });
  await decoder.tracks.ready;
  return decoder;
};
const touch = () =>
  new scope.Touch({ identifier: 0, target: new EventTarget() });
const worklet = async () => {
  const context = audio();
  await context.audioWorklet.addModule(
    URL.createObjectURL(
      new Blob([
        "registerProcessor('p', class extends AudioWorkletProcessor {"
        + " process() {} });",
      ], { type: "text/javascript" }),
    ),
  );
  return new AudioWorkletNode(context, "p");
};
const event = (name: string): Create => () => new scope[name]("leak");

const rows: Record<string, Create> = {
  AbortController: () => new AbortController(),
  AbortSignal: () => AbortSignal.any([new AbortController().signal]),
  TaskController: () => new scope.TaskController(),
  TaskPriorityChangeEvent: () =>
    new scope.TaskPriorityChangeEvent("leak", {
      previousPriority: "background",
    }),
  TaskSignal: () =>
    scope.TaskSignal.any([], {
      priority: new scope.TaskController().signal,
    }),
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
  PermissionStatus: async () => await Yuzuko.permissions.query({ name: "env" }),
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
  "Yuzuko.ChildProcess": async () => {
    const child = new yuzuko.Command(yuzuko.execPath(), {
      args: ["help"],
      stdout: "null",
    }).spawn();
    await child.status;
    return child;
  },
  "Yuzuko.Command": () => new yuzuko.Command(yuzuko.execPath()),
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
  "Yuzuko.TcpListener": () => {
    const listener = yuzuko.listen({ hostname: "127.0.0.1", port: 0 });
    listener.close();
    return listener;
  },
  AudioParamMap: async () => (await worklet()).parameters,
  AudioPlaybackStats: () =>
    (new AudioContext({ sinkId: { type: "none" } } as Any) as Any)
      .playbackStats,
  AudioWorkletNode: () => worklet(),
  DataTransferItem: () => {
    const transfer = new scope.DataTransfer();
    return transfer.items.add("a", "text/plain");
  },
  DataTransferItemList: () => new scope.DataTransfer().items,
  FileList: () => new scope.DataTransfer().files,
  FontFaceSetLoadEvent: () => new scope.FontFaceSetLoadEvent("leak"),
  GPUCompilationInfo: gpu((device) => shader(device).getCompilationInfo()),
  GPUCompilationMessage: gpu(async (device) => {
    device.pushErrorScope("validation");
    const module = device.createShaderModule({ code: "nothing" });
    device.popErrorScope();
    return (await module.getCompilationInfo()).messages[0];
  }),
  GPUInternalError: () => new scope.GPUInternalError("a"),
  GPUOutOfMemoryError: () => new scope.GPUOutOfMemoryError("a"),
  GPUPipelineError: () =>
    new scope.GPUPipelineError("a", { reason: "internal" }),
  GPURenderPassEncoder: gpu((device) =>
    device.createCommandEncoder().beginRenderPass({
      colorAttachments: [{
        view: texture(device).createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    })
  ),
  GPUUncapturedErrorEvent: () =>
    new scope.GPUUncapturedErrorEvent("leak", {
      error: new scope.GPUValidationError("a"),
    }),
  GPUValidationError: () => new scope.GPUValidationError("a"),
  IdleDeadline: () => new Promise((resolve) => requestIdleCallback(resolve)),
  ImageTrack: async () => (await image()).tracks[0],
  ImageTrackList: async () => (await image()).tracks,
  KeyboardLayoutMap: () => (navigator as Any).keyboard.getLayoutMap(),
  MediaStream: () => new scope.MediaStream(),
  MediaStreamAudioSourceNode: () => {
    const context = new AudioContext({ sinkId: { type: "none" } } as Any);
    const { stream } = context.createMediaStreamDestination();
    return context.createMediaStreamSource(stream);
  },
  MediaStreamTrack: () =>
    new AudioContext({ sinkId: { type: "none" } } as Any)
      .createMediaStreamDestination().stream.getTracks()[0],
  OfflineAudioCompletionEvent: () =>
    new scope.OfflineAudioCompletionEvent("leak", {
      renderedBuffer: audio().createBuffer(1, 16, 8000),
    }),
  // The buffer keeps an entry until it is cleared.
  PerformanceMark: () => {
    const mark = performance.mark("leak", { detail: {} });
    performance.clearMarks();
    return mark;
  },
  PerformanceMeasure: () => {
    const measure = performance.measure("leak", { start: 0, detail: {} });
    performance.clearMeasures();
    return measure;
  },
  PerformanceObserverEntryList: () =>
    new Promise((resolve) => {
      const observer = new PerformanceObserver((list) => {
        observer.disconnect();
        resolve(list);
      });
      observer.observe({ entryTypes: ["mark"] });
      performance.mark("leak");
    }),
  PromiseRejectionEvent: () =>
    new scope.PromiseRejectionEvent("leak", { promise: Promise.resolve() }),
  Touch: () => touch(),
  TouchList: () => new scope.TouchEvent("leak", { touches: [touch()] }).touches,
  // A headless host may refuse the lock, and then there is nothing to collect.
  WakeLockSentinel: () =>
    (navigator as Any).wakeLock.request("screen").catch((error: Error) => {
      if (error.name === "NotAllowedError") {
        return null;
      }
      throw error;
    }),
  WebGLActiveInfo: webgl((context) =>
    context.getActiveAttrib(program(context), 0)
  ),
  WebGLContextEvent: () => new scope.WebGLContextEvent("leak"),
  WebGLShaderPrecisionFormat: webgl((context) =>
    context.getShaderPrecisionFormat(
      context.VERTEX_SHADER,
      context.HIGH_FLOAT,
    )
  ),
  WebGLSync: webgl((context) =>
    context.fenceSync(context.SYNC_GPU_COMMANDS_COMPLETE, 0)
  ),
  WebGLUniformLocation: webgl((context) =>
    context.getUniformLocation(program(context), "u")
  ),
  "Yuzuko.AccessibleNode": () => new yuzuko.AccessibleNode(),
  "Yuzuko.ComputedAccessibleNode": async () => {
    const window = new yuzuko.Window();
    const node = new yuzuko.AccessibleNode();
    window.surface.accessibleRoot?.appendChild(node);
    const computed = await window.getComputedAccessibleNode(node);
    window.close();
    return computed;
  },
  "Yuzuko.Demuxer": async () =>
    yuzuko.demux(
      await yuzuko.readFile(
        new URL("../fixtures/media/progressive.mp4", import.meta.url),
      ),
    ),
  "Yuzuko.TcpConn": async () => {
    const listener = yuzuko.listen({ hostname: "127.0.0.1", port: 0 });
    const accepted = listener.accept();
    const connection = await yuzuko.connect(listener.addr);
    (await accepted).close();
    connection.close();
    listener.close();
    return connection;
  },
  "Yuzuko.WindowSurface": () => {
    const window = new yuzuko.Window();
    const { surface } = window;
    window.close();
    return surface;
  },

  // States in which the runtime holds more than the object itself.
  "a reader with a pending read": () => {
    const held = reader().getReader();
    held.read().then(() => held);
    return held;
  },
  "a byte reader with a pending read": () => {
    const held = bytes().getReader({ mode: "byob" });
    held.read(new Uint8Array(4)).then(() => held);
    return held;
  },
  "a stream with a queued chunk": () => {
    let chunk: Any;
    const stream = new ReadableStream({
      start(controller) {
        chunk = {};
        controller.enqueue(chunk);
      },
    });
    chunk.stream = stream;
    return stream;
  },
  "a closed stream with a queued chunk": () => {
    let chunk: Any;
    const stream = new ReadableStream({
      start(controller) {
        chunk = {};
        controller.enqueue(chunk);
        controller.close();
      },
    });
    chunk.stream = stream;
    return stream;
  },
  "an errored stream": () => {
    const reason: Any = {};
    const stream = new ReadableStream({
      start(controller) {
        controller.error(reason);
      },
    });
    reason.stream = stream;
    return stream;
  },
  "a released reader": () => {
    const held = reader().getReader();
    held.closed.catch(() => held);
    held.releaseLock();
    return held;
  },
  "a writer with a queued write": () => {
    const held = new WritableStream({
      write: () => new Promise(() => {}),
    }).getWriter();
    const chunk = { held };
    held.write(chunk).then(() => held);
    held.write(chunk).then(() => held);
    held.close().then(() => held);
    return held;
  },
  "a transform stream with a pending write": () => {
    const held = new TransformStream();
    const writer = held.writable.getWriter();
    writer.write({ held }).then(() => held);
    return held;
  },
  "a transferred stream": () => {
    const source = reader();
    return structuredClone(source, { transfer: [source] } as Any);
  },
  "a teed stream": () => {
    const [left, right] = reader().tee();
    (left as Any).other = right;
    left.getReader().read().then(() => left);
    return right;
  },
  "a piped stream": () => {
    const source = reader();
    const done = source.pipeTo(new WritableStream());
    done.then(() => source);
    return source;
  },
  "a configured WebGPU canvas": gpu((device) => {
    const canvas = new OffscreenCanvas(4, 4) as Any;
    const context = canvas.getContext("webgpu");
    context.configure({ device, format: "rgba8unorm" });
    context.getCurrentTexture().owner = canvas;
    device.canvas = canvas;
    return canvas;
  }),
  "a mapped GPUBuffer": gpu(async (device) => {
    const mapped = device.createBuffer({
      size: 16,
      usage: 0x08,
      mappedAtCreation: true,
    });
    (mapped.getMappedRange() as Any).buffer = mapped;
    return mapped;
  }),
  "a decoder waiting for its data": () => {
    const decoder = new ImageDecoder({ type: "image/png", data: reader() });
    decoder.completed.then(() => decoder);
    decoder.tracks.ready.then(() => decoder);
    return decoder;
  },
  "a configured video decoder": () => {
    const decoder = new VideoDecoder({ output() {}, error() {} });
    decoder.configure({ codec: "vp09.00.10.08" });
    decoder.flush().then(() => decoder);
    return decoder;
  },
  "a child process status": async () => {
    const child = new yuzuko.Command(yuzuko.execPath(), {
      args: ["help"],
      stdout: "null",
    }).spawn();
    (child.status as Any).child = child;
    await child.status;
    return child;
  },
  "a child process stream": async () => {
    const child = new yuzuko.Command(yuzuko.execPath(), {
      args: ["help"],
      stdout: "piped",
    }).spawn();
    (child.stdout as Any).child = child;
    await child.output();
    return child;
  },
  "a foreign library": () => {
    const path = {
      darwin: "libSystem.dylib",
      linux: "libc.so.6",
      windows: "kernel32.dll",
    }[yuzuko.build.os as "darwin"];
    return yuzuko.dlopen(path, {});
  },
  "Yuzuko.UnsafePointerView": () =>
    new yuzuko.UnsafePointerView(yuzuko.UnsafePointer.create(1n)),
  "Yuzuko.UnsafeFnPointer": () => {
    const object = new yuzuko.UnsafeFnPointer(
      yuzuko.UnsafePointer.create(1n),
      { parameters: [], result: "void" },
    );
    // The function and its owner refer to each other.
    object.call.owner = object;
    return object;
  },
  "Yuzuko.UnsafeCallback": () => {
    const callback = new yuzuko.UnsafeCallback({}, () => {});
    callback.close();
    return callback;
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
  "not implemented": "GPUExternalTexture",
  "only the host makes one": "MediaQueryListEvent",
  "one per realm, which keeps it":
    "CacheStorage Clipboard Crypto EventCounts FontFaceSet GPU Keyboard "
    + "Navigator Performance Scheduler Screen SubtleCrypto WakeLock "
    + "WGSLLanguageFeatures",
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
  "not covered yet": "DOMRectList FontData Gamepad GamepadButton GamepadEvent "
    + "GamepadHapticActuator GamepadPose GamepadTouch PerformanceEntry "
    + "PerformanceEventTiming PerformanceNavigationTiming "
    + "PerformanceResourceTiming PerformanceServerTiming Yuzuko.Library "
    + "Yuzuko.TlsConn Yuzuko.TlsListener Yuzuko.Tray",
};

// Rows that are still kept alive. Remove a name once it is fixed.
const known: string[] = [];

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
    }
    if (typeof value === "object" && value !== null) {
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
