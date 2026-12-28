import {
  channels,
  drawBitmap,
  drawTriangle,
  readPixel,
  triangleShader,
} from "./webgpu_draw.ts";

function assert(condition: unknown, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

function errorName(error: unknown): string {
  return error instanceof Error ? error.name : "";
}

function meetsCompatibilityLimits(limits: GPUSupportedLimits): boolean {
  return limits.maxTextureDimension1D >= 4096
    && limits.maxTextureDimension2D >= 4096
    && limits.maxTextureDimension3D >= 2048
    && limits.maxTextureArrayLayers >= 256
    && limits.maxBindGroups >= 4
    && limits.maxBindGroupsPlusVertexBuffers >= 24
    && limits.maxBindingsPerBindGroup >= 1000
    && limits.maxDynamicUniformBuffersPerPipelineLayout >= 8
    && limits.maxDynamicStorageBuffersPerPipelineLayout >= 4
    && limits.maxSampledTexturesPerShaderStage >= 16
    && limits.maxSamplersPerShaderStage >= 16
    && limits.maxStorageBuffersPerShaderStage >= 8
    && limits.maxStorageBuffersInVertexStage >= 0
    && limits.maxStorageBuffersInFragmentStage >= 4
    && limits.maxStorageTexturesPerShaderStage >= 4
    && limits.maxStorageTexturesInVertexStage >= 0
    && limits.maxStorageTexturesInFragmentStage >= 4
    && limits.maxUniformBuffersPerShaderStage >= 12
    && limits.maxUniformBufferBindingSize >= 16384
    && limits.maxStorageBufferBindingSize >= 134217728
    && limits.maxVertexBuffers >= 8
    && limits.maxBufferSize >= 268435456
    && limits.maxVertexAttributes >= 16
    && limits.maxVertexBufferArrayStride >= 2048
    && limits.maxInterStageShaderVariables >= 15
    && limits.maxColorAttachments >= 4
    && limits.maxColorAttachmentBytesPerSample >= 32
    && limits.maxComputeWorkgroupStorageSize >= 16384
    && limits.maxComputeInvocationsPerWorkgroup >= 128
    && limits.maxComputeWorkgroupSizeX >= 128
    && limits.maxComputeWorkgroupSizeY >= 128
    && limits.maxComputeWorkgroupSizeZ >= 64
    && limits.maxComputeWorkgroupsPerDimension >= 65535
    && limits.minUniformBufferOffsetAlignment <= 256
    && limits.minStorageBufferOffsetAlignment <= 256;
}

async function adapterOrSkip() {
  const fallback = await navigator.gpu.requestAdapter({
    forceFallbackAdapter: true,
  });
  assert(fallback === null, "fallback adapter");
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) {
    console.log("webgpu-skipped");
    return null;
  }
  console.log("webgpu-ran");
  return adapter;
}

async function anotherAdapter(
  options?: GPURequestAdapterOptions,
): Promise<GPUAdapter> {
  const adapter = options
    ? await navigator.gpu.requestAdapter(options)
    : await navigator.gpu.requestAdapter();
  if (adapter === null) {
    throw new Error("adapter");
  }
  return adapter;
}

// A time limit that does not outlive the wait it bounds.
function limit<T>(work: Promise<T>, ms: number, message: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const expired = new Promise<never>((_resolve, reject) => {
    timer = setTimeout(() => reject(new Error(message)), ms);
  });
  return Promise.race([work, expired]).finally(() => clearTimeout(timer));
}

// `work`, or `null` after `ms`, without leaving the timer behind.
function within<T>(work: Promise<T>, ms: number): Promise<T | null> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const expired = new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), ms);
  });
  return Promise.race([work, expired]).finally(() => clearTimeout(timer));
}

Yuzuko.test("webgpu constructors keep their intrinsic errors", () => {
  const TypeErrorCtor = TypeError;
  const StringCtor = String;
  const defineProperty = Object.defineProperty;
  globalThis.TypeError = function ReplacedTypeError() {
    return new TypeErrorCtor("replaced");
  } as ErrorConstructor;
  globalThis.String = function ReplacedString() {
    return "replaced";
  } as StringConstructor;
  Object.defineProperty = (() => {
    throw new TypeErrorCtor("replaced defineProperty");
  }) as typeof Object.defineProperty;
  try {
    for (const constructor of [
      GPUError,
      GPUSupportedLimits,
      GPUSupportedFeatures,
      WGSLLanguageFeatures,
      GPUCompilationInfo,
      GPUCompilationMessage,
    ]) {
      let error: unknown = null;
      try {
        new constructor();
      } catch (caught) {
        error = caught;
      }
      assert(
        error instanceof TypeErrorCtor
          && error.message === "Illegal constructor",
        constructor.name,
      );
      let called: unknown = null;
      try {
        // @ts-expect-error interface objects are not constructable or callable.
        constructor();
      } catch (caught) {
        called = caught;
      }
      assert(
        called instanceof TypeErrorCtor
          && called instanceof Error
          && called.message === "Illegal constructor",
        `${constructor.name} call`,
      );
    }
    let missing: unknown = null;
    try {
      // @ts-expect-error options are required.
      new GPUPipelineError();
    } catch (caught) {
      missing = caught;
    }
    assert(
      missing instanceof TypeErrorCtor
        && missing.message === "GPUPipelineError options are required",
      "GPUPipelineError",
    );
    let invalid: unknown = null;
    try {
      new GPUPipelineError("", {
        // @ts-expect-error nope is not a GPUPipelineErrorReason.
        reason: "nope",
      });
    } catch (caught) {
      invalid = caught;
    }
    assert(
      invalid instanceof TypeErrorCtor
        && invalid.message === "The pipeline error reason is invalid",
      "pipeline reason",
    );
    const error = new GPUPipelineError("false", { reason: "internal" });
    assert(error.message === "false", "pipeline string");
    assert(error.reason === "internal", "pipeline reason");
  } finally {
    globalThis.TypeError = TypeErrorCtor;
    globalThis.String = StringCtor;
    Object.defineProperty = defineProperty;
  }
});

Yuzuko.test("preferred format and an empty feature request", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    let threw = false;
    try {
      navigator.gpu.getPreferredCanvasFormat();
    } catch (error) {
      threw = errorName(error) === "InvalidStateError";
    }
    assert(threw, "preferred format without an adapter");
    return;
  }
  const format = navigator.gpu.getPreferredCanvasFormat();
  assert(
    format === "bgra8unorm" || format === "rgba8unorm",
    format,
  );
  assert(typeof adapter.features.has === "function", "features");
  assert(adapter.limits.maxTextureDimension2D >= 1, "limits");
  assert(adapter.isFallbackAdapter === false, "fallback flag");
  if (adapter.features.has("depth-clip-control")) {
    const requested = await adapter.requestDevice({
      requiredFeatures: ["depth-clip-control"],
    });
    assert(requested.features.has("depth-clip-control"), "depth clip");
    requested.destroy();
    let consumed = false;
    try {
      await adapter.requestDevice();
    } catch (error) {
      consumed = errorName(error) === "OperationError";
    }
    assert(consumed, "consumed after destroy");
  } else {
    let rejected = false;
    try {
      await adapter.requestDevice({
        requiredFeatures: ["depth-clip-control"],
      });
    } catch (error) {
      rejected = error instanceof TypeError;
    }
    assert(rejected, "required feature");
  }
  const empty = await anotherAdapter();
  const device = await empty.requestDevice();
  device.destroy();
  let consumed = false;
  try {
    await empty.requestDevice();
  } catch (error) {
    consumed = errorName(error) === "OperationError";
  }
  assert(consumed, "consumed after destroy");
  const limits = await anotherAdapter();
  let rejected = false;
  try {
    await limits.requestDevice({
      // @ts-expect-error not-a-feature is not a GPUFeatureName.
      requiredFeatures: ["not-a-feature"],
    });
  } catch (error) {
    rejected = error instanceof TypeError;
  }
  assert(rejected, "invalid feature name");
  const above = limits.limits.maxTextureDimension2D + 1;
  rejected = false;
  try {
    await limits.requestDevice({
      requiredLimits: { maxTextureDimension2D: above },
    });
  } catch (error) {
    rejected = errorName(error) === "OperationError"
      && error instanceof Error
      && error.message.includes("required limit");
  }
  assert(rejected, "required limit");
  let range = false;
  try {
    await limits.requestDevice({
      requiredLimits: { maxTextureDimension2D: -1 },
    });
  } catch (error) {
    range = errorName(error) === "TypeError";
  }
  assert(range, "required limit range");
  let unknown = false;
  try {
    await limits.requestDevice({
      requiredLimits: { unknownLimitName: 1 },
    });
  } catch (error) {
    unknown = errorName(error) === "OperationError";
  }
  assert(unknown, "unknown limit");
  let alignment = false;
  try {
    await limits.requestDevice({
      requiredLimits: { minUniformBufferOffsetAlignment: 3 },
    });
  } catch (error) {
    alignment = errorName(error) === "OperationError";
  }
  assert(alignment, "alignment limit");
  const undefinedLimit = await limits.requestDevice({
    requiredLimits: { unknownLimitName: undefined },
  });
  undefinedLimit.destroy();
  let afterSuccess = false;
  try {
    await limits.requestDevice();
  } catch (error) {
    afterSuccess = errorName(error) === "OperationError";
  }
  assert(afterSuccess, "consumed after a successful request");
});

Yuzuko.test("requestDevice accepts every advertised feature and limit", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const requiredFeatures = [...adapter.features] as GPUFeatureName[];
  const requiredLimits: Record<string, number> = { ...adapter.limits };
  const device = await adapter.requestDevice({
    requiredFeatures,
    requiredLimits,
  });
  for (const feature of requiredFeatures) {
    assert(device.features.has(feature), feature);
  }
  if (device.features.has("texture-formats-tier1")) {
    assert(
      device.features.has("rg11b10ufloat-renderable"),
      "tier1 enables rg11b10ufloat-renderable",
    );
    device.pushErrorScope("validation");
    const norm = device.createTexture({
      size: [1, 1, 1],
      format: "r16unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING
        | GPUTextureUsage.RENDER_ATTACHMENT,
    });
    assert(await device.popErrorScope() === null, "r16unorm");
    norm.destroy();
    device.pushErrorScope("validation");
    const stored = device.createTexture({
      size: [1, 1, 1],
      format: "r8uint",
      usage: GPUTextureUsage.STORAGE_BINDING,
    });
    assert(await device.popErrorScope() === null, "r8uint storage");
    stored.destroy();
    device.pushErrorScope("validation");
    const multisampled = device.createTexture({
      size: [1, 1, 1],
      format: "r8snorm",
      sampleCount: 4,
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    assert(await device.popErrorScope() === null, "r8snorm multisample");
    multisampled.destroy();
    device.pushErrorScope("validation");
    device.createTexture({
      size: [1, 1, 1],
      format: "r16unorm",
      sampleCount: 4,
      usage: GPUTextureUsage.RENDER_ATTACHMENT
        | GPUTextureUsage.STORAGE_BINDING,
    });
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "multisample storage",
    );
    device.pushErrorScope("validation");
    device.createBindGroupLayout({
      entries: [
        {
          binding: 0,
          visibility: GPUShaderStage.COMPUTE,
          storageTexture: { format: "r8uint", access: "write-only" },
        },
      ],
    });
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "r8uint write-only layout",
    );
    device.pushErrorScope("validation");
    device.createBindGroupLayout({
      entries: [
        {
          binding: 0,
          visibility: GPUShaderStage.COMPUTE,
          storageTexture: { format: "r8uint", access: "read-write" },
        },
      ],
    });
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "r8uint read-write layout",
    );
    device.pushErrorScope("validation");
    const module = device.createShaderModule({
      code: `
        @group(0) @binding(0) var tex: texture_storage_2d<r8uint, write>;
        @compute @workgroup_size(1) fn main() { _ = tex; }
      `,
    });
    device.createComputePipeline({ layout: "auto", compute: { module } });
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "r8uint write pipeline",
    );
  }
  if (device.features.has("texture-compression-bc")) {
    device.pushErrorScope("validation");
    const compressed = device.createTexture({
      size: [4, 4, 1],
      format: "bc1-rgba-unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST,
    });
    assert(await device.popErrorScope() === null, "bc1-rgba-unorm");
    compressed.destroy();
  }
  if (!device.features.has("texture-compression-etc2")) {
    device.pushErrorScope("validation");
    const etc = device.createTexture({
      size: [4, 4, 1],
      format: "etc2-rgb8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING,
    });
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "etc2 without the feature",
    );
    etc.destroy();
  }
  device.destroy();
});

Yuzuko.test("too many bind group layouts is a validation error", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const layout = device.createBindGroupLayout({ entries: [] });
  const bindGroupLayouts = Array.from({ length: 9 }, () => layout);
  device.pushErrorScope("validation");
  const pipeline = device.createPipelineLayout({ bindGroupLayouts });
  assert(pipeline instanceof GPUPipelineLayout, "layout");
  const error = await device.popErrorScope();
  assert(error instanceof GPUValidationError, "too many groups");
  const other = await (await anotherAdapter()).requestDevice();
  device.pushErrorScope("validation");
  other.pushErrorScope("out-of-memory");
  const nested = device.createPipelineLayout({ bindGroupLayouts });
  assert(nested instanceof GPUPipelineLayout, "nested layout");
  const nestedError = await device.popErrorScope();
  assert(
    nestedError instanceof GPUValidationError,
    "scope under another device",
  );
  assert(await other.popErrorScope() === null, "displaced scope");

  const foreignLayout = other.createBindGroupLayout({ entries: [] });
  device.pushErrorScope("validation");
  const mixed = device.createPipelineLayout({
    bindGroupLayouts: [layout, foreignLayout],
  });
  assert(mixed instanceof GPUPipelineLayout, "mismatched layout");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "layout device",
  );
  const foreignBuffer = other.createBuffer({
    size: 16,
    usage: GPUBufferUsage.COPY_DST,
  });
  device.pushErrorScope("validation");
  device.queue.writeBuffer(foreignBuffer, 0, new Uint8Array(16));
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "writeBuffer device",
  );
  const source = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
  });
  const copyEncoder = device.createCommandEncoder();
  copyEncoder.copyBufferToBuffer(source, 0, foreignBuffer, 0, 4);
  device.pushErrorScope("validation");
  copyEncoder.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "copy device",
  );
  device.pushErrorScope("validation");
  const invalidBuffer = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.COPY_SRC
      | GPUBufferUsage.COPY_DST
      | GPUBufferUsage.MAP_READ,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid usage",
  );
  const destroyedBuffer = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
  });
  destroyedBuffer.destroy();
  const stateEncoder = device.createCommandEncoder();
  stateEncoder.copyBufferToBuffer(destroyedBuffer, 0, invalidBuffer, 0, 4);
  device.pushErrorScope("validation");
  stateEncoder.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid wins over destroyed",
  );
  const submitted = device.createCommandEncoder().finish();
  device.pushErrorScope("validation");
  device.queue.submit([submitted, submitted]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "duplicate submit",
  );
  device.pushErrorScope("validation");
  device.queue.submit([submitted]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "resubmit",
  );

  other.destroy();
  device.pushErrorScope("validation");
  device.destroy();
  assert(await device.popErrorScope() === null, "lost scope");
  let empty = "";
  try {
    await device.popErrorScope();
  } catch (error) {
    empty = errorName(error);
  }
  assert(empty === "OperationError", "empty lost scope");
});

Yuzuko.test("a triangle readback and the same current texture", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const canvas = new OffscreenCanvas(16, 16);
  const context = canvas.getContext("webgpu")!;
  assert(context !== null, "context");
  context.configure({ device, format, alphaMode: "opaque" });
  const first = context.getCurrentTexture();
  const second = context.getCurrentTexture();
  assert(first === second, "same texture");
  drawTriangle(device, first, format);
  const center = channels(await readPixel(device, first, 8, 8), format);
  const corner = channels(await readPixel(device, first, 0, 0), format);
  assert(center.g > 200 && center.r < 40 && center.b < 40, "center green");
  assert(corner.r < 40 && corner.g < 40 && corner.b < 40, "corner clear");
  context.unconfigure();
  context.configure({ device, format, alphaMode: "premultiplied" });
  assert(context.getCurrentTexture() !== first, "new texture");
  const dimensionLimit = device.limits.maxTextureDimension2D;
  const wide = new OffscreenCanvas(1, 1);
  const wideContext = wide.getContext("webgpu")!;
  wideContext.configure({ device, format, alphaMode: "opaque" });
  assert(wideContext.getConfiguration() !== null, "canvas at one pixel");
  wide.width = dimensionLimit + 1;
  device.pushErrorScope("validation");
  wideContext.configure({ device, format, alphaMode: "opaque" });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "canvas dimension over limit",
  );
  assert(
    wideContext.getConfiguration() !== null,
    "oversize configure leaves the previous configuration",
  );
  const edge = new OffscreenCanvas(dimensionLimit, 1);
  const edgeContext = edge.getContext("webgpu")!;
  device.pushErrorScope("validation");
  edgeContext.configure({ device, format, alphaMode: "opaque" });
  assert(await device.popErrorScope() === null, "canvas dimension at limit");
  device.destroy();
});

Yuzuko.test("an ImageBitmap is sampled as a texture", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const image = new ImageData(new Uint8ClampedArray([0, 255, 0, 255]), 1, 1);
  const bitmap = await createImageBitmap(image);
  const target = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  drawBitmap(device, target, "rgba8unorm", bitmap);
  const pixel = channels(await readPixel(device, target, 0, 0), "rgba8unorm");
  assert(pixel.g > 200 && pixel.r < 40 && pixel.b < 40, "sampled green");
  device.destroy();
});

Yuzuko.test("a GPUTexture bind group resource binds its default view", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const image = new ImageData(new Uint8ClampedArray([0, 255, 0, 255]), 1, 1);
  const bitmap = await createImageBitmap(image);
  const target = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  device.pushErrorScope("validation");
  drawBitmap(device, target, "rgba8unorm", bitmap, true);
  const error = await device.popErrorScope();
  assert(error === null, `no validation error: ${error?.message}`);
  const pixel = channels(await readPixel(device, target, 0, 0), "rgba8unorm");
  assert(pixel.g > 200 && pixel.r < 40 && pixel.b < 40, "sampled green");
  device.destroy();
});

Yuzuko.test("createBindGroup checks the state of a texture resource", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const entries: GPUBindGroupLayoutEntry[] = [
    {
      binding: 0,
      visibility: GPUShaderStage.COMPUTE,
      texture: { sampleType: "unfilterable-float" },
    },
    {
      binding: 0,
      visibility: GPUShaderStage.FRAGMENT,
      texture: { sampleType: "unfilterable-float", multisampled: true },
    },
    {
      binding: 0,
      visibility: GPUShaderStage.COMPUTE,
      storageTexture: { access: "read-only", format: "r32float" },
    },
    {
      binding: 0,
      visibility: GPUShaderStage.COMPUTE,
      storageTexture: { access: "write-only", format: "r32float" },
    },
  ];
  async function bind(
    entry: GPUBindGroupLayoutEntry,
    state: "destroyed" | "invalid",
    asView: boolean,
  ) {
    const layout = device.createBindGroupLayout({ entries: [entry] });
    let texture: GPUTexture;
    if (state === "invalid") {
      device.pushErrorScope("validation");
      texture = device.createTexture({
        size: [0, 0],
        format: "rgba8unorm",
        usage: GPUTextureUsage.TEXTURE_BINDING,
      });
      await device.popErrorScope();
    } else {
      const storage = entry.storageTexture !== undefined;
      const multisampled = entry.texture?.multisampled === true;
      texture = device.createTexture({
        size: [1, 1],
        format: storage ? "r32float" : "rgba8unorm",
        sampleCount: multisampled ? 4 : 1,
        usage: (storage
          ? GPUTextureUsage.STORAGE_BINDING
          : GPUTextureUsage.TEXTURE_BINDING)
          | (multisampled ? GPUTextureUsage.RENDER_ATTACHMENT : 0),
      });
      texture.destroy();
    }
    device.pushErrorScope("validation");
    const resource = asView ? texture.createView() : texture;
    await device.popErrorScope();
    device.pushErrorScope("validation");
    device.createBindGroup({ layout, entries: [{ binding: 0, resource }] });
    return (await device.popErrorScope()) !== null;
  }
  for (const entry of entries) {
    for (const asView of [false, true]) {
      const kind = `${JSON.stringify(entry.texture ?? entry.storageTexture)} ${
        asView ? "view" : "texture"
      }`;
      assert(
        !(await bind(entry, "destroyed", asView)),
        `a destroyed texture binds: ${kind}`,
      );
      if (
        entry.texture?.multisampled !== true
        && entry.storageTexture === undefined
      ) {
        assert(
          await bind(entry, "invalid", asView),
          `an invalid texture is an error: ${kind}`,
        );
      }
    }
  }
  device.destroy();
});

Yuzuko.test("two canvases keep distinct textures", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const left = new OffscreenCanvas(4, 4).getContext("webgpu")!;
  const right = new OffscreenCanvas(4, 4).getContext("webgpu")!;
  left.configure({ device, format });
  right.configure({ device, format });
  const leftTexture = left.getCurrentTexture();
  const rightTexture = right.getCurrentTexture();
  assert(leftTexture !== rightTexture, "distinct");
  clear(device, leftTexture, { r: 1, g: 0, b: 0, a: 1 });
  clear(device, rightTexture, { r: 0, g: 0, b: 1, a: 1 });
  const red = channels(await readPixel(device, leftTexture, 0, 0), format);
  const blue = channels(await readPixel(device, rightTexture, 0, 0), format);
  assert(red.r > 200 && red.b < 40, "left red");
  assert(blue.b > 200 && blue.r < 40, "right blue");
  device.destroy();
});

Yuzuko.test("validation scope, lost device, and pass validation", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  device.pushErrorScope("out-of-memory");
  assert(await device.popErrorScope() === null, "empty out-of-memory");
  device.pushErrorScope("validation");
  device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.VERTEX,
  });
  const error = await device.popErrorScope();
  assert(error instanceof GPUValidationError, "validation error");
  let invalid = false;
  try {
    // @ts-expect-error createComputePipeline requires a descriptor.
    device.createComputePipeline.call(device);
  } catch (caught) {
    invalid = caught instanceof TypeError;
  }
  assert(invalid, "compute pipeline descriptor");
  const compute = device.createCommandEncoder().beginComputePass();
  compute.end();
  const canvas = new OffscreenCanvas(4, 4);
  const context = canvas.getContext("webgpu")!;
  context.configure({
    device,
    format: navigator.gpu.getPreferredCanvasFormat(),
  });
  invalid = false;
  try {
    device.createCommandEncoder().beginRenderPass({
      colorAttachments: [{
        view: context.getCurrentTexture().createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
      // @ts-expect-error a depth attachment requires a view.
      depthStencilAttachment: {},
    });
  } catch (caught) {
    invalid = caught instanceof TypeError;
  }
  assert(invalid, "depth attachment");
  const depth = device.createTexture({
    size: [1, 1],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  device.pushErrorScope("validation");
  {
    const encoder = device.createCommandEncoder();
    encoder.beginRenderPass({ colorAttachments: [undefined!] }).end();
    encoder.finish();
  }
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "empty render pass",
  );
  device.pushErrorScope("validation");
  {
    const encoder = device.createCommandEncoder();
    encoder.beginRenderPass({
      colorAttachments: [undefined!],
      depthStencilAttachment: {
        view: depth.createView(),
        depthLoadOp: "load",
        depthStoreOp: "store",
      },
    }).end();
    encoder.finish();
  }
  assert((await device.popErrorScope()) === null, "undefined color slot");
  device.pushErrorScope("validation");
  {
    const encoder = device.createCommandEncoder();
    encoder.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: depth.createView(),
        depthLoadOp: "clear",
        depthStoreOp: "store",
        depthClearValue: undefined!,
      },
    }).end();
    encoder.finish();
  }
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "undefined depth clear",
  );
  const queries = device.createQuerySet({ type: "occlusion", count: 2 });
  device.pushErrorScope("validation");
  {
    const encoder = device.createCommandEncoder();
    encoder.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: depth.createView(),
        depthLoadOp: "load",
        depthStoreOp: "store",
      },
      timestampWrites: {
        querySet: queries,
        beginningOfPassWriteIndex: 0,
      },
    }).end();
    encoder.finish();
  }
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "occlusion query used as timestamp",
  );
  const color = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const multisampled = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    sampleCount: 4,
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  device.pushErrorScope("validation");
  const badView = color.createView({ baseArrayLayer: 1 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "view layer",
  );
  device.pushErrorScope("validation");
  {
    const encoder = device.createCommandEncoder();
    encoder.beginRenderPass({
      colorAttachments: [{
        view: multisampled.createView(),
        resolveTarget: badView,
        loadOp: "clear",
        storeOp: "store",
      }],
    }).end();
    encoder.finish();
  }
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid resolve target",
  );
  {
    const encoder = device.createCommandEncoder();
    const buffer = device.createBuffer({
      size: 16,
      usage: GPUBufferUsage.COPY_DST,
    });
    encoder.finish();
    device.pushErrorScope("validation");
    encoder.clearBuffer(buffer);
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "finished encoder",
    );
    device.pushErrorScope("validation");
    const pass = encoder.beginRenderPass({ colorAttachments: [] });
    assert(pass instanceof GPURenderPassEncoder, "render pass after finish");
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "beginRenderPass after finish",
    );
    device.pushErrorScope("validation");
    const compute = encoder.beginComputePass();
    assert(
      compute instanceof GPUComputePassEncoder,
      "compute pass after finish",
    );
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "beginComputePass after finish",
    );
    device.pushErrorScope("validation");
    pass.end();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "end render pass after finish",
    );
    device.pushErrorScope("validation");
    compute.end();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "end compute pass after finish",
    );
    device.pushErrorScope("validation");
    const repeated = encoder.finish();
    assert(repeated instanceof GPUCommandBuffer, "second finish");
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "finish twice",
    );
    device.pushErrorScope("validation");
    device.queue.submit([repeated]);
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "submit a repeated finish",
    );
    const target = device.createTexture({
      size: [1, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const open = device.createCommandEncoder();
    const render = open.beginRenderPass({
      colorAttachments: [{
        view: target.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    render.end();
    device.pushErrorScope("validation");
    render.draw(1);
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "ended render pass",
    );
    const endedCompute = open.beginComputePass();
    endedCompute.end();
    device.pushErrorScope("validation");
    endedCompute.dispatchWorkgroups(1);
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "ended compute pass",
    );
    device.pushErrorScope("validation");
    render.end();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "render end twice",
    );
    device.pushErrorScope("validation");
    endedCompute.end();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "compute end twice",
    );
    const overlapped = device.createCommandEncoder();
    const held = overlapped.beginRenderPass({
      colorAttachments: [{
        view: target.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    const orphan = overlapped.beginComputePass();
    device.pushErrorScope("validation");
    orphan.end();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "orphan pass end",
    );
    held.end();
    device.pushErrorScope("validation");
    const overlappedBuffer = overlapped.finish();
    assert(
      overlappedBuffer instanceof GPUCommandBuffer,
      "finish after an overlapping pass",
    );
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "finish after an overlapping pass",
    );
    const stillOpen = device.createCommandEncoder();
    stillOpen.beginRenderPass({
      colorAttachments: [{
        view: target.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    const staging = device.createBuffer({
      size: 4,
      usage: GPUBufferUsage.COPY_DST,
    });
    stillOpen.clearBuffer(staging);
    device.pushErrorScope("validation");
    const openBuffer = stillOpen.finish();
    assert(
      openBuffer instanceof GPUCommandBuffer,
      "finish while a pass is open",
    );
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "finish while a pass is open",
    );
    open.finish();
    const bundle = device.createRenderBundleEncoder({
      colorFormats: ["rgba8unorm"],
    });
    bundle.pushDebugGroup("open");
    bundle.popDebugGroup();
    bundle.insertDebugMarker("mark");
    const emptyPop = device.createRenderBundleEncoder({
      colorFormats: ["rgba8unorm"],
    });
    emptyPop.popDebugGroup();
    device.pushErrorScope("validation");
    emptyPop.finish();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "empty bundle pop",
    );
    bundle.finish();
    device.pushErrorScope("validation");
    bundle.draw(1);
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "finished bundle",
    );
    device.pushErrorScope("validation");
    bundle.pushDebugGroup("done");
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "finished bundle debug",
    );
  }
  const previousReason = Object.getOwnPropertyDescriptor(
    Object.prototype,
    "reason",
  );
  const previousMessage = Object.getOwnPropertyDescriptor(
    Object.prototype,
    "message",
  );
  Object.defineProperty(Object.prototype, "reason", {
    configurable: true,
    get() {
      return "polluted";
    },
  });
  Object.defineProperty(Object.prototype, "message", {
    configurable: true,
    get() {
      return "polluted";
    },
  });
  const keptBuffer = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.UNIFORM,
  });
  const keptLayout = device.createBindGroupLayout({
    entries: [{
      binding: 0,
      visibility: GPUShaderStage.COMPUTE,
      buffer: { type: "uniform" },
    }],
  });
  const lost = device.lost;
  device.destroy();
  let info: GPUDeviceLostInfo;
  try {
    info = await lost;
  } finally {
    if (previousReason) {
      Object.defineProperty(Object.prototype, "reason", previousReason);
    } else {
      Reflect.deleteProperty(Object.prototype, "reason");
    }
    if (previousMessage) {
      Object.defineProperty(Object.prototype, "message", previousMessage);
    } else {
      Reflect.deleteProperty(Object.prototype, "message");
    }
  }
  assert(info.reason === "destroyed", "lost reason");
  assert(info.message === "The device was destroyed", "lost message");
  const lostBuffer = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_DST,
  });
  assert(lostBuffer instanceof GPUBuffer, "lost buffer");
  const lostTexture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(lostTexture instanceof GPUTexture, "lost texture");
  assert(lostTexture.createView() instanceof GPUTextureView, "lost view");
  const lostEncoder = device.createCommandEncoder();
  const lostCommands = lostEncoder.finish();
  assert(lostCommands instanceof GPUCommandBuffer, "lost finish");
  lostEncoder.finish();
  device.queue.submit([lostCommands]);
  device.queue.writeBuffer(lostBuffer, 0, new Uint8Array(4));
  const lostPipeline = await device.createComputePipelineAsync({
    layout: "auto",
    compute: {
      module: device.createShaderModule({
        code: "@compute @workgroup_size(1) fn main() {}",
      }),
      entryPoint: "main",
    },
  });
  assert(lostPipeline instanceof GPUComputePipeline, "lost async pipeline");
  const lostGroup = device.createBindGroup({
    layout: keptLayout,
    entries: [{ binding: 0, resource: { buffer: keptBuffer } }],
  });
  assert(lostGroup instanceof GPUBindGroup, "lost bind group");
});

Yuzuko.test("writeBuffer round-trips through mapAsync", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const buffer = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  device.queue.writeBuffer(buffer, 0, new Uint8Array([1, 2, 3, 4]));
  await buffer.mapAsync(GPUMapMode.READ);
  const bytes = new Uint8Array(buffer.getMappedRange());
  assert(
    bytes[0] === 1 && bytes[1] === 2 && bytes[2] === 3 && bytes[3] === 4,
    "written bytes",
  );
  buffer.unmap();
  device.destroy();
});

function clear(
  device: GPUDevice,
  texture: GPUTexture,
  color: GPUColorDict,
): void {
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: texture.createView(),
      clearValue: color,
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.end();
  device.queue.submit([encoder.finish()]);
}

const computeShader = `
@group(0) @binding(0) var<storage, read_write> data: array<u32>;

@compute @workgroup_size(1)
fn main() {
  data[0] = data[0] + 1u;
}
`;

function depthShader(z: string, color: string): string {
  return `
@vertex
fn vs(@builtin(vertex_index) vertexIndex: u32) -> @builtin(position) vec4f {
  const positions = array<vec2f, 3>(
    vec2f(-1.0, -1.0),
    vec2f(3.0, -1.0),
    vec2f(-1.0, 3.0),
  );
  return vec4f(positions[vertexIndex], ${z}, 1.0);
}

@fragment
fn fs() -> @location(0) vec4f {
  return vec4f(${color});
}
`;
}

async function readBytes(
  device: GPUDevice,
  source: GPUBuffer,
  size: number,
): Promise<Uint8Array> {
  const read = device.createBuffer({
    size,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const encoder = device.createCommandEncoder();
  encoder.copyBufferToBuffer(source, 0, read, 0, size);
  device.queue.submit([encoder.finish()]);
  await read.mapAsync(GPUMapMode.READ);
  const bytes = new Uint8Array(read.getMappedRange()).slice();
  read.unmap();
  return bytes;
}

Yuzuko.test("a compute shader increments a storage buffer", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const module = device.createShaderModule({ code: computeShader });
  const pipeline = await device.createComputePipelineAsync({
    layout: "auto",
    compute: { module, entryPoint: "main" },
  });
  const storage = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.STORAGE
      | GPUBufferUsage.COPY_SRC
      | GPUBufferUsage.COPY_DST,
  });
  device.queue.writeBuffer(storage, 0, new Uint32Array([7]));
  const group = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [{ binding: 0, resource: { buffer: storage } }],
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginComputePass();
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, group);
  pass.dispatchWorkgroups(1);
  pass.end();
  device.queue.submit([encoder.finish()]);
  const bytes = await readBytes(device, storage, 4);
  const value = new DataView(bytes.buffer).getUint32(0, true);
  assert(value === 8, `storage ${value}`);
  device.destroy();
});

Yuzuko.test("subgroups run when the device lists the feature", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const enableOnly = "enable subgroups;\n";
  const shader = `
enable subgroups;

@group(0) @binding(0) var<storage, read_write> data: u32;

@compute @workgroup_size(1)
fn main() {
  data = subgroupAdd(1u);
}
`;
  async function enableRejected(device: GPUDevice): Promise<boolean> {
    device.pushErrorScope("validation");
    const module = device.createShaderModule({ code: enableOnly });
    const error = await device.popErrorScope();
    const info = await module.getCompilationInfo();
    return error instanceof GPUValidationError
      && info.messages.some((message) => message.type === "error");
  }
  if (!adapter.features.has("subgroups")) {
    let rejected = false;
    try {
      await adapter.requestDevice({ requiredFeatures: ["subgroups"] });
    } catch (error) {
      rejected = error instanceof TypeError;
    }
    assert(rejected, "subgroups required");
    const device = await adapter.requestDevice();
    assert(await enableRejected(device), "enable subgroups");
    device.destroy();
    return;
  }
  const device = await adapter.requestDevice();
  assert(device.features.has("subgroups"), "core lists subgroups");
  device.pushErrorScope("validation");
  const module = device.createShaderModule({ code: shader });
  assert(await device.popErrorScope() === null, "subgroup module");
  const info = await module.getCompilationInfo();
  assert(
    !info.messages.some((message) => message.type === "error"),
    `subgroup shader ${
      info.messages.map((message) => message.message).join("; ")
    }`,
  );
  const pipeline = await device.createComputePipelineAsync({
    layout: "auto",
    compute: { module, entryPoint: "main" },
  });
  const storage = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.STORAGE
      | GPUBufferUsage.COPY_SRC
      | GPUBufferUsage.COPY_DST,
  });
  const group = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [{ binding: 0, resource: { buffer: storage } }],
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginComputePass();
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, group);
  pass.dispatchWorkgroups(1);
  pass.end();
  device.queue.submit([encoder.finish()]);
  const read = await readBytes(device, storage, 4);
  const sum = new DataView(read.buffer).getUint32(0, true);
  assert(sum >= 1, `subgroupAdd ${sum}`);
  device.destroy();

  const compat = await navigator.gpu.requestAdapter({
    featureLevel: "compatibility",
  });
  if (!compat) {
    return;
  }
  const plain = await compat.requestDevice();
  assert(!plain.features.has("subgroups"), "compat omits subgroups");
  assert(await enableRejected(plain), "compat enable subgroups");
  plain.destroy();
  const requested = await (await anotherAdapter({
    featureLevel: "compatibility",
  })).requestDevice({
    requiredFeatures: ["subgroups"],
  });
  assert(requested.features.has("subgroups"), "compat requested subgroups");
  requested.destroy();
});

Yuzuko.test("a nearer fragment wins the depth test", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const color = device.createTexture({
    size: [16, 16],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const depth = device.createTexture({
    size: [16, 16],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  function pipeline(z: string, pixel: string): GPURenderPipeline {
    const module = device.createShaderModule({ code: depthShader(z, pixel) });
    return device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
      depthStencil: {
        format: "depth24plus",
        depthWriteEnabled: true,
        depthCompare: "less",
      },
    });
  }
  const near = pipeline("0.2", "0.0, 1.0, 0.0, 1.0");
  const far = pipeline("0.8", "1.0, 0.0, 0.0, 1.0");
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
    depthStencilAttachment: {
      view: depth.createView(),
      depthClearValue: 1,
      depthLoadOp: "clear",
      depthStoreOp: "store",
    },
  });
  pass.setPipeline(near);
  pass.draw(3);
  pass.setPipeline(far);
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
  const pixel = channels(await readPixel(device, color, 8, 8), "rgba8unorm");
  assert(pixel.g > 200 && pixel.r < 40, `depth pixel ${pixel.r},${pixel.g}`);
  device.destroy();
});

Yuzuko.test("an occlusion query counts covered samples", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const queries = device.createQuerySet({ type: "occlusion", count: 1 });
  assert(queries.count === 1, "query count");
  assert(queries.type === "occlusion", "query type");
  const color = device.createTexture({
    size: [16, 16],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const module = device.createShaderModule({ code: triangleShader });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  const resolved = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC,
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
    occlusionQuerySet: queries,
  });
  pass.setPipeline(pipeline);
  pass.beginOcclusionQuery(0);
  pass.draw(3);
  pass.endOcclusionQuery();
  pass.end();
  encoder.resolveQuerySet(queries, 0, 1, resolved, 0);
  device.queue.submit([encoder.finish()]);
  const bytes = await readBytes(device, resolved, 8);
  const view = new DataView(bytes.buffer);
  const samples = view.getUint32(0, true) + view.getUint32(4, true) * 2 ** 32;
  assert(samples > 0, `occlusion ${samples}`);

  const occlusionPass = () => ({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear" as const,
      storeOp: "store" as const,
    }],
    occlusionQuerySet: queries,
  });
  device.pushErrorScope("validation");
  const nested = device.createCommandEncoder();
  const nestedPass = nested.beginRenderPass(occlusionPass());
  nestedPass.beginOcclusionQuery(0);
  nestedPass.beginOcclusionQuery(0);
  nestedPass.endOcclusionQuery();
  nestedPass.endOcclusionQuery();
  nestedPass.end();
  nested.finish();
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "nested occlusion begin",
  );

  device.pushErrorScope("validation");
  const stillOpen = device.createCommandEncoder();
  const openPass = stillOpen.beginRenderPass(occlusionPass());
  openPass.beginOcclusionQuery(0);
  openPass.end();
  stillOpen.finish();
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "occlusion still open",
  );

  device.pushErrorScope("validation");
  const missingEncoder = device.createCommandEncoder();
  const missingPass = missingEncoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  missingPass.beginOcclusionQuery(0);
  missingPass.endOcclusionQuery();
  missingPass.end();
  missingEncoder.finish();
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "occlusion without a query set",
  );

  device.pushErrorScope("validation");
  const invalidQueries = device.createQuerySet({
    type: "occlusion",
    count: 4097,
  });
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "query count",
  );
  device.pushErrorScope("validation");
  const invalidEncoder = device.createCommandEncoder();
  const invalidPass = invalidEncoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
    occlusionQuerySet: invalidQueries,
  });
  invalidPass.beginOcclusionQuery(0);
  invalidPass.endOcclusionQuery();
  invalidPass.end();
  invalidEncoder.finish();
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "invalid occlusion query set",
  );

  const stencilQueries = device.createQuerySet({ type: "occlusion", count: 1 });
  const stencilColor = device.createTexture({
    size: [16, 16],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const stencil = device.createTexture({
    size: [16, 16],
    format: "stencil8",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const stencilPipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
    depthStencil: {
      format: "stencil8",
      stencilFront: { compare: "equal" },
    },
  });
  const stencilBundles = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
    depthStencilFormat: "stencil8",
  });
  stencilBundles.setPipeline(stencilPipeline);
  stencilBundles.draw(3);
  const stencilBundle = stencilBundles.finish();
  const stencilResolved = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC,
  });
  const stencilSamples = async (reference: number) => {
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: stencilColor.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
      depthStencilAttachment: {
        view: stencil.createView(),
        stencilClearValue: 0,
        stencilLoadOp: "clear",
        stencilStoreOp: "store",
      },
      occlusionQuerySet: stencilQueries,
    });
    pass.setStencilReference(reference);
    pass.beginOcclusionQuery(0);
    pass.executeBundles([stencilBundle]);
    pass.endOcclusionQuery();
    pass.end();
    encoder.resolveQuerySet(stencilQueries, 0, 1, stencilResolved, 0);
    device.queue.submit([encoder.finish()]);
    const bytes = await readBytes(device, stencilResolved, 8);
    const view = new DataView(bytes.buffer);
    return view.getUint32(0, true) + view.getUint32(4, true) * 2 ** 32;
  };
  assert(
    await stencilSamples(1) === 0,
    "bundle stencil reference blocks the draw",
  );
  assert(
    await stencilSamples(0) > 0,
    "bundle stencil reference lets the draw pass",
  );
  device.destroy();
});

Yuzuko.test("timestamp queries follow the device feature", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  if (device.features.has("timestamp-query")) {
    const requested = await (await anotherAdapter()).requestDevice({
      requiredFeatures: ["timestamp-query"],
    });
    assert(requested.features.has("timestamp-query"), "requested feature");
    const queries = device.createQuerySet({ type: "timestamp", count: 2 });
    const resolved = device.createBuffer({
      size: 16,
      usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC,
    });
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass({
      timestampWrites: {
        querySet: queries,
        beginningOfPassWriteIndex: 0,
        endOfPassWriteIndex: 1,
      },
    });
    pass.end();
    encoder.resolveQuerySet(queries, 0, 2, resolved, 0);
    device.queue.submit([encoder.finish()]);
    const bytes = await readBytes(device, resolved, 16);
    assert(bytes.length === 16, "timestamp bytes");
    device.pushErrorScope("validation");
    const invalidQueries = device.createQuerySet({
      type: "timestamp",
      count: 4097,
    });
    assert(
      await device.popErrorScope() instanceof GPUValidationError,
      "timestamp query count",
    );
    device.pushErrorScope("validation");
    const invalidEncoder = device.createCommandEncoder();
    const invalidPass = invalidEncoder.beginComputePass({
      timestampWrites: {
        querySet: invalidQueries,
        beginningOfPassWriteIndex: 0,
      },
    });
    invalidPass.end();
    invalidEncoder.finish();
    assert(
      await device.popErrorScope() instanceof GPUValidationError,
      "invalid timestamp query set",
    );
    requested.destroy();
  } else {
    let unsupported = false;
    try {
      device.createQuerySet({ type: "timestamp", count: 1 });
    } catch (caught) {
      unsupported = errorName(caught) === "NotSupportedError";
    }
    assert(unsupported, "timestamp query");
  }
  device.destroy();
});

Yuzuko.test("a render bundle draws the triangle", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const color = device.createTexture({
    size: [16, 16],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const module = device.createShaderModule({ code: triangleShader });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  const bundles = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  bundles.setPipeline(pipeline);
  bundles.draw(3);
  const bundle = bundles.finish();
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.executeBundles([bundle]);
  pass.end();
  device.queue.submit([encoder.finish()]);
  const pixel = channels(await readPixel(device, color, 8, 8), "rgba8unorm");
  assert(pixel.g > 200 && pixel.r < 40 && pixel.b < 40, "bundle center");

  const stencil = device.createTexture({
    size: [1, 1],
    format: "stencil8",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const depthOnly = device.createTexture({
    size: [1, 1],
    format: "depth16unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const expectBundle = async (
    format: "stencil8" | "depth16unorm",
    view: GPUTextureView,
    passDepth: boolean,
    passStencil: boolean,
    bundleDepth: boolean,
    bundleStencil: boolean,
    label: string,
  ) => {
    const bundle = device.createRenderBundleEncoder({
      colorFormats: [],
      depthStencilFormat: format,
      depthReadOnly: bundleDepth,
      stencilReadOnly: bundleStencil,
    }).finish();
    const depthStencilAttachment: GPURenderPassDepthStencilAttachment = {
      view,
      depthReadOnly: passDepth,
      stencilReadOnly: passStencil,
    };
    if (format !== "stencil8" && !passDepth) {
      depthStencilAttachment.depthLoadOp = "clear";
      depthStencilAttachment.depthStoreOp = "store";
      depthStencilAttachment.depthClearValue = 1;
    }
    if (format !== "depth16unorm" && !passStencil) {
      depthStencilAttachment.stencilLoadOp = "clear";
      depthStencilAttachment.stencilStoreOp = "store";
    }
    device.pushErrorScope("validation");
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment,
    });
    pass.executeBundles([bundle]);
    pass.end();
    encoder.finish();
    const error = await device.popErrorScope();
    const expectError = (passDepth && !bundleDepth)
      || (passStencil && !bundleStencil);
    assert(
      expectError
        ? error instanceof GPUValidationError
        : error === null,
      label,
    );
  };
  await expectBundle(
    "stencil8",
    stencil.createView(),
    false,
    false,
    false,
    false,
    "stencil8 writable bundle",
  );
  await expectBundle(
    "stencil8",
    stencil.createView(),
    true,
    false,
    false,
    false,
    "stencil8 depth read-only mismatch",
  );
  await expectBundle(
    "stencil8",
    stencil.createView(),
    true,
    false,
    true,
    false,
    "stencil8 depth read-only match",
  );
  await expectBundle(
    "depth16unorm",
    depthOnly.createView(),
    false,
    true,
    false,
    false,
    "depth16unorm stencil read-only mismatch",
  );
  await expectBundle(
    "depth16unorm",
    depthOnly.createView(),
    false,
    true,
    false,
    true,
    "depth16unorm stencil read-only match",
  );
  device.pushErrorScope("validation");
  device.createRenderBundleEncoder({
    colorFormats: [],
  });
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "bundle without an attachment",
  );
  device.pushErrorScope("validation");
  device.createRenderBundleEncoder({
    colorFormats: ["depth24plus"],
  });
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "bundle color format",
  );
  device.pushErrorScope("validation");
  device.createRenderBundleEncoder({
    colorFormats: [],
    depthStencilFormat: "rgba8unorm",
  });
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "bundle depth format",
  );
  device.pushErrorScope("validation");
  device.createRenderBundleEncoder({
    colorFormats: new Array<GPUTextureFormat>(8).fill("rgba8unorm"),
  });
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "bundle color bytes",
  );
  device.destroy();
});

const coverShader = `
@vertex
fn vs(@builtin(vertex_index) vertexIndex: u32) -> @builtin(position) vec4f {
  const positions = array<vec2f, 3>(
    vec2f(-1.0, -1.0),
    vec2f(3.0, -1.0),
    vec2f(-1.0, 3.0),
  );
  return vec4f(positions[vertexIndex], 0.0, 1.0);
}

@fragment
fn fs() -> @location(0) vec4f {
  return vec4f(1.0, 0.0, 0.0, 1.0);
}
`;

const storageShader = `
@group(0) @binding(0) var tex: texture_storage_2d<r32uint, read_write>;

@compute @workgroup_size(1)
fn store() {
  textureStore(tex, vec2u(0, 0), vec4u(11u, 0u, 0u, 0u));
}

@compute @workgroup_size(1)
fn bump() {
  let value = textureLoad(tex, vec2u(0, 0));
  textureStore(tex, vec2u(0, 0), value + vec4u(1u, 0u, 0u, 0u));
}
`;

function uintPixel(pixel: ArrayLike<number | undefined>): number {
  return (
    pixel[0]!
    + pixel[1]! * 256
    + pixel[2]! * 65536
    + pixel[3]! * 16777216
  );
}

Yuzuko.test(
  "viewport, scissor, multisample resolve, and storage read-write",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const device = await adapter.requestDevice();
    const color = device.createTexture({
      size: [8, 8],
      format: "rgba8unorm",
      usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
    });
    const module = device.createShaderModule({ code: coverShader });
    const pipeline = device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
    });
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: color.createView(),
        clearValue: { r: 0, g: 0, b: 0, a: 1 },
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    pass.setViewport(0, 0, 4, 8, 0, 1);
    pass.setScissorRect(2, 0, 6, 8);
    pass.setPipeline(pipeline);
    pass.draw(3);
    pass.end();
    device.queue.submit([encoder.finish()]);
    const outsideScissor = channels(
      await readPixel(device, color, 0, 4),
      "rgba8unorm",
    );
    const inside = channels(await readPixel(device, color, 3, 4), "rgba8unorm");
    const outsideViewport = channels(
      await readPixel(device, color, 6, 4),
      "rgba8unorm",
    );
    assert(
      outsideScissor.r < 40 && outsideScissor.g < 40,
      `scissor ${outsideScissor.r}`,
    );
    assert(inside.r > 200 && inside.g < 40, `viewport ${inside.r}`);
    assert(
      outsideViewport.r < 40 && outsideViewport.g < 40,
      `viewport edge ${outsideViewport.r}`,
    );

    const multisample = device.createTexture({
      size: [8, 8],
      format: "rgba8unorm",
      sampleCount: 4,
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const resolved = device.createTexture({
      size: [8, 8],
      format: "rgba8unorm",
      usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
    });
    const triangle = device.createShaderModule({ code: triangleShader });
    const resolvedPipeline = device.createRenderPipeline({
      layout: "auto",
      multisample: { count: 4 },
      vertex: { module: triangle, entryPoint: "vs" },
      fragment: {
        module: triangle,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
    });
    const resolveEncoder = device.createCommandEncoder();
    const resolvePass = resolveEncoder.beginRenderPass({
      colorAttachments: [{
        view: multisample.createView(),
        resolveTarget: resolved.createView(),
        clearValue: { r: 0, g: 0, b: 0, a: 1 },
        loadOp: "clear",
        storeOp: "discard",
      }],
    });
    resolvePass.setPipeline(resolvedPipeline);
    resolvePass.draw(3);
    resolvePass.end();
    device.queue.submit([resolveEncoder.finish()]);
    const center = channels(
      await readPixel(device, resolved, 4, 4),
      "rgba8unorm",
    );
    const corner = channels(
      await readPixel(device, resolved, 0, 0),
      "rgba8unorm",
    );
    assert(center.g > 200 && center.r < 40, `resolve center ${center.g}`);
    assert(corner.g < 40 && corner.r < 40, `resolve corner ${corner.g}`);

    const storageModule = device.createShaderModule({ code: storageShader });
    const storageLayout = device.createBindGroupLayout({
      entries: [{
        binding: 0,
        visibility: GPUShaderStage.COMPUTE,
        storageTexture: { access: "read-write", format: "r32uint" },
      }],
    });
    const pipelineLayout = device.createPipelineLayout({
      bindGroupLayouts: [storageLayout],
    });
    const storePipeline = device.createComputePipeline({
      layout: pipelineLayout,
      compute: { module: storageModule, entryPoint: "store" },
    });
    const bumpPipeline = device.createComputePipeline({
      layout: pipelineLayout,
      compute: { module: storageModule, entryPoint: "bump" },
    });
    const storage = device.createTexture({
      size: [1, 1],
      format: "r32uint",
      usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.COPY_SRC,
    });
    const group = device.createBindGroup({
      layout: storageLayout,
      entries: [{ binding: 0, resource: storage.createView() }],
    });
    const storageEncoder = device.createCommandEncoder();
    const storePass = storageEncoder.beginComputePass();
    storePass.setPipeline(storePipeline);
    storePass.setBindGroup(0, group);
    storePass.dispatchWorkgroups(1);
    storePass.end();
    const bumpPass = storageEncoder.beginComputePass();
    bumpPass.setPipeline(bumpPipeline);
    bumpPass.setBindGroup(0, group);
    bumpPass.dispatchWorkgroups(1);
    bumpPass.end();
    device.queue.submit([storageEncoder.finish()]);
    const stored = uintPixel(await readPixel(device, storage, 0, 0));
    assert(stored === 12, `storage ${stored}`);

    device.pushErrorScope("validation");
    device.createBindGroupLayout({
      entries: [{
        binding: 0,
        visibility: GPUShaderStage.COMPUTE,
        storageTexture: { access: "read-write", format: "rgba8unorm" },
      }],
    });
    const rejected = await device.popErrorScope();
    assert(rejected instanceof GPUValidationError, "rgba8unorm read-write");
    device.pushErrorScope("validation");
    device.createBindGroupLayout({
      entries: [{
        binding: 0,
        visibility: GPUShaderStage.COMPUTE,
        storageTexture: { access: "atomic", format: "r32uint" },
      }],
    });
    const atomic = await device.popErrorScope();
    assert(atomic instanceof GPUValidationError, "atomic storage");

    let unsupported = false;
    try {
      device.createRenderPipeline({
        layout: "auto",
        vertex: { module, entryPoint: "vs" },
        fragment: {
          module,
          entryPoint: "fs",
          targets: [{
            format: "rgba8unorm",
            blend: {
              color: { srcFactor: "src1" },
              alpha: {},
            },
          }],
        },
      });
    } catch (error) {
      unsupported = errorName(error) === "NotSupportedError";
    }
    assert(
      device.features.has("dual-source-blending") !== unsupported,
      "dual source blending",
    );
    let invalidAccess = false;
    try {
      device.createBindGroupLayout({
        entries: [{
          binding: 0,
          visibility: GPUShaderStage.COMPUTE,
          storageTexture: {
            // @ts-expect-error nope is not a storage-texture access.
            access: "nope",
            format: "r32uint",
          },
        }],
      });
    } catch (error) {
      invalidAccess = error instanceof TypeError;
    }
    assert(invalidAccess, "storage access");
    device.destroy();
  },
);

Yuzuko.test("GPU object labels round-trip", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice({ label: "device" });
  assert(device.label === "device", device.label);
  device.label = "device-2";
  assert(device.label === "device-2", "device set");
  assert(device.queue.label === "", "queue starts empty");
  device.queue.label = "queue";
  assert(device.queue.label === "queue", "queue set");
  const buffer = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
    label: "buf",
  });
  assert(buffer.label === "buf", buffer.label);
  buffer.label = "buf2";
  assert(buffer.label === "buf2", "buffer set");
  const texture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
    label: "tex",
  });
  assert(texture.label === "tex", texture.label);
  const view = texture.createView({ label: "view" });
  assert(view.label === "view", view.label);
  const encoder = device.createCommandEncoder({ label: "enc" });
  assert(encoder.label === "enc", encoder.label);
  const pass = encoder.beginComputePass({ label: "pass" });
  assert(pass.label === "pass", pass.label);
  pass.end();
  const command = encoder.finish({ label: "cmd" });
  assert(command.label === "cmd", command.label);
  const canvas = new OffscreenCanvas(4, 4);
  const context = canvas.getContext("webgpu")!;
  assert(context.label === "", "canvas label");
  let threw = false;
  try {
    // @ts-expect-error label is read-only.
    context.label = "nope";
  } catch (error) {
    threw = error instanceof TypeError;
  }
  assert(threw, "canvas label assignment");
  assert(context.label === "", "canvas label stays empty");
  device.destroy();
});

const alphaBlend: GPUBlendState = {
  color: { srcFactor: "src-alpha", dstFactor: "one-minus-src-alpha" },
  alpha: { srcFactor: "src-alpha", dstFactor: "one-minus-src-alpha" },
};

function colorTexture(device: GPUDevice): GPUTexture {
  return device.createTexture({
    size: [16, 16],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
}

async function overdraw(device: GPUDevice, blend: GPUBlendState | null) {
  const color = colorTexture(device);
  const red = device.createShaderModule({
    code: depthShader("0.0", "1.0, 0.0, 0.0, 1.0"),
  });
  const green = device.createShaderModule({
    code: depthShader("0.0", "0.0, 1.0, 0.0, 0.5"),
  });
  function pipeline(module: GPUShaderModule): GPURenderPipeline {
    const target: GPUColorTargetState = { format: "rgba8unorm" };
    if (blend) {
      target.blend = blend;
    }
    return device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: { module, entryPoint: "fs", targets: [target] },
    });
  }
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.setPipeline(pipeline(red));
  pass.draw(3);
  pass.setPipeline(pipeline(green));
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
  return channels(await readPixel(device, color, 8, 8), "rgba8unorm");
}

Yuzuko.test("blend changes a read-back pixel", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const plain = await overdraw(device, null);
  const mixed = await overdraw(device, alphaBlend);
  assert(plain.g > 200 && plain.r < 40, `replace ${plain.r},${plain.g}`);
  assert(mixed.r > 80 && mixed.g > 80, `blend ${mixed.r},${mixed.g}`);
  assert(Math.abs(mixed.r - plain.r) > 40, "blend differs");
  const untouched = await constantBlend(device, false);
  assert(
    untouched.r < 8 && untouched.g < 8 && untouched.b < 8,
    `default constant ${untouched.r},${untouched.g},${untouched.b}`,
  );
  const painted = await constantBlend(device, true);
  assert(painted.r > 200 && painted.a > 200, `set constant ${painted.r}`);
  const reset = await constantBlendAcrossPasses(device);
  assert(reset.r < 8 && reset.a < 8, `constant not inherited ${reset.r}`);
  device.destroy();
});

async function constantBlend(
  device: GPUDevice,
  setConstant: boolean,
): Promise<ReturnType<typeof channels>> {
  const color = colorTexture(device);
  const module = device.createShaderModule({
    code: depthShader("0.0", "1.0, 1.0, 1.0, 1.0"),
  });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{
        format: "rgba8unorm",
        blend: {
          color: { srcFactor: "constant", dstFactor: "one" },
          alpha: { srcFactor: "constant", dstFactor: "one" },
        },
      }],
    },
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 0 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.setPipeline(pipeline);
  if (setConstant) {
    pass.setBlendConstant([1, 1, 1, 1]);
  }
  pass.draw(3);
  pass.end();
  device.pushErrorScope("validation");
  const commands = encoder.finish();
  assert(await device.popErrorScope() === null, "constant blend finish");
  device.pushErrorScope("validation");
  device.queue.submit([commands]);
  assert(await device.popErrorScope() === null, "constant blend submit");
  return channels(await readPixel(device, color, 8, 8), "rgba8unorm");
}

async function constantBlendAcrossPasses(
  device: GPUDevice,
): Promise<ReturnType<typeof channels>> {
  const color = colorTexture(device);
  const module = device.createShaderModule({
    code: depthShader("0.0", "1.0, 1.0, 1.0, 1.0"),
  });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{
        format: "rgba8unorm",
        blend: {
          color: { srcFactor: "constant", dstFactor: "one" },
          alpha: { srcFactor: "constant", dstFactor: "one" },
        },
      }],
    },
  });
  const encoder = device.createCommandEncoder();
  const first = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 0 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  first.setPipeline(pipeline);
  first.setBlendConstant([1, 1, 1, 1]);
  first.draw(3);
  first.end();
  const second = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 0 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  second.setPipeline(pipeline);
  second.draw(3);
  second.end();
  device.pushErrorScope("validation");
  const commands = encoder.finish();
  assert(await device.popErrorScope() === null, "inherited constant finish");
  device.pushErrorScope("validation");
  device.queue.submit([commands]);
  assert(await device.popErrorScope() === null, "inherited constant submit");
  return channels(await readPixel(device, color, 8, 8), "rgba8unorm");
}

async function coveredPixel(device: GPUDevice, alpha: string) {
  const multisample = device.createTexture({
    size: [8, 8],
    format: "rgba8unorm",
    sampleCount: 4,
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const resolved = device.createTexture({
    size: [8, 8],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const module = device.createShaderModule({
    code: depthShader("0.0", `1.0, 0.0, 0.0, ${alpha}`),
  });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    multisample: { count: 4, alphaToCoverageEnabled: true },
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: multisample.createView(),
      resolveTarget: resolved.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "discard",
    }],
  });
  pass.setPipeline(pipeline);
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
  return channels(await readPixel(device, resolved, 4, 4), "rgba8unorm");
}

Yuzuko.test("alpha to coverage resolves covered samples", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const covered = await coveredPixel(device, "1.0");
  const missed = await coveredPixel(device, "0.0");
  assert(covered.r > 200, `coverage ${covered.r}`);
  assert(missed.r < 40, `no coverage ${missed.r}`);
  const colorModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
        return vec4f(1, 0, 0, pos.z);
      }
    `,
  });
  device.pushErrorScope("validation");
  const counted = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: colorModule },
    fragment: {
      module: colorModule,
      targets: [{ format: "rgba8unorm" }],
    },
    multisample: { count: 1, alphaToCoverageEnabled: true },
  });
  assert(
    counted instanceof GPURenderPipeline,
    "alpha to coverage count pipeline",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "alpha to coverage count",
  );
  const holeModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(1) vec4f { return vec4f(1); }
    `,
  });
  const holeTargets: (GPUColorTargetState | null)[] = [];
  holeTargets[1] = { format: "rgba8unorm" };
  device.pushErrorScope("validation");
  const hole = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: holeModule },
    fragment: { module: holeModule, targets: holeTargets },
    multisample: { count: 4, alphaToCoverageEnabled: true },
  });
  assert(hole instanceof GPURenderPipeline, "alpha to coverage hole pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "alpha to coverage target",
  );
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: holeModule },
    fragment: { module: holeModule, targets: holeTargets },
    multisample: { count: 1, alphaToCoverageEnabled: false },
  });
  assert(await device.popErrorScope() === null, "empty color target");
  const sampleMaskModule = device.createShaderModule({
    code: `
      struct Output {
        @builtin(sample_mask) mask_out: u32,
        @location(0) color: vec4f,
      }
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> Output {
        var o: Output;
        o.mask_out = 0xffffffffu;
        o.color = vec4f(1);
        return o;
      }
    `,
  });
  device.pushErrorScope("validation");
  const masked = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: sampleMaskModule },
    fragment: {
      module: sampleMaskModule,
      targets: [{ format: "rgba8unorm" }],
    },
    multisample: { count: 4, alphaToCoverageEnabled: true },
  });
  assert(
    masked instanceof GPURenderPipeline,
    "alpha to coverage mask pipeline",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "alpha to coverage sample mask",
  );
  device.destroy();
});

Yuzuko.test("unclipped depth keeps a fragment outside the clip volume", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const module = device.createShaderModule({
    code: depthShader("2.0", "1.0, 0.0, 0.0, 1.0"),
  });
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
    primitive: { unclippedDepth: false },
  });
  if (!device.features.has("depth-clip-control")) {
    let threw = false;
    try {
      device.createRenderPipeline({
        layout: "auto",
        vertex: { module, entryPoint: "vs" },
        fragment: {
          module,
          entryPoint: "fs",
          targets: [{ format: "rgba8unorm" }],
        },
        primitive: { unclippedDepth: true },
      });
    } catch (error) {
      threw = errorName(error) === "NotSupportedError";
    }
    assert(threw, "unclippedDepth");
    device.destroy();
    return;
  }
  function pipeline(unclipped: boolean): GPURenderPipeline {
    return device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
      primitive: { unclippedDepth: unclipped },
    });
  }
  async function pixel(unclipped: boolean) {
    const color = colorTexture(device);
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: color.createView(),
        clearValue: { r: 0, g: 0, b: 0, a: 1 },
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    pass.setPipeline(pipeline(unclipped));
    pass.draw(3);
    pass.end();
    device.queue.submit([encoder.finish()]);
    return channels(await readPixel(device, color, 8, 8), "rgba8unorm");
  }
  const clipped = await pixel(false);
  const kept = await pixel(true);
  assert(clipped.r < 40, `clipped ${clipped.r}`);
  assert(kept.r > 200, `unclipped ${kept.r}`);
  device.destroy();
});

Yuzuko.test("depth32float-stencil8 rejects a farther fragment", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  if (!device.features.has("depth32float-stencil8")) {
    let threw = false;
    try {
      device.createTexture({
        size: [4, 4],
        format: "depth32float-stencil8",
        usage: GPUTextureUsage.RENDER_ATTACHMENT,
      });
    } catch (error) {
      threw = errorName(error) === "NotSupportedError";
    }
    assert(threw, "depth32float-stencil8");
    device.destroy();
    return;
  }
  const color = colorTexture(device);
  const depth = device.createTexture({
    size: [16, 16],
    format: "depth32float-stencil8",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  function pipeline(z: string, pixel: string): GPURenderPipeline {
    const module = device.createShaderModule({ code: depthShader(z, pixel) });
    return device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
      depthStencil: {
        format: "depth32float-stencil8",
        depthWriteEnabled: true,
        depthCompare: "less",
      },
    });
  }
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
    depthStencilAttachment: {
      view: depth.createView(),
      depthClearValue: 1,
      depthLoadOp: "clear",
      depthStoreOp: "store",
      stencilLoadOp: "clear",
      stencilStoreOp: "store",
    },
  });
  pass.setPipeline(pipeline("0.2", "0.0, 1.0, 0.0, 1.0"));
  pass.draw(3);
  pass.setPipeline(pipeline("0.8", "1.0, 0.0, 0.0, 1.0"));
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
  const pixel = channels(await readPixel(device, color, 8, 8), "rgba8unorm");
  assert(pixel.g > 200 && pixel.r < 40, `depth32 ${pixel.r},${pixel.g}`);
  device.destroy();
});

Yuzuko.test("a render pass clears one slice of a 3D color texture", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const texture = device.createTexture({
    size: { width: 1, height: 1, depthOrArrayLayers: 2 },
    dimension: "3d",
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC
      | GPUTextureUsage.COPY_DST,
  });
  device.pushErrorScope("validation");
  const missing = device.createCommandEncoder();
  const missingPass = missing.beginRenderPass({
    colorAttachments: [{
      view: texture.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  missingPass.end();
  device.queue.submit([missing.finish()]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "missing depth slice",
  );
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: texture.createView(),
      clearValue: { r: 1, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
      depthSlice: 1,
    }],
  });
  pass.end();
  const buffer = device.createBuffer({
    size: 512,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  encoder.copyTextureToBuffer(
    { texture, origin: { x: 0, y: 0, z: 0 } },
    { buffer, bytesPerRow: 256, rowsPerImage: 1 },
    { width: 1, height: 1, depthOrArrayLayers: 1 },
  );
  encoder.copyTextureToBuffer(
    { texture, origin: { x: 0, y: 0, z: 1 } },
    { buffer, bytesPerRow: 256, rowsPerImage: 1, offset: 256 },
    { width: 1, height: 1, depthOrArrayLayers: 1 },
  );
  device.queue.submit([encoder.finish()]);
  await buffer.mapAsync(GPUMapMode.READ);
  const bytes = new Uint8Array(buffer.getMappedRange());
  const sample = (offset: number) =>
    `${bytes[offset] ?? 0},${bytes[offset + 1] ?? 0},${
      bytes[offset + 2] ?? 0
    },${bytes[offset + 3] ?? 0}`;
  assert(sample(0) === "0,0,0,0", `slice 0 ${sample(0)}`);
  assert(sample(256) === "255,0,0,255", `slice 1 ${sample(256)}`);
  buffer.unmap();
  device.destroy();
});

Yuzuko.test("destroying a query set makes resolve a validation error", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const queries = device.createQuerySet({ type: "occlusion", count: 1 });
  queries.destroy();
  queries.destroy();
  const resolved = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC,
  });
  device.pushErrorScope("validation");
  const encoder = device.createCommandEncoder();
  encoder.resolveQuerySet(queries, 0, 1, resolved, 0);
  device.queue.submit([encoder.finish()]);
  const error = await device.popErrorScope();
  assert(error instanceof GPUValidationError, "destroyed query");
  device.destroy();
});

const externalShader = `
@group(0) @binding(0) var tex: texture_external;
@group(0) @binding(1) var samp: sampler;

@vertex
fn vs(@builtin(vertex_index) vertexIndex: u32) -> @builtin(position) vec4f {
  const positions = array<vec2f, 3>(
    vec2f(-1.0, -1.0),
    vec2f(3.0, -1.0),
    vec2f(-1.0, 3.0),
  );
  return vec4f(positions[vertexIndex], 0.0, 1.0);
}

@fragment
fn fs() -> @location(0) vec4f {
  return textureSampleBaseClampToEdge(tex, samp, vec2f(0.5, 0.5));
}
`;

Yuzuko.test("an imported video frame samples as an external texture", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const frame = new VideoFrame(new Uint8Array([255, 0, 0, 255]), {
    format: "RGBA",
    codedWidth: 1,
    codedHeight: 1,
    timestamp: 0,
  });
  let external = null;
  try {
    external = device.importExternalTexture({ source: frame });
  } catch (error) {
    assert(
      errorName(error) === "NotSupportedError",
      `external import ${errorName(error)}`,
    );
    let layoutThrew = false;
    try {
      device.createBindGroupLayout({
        entries: [{
          binding: 0,
          visibility: GPUShaderStage.FRAGMENT,
          externalTexture: {},
        }],
      });
    } catch (layoutError) {
      layoutThrew = errorName(layoutError) === "NotSupportedError";
    }
    assert(layoutThrew, "external layout");
    frame.close();
    device.destroy();
    return;
  }
  const module = device.createShaderModule({ code: externalShader });
  const layout = device.createBindGroupLayout({
    entries: [
      {
        binding: 0,
        visibility: GPUShaderStage.FRAGMENT,
        externalTexture: {},
      },
      {
        binding: 1,
        visibility: GPUShaderStage.FRAGMENT,
        sampler: { type: "filtering" },
      },
    ],
  });
  const pipeline = device.createRenderPipeline({
    layout: device.createPipelineLayout({ bindGroupLayouts: [layout] }),
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  const sampler = device.createSampler({
    magFilter: "linear",
    minFilter: "linear",
  });
  const group = device.createBindGroup({
    layout,
    entries: [
      { binding: 0, resource: external },
      { binding: 1, resource: sampler },
    ],
  });
  const color = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, group);
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
  const pixel = channels(await readPixel(device, color, 1, 1), "rgba8unorm");
  assert(pixel.r > 200 && pixel.g < 40 && pixel.b < 40, `frame ${pixel.r}`);
  frame.close();
  let closed = false;
  try {
    device.importExternalTexture({ source: frame });
  } catch (error) {
    closed = errorName(error) === "InvalidStateError";
  }
  assert(closed, "closed frame");
  let typeError = false;
  try {
    device.importExternalTexture({
      // @ts-expect-error source must be a VideoFrame.
      source: {},
    });
  } catch (error) {
    typeError = error instanceof TypeError;
  }
  assert(typeError, "external source");
  device.destroy();
});

Yuzuko.test("debug markers on the command encoder and on passes", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const encoder = device.createCommandEncoder();
  encoder.pushDebugGroup("group");
  encoder.insertDebugMarker("mark");
  encoder.insertDebugMarker("");
  encoder.popDebugGroup();
  device.pushErrorScope("validation");
  encoder.popDebugGroup();
  encoder.finish();
  const empty = await device.popErrorScope();
  assert(empty instanceof GPUValidationError, "empty command pop");

  const color = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const drawing = device.createCommandEncoder();
  const pass = drawing.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.pushDebugGroup("draw");
  pass.insertDebugMarker("here");
  pass.popDebugGroup();
  pass.end();
  const compute = drawing.beginComputePass();
  compute.pushDebugGroup("dispatch");
  compute.insertDebugMarker("");
  compute.popDebugGroup();
  compute.end();
  device.queue.submit([drawing.finish()]);

  const late = device.createCommandEncoder();
  const latePass = late.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      loadOp: "load",
      storeOp: "store",
    }],
  });
  device.pushErrorScope("validation");
  latePass.popDebugGroup();
  latePass.end();
  late.finish();
  const passError = await device.popErrorScope();
  assert(passError instanceof GPUValidationError, "empty pass pop");

  const computeEncoder = device.createCommandEncoder();
  const lateCompute = computeEncoder.beginComputePass();
  device.pushErrorScope("validation");
  lateCompute.popDebugGroup();
  lateCompute.end();
  computeEncoder.finish();
  const computeError = await device.popErrorScope();
  assert(computeError instanceof GPUValidationError, "empty compute pop");

  const bundle = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  bundle.pushDebugGroup("group");
  bundle.insertDebugMarker("mark");
  bundle.insertDebugMarker("");
  bundle.popDebugGroup();
  assert(
    throwName(() => bundle.setViewport(0, 0, 1, 1, 0, 1))
      === "NotSupportedError",
    "bundle viewport",
  );
  device.pushErrorScope("validation");
  bundle.popDebugGroup();
  bundle.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bundle markers",
  );
  const openGroup = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  openGroup.pushDebugGroup("left");
  device.pushErrorScope("validation");
  openGroup.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "open bundle group",
  );
  device.destroy();
});

Yuzuko.test(
  "a rejected pipeline and render bundle are still returned",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const device = await adapter.requestDevice();
    const module = device.createShaderModule({
      code: `
        @vertex fn vs() -> @builtin(position) vec4f {
          return vec4f(0.0, 0.0, 0.0, 1.0);
        }
        @fragment fn fs() -> @location(0) u32 {
          return 1u;
        }
      `,
    });
    device.pushErrorScope("validation");
    const pipeline = device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "r8uint" }],
      },
      multisample: { count: 4, alphaToCoverageEnabled: true },
    });
    assert(pipeline instanceof GPURenderPipeline, "rejected pipeline");
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "rejected pipeline error",
    );

    const colorModule = device.createShaderModule({ code: triangleShader });
    const color = device.createRenderPipeline({
      layout: "auto",
      vertex: { module: colorModule, entryPoint: "vs" },
      fragment: {
        module: colorModule,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
    });
    const bundle = device.createRenderBundleEncoder({
      colorFormats: [],
      depthStencilFormat: "depth24plus",
    });
    bundle.setPipeline(color);
    device.pushErrorScope("validation");
    const finished = bundle.finish();
    assert(finished instanceof GPURenderBundle, "rejected bundle");
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "rejected bundle error",
    );
    device.destroy();
  },
);

Yuzuko.test("wgslLanguageFeatures lists the implemented extensions", () => {
  const languages = navigator.gpu.wgslLanguageFeatures;
  const names = [...languages];
  assert(
    names.includes("readonly_and_readwrite_storage_textures"),
    "storage textures",
  );
  assert(names.includes("packed_4x8_integer_dot_product"), "dot product");
  assert(names.includes("pointer_composite_access"), "pointer composite");
  assert(
    !names.includes("unrestricted_pointer_parameters"),
    "unimplemented extension",
  );
  assert(languages instanceof WGSLLanguageFeatures, "class");
  assert(!(languages instanceof Set), "not a set");
  assert(
    Object.prototype.toString.call(languages)
      === "[object WGSLLanguageFeatures]",
    "tag",
  );
  assert(languages.size === names.length, "size");
  // @ts-expect-error a readonly setlike has no add.
  assert(languages.add === undefined, "no add");
  // @ts-expect-error a readonly setlike has no delete.
  assert(languages.delete === undefined, "no delete");
  // @ts-expect-error a readonly setlike has no clear.
  assert(languages.clear === undefined, "no clear");
  assert(
    WGSLLanguageFeatures.prototype.keys
      === WGSLLanguageFeatures.prototype.values,
    "keys",
  );
  assert(
    WGSLLanguageFeatures.prototype.values
      === WGSLLanguageFeatures.prototype[Symbol.iterator],
    "iterator",
  );
  assert(
    WGSLLanguageFeatures.prototype.values.name === "values",
    "values name",
  );
  assert(
    WGSLLanguageFeatures.prototype.entries.name === "entries",
    "entries name",
  );
  const size = Object.getOwnPropertyDescriptor(
    WGSLLanguageFeatures.prototype,
    "size",
  );
  assert(
    size?.enumerable === true
      && size.configurable === true
      && size.get?.name === "get size",
    "size getter",
  );
  const hidden = Object.getOwnPropertyDescriptor(
    WGSLLanguageFeatures.prototype,
    Symbol.iterator,
  );
  assert(
    hidden?.enumerable === false && hidden.writable === true,
    "iterator hidden",
  );
  const enumerated: string[] = [];
  for (const key in languages) {
    enumerated.push(key);
  }
  assert(
    enumerated.includes("size")
      && enumerated.includes("has")
      && enumerated.includes("keys")
      && enumerated.includes("values")
      && !enumerated.includes("add"),
    enumerated.join(","),
  );
  assert(languages.has("packed_4x8_integer_dot_product"), "has");
  let hooked = false;
  const label = {
    toString() {
      hooked = true;
      return "pointer_composite_access";
    },
  };
  assert(
    // @ts-expect-error DOMString conversion runs toString.
    languages.has(label),
    "ToString",
  );
  assert(hooked, "toString ran");
  let symbolThrew = false;
  try {
    // @ts-expect-error a symbol is not a DOMString.
    languages.has(Symbol("pointer_composite_access"));
  } catch (error) {
    symbolThrew = error instanceof TypeError;
  }
  assert(symbolThrew, "symbol");
  const values = languages.values();
  assert(
    Object.getPrototypeOf(values) === Object.getPrototypeOf(new Set().values()),
    "iterator prototype",
  );
  assert(
    Object.prototype.toString.call(values) === "[object Set Iterator]",
    "iterator tag",
  );
  assert(values.next === new Set().values().next, "iterator next");
  const entry = languages.entries().next().value;
  assert(
    Array.isArray(entry) && entry[0] === entry[1] && names.includes(entry[0]),
    "entry pair",
  );
  const seen: boolean[] = [];
  languages.forEach(function(this: number, value, key, parent) {
    seen.push(value === key && parent === languages && this === 7);
  }, 7);
  assert(seen.length === languages.size && seen.every(Boolean), "forEach");
  let badForEach = false;
  try {
    // @ts-expect-error forEach requires a function.
    languages.forEach(undefined);
  } catch (error) {
    badForEach = error instanceof TypeError
      && error.message === "WGSLLanguageFeatures.forEach requires a function";
  }
  assert(badForEach, "forEach type");
  let crossed = false;
  try {
    GPUSupportedFeatures.prototype.has.call(
      languages,
      "pointer_composite_access",
    );
  } catch (error) {
    crossed = error instanceof TypeError
      && error.message === "illegal invocation";
  }
  assert(crossed, "cross brand");
  const originalValues = Set.prototype.values;
  const originalHas = Set.prototype.has;
  Set.prototype.values = function() {
    throw new Error("Set.prototype.values");
  };
  Set.prototype.has = () => false;
  try {
    assert(
      [...languages].includes("packed_4x8_integer_dot_product"),
      "captured values",
    );
    assert(languages.has("pointer_composite_access"), "own has");
  } finally {
    Set.prototype.values = originalValues;
    Set.prototype.has = originalHas;
  }
  let assigned = false;
  try {
    // @ts-expect-error size has no setter.
    languages.size = 0;
  } catch (error) {
    assigned = error instanceof TypeError;
  }
  assert(assigned && languages.size === names.length, "size assign");
});

Yuzuko.test("GPUUncapturedErrorEvent carries a GPU error", () => {
  const error = new GPUValidationError("nope");
  const event = new GPUUncapturedErrorEvent("uncapturederror", { error });
  assert(event instanceof GPUUncapturedErrorEvent, "event");
  assert(event.error === error, "error");
  assert(event.isTrusted === false, "script event");
  let missing = false;
  try {
    new GPUUncapturedErrorEvent(
      "uncapturederror",
      // @ts-expect-error error is required.
      {},
    );
  } catch (caught) {
    missing = caught instanceof TypeError;
  }
  assert(missing, "required error");
});

Yuzuko.test("mapAsync writes back and detaches the range", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const buffer = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.MAP_WRITE | GPUBufferUsage.COPY_SRC,
  });
  await buffer.mapAsync(GPUMapMode.WRITE);
  const mapped = buffer.getMappedRange();
  new Uint8Array(mapped).set([
    9,
    8,
    7,
    6,
    5,
    4,
    3,
    2,
    1,
    0,
    1,
    2,
    3,
    4,
    5,
    6,
  ]);
  buffer.unmap();
  assert(mapped.byteLength === 0, "detached");
  const bytes = await readBytes(device, buffer, 16);
  assert(bytes[0] === 9 && bytes[15] === 6, `written ${bytes}`);

  await buffer.mapAsync(GPUMapMode.WRITE);
  buffer.getMappedRange(0, 8);
  let overlap = false;
  try {
    buffer.getMappedRange(4, 8);
  } catch (caught) {
    overlap = errorName(caught) === "OperationError";
  }
  assert(overlap, "overlap");
  let align = false;
  try {
    buffer.getMappedRange(4, 4);
  } catch (caught) {
    align = errorName(caught) === "OperationError";
  }
  assert(align, "offset alignment");
  buffer.unmap();

  let badOffset = false;
  try {
    await buffer.mapAsync(GPUMapMode.WRITE, 4, 4);
  } catch (caught) {
    badOffset = errorName(caught) === "OperationError";
  }
  assert(badOffset, "map offset");

  await buffer.mapAsync(GPUMapMode.WRITE, 8, 8);
  const subrange = buffer.getMappedRange(8);
  assert(subrange.byteLength === 8, "absolute subrange");
  new Uint8Array(subrange).set([4, 4, 4, 4, 3, 3, 3, 3]);
  let transferred = "";
  try {
    const channel = new MessageChannel();
    channel.port1.postMessage(subrange, [subrange]);
  } catch (caught) {
    transferred = errorName(caught);
  }
  assert(transferred === "TypeError", "mapped transfer");
  assert(subrange.byteLength === 8, "transfer left the range");
  buffer.unmap();
  assert(subrange.byteLength === 0, "subrange detached");
  const subBytes = await readBytes(device, buffer, 16);
  assert(subBytes[8] === 4 && subBytes[15] === 3, `sub written ${subBytes}`);

  let huge = "";
  try {
    device.createBuffer({
      size: 9007199254740984,
      usage: GPUBufferUsage.MAP_WRITE,
      mappedAtCreation: true,
    });
  } catch (caught) {
    huge = errorName(caught);
  }
  assert(huge === "RangeError", "mapped creation size");

  await buffer.mapAsync(GPUMapMode.WRITE);
  const held = buffer.getMappedRange();
  device.destroy();
  assert(held.byteLength === 0, "device destroy detaches");
});

Yuzuko.test("writeTimestamp follows the timestamp feature", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const encoder = device.createCommandEncoder();
  if (!device.features.has("timestamp-query")) {
    let unsupported = false;
    try {
      encoder.writeTimestamp(
        device.createQuerySet({ type: "occlusion", count: 1 }),
        0,
      );
    } catch (caught) {
      unsupported = errorName(caught) === "NotSupportedError";
    }
    assert(unsupported, "timestamp write");
    device.destroy();
    return;
  }
  const queries = device.createQuerySet({ type: "timestamp", count: 4 });
  let inside = true;
  try {
    encoder.writeTimestamp(queries, 0);
  } catch (caught) {
    assert(errorName(caught) === "NotSupportedError", "inside encoder");
    inside = false;
  }
  if (inside) {
    const compute = encoder.beginComputePass();
    compute.writeTimestamp(queries, 1);
    compute.end();
    const color = device.createTexture({
      size: [1, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: color.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    pass.writeTimestamp(queries, 2);
    pass.end();
    const occlusion = device.createQuerySet({ type: "occlusion", count: 1 });
    let typed = false;
    try {
      encoder.writeTimestamp(occlusion, 0);
    } catch (caught) {
      typed = caught instanceof TypeError;
    }
    assert(typed, "occlusion query set");
    device.queue.submit([encoder.finish()]);
    queries.destroy();
    const again = device.createCommandEncoder();
    device.pushErrorScope("validation");
    again.writeTimestamp(queries, 0);
    device.queue.submit([again.finish()]);
    const error = await device.popErrorScope();
    assert(error instanceof GPUValidationError, "destroyed timestamp");
  }
  device.destroy();
});

Yuzuko.test("an uncaptured validation error is an event", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  assert(device instanceof EventTarget, "event target");
  const source = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_SRC,
  });
  const destination = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_DST,
  });
  let uncaptured = 0;
  device.onuncapturederror = (event) => {
    if (
      event instanceof GPUUncapturedErrorEvent
      && event.error instanceof GPUValidationError
      && event.isTrusted === true
    ) {
      uncaptured += 1;
    }
  };
  device.pushErrorScope("validation");
  const scoped = device.createCommandEncoder();
  scoped.copyBufferToBuffer(source, 0, destination, 0, 16);
  device.queue.submit([scoped.finish()]);
  const captured = await device.popErrorScope();
  assert(captured instanceof GPUValidationError, "scoped validation");
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  assert(uncaptured === 0, "scope captured the error");

  const seen = new Promise<Event>((resolve) => {
    device.addEventListener("uncapturederror", resolve, { once: true });
  });
  const encoder = device.createCommandEncoder();
  encoder.copyBufferToBuffer(source, 0, destination, 0, 16);
  device.queue.submit([encoder.finish()]);
  const event = await within(seen, 1000);
  assert(event instanceof GPUUncapturedErrorEvent, "event type");
  if (!(event instanceof GPUUncapturedErrorEvent)) {
    throw new Error("event type");
  }
  assert(event.error instanceof GPUValidationError, "validation");
  assert(event.isTrusted === true, "trusted");
  assert(uncaptured >= 1, "handler");
  device.destroy();
});

Yuzuko.test(
  "destroy releases a scope that would capture another device",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const stale = await adapter.requestDevice();
    stale.pushErrorScope("validation");
    stale.destroy();
    const device = await (await anotherAdapter()).requestDevice();
    const seen = new Promise<Event>((resolve) => {
      device.addEventListener("uncapturederror", resolve, { once: true });
    });
    device.createBuffer({ size: 1024, usage: 0xffff });
    const event = await within(seen, 1000);
    assert(event instanceof GPUUncapturedErrorEvent, "uncaptured");
    if (!(event instanceof GPUUncapturedErrorEvent)) {
      throw new Error("uncaptured");
    }
    assert(event.error instanceof GPUValidationError, "validation");
    assert(await stale.popErrorScope() === null, "destroyed scope");
    let empty = "";
    try {
      await stale.popErrorScope();
    } catch (error) {
      empty = errorName(error);
    }
    assert(empty === "OperationError", "empty destroyed scope");
    device.destroy();
  },
);

Yuzuko.test("an out-of-range draw records a validation error", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const module = device.createShaderModule({
    code: `
      @vertex fn vs(@location(0) p: vec2f) -> @builtin(position) vec4f {
        return vec4f(p, 0, 1);
      }
      @fragment fn fs() -> @location(0) vec4f {
        return vec4f(0, 0, 0, 1);
      }
    `,
  });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: {
      module,
      entryPoint: "vs",
      buffers: [{
        arrayStride: 8,
        attributes: [{
          shaderLocation: 0,
          offset: 0,
          format: "float32x2",
        }],
      }],
    },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  const color = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const buffer = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.VERTEX,
  });
  const attachment = () => ({
    colorAttachments: [{
      view: color.createView(),
      loadOp: "clear" as const,
      storeOp: "store" as const,
    }],
  });
  device.pushErrorScope("validation");
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass(attachment());
  pass.setPipeline(pipeline);
  pass.setVertexBuffer(0, buffer);
  pass.draw(2);
  pass.end();
  encoder.finish();
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "draw range",
  );

  device.pushErrorScope("validation");
  const empty = device.createCommandEncoder();
  const emptyPass = empty.beginRenderPass(attachment());
  emptyPass.setPipeline(pipeline);
  emptyPass.setVertexBuffer(0, buffer, 0, 0);
  emptyPass.draw(0);
  emptyPass.end();
  empty.finish();
  assert(await device.popErrorScope() === null, "empty binding");

  device.destroy();
  const next = await (await anotherAdapter()).requestDevice();
  const seen = new Promise<Event>((resolve) => {
    next.addEventListener("uncapturederror", resolve, { once: true });
  });
  next.createBuffer({ size: 1024, usage: 0xffff });
  const event = await within(seen, 1000);
  assert(event instanceof GPUUncapturedErrorEvent, "uncaptured after draw");
  next.destroy();
});

Yuzuko.test(
  "an indexed stride-zero draw does not leak a validation error",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const device = await adapter.requestDevice();
    const module = device.createShaderModule({
      code: `
        @vertex fn vs(@location(0) p: vec2f) -> @builtin(position) vec4f {
          return vec4f(p, 0, 1);
        }
        @fragment fn fs() -> @location(0) vec4f {
          return vec4f(0, 0, 0, 1);
        }
      `,
    });
    const pipeline = device.createRenderPipeline({
      layout: "auto",
      vertex: {
        module,
        entryPoint: "vs",
        buffers: [{
          arrayStride: 0,
          attributes: [{
            shaderLocation: 0,
            offset: 0,
            format: "float32x2",
          }],
        }],
      },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
    });
    const color = device.createTexture({
      size: [1, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const attachment = {
      colorAttachments: [{
        view: color.createView(),
        loadOp: "clear" as const,
        storeOp: "store" as const,
      }],
    };
    const buffer = device.createBuffer({
      size: 208,
      usage: GPUBufferUsage.VERTEX,
    });
    const tiny = device.createBuffer({
      size: 4,
      usage: GPUBufferUsage.VERTEX,
    });
    const indices = device.createBuffer({
      size: 12,
      usage: GPUBufferUsage.INDEX,
    });
    let leaked = false;
    device.addEventListener("uncapturederror", () => {
      leaked = true;
    });
    device.pushErrorScope("validation");
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass(attachment);
    pass.setVertexBuffer(0, buffer, 200, 7);
    pass.setPipeline(pipeline);
    pass.setIndexBuffer(indices, "uint16");
    pass.drawIndexed(3);
    pass.setVertexBuffer(0, tiny, 0, 4);
    pass.drawIndexed(3);
    pass.end();
    const bundleEncoder = device.createRenderBundleEncoder({
      colorFormats: ["rgba8unorm"],
    });
    bundleEncoder.setPipeline(pipeline);
    bundleEncoder.setVertexBuffer(0, buffer, 200, 7);
    bundleEncoder.setIndexBuffer(indices, "uint16");
    bundleEncoder.drawIndexed(3);
    const bundlePass = encoder.beginRenderPass(attachment);
    bundlePass.executeBundles([bundleEncoder.finish()]);
    bundlePass.end();
    device.queue.submit([encoder.finish()]);
    assert(await device.popErrorScope() === null, "indexed stride zero");
    device.pushErrorScope("validation");
    assert(await device.popErrorScope() === null, "scope after submit");
    assert(leaked === false, "uncaptured stride zero");

    device.pushErrorScope("validation");
    const bad = device.createCommandEncoder();
    const badPass = bad.beginRenderPass(attachment);
    badPass.setPipeline(pipeline);
    badPass.setVertexBuffer(0, buffer, 200, 7);
    badPass.draw(1);
    badPass.end();
    bad.finish();
    assert(
      await device.popErrorScope() instanceof GPUValidationError,
      "stride zero draw",
    );

    const emptyIndex = device.createBuffer({
      size: 0,
      usage: GPUBufferUsage.INDEX,
    });
    device.pushErrorScope("validation");
    const zero = device.createCommandEncoder();
    const zeroPass = zero.beginRenderPass(attachment);
    zeroPass.setPipeline(pipeline);
    zeroPass.setVertexBuffer(0, tiny);
    zeroPass.setIndexBuffer(emptyIndex, "uint32");
    zeroPass.drawIndexed(0);
    zeroPass.end();
    device.queue.submit([zero.finish()]);
    assert(await device.popErrorScope() === null, "empty index draw");
    device.pushErrorScope("validation");
    const zeroBad = device.createCommandEncoder();
    const zeroBadPass = zeroBad.beginRenderPass(attachment);
    zeroBadPass.setPipeline(pipeline);
    zeroBadPass.setIndexBuffer(emptyIndex, "uint32");
    zeroBadPass.drawIndexed(0, 1, 1);
    zeroBadPass.end();
    zeroBad.finish();
    assert(
      await device.popErrorScope() instanceof GPUValidationError,
      "empty index firstIndex",
    );

    device.destroy();
    const next = await (await anotherAdapter()).requestDevice();
    let nextLeaked = false;
    next.addEventListener("uncapturederror", () => {
      nextLeaked = true;
    });
    next.pushErrorScope("validation");
    next.createCommandEncoder().finish();
    assert(await next.popErrorScope() === null, "next device");
    assert(nextLeaked === false, "next uncaptured");
    next.destroy();
  },
);

function throwName(fn: () => void): string {
  try {
    fn();
    return "";
  } catch (error) {
    return errorName(error);
  }
}

async function rejectionName(promise: Promise<unknown>): Promise<string> {
  try {
    await promise;
    return "";
  } catch (error) {
    return errorName(error);
  }
}

Yuzuko.test("published WebGPU members match the created objects", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const infoNames = [
    "vendor",
    "device",
    "architecture",
    "description",
  ] as const;
  const previousInfo = infoNames.map((name) =>
    Object.getOwnPropertyDescriptor(Object.prototype, name)
  );
  for (const name of infoNames) {
    Object.defineProperty(Object.prototype, name, {
      configurable: true,
      get() {
        return "polluted";
      },
    });
  }
  try {
    for (const value of [adapter.info, device.adapterInfo]) {
      assert(typeof value.vendor === "string", "vendor");
      assert(value.vendor !== "polluted", "vendor own");
      assert(typeof value.device === "string", "device");
      assert(value.device !== "polluted", "device own");
      assert(value.architecture === "", "architecture");
      assert(typeof value.description === "string", "description");
      assert(value.description !== "polluted", "description own");
      assert(typeof value.subgroupMinSize === "number", "subgroup min");
      assert(typeof value.subgroupMaxSize === "number", "subgroup max");
      assert(value.isFallbackAdapter === false, "fallback");
    }
  } finally {
    infoNames.forEach((name, index) => {
      const descriptor = previousInfo[index];
      if (descriptor) {
        Object.defineProperty(Object.prototype, name, descriptor);
      } else {
        Reflect.deleteProperty(Object.prototype, name);
      }
    });
  }
  const limits = adapter.limits;
  assert(
    limits.maxStorageBuffersInVertexStage
      === limits.maxStorageBuffersPerShaderStage,
    "vertex buffers",
  );
  assert(
    limits.maxStorageBuffersInFragmentStage
      === limits.maxStorageBuffersPerShaderStage,
    "fragment buffers",
  );
  assert(
    limits.maxStorageTexturesInVertexStage
      === limits.maxStorageTexturesPerShaderStage,
    "vertex textures",
  );
  assert(
    limits.maxStorageTexturesInFragmentStage
      === limits.maxStorageTexturesPerShaderStage,
    "fragment textures",
  );
  assert(
    limits.maxSampledTexturesPerShaderStage <= 32
      && limits.maxSamplersPerShaderStage <= 32,
    "stage bindings",
  );
  assert(
    device.limits.maxSampledTexturesPerShaderStage <= 32
      && device.limits.maxSamplersPerShaderStage <= 32,
    "device stage bindings",
  );
  assert(
    device.limits.maxStorageBuffersInVertexStage
      === device.limits.maxStorageBuffersPerShaderStage,
    "device vertex buffers",
  );
  assert(
    device.limits.maxStorageTexturesInFragmentStage
      === device.limits.maxStorageTexturesPerShaderStage,
    "device fragment textures",
  );
  assert(limits instanceof GPUSupportedLimits, "limits class");
  assert(
    "maxImmediateSize" in GPUSupportedLimits.prototype,
    "immediate size",
  );
  assert(
    typeof adapter.limits.maxImmediateSize === "number",
    "adapter immediate",
  );
  assert(device.limits.maxImmediateSize === 0, "device immediate");
  assert(
    typeof GPURenderPassEncoder.prototype.setImmediates === "function",
    "setImmediates",
  );
  assert(adapter.features instanceof GPUSupportedFeatures, "features class");
  assert(!(adapter.features instanceof Set), "features set");
  assert(
    Object.prototype.toString.call(adapter.features)
      === "[object GPUSupportedFeatures]",
    "features tag",
  );
  // @ts-expect-error a readonly setlike has no add.
  assert(adapter.features.add === undefined, "features add");
  assert(
    GPUSupportedFeatures.prototype.keys
      === GPUSupportedFeatures.prototype.values,
    "features keys",
  );
  assert(adapter.features === adapter.features, "adapter features");
  assert(adapter.limits === adapter.limits, "adapter limits");
  assert(adapter.info === adapter.info, "adapter info");
  assert(device.features === device.features, "device features");
  assert(device.limits === device.limits, "device limits");
  assert(device.adapterInfo === device.adapterInfo, "device adapter info");
  assert(device.queue === device.queue, "device queue");
  assert(
    navigator.gpu.wgslLanguageFeatures === navigator.gpu.wgslLanguageFeatures,
    "wgsl features",
  );
  assert(Object.keys(adapter.limits).length === 0, "limit keys");
  assert(adapter.limits.maxTextureDimension2D > 0, "limit value");
  const coreLimits = adapter.features.has("core-features-and-limits");
  const pollutedHas = Set.prototype.has;
  Set.prototype.has = () => {
    throw new Error("Set.prototype.has");
  };
  try {
    let hooked = false;
    const label = {
      toString() {
        hooked = true;
        return "core-features-and-limits";
      },
    };
    assert(
      // @ts-expect-error DOMString conversion runs toString.
      adapter.features.has(label) === coreLimits,
      "features ToString",
    );
    assert(hooked, "features toString ran");
  } finally {
    Set.prototype.has = pollutedHas;
  }
  let featureSymbol = false;
  try {
    // @ts-expect-error a symbol is not a DOMString.
    adapter.features.has(Symbol("core-features-and-limits"));
  } catch (error) {
    featureSymbol = error instanceof TypeError;
  }
  assert(featureSymbol, "features symbol");
  assert(
    device.features.has("core-features-and-limits") === coreLimits,
    "device core feature",
  );
  if (coreLimits) {
    assert(
      adapter.limits.maxBindGroupsPlusVertexBuffers === 24,
      "adapter plus",
    );
    assert(
      device.limits.maxBindGroupsPlusVertexBuffers === 24,
      "device plus",
    );
  }
  assert(Object.keys(device.limits).length === 0, "device limit keys");
  const inherited = await (await anotherAdapter()).requestDevice({
    requiredLimits: adapter.limits as unknown as Record<string, number>,
  });
  assert(
    inherited.limits.maxBindGroupsPlusVertexBuffers
      === device.limits.maxBindGroupsPlusVertexBuffers,
    "inherited plus",
  );
  assert(
    inherited.limits.maxTextureDimension2D
      === device.limits.maxTextureDimension2D,
    "inherited dimension",
  );
  const worse = await (await anotherAdapter()).requestDevice({
    requiredLimits: { maxBindGroups: 1 },
  });
  assert(
    worse.limits.maxBindGroups === device.limits.maxBindGroups,
    "worse bind groups",
  );
  inherited.destroy();
  worse.destroy();
  assert(
    Object.getOwnPropertyDescriptor(
      GPUSupportedLimits.prototype,
      "maxTextureDimension2D",
    )?.get !== undefined,
    "limit getter",
  );
  const limitRecord = adapter.limits as unknown as {
    maxTextureDimension2D: number;
  };
  assert(
    throwName(() => {
      limitRecord.maxTextureDimension2D = 1;
    }) === "TypeError",
    "limit assign",
  );
  assert(throwName(() => new GPUError()) === "TypeError", "GPUError");
  assert(
    new GPUValidationError("broken").message === "broken",
    "validation message",
  );
  assert(new GPUValidationError("x") instanceof GPUError, "validation parent");
  assert(new GPUOutOfMemoryError("x") instanceof GPUError, "oom parent");
  assert(new GPUInternalError("x") instanceof GPUError, "internal parent");
  const requested = await (await anotherAdapter()).requestDevice({
    requiredFeatures: adapter.features as unknown as GPUFeatureName[],
  });
  for (const name of adapter.features) {
    assert(requested.features.has(name), name);
  }
  assert(
    await rejectionName((await anotherAdapter()).requestDevice({
      requiredFeatures: {} as GPUFeatureName[],
    })) === "TypeError",
    "features sequence",
  );

  const usage = GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST;
  const buffer = device.createBuffer({ size: 16, usage });
  assert(buffer.usage === usage, "buffer usage");
  assert(buffer.mapState === "unmapped", "unmapped");
  const mapping = buffer.mapAsync(GPUMapMode.READ);
  assert(buffer.mapState === "pending", "pending after mapAsync");
  device.pushErrorScope("validation");
  device.queue.writeBuffer(buffer, 0, new Uint8Array(4));
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "writeBuffer while pending",
  );
  const copySource = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.COPY_SRC,
  });
  device.pushErrorScope("validation");
  const pendingEncoder = device.createCommandEncoder();
  pendingEncoder.copyBufferToBuffer(copySource, 0, buffer, 0, 4);
  device.queue.submit([pendingEncoder.finish()]);
  assert(
    await device.popErrorScope() instanceof GPUValidationError,
    "submit while pending",
  );
  await mapping;
  assert(buffer.mapState === "mapped", "mapped after mapAsync");
  buffer.unmap();
  assert(buffer.mapState === "unmapped", "unmapped after unmap");

  const textureUsage = GPUTextureUsage.COPY_DST
    | GPUTextureUsage.TEXTURE_BINDING;
  const texture = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: textureUsage,
  });
  assert(texture.dimension === "2d", "dimension");
  assert(texture.depthOrArrayLayers === 1, "layers");
  assert(texture.mipLevelCount === 1, "mips");
  assert(texture.sampleCount === 1, "samples");
  assert(texture.usage === textureUsage, "texture usage");
  texture.createView();
  texture.createView({ swizzle: "rgba" });
  assert(
    throwName(() => texture.createView({ swizzle: "bgra" }))
      === "NotSupportedError",
    "swizzle",
  );
  device.pushErrorScope("validation");
  texture.createView({ usage: 0 });
  assert((await device.popErrorScope()) === null, "view usage zero");
  device.pushErrorScope("validation");
  texture.createView({ usage: GPUTextureUsage.TEXTURE_BINDING });
  assert((await device.popErrorScope()) === null, "view usage subset");
  device.pushErrorScope("validation");
  texture.createView({ usage: GPUTextureUsage.STORAGE_BINDING });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "view usage",
  );
  device.pushErrorScope("validation");
  device.createBindGroupLayout({
    entries: [{ binding: 0, visibility: GPUShaderStage.VERTEX }],
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "layout entry",
  );
  device.pushErrorScope("validation");
  device.createBindGroupLayout({
    entries: [{
      binding: 0,
      visibility: GPUShaderStage.VERTEX,
      buffer: { type: "uniform" },
      sampler: { type: "filtering" },
    }],
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "layout types",
  );
  device.pushErrorScope("validation");
  device.createBindGroupLayout({
    entries: [{
      binding: 0,
      visibility: GPUShaderStage.VERTEX,
      buffer: { type: "uniform" },
    }],
  });
  assert((await device.popErrorScope()) === null, "layout buffer");
  assert(
    device.createSampler({ compare: "less" }) instanceof GPUSampler,
    "compare",
  );
  device.createSampler();

  const attachment = texture.createView();
  device.pushErrorScope("validation");
  const sliceEncoder = device.createCommandEncoder();
  const slicePass = sliceEncoder.beginRenderPass({
    colorAttachments: [{
      view: attachment,
      loadOp: "clear",
      storeOp: "store",
      depthSlice: 0,
    }],
  });
  slicePass.end();
  device.queue.submit([sliceEncoder.finish()]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "depth slice",
  );

  const encoder = device.createCommandEncoder();
  encoder.clearBuffer(buffer);
  assert(
    throwName(() =>
      encoder.copyBufferToTexture(
        // @ts-expect-error the copy source requires a buffer.
        {},
        {},
        [1, 1],
      )
    ) === "TypeError",
    "copyBufferToTexture",
  );
  const pixels = new Uint8Array([9, 8, 7, 6]);
  const upload = device.createBuffer({
    size: 256,
    usage: GPUBufferUsage.MAP_WRITE | GPUBufferUsage.COPY_SRC,
    mappedAtCreation: true,
  });
  new Uint8Array(upload.getMappedRange()).set(pixels);
  upload.unmap();
  const copied = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
  });
  const copy = device.createCommandEncoder();
  copy.copyBufferToTexture(
    { buffer: upload, bytesPerRow: 256 },
    { texture: copied },
    [1, 1],
  );
  device.queue.submit([copy.finish()]);
  const pixel = await readPixel(device, copied, 0, 0);
  assert(pixel.join() === "9,8,7,6", `copied ${pixel}`);
  assert(
    throwName(() =>
      encoder.copyTextureToTexture(
        // @ts-expect-error the copy source requires a texture.
        {},
        {},
        [1, 1],
      )
    ) === "TypeError",
    "copyTextureToTexture",
  );
  const copiedAgain = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
  });
  const again = device.createCommandEncoder();
  again.copyTextureToTexture(
    { texture: copied },
    { texture: copiedAgain },
    [1, 1],
  );
  device.queue.submit([again.finish()]);
  const againPixel = await readPixel(device, copiedAgain, 0, 0);
  assert(againPixel.join() === "9,8,7,6", `texture copy ${againPixel}`);
  assert(
    throwName(() => {
      device.queue.writeTexture(
        // @ts-expect-error the destination requires a texture.
        {},
        new Uint8Array(4),
        {},
        [1, 1],
      );
    }) === "TypeError",
    "writeTexture",
  );

  const drawing = device.createCommandEncoder();
  const pass = drawing.beginRenderPass({
    colorAttachments: [{
      view: texture.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.setBlendConstant([0, 0, 0, 0]);
  pass.setStencilReference(0);

  const shader = device.createShaderModule({ code: triangleShader });
  const info = await shader.getCompilationInfo();
  assert(Array.isArray(info.messages), "compilation info");
  assert(
    await rejectionName(device.createRenderPipelineAsync(
      // @ts-expect-error layout and vertex are required.
      {},
    )) === "TypeError",
    "render pipeline async",
  );
  let pipelineError: unknown = null;
  try {
    await device.createRenderPipelineAsync({
      layout: "auto",
      vertex: { module: shader, entryPoint: "missing" },
    });
  } catch (error) {
    pipelineError = error;
  }
  if (!(pipelineError instanceof GPUPipelineError)) {
    throw new Error(`pipeline error ${errorName(pipelineError)}`);
  }
  assert(pipelineError instanceof DOMException, "pipeline exception");
  assert(pipelineError.reason === "validation", "pipeline reason");
  assert(
    GPUPipelineError.prototype instanceof DOMException,
    "pipeline prototype",
  );
  const constructed = new GPUPipelineError("nope", { reason: "validation" });
  assert(constructed.message === "nope", "pipeline message");
  assert(constructed.reason === "validation", "constructed reason");
  assert(constructed instanceof DOMException, "constructed exception");
  const installedPipelineError = GPUPipelineError;
  const previousReason = Object.getOwnPropertyDescriptor(
    Object.prototype,
    "reason",
  );
  Object.defineProperty(Object.prototype, "reason", {
    configurable: true,
    get() {
      return "internal";
    },
  });
  globalThis.GPUPipelineError = function ReplacedPipelineError() {
    throw new TypeError("replaced");
  } as unknown as typeof GPUPipelineError;
  try {
    let replaced: unknown = null;
    try {
      await device.createRenderPipelineAsync({
        layout: "auto",
        vertex: { module: shader, entryPoint: "missing" },
      });
    } catch (error) {
      replaced = error;
    }
    if (!(replaced instanceof installedPipelineError)) {
      throw new Error(`installed pipeline error ${errorName(replaced)}`);
    }
    assert(!(replaced instanceof GPUPipelineError), "replaced pipeline error");
    assert(replaced.reason === "validation", "polluted pipeline reason");
  } finally {
    globalThis.GPUPipelineError = installedPipelineError;
    if (previousReason) {
      Object.defineProperty(Object.prototype, "reason", previousReason);
    } else {
      Reflect.deleteProperty(Object.prototype, "reason");
    }
  }
  assert(
    await rejectionName(device.queue.onSubmittedWorkDone()) === "",
    "submitted work",
  );
  const gone = await (await anotherAdapter()).requestDevice();
  gone.destroy();
  assert(
    await rejectionName(gone.queue.onSubmittedWorkDone()) === "",
    "submitted work lost",
  );
  device.pushErrorScope("validation");
  const zero = device.createTexture({
    size: [0, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST,
  });
  const zeroError = await device.popErrorScope();
  assert(zeroError instanceof GPUValidationError, "zero size");
  assert(zero instanceof GPUTexture, "zero texture");
  device.pushErrorScope("validation");
  const snorm = device.createTexture({
    size: [1, 1],
    format: "r8snorm",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING,
  });
  const snormError = await device.popErrorScope();
  assert(snormError === null, "r8snorm");
  assert(snorm.format === "r8snorm", "r8snorm format");
  device.pushErrorScope("validation");
  const compressed = device.createTexture({
    size: [4, 4],
    format: "bc1-rgba-unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  const compressedError = await device.popErrorScope();
  if (device.features.has("texture-compression-bc")) {
    assert(compressedError === null, "bc");
  } else {
    assert(compressedError instanceof GPUValidationError, "bc");
  }
  assert(compressed.format === "bc1-rgba-unorm", "bc format");

  const canvas = new OffscreenCanvas(4, 4);
  const context = canvas.getContext("webgpu")!;
  assert(context !== null, "webgpu context");
  assert(context.getConfiguration() === null, "unconfigured");
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format });
  const configNames = [
    "format",
    "alphaMode",
    "colorSpace",
    "usage",
    "mode",
  ] as const;
  const previousConfig = configNames.map((name) =>
    Object.getOwnPropertyDescriptor(Object.prototype, name)
  );
  for (const name of configNames) {
    Object.defineProperty(Object.prototype, name, {
      configurable: true,
      get() {
        return "polluted";
      },
    });
  }
  let configuration: GPUCanvasConfiguration | null;
  try {
    configuration = context.getConfiguration();
    assert(configuration !== null, "configured");
    if (configuration === null) {
      throw new Error("configured");
    }
    assert(configuration.device === device, "config device");
    assert(configuration.format === format, "config format");
    assert(configuration.alphaMode === "opaque", "alpha");
    assert(configuration.colorSpace === "srgb", "color space");
    assert(configuration.toneMapping!.mode === "standard", "tone mapping");
    assert(Array.isArray(configuration.viewFormats), "view formats");
    assert(
      configuration.usage === GPUTextureUsage.RENDER_ATTACHMENT,
      "config usage",
    );
  } finally {
    configNames.forEach((name, index) => {
      const descriptor = previousConfig[index];
      if (descriptor) {
        Object.defineProperty(Object.prototype, name, descriptor);
      } else {
        Reflect.deleteProperty(Object.prototype, name);
      }
    });
  }
  const current = context.getCurrentTexture();
  const canvasUsage = GPUTextureUsage.RENDER_ATTACHMENT
    | GPUTextureUsage.TEXTURE_BINDING
    | GPUTextureUsage.COPY_SRC;
  assert((current.usage & canvasUsage) === canvasUsage, "canvas usage");
  assert(current.dimension === "2d", "canvas dimension");
  assert(current.mipLevelCount === 1, "canvas mips");
  assert(current.depthOrArrayLayers === 1, "canvas layers");
  assert(current.sampleCount === 1, "canvas samples");
  context.configure({
    device,
    format,
    toneMapping: { mode: "standard" },
  });
  assert(
    context.getConfiguration()!.toneMapping!.mode === "standard",
    "standard tone mapping",
  );
  assert(
    throwName(() => {
      context.configure({
        device,
        format,
        toneMapping: { mode: "extended" },
      });
    }) === "NotSupportedError",
    "extended tone mapping",
  );

  buffer.destroy();
  assert(buffer.usage === usage, "usage after destroy");
  assert(buffer.mapState === "unmapped", "unmapped after destroy");
  texture.destroy();
  assert(texture.usage === textureUsage, "texture usage after destroy");
  assert(texture.sampleCount === 1, "samples after destroy");
  device.destroy();
});

Yuzuko.test("ImageData copies into a texture", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const data = new ImageData(new Uint8ClampedArray([0, 255, 0, 255]), 1, 1);
  const texture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST
      | GPUTextureUsage.COPY_SRC
      | GPUTextureUsage.RENDER_ATTACHMENT,
  });
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture },
    [1, 1],
  );
  const pixel = channels(await readPixel(device, texture, 0, 0), "rgba8unorm");
  assert(
    pixel.g === 255 && pixel.r === 0 && pixel.b === 0 && pixel.a === 255,
    "green",
  );

  const bytes = new Uint8ClampedArray([0, 255, 0, 255]);
  const detached = new ImageData(bytes, 1, 1);
  structuredClone(bytes.buffer, { transfer: [bytes.buffer] });
  assert(
    throwName(() => {
      device.queue.copyExternalImageToTexture(
        { source: detached },
        { texture },
        [1, 1],
      );
    }) === "InvalidStateError",
    "detached ImageData",
  );
  const rectangles: [number[], number[]][] = [
    [[0xffffffff, 0], [2, 1]],
    [[0, 0], [200000, 200000]],
    [[1, 0], [1, 1]],
  ];
  for (const [origin, size] of rectangles) {
    assert(
      throwName(() => {
        device.queue.copyExternalImageToTexture(
          { source: data, origin },
          { texture },
          size,
        );
      }) === "OperationError",
      `source rectangle ${origin} ${size}`,
    );
  }
  device.destroy();
});

Yuzuko.test("external image copies use color-renderable formats", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const data = new ImageData(
    new Uint8ClampedArray([10, 20, 30, 255, 40, 50, 60, 128]),
    2,
    1,
  );
  const usage = GPUTextureUsage.COPY_SRC
    | GPUTextureUsage.COPY_DST
    | GPUTextureUsage.RENDER_ATTACHMENT;

  async function readTexels(
    texture: GPUTexture,
    byteCount: number,
    height = 1,
  ): Promise<Uint8Array> {
    const bytesPerRow = 256;
    const buffer = device.createBuffer({
      size: bytesPerRow * height,
      usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
    });
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToBuffer(
      { texture },
      { buffer, bytesPerRow },
      [texture.width, height],
    );
    device.queue.submit([encoder.finish()]);
    await buffer.mapAsync(GPUMapMode.READ);
    const bytes = new Uint8Array(
      buffer.getMappedRange().slice(0, byteCount),
    );
    buffer.unmap();
    buffer.destroy();
    return bytes;
  }

  const red = device.createTexture({
    size: [1, 1],
    format: "r8unorm",
    usage,
  });
  device.queue.copyExternalImageToTexture(
    { source: data, origin: { x: 1, y: 0 } },
    { texture: red },
    { width: 1, height: 1 },
  );
  const redBytes = await readTexels(red, 1);
  assert(redBytes[0] === 40, "r8unorm subrectangle");
  const column = new ImageData(
    new Uint8ClampedArray([10, 0, 0, 255, 40, 0, 0, 255]),
    1,
    2,
  );
  const flipped = device.createTexture({
    size: [1, 2],
    format: "r8unorm",
    usage,
  });
  device.queue.copyExternalImageToTexture(
    { source: column, flipY: true },
    { texture: flipped },
    [1, 2],
  );
  const flippedBytes = await readTexels(flipped, 257, 2);
  assert(
    flippedBytes[0] === 40 && flippedBytes[256] === 10,
    "flipY",
  );
  device.pushErrorScope("validation");
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: red },
    [0, 0],
  );
  assert((await device.popErrorScope()) === null, "zero copy");
  assert(
    throwName(() => {
      device.queue.copyExternalImageToTexture(
        { source: data, origin: { x: 2, y: 0 } },
        { texture: red },
        [1, 1],
      );
    }) === "OperationError",
    "source origin",
  );

  const rg = device.createTexture({
    size: [1, 1],
    format: "rg8unorm",
    usage,
  });
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: rg },
    [1, 1],
  );
  const rgBytes = await readTexels(rg, 2);
  assert(rgBytes[0] === 10 && rgBytes[1] === 20, "rg8unorm");

  const bgra = device.createTexture({
    size: [1, 1],
    format: "bgra8unorm",
    usage,
  });
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: bgra },
    [1, 1],
  );
  const bgraBytes = await readTexels(bgra, 4);
  assert(
    bgraBytes[0] === 30
      && bgraBytes[1] === 20
      && bgraBytes[2] === 10
      && bgraBytes[3] === 255,
    "bgra8unorm",
  );

  const half = device.createTexture({
    size: [1, 1],
    format: "r16float",
    usage,
  });
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: half },
    [1, 1],
  );
  const halfBytes = await readTexels(half, 2);
  assert(halfBytes[0] === 0x05 && halfBytes[1] === 0x29, "r16float");

  const packed = device.createTexture({
    size: [1, 1],
    format: "rgb10a2unorm",
    usage,
  });
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: packed },
    [1, 1],
  );
  const packedBytes = await readTexels(packed, 4);
  assert(
    packedBytes[0] === 0x28
      && packedBytes[1] === 0x40
      && packedBytes[2] === 0x81
      && packedBytes[3] === 0xc7,
    "rgb10a2unorm",
  );

  const integer = device.createTexture({
    size: [1, 1],
    format: "r8uint",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT,
  });
  device.pushErrorScope("validation");
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: integer },
    [1, 1],
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "r8uint",
  );

  const copyOnly = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST,
  });
  device.pushErrorScope("validation");
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: copyOnly },
    [1, 1],
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "missing render attachment",
  );

  const mipped = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage,
  });
  device.pushErrorScope("validation");
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: mipped, mipLevel: 1 },
    [1, 1],
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "mip level",
  );

  red.destroy();
  device.pushErrorScope("validation");
  assert(
    throwName(() => {
      device.queue.copyExternalImageToTexture(
        { source: data },
        { texture: red },
        [1, 1],
      );
    }) === "",
    "destroyed copy does not throw",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed texture",
  );

  const canvas = new OffscreenCanvas(1, 1);
  assert(
    throwName(() => {
      device.queue.copyExternalImageToTexture(
        { source: canvas },
        { texture: bgra },
        [1, 1],
      );
    }) === "OperationError",
    "canvas without a context",
  );
  device.destroy();
});

Yuzuko.test("WebGPU adapter, queue, and pipeline options", async () => {
  assert(GPUTextureUsage.TRANSIENT_ATTACHMENT === 0x20, "transient bit");
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  assert(
    await navigator.gpu.requestAdapter({ featureLevel: "core" }) !== null,
    "core",
  );
  const coreProbe = await adapter.requestDevice();
  const coreTexture = coreProbe.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  if (coreProbe.features.has("core-features-and-limits")) {
    assert(
      coreTexture.textureBindingViewDimension === undefined,
      "core binding",
    );
  } else {
    assert(
      coreTexture.textureBindingViewDimension === "2d",
      "downlevel binding",
    );
  }
  assert(
    throwName(() => {
      coreProbe.createTexture({
        size: [1, 1],
        format: "rgba8unorm",
        usage: GPUTextureUsage.TEXTURE_BINDING,
        // @ts-expect-error the binding dimension is not a GPUTextureViewDimension.
        textureBindingViewDimension: "nope",
      });
    }) === "TypeError",
    "binding dimension",
  );
  coreProbe.destroy();

  const meetsCompat = meetsCompatibilityLimits(adapter.limits);
  const compat = await navigator.gpu.requestAdapter({
    featureLevel: "compatibility",
  });
  assert((compat !== null) === meetsCompat, "compatibility");
  if (compat) {
    assert(
      compat.features.has("core-features-and-limits")
        === adapter.features.has("core-features-and-limits"),
      "compat adapter feature",
    );
    const compatDevice = await compat.requestDevice();
    assert(
      !compatDevice.features.has("core-features-and-limits"),
      "compat device core feature",
    );
    assert(
      !compatDevice.features.has("timestamp-query"),
      "compat device timestamp",
    );
    if (compat.features.has("texture-formats-tier1")) {
      const tier1 = await (await anotherAdapter({
        featureLevel: "compatibility",
      })).requestDevice({
        requiredFeatures: ["texture-formats-tier1"],
      });
      assert(tier1.features.has("texture-formats-tier1"), "requested tier1");
      assert(
        tier1.features.has("rg11b10ufloat-renderable"),
        "tier1 enables rg11b10ufloat-renderable",
      );
      assert(
        !tier1.features.has("timestamp-query"),
        "tier1 does not add timestamp",
      );
      tier1.destroy();
    }
    const capped = (name: keyof GPUSupportedLimits, compatDefault: number) => {
      assert(
        compatDevice.limits[name]
          === Math.min(compatDefault, adapter.limits[name]),
        String(name),
      );
    };
    capped("maxTextureDimension1D", 4096);
    capped("maxTextureDimension2D", 4096);
    capped("maxColorAttachments", 4);
    capped("maxUniformBufferBindingSize", 16384);
    capped("maxInterStageShaderVariables", 15);
    capped("maxComputeInvocationsPerWorkgroup", 128);
    capped("maxComputeWorkgroupSizeX", 128);
    capped("maxComputeWorkgroupSizeY", 128);
    assert(
      compatDevice.limits.maxStorageBuffersInVertexStage === 0,
      "vertex storage buffers",
    );
    assert(
      compatDevice.limits.maxStorageTexturesInVertexStage === 0,
      "vertex storage textures",
    );
    assert(
      compatDevice.limits.maxStorageBuffersInFragmentStage === 4,
      "fragment storage buffers",
    );
    const one = compatDevice.createTexture({
      size: [1, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING,
    });
    assert(one.textureBindingViewDimension === "2d", "binding 2d");
    const layers = compatDevice.createTexture({
      size: [4, 4, 6],
      format: "rgba8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING,
      textureBindingViewDimension: "2d-array",
    });
    assert(layers.textureBindingViewDimension === "2d-array", "binding array");
    compatDevice.pushErrorScope("validation");
    compatDevice.createTexture({
      size: [1, 1],
      format: "bgra8unorm-srgb",
      usage: GPUTextureUsage.TEXTURE_BINDING,
    });
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "bgra8unorm-srgb",
    );
    compatDevice.pushErrorScope("validation");
    compatDevice.createTexture({
      size: [1, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING,
      viewFormats: ["rgba8unorm-srgb"],
    });
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "srgb view",
    );
    compatDevice.pushErrorScope("validation");
    compatDevice.createTexture({
      size: [1, 1],
      format: "rgba8unorm-srgb",
      usage: GPUTextureUsage.TEXTURE_BINDING,
    });
    assert(await compatDevice.popErrorScope() === null, "rgba8unorm-srgb");
    compatDevice.pushErrorScope("validation");
    compatDevice.createTexture({
      size: [1, 1],
      format: "rg32float",
      usage: GPUTextureUsage.STORAGE_BINDING,
    });
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "rg32float storage",
    );
    compatDevice.pushErrorScope("validation");
    compatDevice.createTexture({
      size: [4096, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING,
    });
    assert(await compatDevice.popErrorScope() === null, "size 4096");
    compatDevice.pushErrorScope("validation");
    compatDevice.createTexture({
      size: [4097, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.TEXTURE_BINDING,
    });
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "size 4097",
    );
    compatDevice.pushErrorScope("validation");
    const cubeView = layers.createView({ dimension: "cube" });
    assert(cubeView instanceof GPUTextureView, "cube view");
    assert(await compatDevice.popErrorScope() === null, "cube view error");
    const cubeLayout = compatDevice.createBindGroupLayout({
      entries: [{
        binding: 0,
        visibility: GPUShaderStage.FRAGMENT,
        texture: { viewDimension: "cube" },
      }],
    });
    compatDevice.pushErrorScope("validation");
    compatDevice.createBindGroup({
      layout: cubeLayout,
      entries: [{ binding: 0, resource: cubeView }],
    });
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "bind mismatch",
    );
    compatDevice.pushErrorScope("validation");
    const arrayView = layers.createView({ dimension: "cube-array" });
    assert(arrayView instanceof GPUTextureView, "cube array view");
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "cube array",
    );
    const compatModule = compatDevice.createShaderModule({
      code: triangleShader,
    });
    compatDevice.pushErrorScope("validation");
    const zeroBias = compatDevice.createRenderPipeline({
      layout: "auto",
      vertex: { module: compatModule, entryPoint: "vs" },
      depthStencil: {
        format: "depth24plus",
        depthWriteEnabled: true,
        depthCompare: "less",
        depthBiasClamp: 0,
      },
    });
    assert(zeroBias instanceof GPURenderPipeline, "compat zero bias pipeline");
    assert(await compatDevice.popErrorScope() === null, "compat zero bias");
    compatDevice.pushErrorScope("validation");
    const biased = compatDevice.createRenderPipeline({
      layout: "auto",
      vertex: { module: compatModule, entryPoint: "vs" },
      depthStencil: {
        format: "depth24plus",
        depthWriteEnabled: true,
        depthCompare: "less",
        depthBiasClamp: 1,
      },
    });
    assert(biased instanceof GPURenderPipeline, "compat bias pipeline");
    assert(
      (await compatDevice.popErrorScope()) instanceof GPUValidationError,
      "compat depth bias",
    );
    if (adapter.features.has("core-features-and-limits")) {
      const upgraded = await (await anotherAdapter({
        featureLevel: "compatibility",
      })).requestDevice({
        requiredFeatures: ["core-features-and-limits"],
      });
      assert(
        upgraded.features.has("core-features-and-limits"),
        "requested core",
      );
      assert(!upgraded.features.has("timestamp-query"), "no auto timestamp");
      assert(
        !upgraded.features.has("depth-clip-control"),
        "no auto depth clip",
      );
      assert(
        upgraded.limits.maxStorageBuffersInVertexStage
          === upgraded.limits.maxStorageBuffersPerShaderStage,
        "vertex storage buffers raised",
      );
      assert(
        upgraded.limits.maxStorageBuffersInVertexStage > 0,
        "vertex storage raised",
      );
      assert(
        upgraded.limits.maxStorageBuffersInFragmentStage
          === upgraded.limits.maxStorageBuffersPerShaderStage,
        "fragment storage buffers raised",
      );
      assert(
        upgraded.limits.maxStorageTexturesInVertexStage
          === upgraded.limits.maxStorageTexturesPerShaderStage,
        "vertex storage textures raised",
      );
      assert(
        upgraded.limits.maxStorageTexturesInFragmentStage
          === upgraded.limits.maxStorageTexturesPerShaderStage,
        "fragment storage textures raised",
      );
      const upgradedTexture = upgraded.createTexture({
        size: [1, 1],
        format: "rgba8unorm",
        usage: GPUTextureUsage.TEXTURE_BINDING,
      });
      assert(
        upgradedTexture.textureBindingViewDimension === undefined,
        "upgraded binding",
      );
      upgraded.destroy();
    }
    compatDevice.destroy();
  }
  assert(
    await navigator.gpu.requestAdapter({ xrCompatible: true }) === null,
    "xr",
  );
  assert(
    await navigator.gpu.requestAdapter({ xrCompatible: false }) !== null,
    "xr false",
  );
  assert(
    await rejectionName(
      navigator.gpu.requestAdapter({ featureLevel: "extended" }),
    ) === "TypeError",
    "feature level",
  );
  const level = {
    toString() {
      throw new RangeError("level");
    },
  };
  assert(
    await rejectionName(navigator.gpu.requestAdapter({
      // @ts-expect-error featureLevel is converted with ToString.
      featureLevel: level,
    })) === "RangeError",
    "feature level throw",
  );

  const plain = await (await anotherAdapter()).requestDevice();
  assert(plain.queue.label === "", "omitted queue label");
  plain.destroy();
  assert(
    await rejectionName((await anotherAdapter()).requestDevice({
      // @ts-expect-error defaultQueue is not null.
      defaultQueue: null,
    })) === "TypeError",
    "null queue",
  );
  const device = await (await anotherAdapter()).requestDevice({
    defaultQueue: { label: "frames" },
  });
  assert(device.queue.label === "frames", "queue label");

  device.pushErrorScope("validation");
  device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT
      | GPUTextureUsage.TRANSIENT_ATTACHMENT,
  });
  assert(await device.popErrorScope() === null, "transient texture");
  device.pushErrorScope("validation");
  device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.TRANSIENT_ATTACHMENT,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bad transient",
  );
  device.pushErrorScope("validation");
  const counted = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    sampleCount: 2,
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(counted.sampleCount === 2, "requested samples");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "sample count",
  );
  device.pushErrorScope("validation");
  const oneD = device.createTexture({
    size: [4, 1, 1],
    dimension: "1d",
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(oneD.dimension === "1d", oneD.dimension);
  assert(oneD.width === 4, "1d width");
  assert(oneD.depthOrArrayLayers === 1, "1d depth");
  assert(oneD.mipLevelCount === 1, "1d mips");
  assert(await device.popErrorScope() === null, "1d texture");
  device.pushErrorScope("validation");
  device.createTexture({
    size: [4, 1, 1],
    dimension: "1d",
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "1d render",
  );
  device.pushErrorScope("validation");
  const volume = device.createTexture({
    size: [4, 4, 4],
    dimension: "3d",
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  assert(volume.dimension === "3d", volume.dimension);
  assert(volume.depthOrArrayLayers === 4, "3d depth");
  assert(volume.mipLevelCount === 1, "3d mips");
  assert(await device.popErrorScope() === null, "3d render");
  const copied = device.createTexture({
    size: [4, 4, 4],
    dimension: "3d",
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST,
  });
  device.pushErrorScope("validation");
  device.queue.writeTexture(
    { texture: copied },
    new Uint8Array(256 * 4 * 4),
    { bytesPerRow: 256, rowsPerImage: 4 },
    [4, 4, 4],
  );
  assert(await device.popErrorScope() === null, "3d write");
  device.pushErrorScope("validation");
  device.createTexture({
    size: [4, 4, 1],
    dimension: "3d",
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT
      | GPUTextureUsage.TRANSIENT_ATTACHMENT,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "3d transient",
  );
  const cube = device.createTexture({
    size: [4, 4, 6],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(cube.dimension === "2d", cube.dimension);
  assert(cube.depthOrArrayLayers === 6, "cube layers");
  assert(cube.width === 4 && cube.height === 4, "cube size");
  device.pushErrorScope("validation");
  cube.createView({ dimension: "cube" });
  assert(await device.popErrorScope() === null, "cube view");
  const wide = device.createTexture({
    size: [8, 4, 6],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  device.pushErrorScope("validation");
  wide.createView({ dimension: "cube" });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "nonsquare cube",
  );
  const mips = device.createTexture({
    size: [8, 8],
    mipLevelCount: 3,
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(mips.mipLevelCount === 3, "mip count");
  assert(mips.dimension === "2d", "mip dimension");
  assert(mips.width === 8 && mips.height === 8, "mip size");
  device.pushErrorScope("validation");
  mips.createView({ baseMipLevel: 1, mipLevelCount: 2 });
  assert(await device.popErrorScope() === null, "mip range");
  device.pushErrorScope("validation");
  mips.createView({ baseMipLevel: 2, mipLevelCount: 2 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "mip overflow",
  );
  device.pushErrorScope("validation");
  device.createTexture({
    size: [4, 4],
    mipLevelCount: 2,
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT
      | GPUTextureUsage.TRANSIENT_ATTACHMENT,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "transient mips",
  );
  device.pushErrorScope("validation");
  device.createTexture({
    size: [4, 4, 2],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT
      | GPUTextureUsage.TRANSIENT_ATTACHMENT,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "transient layers",
  );
  device.pushErrorScope("validation");
  const queries = device.createQuerySet({ type: "occlusion", count: 0 });
  assert(queries.count === 0, "query count");
  assert(await device.popErrorScope() === null, "query count zero");
  const empty = device.createBindGroupLayout({ entries: [] });
  device.pushErrorScope("validation");
  device.createPipelineLayout({ bindGroupLayouts: [null, empty] });
  assert(await device.popErrorScope() === null, "null bind group layout");
  device.pushErrorScope("validation");
  const invalidTexture = device.createTexture({
    size: [0, 0, 0],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid texture",
  );
  assert(invalidTexture.width === 0, "invalid width");
  assert(invalidTexture.height === 0, "invalid height");
  assert(invalidTexture.depthOrArrayLayers === 0, "invalid depth");
  assert(invalidTexture.dimension === "2d", "invalid dimension");
  assert(invalidTexture.mipLevelCount === 1, "invalid mips");
  const side = device.limits.maxTextureDimension2D;
  const layers = device.limits.maxTextureArrayLayers;
  if (side * side * layers * 16 > 2 * 1024 * 1024 * 1024) {
    device.pushErrorScope("validation");
    device.createTexture({
      size: [side, side, layers],
      format: "rgba32float",
      usage: GPUTextureUsage.COPY_DST,
    });
    assert(await device.popErrorScope() === null, "huge texture validation");
    device.pushErrorScope("out-of-memory");
    const huge = device.createTexture({
      size: [side, side, layers],
      format: "rgba32float",
      usage: GPUTextureUsage.COPY_DST,
    });
    assert(huge instanceof GPUTexture, "huge texture");
    assert(
      (await device.popErrorScope()) instanceof GPUOutOfMemoryError,
      "huge texture oom",
    );
  }
  device.pushErrorScope("validation");
  invalidTexture.createView();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid texture view",
  );
  const destroyedTexture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  destroyedTexture.destroy();
  device.pushErrorScope("validation");
  destroyedTexture.createView();
  assert(await device.popErrorScope() === null, "destroyed texture view");

  const layout = device.createPipelineLayout({ bindGroupLayouts: [] });
  device.createShaderModule({
    code: triangleShader,
    compilationHints: [
      { entryPoint: "vs", layout: "auto" },
      { entryPoint: "fs", layout },
    ],
  });
  assert(
    throwName(() => {
      device.createShaderModule({
        code: triangleShader,
        compilationHints: [{
          entryPoint: "vs",
          // @ts-expect-error a plain object is not a GPUPipelineLayout.
          layout: {},
        }],
      });
    }) === "TypeError",
    "hint layout",
  );
  assert(
    throwName(() => {
      device.createShaderModule({
        code: triangleShader,
        compilationHints: [
          // @ts-expect-error a hint requires an entryPoint.
          {},
        ],
      });
    }) === "TypeError",
    "hint entry",
  );
  assert(
    throwName(() => {
      device.createShaderModule({
        code: triangleShader,
        // @ts-expect-error compilationHints is not null.
        compilationHints: null,
      });
    }) === "TypeError",
    "hint null",
  );
  device.pushErrorScope("validation");
  device.createPipelineLayout({ bindGroupLayouts: [], immediateSize: 0 });
  assert(await device.popErrorScope() === null, "immediate 0");
  device.pushErrorScope("validation");
  device.createPipelineLayout({ bindGroupLayouts: [], immediateSize: 4 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "immediate 4",
  );
  device.pushErrorScope("validation");
  device.createPipelineLayout({ bindGroupLayouts: [], immediateSize: 2 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "immediate 2",
  );
  device.pushErrorScope("validation");
  const rejected = device.createCommandEncoder();
  const rejectedPass = rejected.beginComputePass();
  rejectedPass.setImmediates(0, new Uint32Array([1]));
  rejectedPass.end();
  rejected.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "immediate write",
  );
  if (
    adapter.features.has("immediates")
    && adapter.limits.maxImmediateSize >= 4
  ) {
    const immediateDevice = await (await anotherAdapter()).requestDevice({
      requiredFeatures: ["immediates"],
      requiredLimits: { maxImmediateSize: 4 },
    });
    assert(immediateDevice.limits.maxImmediateSize === 4, "raised max");
    const immediateModule = immediateDevice.createShaderModule({
      code: `
        struct Imm { value: u32 }
        var<immediate> imm: Imm;
        @group(0) @binding(0) var<storage, read_write> values: array<u32>;
        @compute @workgroup_size(1)
        fn main() { values[0] = imm.value; }
      `,
    });
    const immediateLayout = immediateDevice.createPipelineLayout({
      bindGroupLayouts: [
        immediateDevice.createBindGroupLayout({
          entries: [{
            binding: 0,
            visibility: GPUShaderStage.COMPUTE,
            buffer: { type: "storage" },
          }],
        }),
      ],
      immediateSize: 4,
    });
    const immediatePipeline = immediateDevice.createComputePipeline({
      layout: immediateLayout,
      compute: { module: immediateModule, entryPoint: "main" },
    });
    const immediateStorage = immediateDevice.createBuffer({
      size: 4,
      usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC,
    });
    const immediateRead = immediateDevice.createBuffer({
      size: 4,
      usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
    });
    const immediateBind = immediateDevice.createBindGroup({
      layout: immediatePipeline.getBindGroupLayout(0),
      entries: [{ binding: 0, resource: { buffer: immediateStorage } }],
    });
    const immediateEncoder = immediateDevice.createCommandEncoder();
    const immediatePass = immediateEncoder.beginComputePass();
    immediatePass.setPipeline(immediatePipeline);
    immediatePass.setBindGroup(0, immediateBind);
    immediatePass.setImmediates(0, new Uint32Array([7]));
    immediatePass.dispatchWorkgroups(1);
    immediatePass.end();
    immediateEncoder.copyBufferToBuffer(
      immediateStorage,
      0,
      immediateRead,
      0,
      4,
    );
    immediateDevice.queue.submit([immediateEncoder.finish()]);
    await immediateRead.mapAsync(GPUMapMode.READ);
    const immediateValue = new Uint32Array(immediateRead.getMappedRange())[0];
    immediateRead.unmap();
    assert(immediateValue === 7, `immediate ${immediateValue}`);

    const color = immediateDevice.createShaderModule({
      code: `
        struct Imm { value: u32 }
        var<immediate> imm: Imm;
        @vertex
        fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
          const positions = array<vec2f, 3>(
            vec2f(-1.0, -1.0),
            vec2f(3.0, -1.0),
            vec2f(-1.0, 3.0),
          );
          return vec4f(positions[index], 0.0, 1.0);
        }
        @fragment
        fn fs() -> @location(0) vec4f {
          return vec4f(f32(imm.value) / 7.0, 0.0, 0.0, 1.0);
        }
      `,
    });
    const colorLayout = immediateDevice.createPipelineLayout({
      bindGroupLayouts: [],
      immediateSize: 4,
    });
    const colorPipeline = immediateDevice.createRenderPipeline({
      layout: colorLayout,
      vertex: { module: color, entryPoint: "vs" },
      fragment: {
        module: color,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
    });
    async function readRed(useBundle: boolean): Promise<number> {
      const target = immediateDevice.createTexture({
        size: [1, 1],
        format: "rgba8unorm",
        usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
      });
      const bytes = immediateDevice.createBuffer({
        size: 256,
        usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
      });
      const encoder = immediateDevice.createCommandEncoder();
      const pass = encoder.beginRenderPass({
        colorAttachments: [{
          view: target.createView(),
          loadOp: "clear",
          storeOp: "store",
          clearValue: { r: 0, g: 0, b: 0, a: 1 },
        }],
      });
      if (useBundle) {
        const bundleEncoder = immediateDevice.createRenderBundleEncoder({
          colorFormats: ["rgba8unorm"],
        });
        bundleEncoder.setPipeline(colorPipeline);
        bundleEncoder.setImmediates(0, new Uint32Array([7]));
        bundleEncoder.draw(3);
        pass.executeBundles([bundleEncoder.finish()]);
      } else {
        pass.setPipeline(colorPipeline);
        pass.setImmediates(0, new Uint32Array([7]));
        pass.draw(3);
      }
      pass.end();
      encoder.copyTextureToBuffer(
        { texture: target },
        { buffer: bytes, bytesPerRow: 256 },
        [1, 1],
      );
      immediateDevice.queue.submit([encoder.finish()]);
      await bytes.mapAsync(GPUMapMode.READ);
      const red = new Uint8Array(bytes.getMappedRange())[0] ?? 0;
      bytes.unmap();
      target.destroy();
      return red;
    }
    assert(await readRed(false) === 255, "render immediate");
    assert(await readRed(true) === 255, "bundle immediate");
    immediateDevice.destroy();
  }

  const vertexModule = device.createShaderModule({
    code: `
      override bias: f32 = 1.0;
      @vertex
      fn vs(@builtin(vertex_index) vertexIndex: u32) -> @builtin(position) vec4f {
        const positions = array<vec2f, 3>(
          vec2f(-1.0, -1.0),
          vec2f(3.0, -1.0),
          vec2f(-1.0, 3.0),
        );
        return vec4f(positions[vertexIndex] + vec2f(bias, 0.0), 0.0, 1.0);
      }
    `,
  });
  const fragmentModule = device.createShaderModule({
    code: `
      override amount: f32 = 0.0;
      @fragment
      fn fs() -> @location(0) vec4f {
        return vec4f(0.0, amount, 0.0, 1.0);
      }
    `,
  });
  const painted = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: vertexModule, entryPoint: "vs", constants: { bias: 0 } },
    fragment: {
      module: fragmentModule,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
      constants: { amount: 1 },
    },
  });
  const drawing = device.createCommandEncoder();
  const drawPass = drawing.beginRenderPass({
    colorAttachments: [{
      view: painted.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  drawPass.setPipeline(pipeline);
  drawPass.draw(3);
  drawPass.end();
  device.queue.submit([drawing.finish()]);
  const paintedPixel = channels(
    await readPixel(device, painted, 0, 0),
    "rgba8unorm",
  );
  assert(paintedPixel.g === 255 && paintedPixel.r === 0, "override green");
  assert(
    throwName(() => {
      device.createRenderPipeline({
        layout: "auto",
        vertex: {
          module: vertexModule,
          entryPoint: "vs",
          constants: {
            // @ts-expect-error a pipeline constant is a number.
            bias: "nope",
          },
        },
        fragment: {
          module: fragmentModule,
          entryPoint: "fs",
          targets: [{ format: "rgba8unorm" }],
        },
      });
    }) === "TypeError",
    "constant",
  );

  const computeModule = device.createShaderModule({
    code: `
      override factor: f32 = 1.0;
      @group(0) @binding(0) var<storage, read_write> values: array<f32>;
      @compute @workgroup_size(1)
      fn main() {
        values[0] = factor;
      }
    `,
  });
  const compute = device.createComputePipeline({
    layout: "auto",
    compute: {
      module: computeModule,
      entryPoint: "main",
      constants: { factor: 0.5 },
    },
  });
  const storage = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC,
  });
  const readback = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const bind = device.createBindGroup({
    layout: compute.getBindGroupLayout(0),
    entries: [{ binding: 0, resource: { buffer: storage } }],
  });
  const computeEncoder = device.createCommandEncoder();
  const computePass = computeEncoder.beginComputePass();
  computePass.setPipeline(compute);
  computePass.setBindGroup(0, bind);
  computePass.dispatchWorkgroups(1);
  computePass.end();
  computeEncoder.copyBufferToBuffer(storage, 0, readback, 0, 4);
  device.queue.submit([computeEncoder.finish()]);
  await readback.mapAsync(GPUMapMode.READ);
  const factor = new Float32Array(readback.getMappedRange())[0];
  readback.unmap();
  assert(factor === 0.5, "compute factor");

  const attachment = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const passPipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: {
      module: device.createShaderModule({ code: triangleShader }),
      entryPoint: "vs",
    },
    fragment: {
      module: device.createShaderModule({ code: triangleShader }),
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  async function drawCount(draws: number, bundles?: GPURenderBundle[]) {
    device.pushErrorScope("validation");
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: attachment.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
      maxDrawCount: 1,
    });
    pass.setPipeline(passPipeline);
    for (let index = 0; index < draws; index += 1) {
      pass.draw(3);
    }
    if (bundles) {
      pass.executeBundles(bundles);
    }
    pass.end();
    device.queue.submit([encoder.finish()]);
    return device.popErrorScope();
  }
  assert(await drawCount(1) === null, "one draw");
  assert((await drawCount(2)) instanceof GPUValidationError, "two draws");
  const bundleEncoder = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  bundleEncoder.pushDebugGroup("group");
  bundleEncoder.popDebugGroup();
  bundleEncoder.insertDebugMarker("mark");
  assert(
    throwName(() => bundleEncoder.setViewport(0, 0, 1, 1, 0, 1))
      === "NotSupportedError",
    "viewport",
  );
  assert(
    throwName(() => bundleEncoder.setScissorRect(0, 0, 1, 1))
      === "NotSupportedError",
    "scissor",
  );
  assert(
    throwName(() => bundleEncoder.setViewport(NaN, 0, 1, 1, 0, 1))
      === "TypeError",
    "viewport nan",
  );
  bundleEncoder.setPipeline(passPipeline);
  bundleEncoder.draw(3);
  const bundle = bundleEncoder.finish();
  device.pushErrorScope("validation");
  bundleEncoder.pushDebugGroup("group");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "finished",
  );
  device.pushErrorScope("validation");
  bundleEncoder.setViewport(NaN, 0, 1, 1, 0, 1);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "finished nan",
  );
  device.pushErrorScope("validation");
  bundleEncoder.setViewport(0, 0, 1, 1, 0, 1);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "finished viewport",
  );
  assert(await drawCount(0, [bundle]) === null, "one bundle");
  assert(
    (await drawCount(0, [bundle, bundle])) instanceof GPUValidationError,
    "two bundles",
  );
  device.destroy();
});

function colorModule(device: GPUDevice): GPUShaderModule {
  return device.createShaderModule({
    code: `
      @vertex
      fn vs(@location(0) color: vec4f) -> @builtin(position) vec4f {
        return vec4f(color.xy, 0.0, 1.0);
      }

      @fragment
      fn fs() -> @location(0) vec4f {
        return vec4f(1.0, 0.0, 0.0, 1.0);
      }
    `,
  });
}

function sampleAddress(
  device: GPUDevice,
  addressMode: GPUAddressMode,
): GPUTexture {
  const image = device.createTexture({
    size: [2, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING
      | GPUTextureUsage.COPY_DST
      | GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const data = new ImageData(
    new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255]),
    2,
    1,
  );
  device.queue.copyExternalImageToTexture(
    { source: data },
    { texture: image },
    [2, 1],
  );
  const module = device.createShaderModule({
    code: `
      @group(0) @binding(0) var samp: sampler;
      @group(0) @binding(1) var tex: texture_2d<f32>;

      @vertex
      fn vs(@builtin(vertex_index) vertexIndex: u32) -> @builtin(position) vec4f {
        const positions = array<vec2f, 3>(
          vec2f(-1.0, -1.0),
          vec2f(3.0, -1.0),
          vec2f(-1.0, 3.0),
        );
        return vec4f(positions[vertexIndex], 0.0, 1.0);
      }

      @fragment
      fn fs() -> @location(0) vec4f {
        return textureSample(tex, samp, vec2f(1.2, 0.5));
      }
    `,
  });
  const pipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module, entryPoint: "vs" },
    fragment: {
      module,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  const sampler = device.createSampler({
    addressModeU: addressMode,
    magFilter: "nearest",
    minFilter: "nearest",
    mipmapFilter: "nearest",
  });
  const group = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [
      { binding: 0, resource: sampler },
      { binding: 1, resource: image.createView() },
    ],
  });
  const target = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC,
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: target.createView(),
      clearValue: { r: 0, g: 0, b: 0, a: 1 },
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, group);
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
  return target;
}

function colorPass(device: GPUDevice): {
  encoder: GPUCommandEncoder;
  pass: GPURenderPassEncoder;
} {
  const color = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: color.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  return { encoder, pass };
}

Yuzuko.test("device-timeline validation follows the WebGPU spec", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();

  device.pushErrorScope("validation");
  const empty = device.createBuffer({
    size: 0,
    usage: GPUBufferUsage.COPY_SRC,
  });
  assert(empty.size === 0, `empty size ${empty.size}`);
  assert(await device.popErrorScope() === null, "empty buffer");

  device.pushErrorScope("validation");
  const oversized = device.createBuffer({
    size: device.limits.maxBufferSize + 1,
    usage: GPUBufferUsage.COPY_SRC,
  });
  assert(
    oversized.size === device.limits.maxBufferSize + 1,
    `oversized ${oversized.size}`,
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "oversized buffer",
  );

  const mapped = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_WRITE | GPUBufferUsage.COPY_SRC,
    mappedAtCreation: true,
  });
  assert(mapped.mapState === "mapped", "mapped at creation");
  new Uint8Array(mapped.getMappedRange()).set([9, 8, 7, 6]);
  mapped.unmap();
  const readback = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  device.pushErrorScope("validation");
  const copy = device.createCommandEncoder();
  copy.copyBufferToBuffer(mapped, readback, 4);
  device.queue.submit([copy.finish()]);
  assert(await device.popErrorScope() === null, "mapped copy");
  await readback.mapAsync(GPUMapMode.READ);
  const mappedBytes = new Uint8Array(readback.getMappedRange());
  assert(
    mappedBytes[0] === 9 && mappedBytes[3] === 6,
    `mapped bytes ${mappedBytes[0]},${mappedBytes[3]}`,
  );
  readback.unmap();

  assert(
    throwName(() => {
      device.createBuffer({
        size: 2,
        usage: GPUBufferUsage.MAP_WRITE,
        mappedAtCreation: true,
      });
    }) === "RangeError",
    "mapped alignment",
  );

  device.pushErrorScope("validation");
  const invalidMap = device.createBuffer({
    size: 16,
    usage: 0xffffffff,
    mappedAtCreation: true,
  });
  assert(invalidMap.mapState === "mapped", "invalid mapped");
  assert(invalidMap.getMappedRange().byteLength === 16, "invalid range");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid usage",
  );
  invalidMap.unmap();

  const words = new Uint32Array([0x11223344, 0xaabbccdd]);
  const element = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
  });
  device.queue.writeBuffer(element, 0, words, 1, 1);
  await element.mapAsync(GPUMapMode.READ);
  const written = new Uint8Array(element.getMappedRange());
  const expected = new Uint8Array(words.buffer, 4, 4);
  assert(
    written[0] === expected[0]
      && written[1] === expected[1]
      && written[2] === expected[2]
      && written[3] === expected[3],
    "typed array element",
  );
  element.unmap();
  let writeData = "";
  try {
    device.queue.writeBuffer(element, 0, new Uint8Array(4), 0, 8);
  } catch (error) {
    writeData = error instanceof Error ? error.message : "";
  }
  assert(writeData === "The write is outside the data", writeData);
  device.pushErrorScope("validation");
  device.queue.writeBuffer(element, 8, new Uint8Array(4));
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "write range",
  );

  const source = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_SRC,
  });
  const destination = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_DST,
  });
  device.pushErrorScope("validation");
  const copies = device.createCommandEncoder();
  copies.copyBufferToBuffer(source, 0, destination, 0, 0);
  copies.copyBufferToBuffer(source, destination, 0);
  copies.copyBufferToBuffer(source, 0, destination, 0);
  device.queue.submit([copies.finish()]);
  assert(await device.popErrorScope() === null, "empty copy");

  const unset = colorPass(device);
  unset.pass.setVertexBuffer(0, null);
  unset.pass.end();
  device.pushErrorScope("validation");
  unset.encoder.finish();
  assert(await device.popErrorScope() === null, "unset vertex");

  const viewport = colorPass(device);
  assert(throwName(() => viewport.pass.draw(-1)) === "TypeError", "draw range");
  assert(
    throwName(() => viewport.pass.drawIndexed(1, 1, 0, 2 ** 31))
      === "TypeError",
    "base vertex",
  );
  viewport.pass.setViewport(0, 0, -1, 1, 0, 1);
  viewport.pass.end();
  device.pushErrorScope("validation");
  viewport.encoder.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "viewport range",
  );

  const vertex = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.VERTEX,
  });
  const outOfRange = colorPass(device);
  outOfRange.pass.setVertexBuffer(0, vertex, 8, 16);
  outOfRange.pass.end();
  device.pushErrorScope("validation");
  outOfRange.encoder.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "vertex range",
  );

  const kept = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.VERTEX,
  });
  const destroyed = colorPass(device);
  destroyed.pass.setVertexBuffer(0, kept);
  destroyed.pass.end();
  const commands = destroyed.encoder.finish();
  kept.destroy();
  device.pushErrorScope("validation");
  device.queue.submit([commands]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed vertex submit",
  );

  const attachment = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const encoded = device.createCommandEncoder();
  const encodedPass = encoded.beginRenderPass({
    colorAttachments: [{
      view: attachment.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  encodedPass.end();
  const encodedCommands = encoded.finish();
  attachment.destroy();
  device.pushErrorScope("validation");
  device.queue.submit([encodedCommands]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed color attachment",
  );

  const gone = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  gone.destroy();
  const after = device.createCommandEncoder();
  const afterPass = after.beginRenderPass({
    colorAttachments: [{
      view: gone.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  afterPass.end();
  device.pushErrorScope("validation");
  after.finish();
  assert(await device.popErrorScope() === null, "finish stays valid");
  const afterCommands = device.createCommandEncoder();
  const replay = afterCommands.beginRenderPass({
    colorAttachments: [{
      view: gone.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  replay.end();
  device.pushErrorScope("validation");
  device.queue.submit([afterCommands.finish()]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed before encode",
  );

  const depthAttachment = device.createTexture({
    size: [4, 4],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const depthColor = device.createTexture({
    size: [4, 4],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const depthEncoder = device.createCommandEncoder();
  const depthPass = depthEncoder.beginRenderPass({
    colorAttachments: [{
      view: depthColor.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
    depthStencilAttachment: {
      view: depthAttachment.createView(),
      depthClearValue: 1,
      depthLoadOp: "clear",
      depthStoreOp: "store",
    },
  });
  depthPass.end();
  const depthCommands = depthEncoder.finish();
  depthAttachment.destroy();
  device.pushErrorScope("validation");
  device.queue.submit([depthCommands]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed depth attachment",
  );

  const canvas = new OffscreenCanvas(2, 2);
  const context = canvas.getContext("webgpu");
  assert(context !== null, "webgpu canvas");
  if (context) {
    context.configure({ device, format: "rgba8unorm" });
    const current = context.getCurrentTexture();
    canvas.width = 4;
    const expired = device.createCommandEncoder();
    const expiredPass = expired.beginRenderPass({
      colorAttachments: [{
        view: current.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    expiredPass.end();
    device.pushErrorScope("validation");
    device.queue.submit([expired.finish()]);
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "resized canvas texture",
    );
  }

  device.pushErrorScope("validation");
  const texture = device.createTexture({
    size: [0, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(texture.width === 0 && texture.height === 1, "zero texture");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "zero texture validation",
  );

  device.pushErrorScope("validation");
  const emptyQueries = device.createQuerySet({ type: "occlusion", count: 0 });
  assert(emptyQueries.count === 0, `query count ${emptyQueries.count}`);
  assert(await device.popErrorScope() === null, "zero query set");
  const queries = device.createQuerySet({ type: "occlusion", count: 1 });
  const resolved = device.createBuffer({
    size: 256,
    usage: GPUBufferUsage.QUERY_RESOLVE,
  });
  device.pushErrorScope("validation");
  const fitting = device.createCommandEncoder();
  fitting.resolveQuerySet(queries, 0, 0, resolved, 0);
  fitting.finish();
  assert(await device.popErrorScope() === null, "empty resolve");
  device.pushErrorScope("validation");
  const overrun = device.createCommandEncoder();
  overrun.resolveQuerySet(queries, 1, 0, resolved, 0);
  overrun.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "resolve past the end",
  );
  device.pushErrorScope("validation");
  const invalidQueries = device.createQuerySet({
    type: "occlusion",
    count: 4097,
  });
  assert(invalidQueries.count === 4097, "invalid query count");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "query count",
  );
  const invalidResolve = device.createCommandEncoder();
  invalidResolve.resolveQuerySet(invalidQueries, 0, 1, resolved, 0);
  device.pushErrorScope("validation");
  invalidResolve.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid query resolve",
  );
  const destroyedQueries = device.createQuerySet({
    type: "occlusion",
    count: 2,
  });
  destroyedQueries.destroy();
  const destroyedResolve = device.createCommandEncoder();
  destroyedResolve.resolveQuerySet(destroyedQueries, 0, 1, resolved, 0);
  device.pushErrorScope("validation");
  const destroyedCommands = destroyedResolve.finish();
  assert(await device.popErrorScope() === null, "destroyed query finish");
  device.pushErrorScope("validation");
  device.queue.submit([destroyedCommands]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed query submit",
  );

  device.pushErrorScope("validation");
  const anisotropy = device.createSampler({ maxAnisotropy: 0 });
  assert(anisotropy instanceof GPUSampler, "anisotropy sampler");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "anisotropy below 1",
  );
  device.pushErrorScope("validation");
  device.createSampler({ maxAnisotropy: 1.5 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "anisotropy rounds away from 1",
  );
  device.pushErrorScope("validation");
  device.createSampler({ lodMinClamp: -1 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "negative lod",
  );
  device.pushErrorScope("validation");
  device.createSampler({ lodMinClamp: 2, lodMaxClamp: 1 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "lod order",
  );
  device.pushErrorScope("validation");
  device.createSampler({
    maxAnisotropy: 4,
    magFilter: "nearest",
    minFilter: "nearest",
    mipmapFilter: "nearest",
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "anisotropy filter",
  );
  device.pushErrorScope("validation");
  device.createSampler({
    addressModeU: "repeat",
    magFilter: "linear",
    minFilter: "linear",
    mipmapFilter: "linear",
    maxAnisotropy: 4,
  });
  assert(await device.popErrorScope() === null, "linear anisotropy");
  assert(
    throwName(() => {
      device.createSampler({
        // @ts-expect-error the address mode is not a GPUAddressMode.
        addressModeU: "nope",
        compare: "less",
      });
    }) === "TypeError",
    "address before compare",
  );
  assert(
    throwName(() => device.createSampler({ lodMinClamp: Number.NaN }))
      === "TypeError",
    "lod nan",
  );
  assert(
    throwName(() => device.createSampler({ lodMinClamp: 1e40 }))
      === "TypeError",
    "lod range",
  );
  assert(
    throwName(() =>
      device.createSampler({ maxAnisotropy: Number.POSITIVE_INFINITY })
    )
      === "TypeError",
    "anisotropy infinite",
  );
  assert(
    throwName(() => {
      // @ts-expect-error a sampler descriptor is an object.
      device.createSampler(1);
    }) === "TypeError",
    "sampler descriptor",
  );
  assert(
    device.createSampler(
      // @ts-expect-error null is not a sampler descriptor.
      null,
    ) instanceof GPUSampler,
    "null sampler",
  );
  const repeated = channels(
    await readPixel(device, sampleAddress(device, "repeat"), 0, 0),
    "rgba8unorm",
  );
  assert(
    repeated.r === 255 && repeated.g === 0,
    `repeat ${repeated.r},${repeated.g}`,
  );
  const clamped = channels(
    await readPixel(device, sampleAddress(device, "clamp-to-edge"), 0, 0),
    "rgba8unorm",
  );
  assert(
    clamped.r === 0 && clamped.g === 255,
    `clamp ${clamped.r},${clamped.g}`,
  );

  const attributes = colorModule(device);
  device.pushErrorScope("validation");
  const formatted = device.createRenderPipeline({
    layout: "auto",
    vertex: {
      module: attributes,
      entryPoint: "vs",
      buffers: [{
        arrayStride: 4,
        attributes: [{ shaderLocation: 0, offset: 0, format: "unorm8x4" }],
      }],
    },
    fragment: {
      module: attributes,
      entryPoint: "fs",
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(formatted instanceof GPURenderPipeline, "unorm8x4 pipeline");
  assert(await device.popErrorScope() === null, "unorm8x4");
  assert(
    throwName(() => {
      device.createRenderPipeline({
        layout: "auto",
        vertex: {
          module: attributes,
          entryPoint: "vs",
          buffers: [{
            arrayStride: 4,
            attributes: [{
              shaderLocation: 0,
              offset: 0,
              format: "snorm10-10-10-2",
            }],
          }],
        },
      });
    }) === "NotSupportedError",
    "snorm10-10-10-2",
  );
  assert(
    throwName(() => {
      device.createRenderPipeline({
        layout: "auto",
        vertex: {
          module: attributes,
          entryPoint: "vs",
          buffers: [{
            arrayStride: 4,
            attributes: [{
              shaderLocation: 0,
              offset: 0,
              // @ts-expect-error the vertex format is not a GPUVertexFormat.
              format: "nope",
            }],
          }],
        },
      });
    }) === "TypeError",
    "vertex format",
  );

  device.pushErrorScope("validation");
  const viewTexture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
    viewFormats: ["rgba8unorm-srgb"],
  });
  assert(await device.popErrorScope() === null, "view formats");
  device.pushErrorScope("validation");
  const srgb = viewTexture.createView({ format: "rgba8unorm-srgb" });
  assert(srgb instanceof GPUTextureView, "srgb view");
  assert(await device.popErrorScope() === null, "listed view format");
  device.pushErrorScope("validation");
  viewTexture.createView({ format: "rgba8unorm" });
  assert(await device.popErrorScope() === null, "same view format");
  device.pushErrorScope("validation");
  const plain = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  plain.createView({ format: "rgba8unorm-srgb" });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "unlisted view format",
  );
  device.pushErrorScope("validation");
  device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
    viewFormats: ["r8unorm"],
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "incompatible view format",
  );
  device.pushErrorScope("validation");
  const depth = device.createTexture({
    size: [1, 1],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  depth.createView({ aspect: "depth-only" });
  assert(await device.popErrorScope() === null, "depth view");
  device.pushErrorScope("validation");
  plain.createView({ aspect: "depth-only" });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "color aspect",
  );
  device.pushErrorScope("validation");
  plain.createView({ dimension: "1d" });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "1d view",
  );
  device.pushErrorScope("validation");
  plain.createView({ baseMipLevel: 1 });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "mip level",
  );
  device.pushErrorScope("validation");
  plain.createView({
    dimension: "2d",
    aspect: "all",
    baseMipLevel: 0,
    mipLevelCount: 1,
    baseArrayLayer: 0,
    arrayLayerCount: 1,
  });
  assert(await device.popErrorScope() === null, "explicit view");
  assert(
    throwName(() => {
      plain.createView({
        // @ts-expect-error the aspect is not a GPUTextureAspect.
        aspect: "nope",
      });
    }) === "TypeError",
    "aspect",
  );
  assert(
    throwName(() => {
      // @ts-expect-error a view descriptor is an object.
      plain.createView(1);
    }) === "TypeError",
    "view descriptor",
  );
  plain.destroy();
  assert(
    throwName(() => {
      plain.createView({
        // @ts-expect-error the aspect is not a GPUTextureAspect.
        aspect: "nope",
      });
    }) === "TypeError",
    "destroyed aspect",
  );
  assert(plain.createView() instanceof GPUTextureView, "destroyed view");
  assert(
    throwName(() => plain.createView({ baseMipLevel: -1 })) === "TypeError",
    "mip range",
  );

  const positioned = device.createShaderModule({ code: triangleShader });
  device.pushErrorScope("validation");
  const biased = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: positioned, entryPoint: "vs" },
    depthStencil: {
      format: "depth24plus",
      depthWriteEnabled: true,
      depthCompare: "less",
      depthBias: 3,
      depthBiasSlopeScale: 0.5,
      depthBiasClamp: 1,
    },
  });
  assert(biased instanceof GPURenderPipeline, "depth bias pipeline");
  assert(await device.popErrorScope() === null, "depth bias");
  device.pushErrorScope("validation");
  const vertexOnly = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: positioned, entryPoint: "vs" },
  });
  assert(vertexOnly instanceof GPURenderPipeline, "vertex-only pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "vertex-only target",
  );
  assert(
    throwName(() => {
      device.createRenderPipeline({
        layout: "auto",
        vertex: { module: positioned, entryPoint: "vs" },
        depthStencil: {
          format: "depth24plus",
          depthWriteEnabled: true,
          depthCompare: "less",
          depthBias: 2 ** 31,
        },
      });
    }) === "TypeError",
    "depth bias range",
  );
  assert(
    throwName(() => {
      device.createRenderPipeline({
        layout: "auto",
        vertex: { module: positioned, entryPoint: "vs" },
        depthStencil: {
          format: "depth24plus",
          depthWriteEnabled: true,
          depthCompare: "less",
          depthBiasSlopeScale: 1e40,
        },
      });
    }) === "TypeError",
    "depth bias slope",
  );

  const maskModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f { return vec4f(0); }
    `,
  });
  device.pushErrorScope("validation");
  const masked = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: maskModule },
    fragment: {
      module: maskModule,
      targets: [{ format: "rgba8unorm", writeMask: 0x10 }],
    },
  });
  assert(masked instanceof GPURenderPipeline, "write mask pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "write mask",
  );
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: maskModule },
    fragment: {
      module: maskModule,
      targets: [{ format: "rgba8unorm", writeMask: 0x80000001 }],
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "write mask high bit",
  );
  const asyncMask = await device
    .createRenderPipelineAsync({
      layout: "auto",
      vertex: { module: maskModule },
      fragment: {
        module: maskModule,
        targets: [{ format: "rgba8unorm", writeMask: 0x10 }],
      },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncMask, "async write mask");
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: maskModule },
    fragment: {
      module: maskModule,
      targets: [{ format: "rgba8unorm", writeMask: 0xf }],
    },
  });
  assert(await device.popErrorScope() === null, "write mask all");

  device.pushErrorScope("validation");
  const countedPipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: maskModule },
    fragment: {
      module: maskModule,
      targets: [{ format: "rgba8unorm" }],
    },
    multisample: { count: 2 },
  });
  assert(
    countedPipeline instanceof GPURenderPipeline,
    "pipeline sample count",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "pipeline sample count error",
  );
  const asyncCount = await device
    .createRenderPipelineAsync({
      layout: "auto",
      vertex: { module: maskModule },
      fragment: {
        module: maskModule,
        targets: [{ format: "rgba8unorm" }],
      },
      multisample: { count: 2 },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncCount, "async pipeline sample count");
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: maskModule },
    fragment: {
      module: maskModule,
      targets: [{ format: "rgba8unorm" }],
    },
    multisample: { count: 4 },
  });
  assert(await device.popErrorScope() === null, "pipeline sample count 4");
  assert(
    throwName(() => {
      device.createRenderBundleEncoder({
        colorFormats: ["rgba8unorm"],
        sampleCount: 2,
      });
    }) === "TypeError",
    "bundle sample count",
  );

  const narrowModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) f32 { return 0; }
    `,
  });
  device.pushErrorScope("validation");
  const narrow = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: narrowModule },
    fragment: {
      module: narrowModule,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(narrow instanceof GPURenderPipeline, "narrow output pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "narrow output",
  );
  const asyncNarrow = await device
    .createRenderPipelineAsync({
      layout: "auto",
      vertex: { module: narrowModule },
      fragment: {
        module: narrowModule,
        targets: [{ format: "rgba8unorm" }],
      },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncNarrow, "async narrow output");
  const wideModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f { return vec4f(0); }
    `,
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: wideModule },
    fragment: {
      module: wideModule,
      targets: [{ format: "r8unorm" }],
    },
  });
  assert(await device.popErrorScope() === null, "wide output");
  const shortBlend = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec2f { return vec2f(0); }
    `,
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: shortBlend },
    fragment: {
      module: shortBlend,
      targets: [{
        format: "r8unorm",
        blend: {
          color: { srcFactor: "one-minus-src-alpha", dstFactor: "one" },
          alpha: { srcFactor: "one", dstFactor: "zero" },
        },
      }],
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "src-alpha blend",
  );
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: wideModule },
    fragment: {
      module: wideModule,
      targets: [{
        format: "r8unorm",
        blend: {
          color: { srcFactor: "src-alpha", dstFactor: "one" },
          alpha: { srcFactor: "one", dstFactor: "zero" },
        },
      }],
    },
  });
  assert(await device.popErrorScope() === null, "vec4 src-alpha");
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: shortBlend },
    fragment: {
      module: shortBlend,
      targets: [{
        format: "r8unorm",
        blend: {
          color: { srcFactor: "one", dstFactor: "zero" },
          alpha: { srcFactor: "src-alpha", dstFactor: "one" },
        },
      }],
    },
  });
  assert(await device.popErrorScope() === null, "alpha factor");
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: shortBlend },
    fragment: {
      module: shortBlend,
      targets: [{ format: "rg8unorm" }],
    },
  });
  assert(await device.popErrorScope() === null, "matching width");
  const uintModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4u { return vec4u(0); }
    `,
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: uintModule },
    fragment: {
      module: uintModule,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "output sample type",
  );
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: uintModule },
    fragment: {
      module: uintModule,
      targets: [{ format: "rgba8uint" }],
    },
  });
  assert(await device.popErrorScope() === null, "uint output");
  const silentModule = device.createShaderModule({
    code: `
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() {}
    `,
  });
  device.pushErrorScope("validation");
  const unwritten = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: silentModule },
    fragment: {
      module: silentModule,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(unwritten instanceof GPURenderPipeline, "unwritten pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "unwritten target",
  );
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: silentModule },
    fragment: {
      module: silentModule,
      targets: [{ format: "rgba8unorm", writeMask: 0 }],
    },
  });
  assert(await device.popErrorScope() === null, "unwritten mask");

  const depthFiltering = device.createShaderModule({
    code: `
      @group(0) @binding(0) var t: texture_depth_2d;
      @group(0) @binding(1) var s: sampler;
      fn read() { return textureGather(t, s, vec2f(0)); }
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f {
        _ = read();
        return vec4f(0);
      }
    `,
  });
  const depthLayout = device.createPipelineLayout({
    bindGroupLayouts: [
      device.createBindGroupLayout({
        entries: [
          {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            texture: { sampleType: "depth" },
          },
          {
            binding: 1,
            visibility: GPUShaderStage.FRAGMENT,
            sampler: { type: "filtering" },
          },
        ],
      }),
    ],
  });
  device.pushErrorScope("validation");
  const depthPipeline = device.createRenderPipeline({
    layout: depthLayout,
    vertex: { module: depthFiltering },
    fragment: {
      module: depthFiltering,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(
    depthPipeline instanceof GPURenderPipeline,
    "depth filtering pipeline",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "depth filtering",
  );
  const asyncDepth = await device
    .createRenderPipelineAsync({
      layout: depthLayout,
      vertex: { module: depthFiltering },
      fragment: {
        module: depthFiltering,
        targets: [{ format: "rgba8unorm" }],
      },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncDepth, "async depth filtering");
  const floatFiltering = device.createShaderModule({
    code: `
      @group(0) @binding(0) var t: texture_2d<f32>;
      @group(0) @binding(1) var s: sampler;
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f {
        return textureGather(0, t, s, vec2f(0));
      }
    `,
  });
  const floatLayout = device.createPipelineLayout({
    bindGroupLayouts: [
      device.createBindGroupLayout({
        entries: [
          {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            texture: { sampleType: "float" },
          },
          {
            binding: 1,
            visibility: GPUShaderStage.FRAGMENT,
            sampler: { type: "filtering" },
          },
        ],
      }),
    ],
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: floatLayout,
    vertex: { module: floatFiltering },
    fragment: {
      module: floatFiltering,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(await device.popErrorScope() === null, "float filtering");
  const depthSample = device.createShaderModule({
    code: `
      @group(0) @binding(0) var t: texture_depth_2d;
      @group(0) @binding(1) var s: sampler;
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f {
        _ = textureSample(t, s, vec2f(0));
        return vec4f(0);
      }
    `,
  });
  const depthSampleLayout = device.createPipelineLayout({
    bindGroupLayouts: [
      device.createBindGroupLayout({
        entries: [
          {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            texture: { sampleType: "depth" },
          },
          {
            binding: 1,
            visibility: GPUShaderStage.FRAGMENT,
            sampler: { type: "filtering" },
          },
        ],
      }),
    ],
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: depthSampleLayout,
    vertex: { module: depthSample },
    fragment: {
      module: depthSample,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "depth sample filtering",
  );
  const depthNearest = device.createShaderModule({
    code: `
      @group(0) @binding(0) var t: texture_depth_2d;
      @group(0) @binding(1) var s: sampler;
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f {
        _ = textureSample(t, s, vec2f(0));
        return vec4f(0);
      }
    `,
  });
  const nearestLayout = device.createPipelineLayout({
    bindGroupLayouts: [
      device.createBindGroupLayout({
        entries: [
          {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            texture: { sampleType: "depth" },
          },
          {
            binding: 1,
            visibility: GPUShaderStage.FRAGMENT,
            sampler: { type: "non-filtering" },
          },
        ],
      }),
    ],
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: nearestLayout,
    vertex: { module: depthNearest },
    fragment: {
      module: depthNearest,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(await device.popErrorScope() === null, "depth non-filtering");
  const depthCompare = device.createShaderModule({
    code: `
      @group(0) @binding(0) var t: texture_depth_2d;
      @group(0) @binding(1) var s: sampler_comparison;
      @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0, 0, 0, 1); }
      @fragment fn fs() -> @location(0) vec4f {
        _ = textureSampleCompare(t, s, vec2f(0), 0);
        return vec4f(0);
      }
    `,
  });
  const compareLayout = device.createPipelineLayout({
    bindGroupLayouts: [
      device.createBindGroupLayout({
        entries: [
          {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            texture: { sampleType: "depth" },
          },
          {
            binding: 1,
            visibility: GPUShaderStage.FRAGMENT,
            sampler: { type: "comparison" },
          },
        ],
      }),
    ],
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: compareLayout,
    vertex: { module: depthCompare },
    fragment: {
      module: depthCompare,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(await device.popErrorScope() === null, "depth comparison");
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: depthFiltering },
    fragment: {
      module: depthFiltering,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "auto depth gather",
  );
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: depthNearest },
    fragment: {
      module: depthNearest,
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(await device.popErrorScope() === null, "auto depth sample");
  const depthCompute = device.createShaderModule({
    code: `
      @group(0) @binding(0) var t: texture_depth_2d;
      @group(1) @binding(1) var s: sampler;
      fn read() { _ = textureGather(t, s, vec2f(0)); }
      @compute @workgroup_size(1) fn cs() { read(); }
    `,
  });
  const computeLayout = device.createPipelineLayout({
    bindGroupLayouts: [
      device.createBindGroupLayout({
        entries: [
          {
            binding: 0,
            visibility: GPUShaderStage.COMPUTE,
            texture: { sampleType: "depth" },
          },
        ],
      }),
      device.createBindGroupLayout({
        entries: [
          {
            binding: 1,
            visibility: GPUShaderStage.COMPUTE,
            sampler: { type: "filtering" },
          },
        ],
      }),
    ],
  });
  device.pushErrorScope("validation");
  const computePipeline = device.createComputePipeline({
    layout: computeLayout,
    compute: { module: depthCompute },
  });
  assert(
    computePipeline instanceof GPUComputePipeline,
    "depth compute pipeline",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "depth compute filtering",
  );
  const asyncCompute = await device
    .createComputePipelineAsync({
      layout: computeLayout,
      compute: { module: depthCompute },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncCompute, "async depth compute");

  const stageOut = device.createShaderModule({
    code: `
      struct V {
        @location(0) @interpolate(flat, either) v: vec2f,
        @builtin(position) pos: vec4f,
      }
      @vertex fn vs() -> V {
        var out: V;
        out.pos = vec4f(0, 0, 0, 1);
        return out;
      }
    `,
  });
  const stageIn = device.createShaderModule({
    code: `
      struct F {
        @location(0) @interpolate(flat, either) v: f32,
      }
      @fragment fn fs(input: F) -> @location(0) vec4f {
        return vec4f(input.v);
      }
    `,
  });
  device.pushErrorScope("validation");
  const stagePipeline = device.createRenderPipeline({
    layout: "auto",
    vertex: { module: stageOut },
    fragment: { module: stageIn, targets: [{ format: "rgba8unorm" }] },
  });
  assert(stagePipeline instanceof GPURenderPipeline, "inter-stage pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "inter-stage vec2 to f32",
  );
  const asyncStage = await device
    .createRenderPipelineAsync({
      layout: "auto",
      vertex: { module: stageOut },
      fragment: { module: stageIn, targets: [{ format: "rgba8unorm" }] },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncStage, "async inter-stage");
  const stageVec3 = device.createShaderModule({
    code: `
      struct V {
        @location(0) @interpolate(flat, either) v: vec3f,
        @builtin(position) pos: vec4f,
      }
      @vertex fn vs() -> V {
        var out: V;
        out.pos = vec4f(0, 0, 0, 1);
        return out;
      }
    `,
  });
  const stageVec2 = device.createShaderModule({
    code: `
      struct F {
        @location(0) @interpolate(flat, either) v: vec2f,
      }
      @fragment fn fs(input: F) -> @location(0) vec4f {
        return vec4f(input.v, 0, 1);
      }
    `,
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: stageVec3 },
    fragment: { module: stageVec2, targets: [{ format: "rgba8unorm" }] },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "inter-stage vec3 to vec2",
  );
  const stageMatch = device.createShaderModule({
    code: `
      struct V {
        @location(0) @interpolate(flat, either) v: vec2f,
        @builtin(position) pos: vec4f,
      }
      @vertex fn vs() -> V {
        var out: V;
        out.pos = vec4f(0, 0, 0, 1);
        return out;
      }
    `,
  });
  const stageMatchIn = device.createShaderModule({
    code: `
      struct F {
        @location(0) @interpolate(flat, either) v: vec2f,
      }
      @fragment fn fs(input: F) -> @location(0) vec4f {
        return vec4f(input.v, 0, 1);
      }
    `,
  });
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: stageMatch },
    fragment: { module: stageMatchIn, targets: [{ format: "rgba8unorm" }] },
  });
  assert(await device.popErrorScope() === null, "inter-stage match");

  const storageLimit = device.limits.maxComputeWorkgroupStorageSize;
  const overUnits = Math.floor(storageLimit / 16) + 1;
  const overStorageCode = `
    var<workgroup> data: array<vec4<f32>, ${overUnits}>;
    @compute @workgroup_size(1) fn main() {
      data[0] = data[${overUnits - 1}];
    }
  `;
  device.pushErrorScope("validation");
  const overStorage = device.createComputePipeline({
    layout: "auto",
    compute: { module: device.createShaderModule({ code: overStorageCode }) },
  });
  assert(overStorage instanceof GPUComputePipeline, "workgroup pipeline");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "workgroup over limit",
  );
  const asyncStorage = await device
    .createComputePipelineAsync({
      layout: "auto",
      compute: {
        module: device.createShaderModule({ code: overStorageCode }),
      },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncStorage, "async workgroup storage");
  const atUnits = Math.floor(storageLimit / 16);
  device.pushErrorScope("validation");
  device.createComputePipeline({
    layout: "auto",
    compute: {
      module: device.createShaderModule({
        code: `
          var<workgroup> data: array<vec4<f32>, ${atUnits}>;
          @compute @workgroup_size(1) fn main() {
            data[0] = data[${atUnits - 1}];
          }
        `,
      }),
    },
  });
  assert(await device.popErrorScope() === null, "workgroup at limit");
  device.pushErrorScope("validation");
  device.createComputePipeline({
    layout: "auto",
    compute: {
      module: device.createShaderModule({
        code: `
          var<workgroup> unused: array<vec4<f32>, ${overUnits}>;
          var<workgroup> used: vec4<f32>;
          @compute @workgroup_size(1) fn main() {
            used = vec4f(used.x, 0, 0, 1);
          }
        `,
      }),
    },
  });
  assert(await device.popErrorScope() === null, "unused workgroup storage");
  device.pushErrorScope("validation");
  device.createComputePipeline({
    layout: "auto",
    compute: {
      module: device.createShaderModule({
        code: `
          override count: u32;
          var<workgroup> data: array<vec4<f32>, count>;
          @compute @workgroup_size(1) fn main() {
            data[0] = data[0];
          }
        `,
      }),
      constants: { count: overUnits },
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "override workgroup storage",
  );
  const textureLimit = device.limits.maxSampledTexturesPerShaderStage;
  const textureShader = (count: number) => {
    let code = "";
    for (let index = 0; index < count; index += 1) {
      code += `@group(0) @binding(${index}) var t${index}: texture_2d<f32>;\n`;
    }
    code += "@compute @workgroup_size(1) fn main() {\n";
    for (let index = 0; index < count; index += 1) {
      code += `  _ = textureLoad(t${index}, vec2u(0), 0);\n`;
    }
    code += "}\n";
    return code;
  };
  device.pushErrorScope("validation");
  const overTextures = device.createComputePipeline({
    layout: "auto",
    compute: {
      module: device.createShaderModule({
        code: textureShader(textureLimit + 1),
      }),
    },
  });
  assert(
    overTextures instanceof GPUComputePipeline,
    "sampled texture pipeline",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "sampled textures over limit",
  );
  const textureEntries = Array.from(
    { length: textureLimit + 1 },
    (_, index) => ({
      binding: index,
      visibility: GPUShaderStage.COMPUTE,
      texture: {},
    }),
  );
  device.pushErrorScope("validation");
  const overTextureLayout = device.createBindGroupLayout({
    entries: textureEntries,
  });
  assert(
    overTextureLayout instanceof GPUBindGroupLayout,
    "sampled texture layout",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "sampled texture layout over limit",
  );
  const groupLimit = device.limits.maxBindGroups;
  device.pushErrorScope("validation");
  const highGroupModule = device.createShaderModule({
    code: `
      @group(${groupLimit}) @binding(0) var<uniform> value: f32;
      @compute @workgroup_size(1) fn main() {
        _ = value;
      }
    `,
  });
  assert(
    highGroupModule instanceof GPUShaderModule,
    "high bind group module",
  );
  assert(
    await device.popErrorScope() === null,
    "shader module allows a high bind group",
  );
  device.pushErrorScope("validation");
  const highGroupPipeline = device.createComputePipeline({
    layout: "auto",
    compute: { module: highGroupModule },
  });
  assert(
    highGroupPipeline instanceof GPUComputePipeline,
    "high bind group pipeline",
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bind group index over limit",
  );

  const byteAdapter = await anotherAdapter();
  const byteCeiling = byteAdapter.limits.maxColorAttachmentBytesPerSample;
  assert(
    device.limits.maxColorAttachmentBytesPerSample
      === Math.min(32, byteCeiling),
    `default color bytes ${device.limits.maxColorAttachmentBytesPerSample}`,
  );
  const rgba8Cost = 8;
  const attachmentCode = (count: number) => {
    const fields = Array.from(
      { length: count },
      (_, index) => `@location(${index}) o${index}: vec4f`,
    ).join(", ");
    const values = Array.from({ length: count }, () => "vec4f(0)").join(", ");
    return `
      struct Out { ${fields} }
      @vertex fn vs() -> @builtin(position) vec4f {
        return vec4f(0, 0, 0, 1);
      }
      @fragment fn fs() -> Out {
        return Out(${values});
      }
    `;
  };
  const finishColors = async (gpu: GPUDevice, count: number) => {
    const encoder = gpu.createCommandEncoder();
    const colorAttachments = Array.from({ length: count }, () => ({
      view: gpu.createTexture({
        size: [1, 1],
        format: "rgba8unorm" as const,
        usage: GPUTextureUsage.RENDER_ATTACHMENT,
      }).createView(),
      loadOp: "clear" as const,
      storeOp: "store" as const,
    }));
    encoder.beginRenderPass({ colorAttachments }).end();
    gpu.pushErrorScope("validation");
    encoder.finish();
    return gpu.popErrorScope();
  };
  const pipelineColors = async (gpu: GPUDevice, count: number) => {
    const module = gpu.createShaderModule({ code: attachmentCode(count) });
    gpu.pushErrorScope("validation");
    const pipeline = gpu.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: Array.from({ length: count }, () => ({
          format: "rgba8unorm" as const,
        })),
      },
    });
    assert(pipeline instanceof GPURenderPipeline, "color byte pipeline");
    return gpu.popErrorScope();
  };
  const overCount = 5;
  if (
    overCount <= device.limits.maxColorAttachments
    && rgba8Cost * overCount > device.limits.maxColorAttachmentBytesPerSample
  ) {
    assert(
      (await finishColors(device, overCount)) instanceof GPUValidationError,
      "default pass color bytes",
    );
    assert(
      (await pipelineColors(device, overCount)) instanceof GPUValidationError,
      "default pipeline color bytes",
    );
  }
  if (byteCeiling > device.limits.maxColorAttachmentBytesPerSample) {
    const raised = await byteAdapter.requestDevice({
      requiredLimits: { maxColorAttachmentBytesPerSample: byteCeiling },
    });
    assert(
      raised.limits.maxColorAttachmentBytesPerSample === byteCeiling,
      `raised color bytes ${raised.limits.maxColorAttachmentBytesPerSample}`,
    );
    const fit = Math.min(
      raised.limits.maxColorAttachments,
      Math.floor(byteCeiling / rgba8Cost),
    );
    assert(fit >= overCount, `fitting attachments ${fit}`);
    assert(await finishColors(raised, fit) === null, "raised pass color bytes");
    assert(
      await pipelineColors(raised, fit) === null,
      "raised pipeline color bytes",
    );
    raised.destroy();
  }

  device.destroy();
});

Yuzuko.test("queue texture writes, clears, and compilation info", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const texture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
  });
  device.queue.writeTexture(
    { texture },
    new Uint8Array([9, 8, 7, 6]),
    {},
    [1, 1],
  );
  const read = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const copy = device.createCommandEncoder();
  copy.copyTextureToBuffer({ texture }, { buffer: read }, [1, 1]);
  device.queue.submit([copy.finish()]);
  await read.mapAsync(GPUMapMode.READ);
  const written = new Uint8Array(read.getMappedRange());
  assert(
    written[0] === 9 && written[1] === 8 && written[2] === 7
      && written[3] === 6,
    `writeTexture ${written}`,
  );
  read.unmap();

  const grid = device.createTexture({
    size: [2, 2],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
  });
  const row = 256;
  const gridBytes = new Uint8Array(row * 2);
  gridBytes.set([1, 0, 0, 255, 2, 0, 0, 255], 0);
  gridBytes.set([3, 0, 0, 255, 4, 0, 0, 255], row);
  device.queue.writeTexture(
    { texture: grid },
    gridBytes,
    { bytesPerRow: row },
    [2, 2],
  );
  const originRead = device.createBuffer({
    size: row,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const originCopy = device.createCommandEncoder();
  originCopy.copyTextureToBuffer(
    { texture: grid, origin: { x: 1, y: 1 } },
    { buffer: originRead, bytesPerRow: row },
    [1, 1],
  );
  device.queue.submit([originCopy.finish()]);
  await originRead.mapAsync(GPUMapMode.READ);
  const originBytes = new Uint8Array(originRead.getMappedRange());
  assert(
    originBytes[0] === 4 && originBytes[1] === 0 && originBytes[2] === 0
      && originBytes[3] === 255,
    `copy origin ${originBytes[0]},${originBytes[1]},${originBytes[2]},${
      originBytes[3]
    }`,
  );
  originRead.unmap();
  grid.destroy();

  const unbound = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  device.pushErrorScope("validation");
  device.queue.writeTexture(
    { texture: unbound },
    new Uint8Array(4),
    {},
    [1, 1],
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "writeTexture usage",
  );
  assert(
    throwName(() => {
      device.queue.writeTexture({ texture }, 1 as never, {}, [1, 1]);
    }) === "TypeError",
    "writeTexture data",
  );
  texture.destroy();
  device.pushErrorScope("validation");
  device.queue.writeTexture(
    { texture },
    new Uint8Array(4),
    {},
    [1, 1],
  );
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed writeTexture",
  );

  device.pushErrorScope("validation");
  const invalidTexture = device.createTexture({
    size: [0, 0, 0],
    format: "rgba8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "zero size texture",
  );
  const copyBuffer = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
  });
  const invalidCopy = device.createCommandEncoder();
  invalidCopy.copyBufferToTexture(
    { buffer: copyBuffer, bytesPerRow: 0 },
    { texture: invalidTexture },
    [0, 0, 0],
  );
  device.pushErrorScope("validation");
  invalidCopy.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid texture copy",
  );
  const doomed = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_SRC | GPUTextureUsage.COPY_DST,
  });
  doomed.destroy();
  const destroyedCopy = device.createCommandEncoder();
  destroyedCopy.copyTextureToBuffer(
    { texture: doomed },
    { buffer: copyBuffer, bytesPerRow: 0 },
    [0, 0, 0],
  );
  device.pushErrorScope("validation");
  const destroyedCommands = destroyedCopy.finish();
  assert(await device.popErrorScope() === null, "destroyed texture finish");
  device.pushErrorScope("validation");
  device.queue.submit([destroyedCommands]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed texture submit",
  );
  device.pushErrorScope("validation");
  const invalidBuffer = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_SRC,
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid copy buffer",
  );
  const validTexture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.COPY_SRC | GPUTextureUsage.COPY_DST,
  });
  const invalidBufferCopy = device.createCommandEncoder();
  invalidBufferCopy.copyTextureToBuffer(
    { texture: validTexture },
    { buffer: invalidBuffer, bytesPerRow: 0 },
    [0, 0, 0],
  );
  device.pushErrorScope("validation");
  invalidBufferCopy.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "invalid buffer copy",
  );
  const doomedBuffer = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
  });
  doomedBuffer.destroy();
  const destroyedBufferCopy = device.createCommandEncoder();
  destroyedBufferCopy.copyBufferToTexture(
    { buffer: doomedBuffer, bytesPerRow: 0 },
    { texture: validTexture },
    [0, 0, 0],
  );
  device.pushErrorScope("validation");
  const destroyedBufferCommands = destroyedBufferCopy.finish();
  assert(await device.popErrorScope() === null, "destroyed buffer finish");
  device.pushErrorScope("validation");
  device.queue.submit([destroyedBufferCommands]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "destroyed buffer submit",
  );

  const buffer = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST,
  });
  device.queue.writeBuffer(buffer, 0, new Uint8Array(16).fill(7));
  const clear = device.createCommandEncoder();
  clear.clearBuffer(buffer, 4, 8);
  device.queue.submit([clear.finish()]);
  const cleared = await readBytes(device, buffer, 16);
  assert(
    cleared[3] === 7 && cleared[4] === 0 && cleared[11] === 0
      && cleared[12] === 7,
    `clear ${cleared}`,
  );

  const sourceOnly = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.COPY_SRC,
  });
  device.pushErrorScope("validation");
  const rejected = device.createCommandEncoder();
  rejected.clearBuffer(sourceOnly);
  device.queue.submit([rejected.finish()]);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "clearBuffer usage",
  );

  const compare = device.createSampler({ compare: "less" });
  assert(compare instanceof GPUSampler, "compare sampler");
  assert(
    device.createSampler({
      // @ts-expect-error null leaves the sampler without a compare function.
      compare: null,
    }) instanceof GPUSampler,
    "null compare",
  );
  assert(
    throwName(() => {
      device.createSampler({
        // @ts-expect-error sideways is not a compare function.
        compare: "sideways",
      });
    }) === "TypeError",
    "compare name",
  );
  device.pushErrorScope("validation");
  const anisotropic = device.createSampler({
    compare: "less",
    maxAnisotropy: 4,
    magFilter: "linear",
    minFilter: "linear",
    mipmapFilter: "linear",
  });
  assert(anisotropic instanceof GPUSampler, "anisotropic compare");
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "compare anisotropy",
  );

  const module = device.createShaderModule({
    code: "@fragment fn main() -> @location(0) vec4f { return vec4f(1); }",
  });
  const info = await module.getCompilationInfo();
  assert(info instanceof GPUCompilationInfo, "compilation info");
  assert(Array.isArray(info.messages), "messages");
  assert(Object.isFrozen(info.messages), "frozen messages");
  device.pushErrorScope("validation");
  const broken = device.createShaderModule({ code: "?" });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "broken shader",
  );
  const installedInfo = GPUCompilationInfo;
  const installedMessage = GPUCompilationMessage;
  globalThis.GPUCompilationInfo = function ReplacedInfo() {
    throw new TypeError("replaced");
  } as unknown as typeof GPUCompilationInfo;
  globalThis.GPUCompilationMessage = function ReplacedMessage() {
    throw new TypeError("replaced");
  } as unknown as typeof GPUCompilationMessage;
  try {
    const brokenInfo = await broken.getCompilationInfo();
    assert(brokenInfo instanceof installedInfo, "installed compilation info");
    assert(
      !(brokenInfo instanceof GPUCompilationInfo),
      "replaced compilation info",
    );
    assert(Object.isFrozen(brokenInfo.messages), "frozen after replacement");
    const message = brokenInfo.messages[0];
    if (!(message instanceof installedMessage)) {
      throw new Error("installed compilation message");
    }
    assert(
      !(message instanceof GPUCompilationMessage),
      "replaced compilation message",
    );
    assert(message.type === "error", "broken message type");
  } finally {
    globalThis.GPUCompilationInfo = installedInfo;
    globalThis.GPUCompilationMessage = installedMessage;
  }

  const target = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [{
      view: target.createView(),
      loadOp: "clear",
      storeOp: "store",
    }],
  });
  pass.setBlendConstant([0.1, 0.2, 0.3, 1]);
  pass.setBlendConstant({ r: 1, g: 0, b: 0, a: 1 });
  assert(
    throwName(() => {
      pass.setBlendConstant([0.1, 0.2, 0.3]);
    }) === "TypeError",
    "three channel blend",
  );
  assert(
    throwName(() => {
      pass.setBlendConstant(
        // @ts-expect-error a is required.
        { r: 0, g: 1, b: 0 },
      );
    }) === "TypeError",
    "blend without a",
  );
  pass.setBlendConstant(
    // @ts-expect-error a typed array is a GPUColor sequence.
    new Float32Array([0, 0, 0, 1]),
  );
  pass.setStencilReference(3);
  assert(
    throwName(() => {
      pass.setBlendConstant([Number.NaN, 0, 0, 1]);
    }) === "TypeError",
    "non-finite blend",
  );
  assert(
    throwName(() => {
      pass.setBlendConstant([0, 1]);
    }) === "TypeError",
    "short blend",
  );
  assert(
    throwName(() => {
      pass.setBlendConstant(
        // @ts-expect-error r is required.
        { g: 0, b: 0 },
      );
    }) === "TypeError",
    "blend dictionary",
  );
  pass.end();
  device.pushErrorScope("validation");
  pass.setStencilReference(1);
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "ended stencil",
  );
  device.queue.submit([encoder.finish()]);
  device.destroy();
});

Yuzuko.test("a draw range past 2^32 is a validation error", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const texture = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const draws: [
    string,
    (pass: GPURenderPassEncoder | GPURenderBundleEncoder) => void,
  ][] = [
    ["vertex", (pass) => pass.draw(2, 1, 0xffffffff)],
    ["instance", (pass) => pass.draw(1, 2, 0, 0xffffffff)],
    ["index", (pass) => pass.drawIndexed(2, 1, 0xffffffff)],
    ["indexed instance", (pass) => pass.drawIndexed(1, 2, 0, 0, 0xffffffff)],
  ];
  for (const [label, draw] of draws) {
    device.pushErrorScope("validation");
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: texture.createView(),
        loadOp: "clear",
        storeOp: "store",
      }],
    });
    draw(pass);
    pass.end();
    encoder.finish();
    assert(
      await device.popErrorScope() instanceof GPUValidationError,
      `pass ${label}`,
    );

    device.pushErrorScope("validation");
    const bundle = device.createRenderBundleEncoder({
      colorFormats: ["rgba8unorm"],
    });
    draw(bundle);
    bundle.finish();
    assert(
      await device.popErrorScope() instanceof GPUValidationError,
      `bundle ${label}`,
    );
  }
  device.destroy();
});

Yuzuko.test(
  "a missing depth or stencil aspect ignores that aspect's read-only flag",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const device = await adapter.requestDevice();
    const depth = device.createTexture({
      size: [1, 1],
      format: "depth24plus",
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const depthEncoder = device.createCommandEncoder();
    const depthPass = depthEncoder.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: depth.createView(),
        depthClearValue: 1,
        depthLoadOp: "clear",
        depthStoreOp: "store",
        stencilReadOnly: true,
      },
    });
    depthPass.end();
    device.pushErrorScope("validation");
    depthEncoder.finish();
    assert(
      await device.popErrorScope() === null,
      "depth-only stencilReadOnly",
    );
    device.pushErrorScope("validation");
    const depthBad = device.createCommandEncoder();
    const depthBadPass = depthBad.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: depth.createView(),
        depthClearValue: 1,
        depthLoadOp: "clear",
        depthStoreOp: "store",
        stencilLoadOp: "load",
        stencilStoreOp: "store",
      },
    });
    depthBadPass.end();
    depthBad.finish();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "depth-only stencilLoadOp",
    );

    const stencil = device.createTexture({
      size: [1, 1],
      format: "stencil8",
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const stencilEncoder = device.createCommandEncoder();
    const stencilPass = stencilEncoder.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: stencil.createView(),
        depthReadOnly: true,
        stencilClearValue: 0,
        stencilLoadOp: "clear",
        stencilStoreOp: "store",
      },
    });
    stencilPass.end();
    device.pushErrorScope("validation");
    stencilEncoder.finish();
    assert(
      await device.popErrorScope() === null,
      "stencil-only depthReadOnly",
    );
    device.pushErrorScope("validation");
    const stencilBad = device.createCommandEncoder();
    const stencilBadPass = stencilBad.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: stencil.createView(),
        depthLoadOp: "clear",
        depthStoreOp: "store",
        stencilClearValue: 0,
        stencilLoadOp: "clear",
        stencilStoreOp: "store",
      },
    });
    stencilBadPass.end();
    stencilBad.finish();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "stencil-only depthLoadOp",
    );
    const transient = device.createTexture({
      size: [1, 1],
      format: "depth24plus",
      usage: GPUTextureUsage.RENDER_ATTACHMENT
        | GPUTextureUsage.TRANSIENT_ATTACHMENT,
    });
    device.pushErrorScope("validation");
    const transientBad = device.createCommandEncoder();
    const transientBadPass = transientBad.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: transient.createView(),
        depthLoadOp: "load",
        depthStoreOp: "store",
      },
    });
    transientBadPass.end();
    transientBad.finish();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "transient depth load",
    );
    device.pushErrorScope("validation");
    const transientOk = device.createCommandEncoder();
    const transientOkPass = transientOk.beginRenderPass({
      colorAttachments: [],
      depthStencilAttachment: {
        view: transient.createView(),
        depthLoadOp: "clear",
        depthStoreOp: "discard",
      },
    });
    transientOkPass.end();
    transientOk.finish();
    assert(
      (await device.popErrorScope()) === null,
      "transient depth clear",
    );
    transient.destroy();

    const shader = device.createShaderModule({
      code: `
        @vertex fn vs() -> @builtin(position) vec4f {
          return vec4f(0, 0, 0, 1);
        }
        @fragment fn fs() {}
      `,
    });
    const stencilPipeline = device.createRenderPipeline({
      layout: "auto",
      vertex: { module: shader },
      fragment: { module: shader, targets: [] },
      depthStencil: {
        format: "stencil8",
        depthWriteEnabled: false,
        depthCompare: "always",
        stencilFront: { passOp: "replace" },
      },
    });
    assert(stencilPipeline instanceof GPURenderPipeline, "stencil pipeline");
    let rejected = false;
    try {
      device.createRenderPipeline({
        layout: "auto",
        vertex: { module: shader },
        fragment: { module: shader, targets: [] },
        depthStencil: {
          format: "stencil8",
          depthWriteEnabled: true,
          depthCompare: "always",
        },
      });
    } catch (error) {
      rejected = error instanceof TypeError;
    }
    assert(rejected, "stencil depthWriteEnabled");
    rejected = false;
    try {
      device.createRenderPipeline({
        layout: "auto",
        vertex: { module: shader },
        fragment: { module: shader, targets: [] },
        depthStencil: {
          format: "stencil8",
          depthWriteEnabled: false,
          depthCompare: "less",
        },
      });
    } catch (error) {
      rejected = error instanceof TypeError;
    }
    assert(rejected, "stencil depthCompare");
    device.destroy();
  },
);

Yuzuko.test(
  "a dedicated worker runs a compute shader on its own device",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const source = [
      "(async () => {",
      "  try {",
      "    const adapter = await navigator.gpu.requestAdapter();",
      "    if (!adapter) { postMessage({ error: 'no adapter' }); return; }",
      "    const device = await adapter.requestDevice();",
      "    const module = device.createShaderModule({",
      "      code: `",
      "        struct Buffer { data: array<u32> };",
      "        @group(0) @binding(0) var<storage, read_write> buffer: Buffer;",
      "        @compute @workgroup_size(1) fn main(",
      "          @builtin(global_invocation_id) id: vec3<u32>",
      "        ) { buffer.data[id.x] = 1230000u; }",
      "      `,",
      "    });",
      "    const pipeline = device.createComputePipeline({",
      "      layout: 'auto',",
      "      compute: { module, entryPoint: 'main' },",
      "    });",
      "    const storage = device.createBuffer({",
      "      size: 4,",
      "      usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC,",
      "    });",
      "    const read = device.createBuffer({",
      "      size: 4,",
      "      usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,",
      "    });",
      "    const group = device.createBindGroup({",
      "      layout: pipeline.getBindGroupLayout(0),",
      "      entries: [{ binding: 0, resource: { buffer: storage } }],",
      "    });",
      "    const encoder = device.createCommandEncoder();",
      "    const pass = encoder.beginComputePass();",
      "    pass.setPipeline(pipeline);",
      "    pass.setBindGroup(0, group);",
      "    pass.dispatchWorkgroups(1);",
      "    pass.end();",
      "    encoder.copyBufferToBuffer(storage, 0, read, 0, 4);",
      "    device.queue.submit([encoder.finish()]);",
      "    await read.mapAsync(GPUMapMode.READ);",
      "    const value = new Uint32Array(read.getMappedRange())[0];",
      "    read.unmap();",
      "    storage.destroy();",
      "    read.destroy();",
      "    device.destroy();",
      "    postMessage({ value });",
      "  } catch (error) {",
      "    postMessage({ error: String(error) });",
      "  }",
      "})();",
    ].join("\n");
    const worker = new Worker(
      "data:text/javascript," + encodeURIComponent(source),
    );
    const message = await limit(
      new Promise<{ value?: number; error?: string }>(
        (resolve, reject) => {
          worker.onmessage = (event: MessageEvent) => resolve(event.data);
          worker.onerror = () => reject(new Error("worker error"));
        },
      ),
      60000,
      "worker timed out",
    );
    worker.terminate();
    assert(message.error === undefined, String(message.error));
    assert(message.value === 1230000, `worker value ${message.value}`);
    const device = await adapter.requestDevice();
    const buffer = device.createBuffer({
      size: 4,
      usage: GPUBufferUsage.COPY_SRC,
    });
    assert(buffer.size === 4, "main device");
    buffer.destroy();
    device.destroy();
  },
);

Yuzuko.test(
  "dropped command buffers still validate the next copy",
  async () => {
    const adapter = await adapterOrSkip();
    if (!adapter) {
      return;
    }
    const device = await adapter.requestDevice();
    const texture = device.createTexture({
      size: [4, 1],
      format: "rgba8unorm",
      usage: GPUTextureUsage.COPY_DST,
    });
    for (let i = 0; i < 4500; i++) {
      const encoder = device.createCommandEncoder();
      const buffer = device.createBuffer({
        size: 256,
        usage: GPUBufferUsage.COPY_SRC,
      });
      encoder.copyBufferToTexture(
        { buffer, bytesPerRow: 256 },
        { texture },
        [4, 1, 1],
      );
      encoder.finish();
    }
    device.pushErrorScope("validation");
    const encoder = device.createCommandEncoder();
    const buffer = device.createBuffer({
      size: 4,
      usage: GPUBufferUsage.COPY_SRC,
    });
    encoder.copyBufferToTexture(
      { buffer, bytesPerRow: 0 },
      { texture },
      [4, 1, 1],
    );
    encoder.finish();
    assert(
      (await device.popErrorScope()) instanceof GPUValidationError,
      "short copy after many finishes",
    );
    device.destroy();
  },
);

Yuzuko.test("a resource from another device invalidates the encoder", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const other = await (await anotherAdapter()).requestDevice();
  const computeCode = "@compute @workgroup_size(1) fn main() {}";
  const ownPipeline = device.createComputePipeline({
    layout: "auto",
    compute: { module: device.createShaderModule({ code: computeCode }) },
  });
  const otherPipeline = other.createComputePipeline({
    layout: "auto",
    compute: { module: other.createShaderModule({ code: computeCode }) },
  });
  const vertex = `@vertex fn main() -> @builtin(position) vec4f {
    return vec4f(0);
  }`;
  const fragment = `@fragment fn main() -> @location(0) vec4f {
    return vec4f(0);
  }`;
  function renderPipeline(source: GPUDevice): GPURenderPipeline {
    return source.createRenderPipeline({
      layout: "auto",
      vertex: { module: source.createShaderModule({ code: vertex }) },
      fragment: {
        module: source.createShaderModule({ code: fragment }),
        targets: [{ format: "rgba8unorm" }],
      },
    });
  }
  const ownRender = renderPipeline(device);
  const otherRender = renderPipeline(other);
  const color = device.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const attachment = {
    view: color.createView(),
    loadOp: "clear" as const,
    storeOp: "store" as const,
    clearValue: { r: 0, g: 0, b: 0, a: 1 },
  };

  async function finishError(
    encode: (encoder: GPUCommandEncoder) => void,
  ): Promise<boolean> {
    device.pushErrorScope("validation");
    const encoder = device.createCommandEncoder();
    encode(encoder);
    encoder.finish();
    return (await device.popErrorScope()) instanceof GPUValidationError;
  }

  assert(
    await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(otherPipeline);
      pass.end();
    }),
    "compute pipeline",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(ownPipeline);
      pass.end();
    })),
    "same device pipeline",
  );

  const otherIndirect = other.createBuffer({
    size: 16,
    usage: GPUBufferUsage.INDIRECT,
  });
  const ownIndirect = device.createBuffer({
    size: 16,
    usage: GPUBufferUsage.INDIRECT,
  });
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(ownPipeline);
      pass.dispatchWorkgroupsIndirect(otherIndirect, 0);
      pass.end();
    }),
    "indirect dispatch",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(ownPipeline);
      pass.dispatchWorkgroupsIndirect(ownIndirect, 0);
      pass.end();
    })),
    "same device indirect dispatch",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.setPipeline(otherRender);
      pass.end();
    }),
    "render pipeline",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.setPipeline(ownRender);
      pass.drawIndirect(otherIndirect, 0);
      pass.end();
    }),
    "indirect draw",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.setPipeline(ownRender);
      pass.drawIndirect(ownIndirect, 0);
      pass.end();
    })),
    "same device render pipeline",
  );

  device.pushErrorScope("validation");
  const bundleEncoder = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  bundleEncoder.setPipeline(otherRender);
  bundleEncoder.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bundle pipeline",
  );
  device.pushErrorScope("validation");
  const indirectBundle = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  indirectBundle.setPipeline(ownRender);
  indirectBundle.drawIndirect(otherIndirect, 0);
  indirectBundle.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bundle indirect draw",
  );

  const otherBundle = other
    .createRenderBundleEncoder({ colorFormats: ["rgba8unorm"] })
    .finish();
  const ownBundle = device
    .createRenderBundleEncoder({ colorFormats: ["rgba8unorm"] })
    .finish();
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.executeBundles([otherBundle]);
      pass.end();
    }),
    "bundle",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.executeBundles([ownBundle]);
      pass.end();
    })),
    "same device bundle",
  );

  const otherQueries = other.createQuerySet({ type: "occlusion", count: 1 });
  const ownQueries = device.createQuerySet({ type: "occlusion", count: 1 });
  const otherResolve = other.createBuffer({
    size: 8,
    usage: GPUBufferUsage.QUERY_RESOLVE,
  });
  const ownResolve = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.QUERY_RESOLVE,
  });
  assert(
    await finishError((encoder) => {
      encoder.resolveQuerySet(otherQueries, 0, 1, ownResolve, 0);
    }),
    "query set",
  );
  assert(
    await finishError((encoder) => {
      encoder.resolveQuerySet(ownQueries, 0, 1, otherResolve, 0);
    }),
    "resolve buffer",
  );
  assert(
    !(await finishError((encoder) => {
      encoder.resolveQuerySet(ownQueries, 0, 1, ownResolve, 0);
    })),
    "same device resolve",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
        occlusionQuerySet: otherQueries,
      });
      pass.end();
    }),
    "occlusion query set",
  );

  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: device.createShaderModule({ code: vertex }) },
    fragment: {
      module: other.createShaderModule({ code: fragment }),
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "fragment module",
  );
  const asyncRejected = await device
    .createRenderPipelineAsync({
      layout: "auto",
      vertex: { module: device.createShaderModule({ code: vertex }) },
      fragment: {
        module: other.createShaderModule({ code: fragment }),
        targets: [{ format: "rgba8unorm" }],
      },
    })
    .then(
      () => false,
      (error: unknown) => error instanceof GPUPipelineError,
    );
  assert(asyncRejected, "async fragment module");
  const otherDepth = other.createTexture({
    size: [1, 1],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  const ownDepth = device.createTexture({
    size: [1, 1],
    format: "depth24plus",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: otherDepth.createView(),
          depthClearValue: 0,
          depthLoadOp: "clear",
          depthStoreOp: "store",
        },
      });
      pass.end();
    }),
    "depth attachment",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: ownDepth.createView(),
          depthClearValue: 0,
          depthLoadOp: "clear",
          depthStoreOp: "store",
        },
      });
      pass.end();
    })),
    "same device depth attachment",
  );
  const otherColor = other.createTexture({
    size: [1, 1],
    format: "rgba8unorm",
    usage: GPUTextureUsage.RENDER_ATTACHMENT,
  });
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [
          {
            view: otherColor.createView(),
            loadOp: "clear",
            storeOp: "store",
          },
        ],
      });
      pass.end();
    }),
    "color attachment",
  );
  otherDepth.destroy();
  ownDepth.destroy();
  otherColor.destroy();
  const ownUniform = device.createBuffer({
    size: 4,
    usage: GPUBufferUsage.UNIFORM,
  });
  const otherUniform = other.createBuffer({
    size: 4,
    usage: GPUBufferUsage.UNIFORM,
  });
  const ownLayout = device.createBindGroupLayout({
    entries: [
      {
        binding: 0,
        visibility: GPUShaderStage.COMPUTE,
        buffer: { type: "uniform" },
      },
    ],
  });
  const otherLayout = other.createBindGroupLayout({
    entries: [
      {
        binding: 0,
        visibility: GPUShaderStage.COMPUTE,
        buffer: { type: "uniform" },
      },
    ],
  });
  const ownGroup = device.createBindGroup({
    layout: ownLayout,
    entries: [{ binding: 0, resource: { buffer: ownUniform } }],
  });
  const otherGroup = other.createBindGroup({
    layout: otherLayout,
    entries: [{ binding: 0, resource: { buffer: otherUniform } }],
  });
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setBindGroup(0, otherGroup);
      pass.end();
    }),
    "bind group",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setBindGroup(0, ownGroup);
      pass.end();
    })),
    "same device bind group",
  );
  device.pushErrorScope("validation");
  const groupBundle = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  groupBundle.setBindGroup(0, otherGroup);
  groupBundle.finish();
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bundle bind group",
  );
  device.pushErrorScope("validation");
  device.createBindGroup({
    layout: otherLayout,
    entries: [{ binding: 0, resource: { buffer: ownUniform } }],
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bind group layout",
  );
  device.pushErrorScope("validation");
  device.createBindGroup({
    layout: ownLayout,
    entries: [{ binding: 0, resource: { buffer: otherUniform } }],
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bind group buffer",
  );
  const otherSampler = other.createSampler({ magFilter: "linear" });
  const samplerLayout = device.createBindGroupLayout({
    entries: [
      {
        binding: 0,
        visibility: GPUShaderStage.FRAGMENT,
        sampler: { type: "filtering" },
      },
    ],
  });
  device.pushErrorScope("validation");
  device.createBindGroup({
    layout: samplerLayout,
    entries: [{ binding: 0, resource: otherSampler }],
  });
  assert(
    (await device.popErrorScope()) instanceof GPUValidationError,
    "bind group sampler",
  );
  device.pushErrorScope("validation");
  device.createBindGroup({
    layout: ownLayout,
    entries: [{ binding: 0, resource: { buffer: ownUniform } }],
  });
  assert((await device.popErrorScope()) === null, "same device bind group");
  ownUniform.destroy();
  otherUniform.destroy();
  device.pushErrorScope("validation");
  device.createRenderPipeline({
    layout: "auto",
    vertex: { module: device.createShaderModule({ code: vertex }) },
    fragment: {
      module: device.createShaderModule({ code: fragment }),
      targets: [{ format: "rgba8unorm" }],
    },
  });
  assert((await device.popErrorScope()) === null, "same device shaders");

  const usageTexture = device.createTexture({
    size: [4, 4, 2],
    mipLevelCount: 2,
    format: "r32float",
    usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.STORAGE_BINDING,
  });
  function usageGroup(
    access: "sampled" | GPUStorageTextureAccess,
    baseMipLevel: number,
  ): GPUBindGroup {
    const view = usageTexture.createView({
      dimension: "2d-array",
      baseMipLevel,
      mipLevelCount: 1,
      baseArrayLayer: 0,
      arrayLayerCount: 2,
    });
    const layout = device.createBindGroupLayout({
      entries: [
        access === "sampled"
          ? {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            texture: {
              sampleType: "unfilterable-float",
              viewDimension: "2d-array",
            },
          }
          : {
            binding: 0,
            visibility: GPUShaderStage.FRAGMENT,
            storageTexture: {
              access,
              format: "r32float",
              viewDimension: "2d-array",
            },
          },
      ],
    });
    return device.createBindGroup({
      layout,
      entries: [{ binding: 0, resource: view }],
    });
  }
  const sampledUsage = usageGroup("sampled", 0);
  const writeUsage = usageGroup("write-only", 0);
  const writeAgain = usageGroup("write-only", 0);
  const writeOtherMip = usageGroup("write-only", 1);
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.setBindGroup(0, sampledUsage);
      pass.setBindGroup(1, writeUsage);
      pass.end();
    }),
    "overlapping texture usages",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.setBindGroup(0, writeUsage);
      pass.setBindGroup(1, writeAgain);
      pass.end();
    })),
    "same storage access",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.setBindGroup(0, sampledUsage);
      pass.setBindGroup(1, writeOtherMip);
      pass.end();
    })),
    "non-overlapping mips",
  );
  assert(
    !(await finishError((encoder) => {
      const first = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      first.setBindGroup(0, sampledUsage);
      first.end();
      const second = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      second.setBindGroup(0, writeUsage);
      second.end();
    })),
    "different render passes",
  );
  device.pushErrorScope("validation");
  const sampledBundleEncoder = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  sampledBundleEncoder.setBindGroup(0, sampledUsage);
  const sampledBundle = sampledBundleEncoder.finish();
  const writeBundleEncoder = device.createRenderBundleEncoder({
    colorFormats: ["rgba8unorm"],
  });
  writeBundleEncoder.setBindGroup(0, writeUsage);
  const writeBundle = writeBundleEncoder.finish();
  assert((await device.popErrorScope()) === null, "bundle finish");
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.executeBundles([sampledBundle, writeBundle]);
      pass.end();
    }),
    "bundle texture usages",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      pass.executeBundles([sampledBundle]);
      pass.end();
    })),
    "one bundle texture usage",
  );

  const depthStencil = device.createTexture({
    size: [4, 4],
    format: "depth24plus-stencil8",
    usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING,
  });
  const depthSampledLayout = device.createBindGroupLayout({
    entries: [
      {
        binding: 0,
        visibility: GPUShaderStage.FRAGMENT,
        texture: { sampleType: "depth", viewDimension: "2d" },
      },
    ],
  });
  const depthSampledGroup = device.createBindGroup({
    layout: depthSampledLayout,
    entries: [
      {
        binding: 0,
        resource: depthStencil.createView({ aspect: "depth-only" }),
      },
    ],
  });
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: { view: depthStencil.createView() },
      });
      pass.setBindGroup(0, depthSampledGroup);
      pass.setBindGroup(0, sampledUsage);
      pass.end();
    }),
    "missing depth stencil ops",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: depthStencil.createView(),
          depthReadOnly: true,
          stencilReadOnly: true,
        },
      });
      pass.setBindGroup(0, depthSampledGroup);
      pass.end();
    })),
    "read-only depth stencil attachment",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: depthStencil.createView(),
          depthReadOnly: true,
          depthLoadOp: "load",
          depthStoreOp: "store",
          stencilReadOnly: true,
        },
      });
      pass.end();
    }),
    "read-only depth keeps load op",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: depthStencil.createView(),
          depthReadOnly: true,
          stencilLoadOp: "load",
          stencilStoreOp: "store",
        },
      });
      pass.setBindGroup(0, depthSampledGroup);
      pass.end();
    }),
    "sampled read-only depth while stencil is written",
  );
  assert(
    !(await finishError((encoder) => {
      const first = encoder.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: depthStencil.createView(),
          depthLoadOp: "load",
          depthStoreOp: "store",
          stencilLoadOp: "load",
          stencilStoreOp: "store",
        },
      });
      first.end();
      const later = encoder.beginRenderPass({
        colorAttachments: [attachment],
      });
      later.setBindGroup(0, depthSampledGroup);
      later.end();
    })),
    "depth attachment and a later pass",
  );

  function storageGroup(
    access: GPUStorageTextureAccess,
    baseMipLevel: number,
  ): { group: GPUBindGroup; layout: GPUBindGroupLayout } {
    const view = usageTexture.createView({
      dimension: "2d-array",
      baseMipLevel,
      mipLevelCount: 1,
      baseArrayLayer: 0,
      arrayLayerCount: 1,
    });
    const layout = device.createBindGroupLayout({
      entries: [
        {
          binding: 0,
          visibility: GPUShaderStage.COMPUTE,
          storageTexture: {
            access,
            format: "r32float",
            viewDimension: "2d-array",
          },
        },
      ],
    });
    return {
      layout,
      group: device.createBindGroup({
        layout,
        entries: [{ binding: 0, resource: view }],
      }),
    };
  }
  const computeWrite0 = storageGroup("write-only", 0);
  const computeWrite0b = storageGroup("write-only", 0);
  const computeWrite1 = storageGroup("write-only", 1);
  const computeRead0 = storageGroup("read-only", 0);
  const computeRead0b = storageGroup("read-only", 0);
  const writeModule = device.createShaderModule({
    code: `
      @group(0) @binding(0) var a: texture_storage_2d_array<r32float, write>;
      @group(1) @binding(0) var b: texture_storage_2d_array<r32float, write>;
      @compute @workgroup_size(1) fn main() {
        textureStore(a, vec2u(0, 0), 0, vec4f(0));
        textureStore(b, vec2u(0, 0), 0, vec4f(0));
      }
    `,
  });
  device.pushErrorScope("validation");
  const writePipeline = device.createComputePipeline({
    layout: device.createPipelineLayout({
      bindGroupLayouts: [computeWrite0.layout, computeWrite0b.layout],
    }),
    compute: { module: writeModule },
  });
  assert((await device.popErrorScope()) === null, "write pipeline");
  const readModule = device.createShaderModule({
    code: `
      @group(0) @binding(0) var a: texture_storage_2d_array<r32float, read>;
      @group(1) @binding(0) var b: texture_storage_2d_array<r32float, read>;
      @compute @workgroup_size(1) fn main() {
        let sampleA = textureLoad(a, vec2u(0, 0), 0);
        let sampleB = textureLoad(b, vec2u(0, 0), 0);
        if (sampleA.x == sampleB.x) {
          return;
        }
      }
    `,
  });
  device.pushErrorScope("validation");
  const readPipeline = device.createComputePipeline({
    layout: device.createPipelineLayout({
      bindGroupLayouts: [computeRead0.layout, computeRead0b.layout],
    }),
    compute: { module: readModule },
  });
  assert((await device.popErrorScope()) === null, "read pipeline");
  const oneWriteModule = device.createShaderModule({
    code: `
      @group(0) @binding(0) var a: texture_storage_2d_array<r32float, write>;
      @compute @workgroup_size(1) fn main() {
        textureStore(a, vec2u(0, 0), 0, vec4f(0));
      }
    `,
  });
  device.pushErrorScope("validation");
  const oneWritePipeline = device.createComputePipeline({
    layout: device.createPipelineLayout({
      bindGroupLayouts: [computeWrite0.layout],
    }),
    compute: { module: oneWriteModule },
  });
  assert((await device.popErrorScope()) === null, "one write pipeline");
  const indirect = device.createBuffer({
    size: 12,
    usage: GPUBufferUsage.INDIRECT | GPUBufferUsage.COPY_DST,
  });
  device.queue.writeBuffer(indirect, 0, new Uint32Array([1, 1, 1]));
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(writePipeline);
      pass.setBindGroup(0, computeWrite0.group);
      pass.setBindGroup(1, computeWrite0b.group);
      pass.end();
    })),
    "compute bindings without a dispatch",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(writePipeline);
      pass.setBindGroup(0, computeWrite0.group);
      pass.setBindGroup(1, computeWrite0b.group);
      pass.dispatchWorkgroups(1);
      pass.end();
    }),
    "compute write alias",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(writePipeline);
      pass.setBindGroup(0, computeWrite0.group);
      pass.setBindGroup(1, computeWrite1.group);
      pass.dispatchWorkgroups(1);
      pass.end();
    })),
    "compute writes of different mips",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(writePipeline);
      pass.setBindGroup(0, computeWrite0.group);
      pass.setBindGroup(0, computeWrite1.group);
      pass.setBindGroup(1, computeWrite0b.group);
      pass.dispatchWorkgroups(1);
      pass.end();
    })),
    "compute replaced bind group",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(oneWritePipeline);
      pass.setBindGroup(0, computeWrite0.group);
      pass.setBindGroup(1, computeWrite0b.group);
      pass.setBindGroup(1, null);
      pass.dispatchWorkgroups(1);
      pass.end();
    })),
    "compute cleared bind group",
  );
  assert(
    !(await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(readPipeline);
      pass.setBindGroup(0, computeRead0.group);
      pass.setBindGroup(1, computeRead0b.group);
      pass.dispatchWorkgroups(1);
      pass.end();
    })),
    "compute read-only alias",
  );
  assert(
    await finishError((encoder) => {
      const pass = encoder.beginComputePass();
      pass.setPipeline(writePipeline);
      pass.setBindGroup(0, computeWrite0.group);
      pass.setBindGroup(1, computeWrite0b.group);
      pass.dispatchWorkgroupsIndirect(indirect, 0);
      pass.end();
    }),
    "compute indirect write alias",
  );

  indirect.destroy();
  depthStencil.destroy();
  usageTexture.destroy();
  color.destroy();
  device.destroy();
  other.destroy();
});

Yuzuko.test("uniform buffers per stage stop at the device limit", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) return;
  const device = await adapter.requestDevice();
  const limit = device.limits.maxUniformBuffersPerShaderStage;
  const entries = (count: number): GPUBindGroupLayoutEntry[] =>
    Array.from({ length: count }, (_, binding) => ({
      binding,
      visibility: GPUShaderStage.FRAGMENT,
      buffer: { type: "uniform" as const },
    }));
  device.pushErrorScope("validation");
  const fits = device.createBindGroupLayout({ entries: entries(limit) });
  assert(await device.popErrorScope() === null, "at the limit");
  device.pushErrorScope("validation");
  device.createBindGroupLayout({ entries: entries(limit + 1) });
  assert(await device.popErrorScope() !== null, "over the limit");
  device.pushErrorScope("validation");
  device.createPipelineLayout({ bindGroupLayouts: [fits, fits] });
  assert(await device.popErrorScope() !== null, "pipeline layout");
  const declarations = Array.from(
    { length: limit + 1 },
    (_, index) => `@group(0) @binding(${index}) var<uniform> u${index}: vec4f;`,
  ).join("\n");
  const sum = Array.from({ length: limit + 1 }, (_, index) => `u${index}`)
    .join(" + ");
  const module = device.createShaderModule({
    code:
      `${declarations}\n@compute @workgroup_size(1) fn main() { _ = ${sum}; }`,
  });
  device.pushErrorScope("validation");
  device.createComputePipeline({
    layout: "auto",
    compute: { module, entryPoint: "main" },
  });
  assert(await device.popErrorScope() !== null, "auto layout");
  device.destroy();
});

Yuzuko.test("mapAsync rejects READ and WRITE together", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const buffer = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const writable = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.MAP_WRITE | GPUBufferUsage.COPY_SRC,
  });
  for (const target of [buffer, writable]) {
    device.pushErrorScope("validation");
    let rejected = "";
    try {
      await target.mapAsync(GPUMapMode.READ | GPUMapMode.WRITE);
    } catch (caught) {
      rejected = errorName(caught);
    }
    assert(rejected === "OperationError", `rejected ${rejected}`);
    const error = await device.popErrorScope();
    assert(error instanceof GPUValidationError, "validation error");
    assert(target.mapState === "unmapped", target.mapState);
  }
  device.destroy();
});

Yuzuko.test("GPU waits leave the event loop running", async () => {
  const adapter = await adapterOrSkip();
  if (!adapter) {
    return;
  }
  const device = await adapter.requestDevice();
  const buffer = device.createBuffer({
    size: 8,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const module = device.createShaderModule({
    code: "@compute @workgroup_size(1) fn main() {}",
  });
  let pipelineSettled = false;
  const pipeline = device.createComputePipelineAsync({
    layout: "auto",
    compute: { module },
  }).then((created) => {
    pipelineSettled = true;
    return created;
  });
  await Promise.resolve();
  assert(!pipelineSettled, "the pipeline compiles off the thread");
  assert((await pipeline) instanceof GPUComputePipeline, "pipeline");
  const order: string[] = [];
  let taskRan = false;
  setTimeout(() => taskRan = true, 0);
  const mapped = buffer.mapAsync(GPUMapMode.READ).then(() => order.push("map"));
  const done = device.queue.onSubmittedWorkDone().then(() =>
    order.push("done")
  );
  assert(order.length === 0 && !taskRan, "nothing settled in the call");
  await Promise.all([mapped, done]);
  assert(order.join() === "map,done", order.join());
  buffer.unmap();

  const aborted = buffer.mapAsync(GPUMapMode.READ).then(
    () => "mapped",
    errorName,
  );
  buffer.unmap();
  assert(await aborted === "AbortError", "unmap rejects a pending map");
  await buffer.mapAsync(GPUMapMode.READ);
  device.destroy();
});

Yuzuko.test("device members keep identity and lost resolves", async () => {
  const adapter = await navigator.gpu.requestAdapter();
  if (adapter === null) {
    return;
  }
  const device = await adapter.requestDevice();
  type Marked = { seen?: boolean };
  const members = () =>
    [
      device.queue,
      device.features,
      device.limits,
      device.adapterInfo,
      device.lost,
    ] as unknown as Marked[];
  members().forEach((member) => member.seen = true);
  await new Promise((resolve) => setTimeout(resolve, 0));
  (globalThis as { gc?: () => void }).gc?.();
  const kept = members().map((member) => member.seen);
  assert(kept.every(Boolean), kept.join());
  device.destroy();
  assert((await device.lost).reason === "destroyed", "lost resolves");
});
