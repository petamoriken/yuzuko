/// <reference lib="esnext" />

/**
 * Types for programs that run on the Yuzuko runtime.
 *
 * @packageDocumentation
 */

type AlgorithmIdentifier = Algorithm | string;
type AllowSharedBufferSource =
  | ArrayBufferLike
  | ArrayBufferView<ArrayBufferLike>;
type AudioContextLatencyCategory = "balanced" | "interactive" | "playback";
type AudioContextState = "closed" | "interrupted" | "running" | "suspended";
type AudioSampleFormat =
  | "f32"
  | "f32-planar"
  | "s16"
  | "s16-planar"
  | "s32"
  | "s32-planar"
  | "u8"
  | "u8-planar";
type AutomationRate = "a-rate" | "k-rate";
type BinaryType = "arraybuffer" | "blob";
type BodyInit = ReadableStream | XMLHttpRequestBodyInit;
type XMLHttpRequestBodyInit =
  | Blob
  | BufferSource
  | FormData
  | URLSearchParams
  | string;
type BufferSource = ArrayBufferView<ArrayBuffer> | ArrayBuffer;
type CanvasDirection = "inherit" | "ltr" | "rtl";
type CanvasFillRule = "evenodd" | "nonzero";
type CanvasImageSource = ImageBitmap | OffscreenCanvas | VideoFrame;
type CanvasLineCap = "butt" | "round" | "square";
type CanvasLineJoin = "bevel" | "miter" | "round";
type CanvasFontKerning = "auto" | "none" | "normal";
type CanvasFontStretch =
  | "condensed"
  | "expanded"
  | "extra-condensed"
  | "extra-expanded"
  | "normal"
  | "semi-condensed"
  | "semi-expanded"
  | "ultra-condensed"
  | "ultra-expanded";
type CanvasFontVariantCaps =
  | "all-petite-caps"
  | "all-small-caps"
  | "normal"
  | "petite-caps"
  | "small-caps"
  | "titling-caps"
  | "unicase";
type CanvasTextAlign = "center" | "end" | "left" | "right" | "start";
type CanvasTextBaseline =
  | "alphabetic"
  | "bottom"
  | "hanging"
  | "ideographic"
  | "middle"
  | "top";
type CanvasTextRendering =
  | "auto"
  | "geometricPrecision"
  | "optimizeLegibility"
  | "optimizeSpeed";
type BiquadFilterType =
  | "allpass"
  | "bandpass"
  | "highpass"
  | "highshelf"
  | "lowpass"
  | "lowshelf"
  | "notch"
  | "peaking";
type ChannelCountMode = "clamped-max" | "explicit" | "max";
type ChannelInterpretation = "discrete" | "speakers";
type DistanceModelType = "exponential" | "inverse" | "linear";
type OverSampleType = "2x" | "4x" | "none";
type PanningModelType = "HRTF" | "equalpower";
type CodecState = "closed" | "configured" | "unconfigured";
type ColorSpaceConversion = "default" | "none";
type DOMHighResTimeStamp = number;
interface DecodeErrorCallback {
  (error: DOMException): void;
}
interface DecodeSuccessCallback {
  (decodedData: AudioBuffer): void;
}
type EncodedAudioChunkType = "delta" | "key";
type EncodedVideoChunkType = "delta" | "key";
type EventListenerOrEventListenerObject = EventListener | EventListenerObject;
type FontDisplay = "auto" | "block" | "fallback" | "optional" | "swap";
type FontFaceLoadStatus = "error" | "loaded" | "loading" | "unloaded";
type FontFaceSetLoadStatus = "loaded" | "loading";
type FormDataEntryValue = File | string;
interface FrameRequestCallback {
  (time: DOMHighResTimeStamp): void;
}
type GPUAddressMode = "clamp-to-edge" | "mirror-repeat" | "repeat";
type GPUBindingResource =
  | GPUSampler
  | GPUTexture
  | GPUTextureView
  | GPUBuffer
  | GPUBufferBinding
  | GPUExternalTexture;
type GPUBlendFactor =
  | "constant"
  | "dst"
  | "dst-alpha"
  | "one"
  | "one-minus-constant"
  | "one-minus-dst"
  | "one-minus-dst-alpha"
  | "one-minus-src"
  | "one-minus-src-alpha"
  | "one-minus-src1"
  | "one-minus-src1-alpha"
  | "src"
  | "src-alpha"
  | "src-alpha-saturated"
  | "src1"
  | "src1-alpha"
  | "zero";
type GPUBlendOperation =
  | "add"
  | "max"
  | "min"
  | "reverse-subtract"
  | "subtract";
type GPUBufferBindingType = "read-only-storage" | "storage" | "uniform";
type GPUBufferUsageFlags = number;
type GPUCanvasAlphaMode = "opaque" | "premultiplied";
type GPUColor = number[] | GPUColorDict;
interface GPUColorDict {
  a: number;
  b: number;
  g: number;
  r: number;
}
type GPUColorWriteFlags = number;
interface GPUComputePassEncoder extends GPUBindingCommandsMixin, GPUObjectBase {
  dispatchWorkgroups(
    workgroupCountX: GPUSize32,
    workgroupCountY?: GPUSize32,
    workgroupCountZ?: GPUSize32,
  ): void;
  dispatchWorkgroupsIndirect(
    indirectBuffer: GPUBuffer,
    indirectOffset: GPUSize64,
  ): void;
  end(): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUComputePassEncoder/pushDebugGroup)
   */
  pushDebugGroup(groupLabel: string): void;
  /**
   * An empty stack is a validation error, reported when `finish()` encodes the
   * command buffer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUComputePassEncoder/popDebugGroup)
   */
  popDebugGroup(): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUComputePassEncoder/insertDebugMarker)
   */
  insertDebugMarker(markerLabel: string): void;
  /**
   * Records a timestamp query. The device needs `timestamp-query` and wgpu's
   * inside-pass capability.
   *
   * @throws {@link DOMException} `NotSupportedError` when `timestamp-query`
   * is not enabled or the adapter cannot write timestamps inside a pass.
   * @throws {@link TypeError} When `querySet` is not a timestamp query set.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUComputePassEncoder/writeTimestamp)
   */
  writeTimestamp(querySet: GPUQuerySet, queryIndex: GPUSize32): void;
  setPipeline(pipeline: GPUComputePipeline): void;
}

interface GPUBindingCommandsMixin {
  setBindGroup(
    index: GPUIndex32,
    bindGroup: GPUBindGroup | null,
    dynamicOffsets?: GPUBufferDynamicOffset[],
  ): void;
  setBindGroup(
    index: GPUIndex32,
    bindGroup: GPUBindGroup | null,
    dynamicOffsetsData: Uint32Array<ArrayBufferLike>,
    dynamicOffsetsDataStart: GPUSize64,
    dynamicOffsetsDataLength: GPUSize32,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBindingCommandsMixin/setImmediates) */
  setImmediates(
    rangeOffset: GPUSize32,
    data: AllowSharedBufferSource,
    dataOffset?: GPUSize64,
    size?: GPUSize64,
  ): void;
}
type GPUIndex32 = number;
type GPUBufferDynamicOffset = number;
type GPUSize64 = number;
type GPUSize32 = number;
interface GPUBindingCommandsMixin {
  setBindGroup(
    index: GPUIndex32,
    bindGroup: GPUBindGroup | null,
    dynamicOffsets?: Iterable<GPUBufferDynamicOffset>,
  ): void;
}
interface GPUObjectBase {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUObjectBase/label) */
  label: string;
}
interface GPUComputePipeline extends GPUObjectBase, GPUPipelineBase {
}

interface GPUPipelineBase {
  getBindGroupLayout(index: number): GPUBindGroupLayout;
}
type GPUCopyExternalImageSource =
  | ImageBitmap
  | ImageData
  | OffscreenCanvas
  | VideoFrame;
type GPUCullMode = "back" | "front" | "none";
type GPUDeviceLostReason = "destroyed" | "unknown";
/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUError) */
interface GPUError {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUError/message) */
  readonly message: string;
}
declare var GPUError: {
  prototype: GPUError;
  new(): GPUError;
};

type GPUErrorFilter = "internal" | "out-of-memory" | "validation";
type GPUPipelineErrorReason = "internal" | "validation";
type GPUExtent3D = GPUIntegerCoordinate[] | GPUExtent3DDict;
type GPUIntegerCoordinate = number;
interface GPUExtent3DDict {
  depthOrArrayLayers?: GPUIntegerCoordinate;
  height?: GPUIntegerCoordinate;
  width: GPUIntegerCoordinate;
}
type GPUFeatureName =
  | "atomic-vec2u-min-max"
  | "bgra8unorm-storage"
  | "clip-distances"
  | "core-features-and-limits"
  | "depth-clip-control"
  | "depth32float-stencil8"
  | "dual-source-blending"
  | "float32-blendable"
  | "float32-filterable"
  | "immediates"
  | "indirect-first-instance"
  | "primitive-index"
  | "rg11b10ufloat-renderable"
  | "shader-f16"
  | "subgroup-size-control"
  | "subgroups"
  | "texture-component-swizzle"
  | "texture-compression-astc"
  | "texture-compression-astc-sliced-3d"
  | "texture-compression-bc"
  | "texture-compression-bc-sliced-3d"
  | "texture-compression-etc2"
  | "texture-compression-unaligned"
  | "texture-formats-tier1"
  | "texture-formats-tier2"
  | "timestamp-query";
type GPUFilterMode = "linear" | "nearest";
type GPUFrontFace = "ccw" | "cw";
type GPUIndexFormat = "uint16" | "uint32";
type GPULoadOp = "clear" | "load";
type GPUMapModeFlags = number;
type GPUBufferMapState = "mapped" | "pending" | "unmapped";
type GPUMipmapFilterMode = "linear" | "nearest";
type GPUOrigin2D = GPUIntegerCoordinate[] | GPUOrigin2DDict;
interface GPUOrigin2DDict {
  x?: GPUIntegerCoordinate;
  y?: GPUIntegerCoordinate;
}
type GPUOrigin3D = GPUIntegerCoordinate[] | GPUOrigin3DDict;
interface GPUOrigin3DDict {
  x?: GPUIntegerCoordinate;
  y?: GPUIntegerCoordinate;
  z?: GPUIntegerCoordinate;
}
type GPUPowerPreference = "high-performance" | "low-power";
type GPUPrimitiveTopology =
  | "line-list"
  | "line-strip"
  | "point-list"
  | "triangle-list"
  | "triangle-strip";
interface GPUQuerySet extends GPUObjectBase {
  readonly count: GPUSize32Out;
  readonly type: GPUQueryType;

  /**
   * Marks this set destroyed. A later `resolveQuerySet` or `writeTimestamp` of
   * this set is a validation error. wgpu has no query-set destroy, so that command
   * is recorded out of range.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQuerySet/destroy)
   */
  destroy(): void;
}

type GPUSize32Out = number;
type GPUQueryType = "occlusion" | "timestamp";
/**
 * The **`GPURenderBundleEncoder`** interface of the WebGPU API is used to pre-record bundles of commands.
 * Available only in secure contexts.
 *
 * `pushDebugGroup`, `popDebugGroup`, `insertDebugMarker`, `setViewport`, and
 * `setScissorRect` throw `NotSupportedError`. wgpu's `RenderBundleEncoder` does
 * not record them. A finished encoder throws `InvalidStateError` before that.
 * A non-finite `setViewport` argument throws `TypeError` before `NotSupportedError`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderBundleEncoder)
 */
interface GPURenderBundleEncoder
  extends GPUBindingCommandsMixin, GPUObjectBase, GPURenderCommandsMixin
{
  finish(descriptor?: GPURenderBundleDescriptor): GPURenderBundle;

  /**
   * @throws {@link DOMException} `NotSupportedError` wgpu does not record this on a render bundle.
   * @throws {@link DOMException} `InvalidStateError` The encoder has finished.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/pushDebugGroup)
   */
  pushDebugGroup(groupLabel: string): void;

  /**
   * @throws {@link DOMException} `NotSupportedError` wgpu does not record this on a render bundle.
   * @throws {@link DOMException} `InvalidStateError` The encoder has finished.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/popDebugGroup)
   */
  popDebugGroup(): void;

  /**
   * @throws {@link DOMException} `NotSupportedError` wgpu does not record this on a render bundle.
   * @throws {@link DOMException} `InvalidStateError` The encoder has finished.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/insertDebugMarker)
   */
  insertDebugMarker(markerLabel: string): void;

  /**
   * @throws {@link TypeError} When an argument is not finite.
   * @throws {@link DOMException} `NotSupportedError` wgpu does not record this on a render bundle.
   * @throws {@link DOMException} `InvalidStateError` The encoder has finished.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setViewport)
   */
  setViewport(
    x: number,
    y: number,
    width: number,
    height: number,
    minDepth: number,
    maxDepth: number,
  ): void;

  /**
   * @throws {@link DOMException} `NotSupportedError` wgpu does not record this on a render bundle.
   * @throws {@link DOMException} `InvalidStateError` The encoder has finished.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setScissorRect)
   */
  setScissorRect(
    x: GPUIntegerCoordinate,
    y: GPUIntegerCoordinate,
    width: GPUIntegerCoordinate,
    height: GPUIntegerCoordinate,
  ): void;
}

interface GPURenderCommandsMixin {
  draw(
    vertexCount: GPUSize32,
    instanceCount?: GPUSize32,
    firstVertex?: GPUSize32,
    firstInstance?: GPUSize32,
  ): void;
  drawIndexed(
    indexCount: GPUSize32,
    instanceCount?: GPUSize32,
    firstIndex?: GPUSize32,
    baseVertex?: GPUSignedOffset32,
    firstInstance?: GPUSize32,
  ): void;
  drawIndexedIndirect(
    indirectBuffer: GPUBuffer,
    indirectOffset: GPUSize64,
  ): void;
  drawIndirect(indirectBuffer: GPUBuffer, indirectOffset: GPUSize64): void;
  setIndexBuffer(
    buffer: GPUBuffer,
    indexFormat: GPUIndexFormat,
    offset?: GPUSize64,
    size?: GPUSize64,
  ): void;
  setPipeline(pipeline: GPURenderPipeline): void;
  setVertexBuffer(
    slot: GPUIndex32,
    buffer: GPUBuffer | null,
    offset?: GPUSize64,
    size?: GPUSize64,
  ): void;
}
type GPUSignedOffset32 = number;
interface GPURenderBundleDescriptor {
  label?: string;
}
interface GPURenderBundle extends GPUObjectBase {}
declare var GPURenderBundle: {
  prototype: GPURenderBundle;
  new(): GPURenderBundle;
};
interface GPURenderPassDepthStencilAttachment {
  depthClearValue?: number;
  depthLoadOp?: GPULoadOp;
  depthReadOnly?: boolean;
  depthStoreOp?: GPUStoreOp;
  stencilClearValue?: GPUStencilValue;
  stencilLoadOp?: GPULoadOp;
  stencilReadOnly?: boolean;
  stencilStoreOp?: GPUStoreOp;
  view: GPUTexture | GPUTextureView;
}
type GPUStencilValue = number;
interface GPURenderPassTimestampWrites {
  beginningOfPassWriteIndex?: GPUSize32;
  endOfPassWriteIndex?: GPUSize32;
  querySet: GPUQuerySet;
}
type GPUSamplerBindingType = "comparison" | "filtering" | "non-filtering";
type GPUShaderStageFlags = number;
type GPUStoreOp = "discard" | "store";
/**
 * The **`GPUSupportedFeatures`** interface of the WebGPU API is a Set-like object that describes additional functionality supported by a GPUAdapter.
 * Available only in secure contexts.
 *
 * @throws {@link TypeError} Illegal constructor.
 * @throws {@link TypeError} When a method's `this` is not a `GPUSupportedFeatures`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUSupportedFeatures)
 */
interface GPUSupportedFeatures {
  forEach(
    callbackfn: (
      value: string,
      key: string,
      parent: GPUSupportedFeatures,
    ) => void,
    thisArg?: any,
  ): void;
}
declare var GPUSupportedFeatures: {
  prototype: GPUSupportedFeatures;
  new(): GPUSupportedFeatures;
};

interface GPUSupportedFeatures extends ReadonlySet<string> {
}
interface GPUSupportedLimits {
  readonly maxBindGroups: number;
  readonly maxBindGroupsPlusVertexBuffers: number;
  readonly maxBindingsPerBindGroup: number;
  readonly maxBufferSize: number;
  readonly maxColorAttachmentBytesPerSample: number;
  readonly maxColorAttachments: number;
  readonly maxComputeInvocationsPerWorkgroup: number;
  readonly maxComputeWorkgroupSizeX: number;
  readonly maxComputeWorkgroupSizeY: number;
  readonly maxComputeWorkgroupSizeZ: number;
  readonly maxComputeWorkgroupStorageSize: number;
  readonly maxComputeWorkgroupsPerDimension: number;
  readonly maxDynamicStorageBuffersPerPipelineLayout: number;
  readonly maxDynamicUniformBuffersPerPipelineLayout: number;
  readonly maxInterStageShaderVariables: number;
  readonly maxSampledTexturesPerShaderStage: number;
  readonly maxSamplersPerShaderStage: number;
  readonly maxStorageBufferBindingSize: number;
  readonly maxStorageBuffersPerShaderStage: number;
  readonly maxStorageBuffersInVertexStage: number;
  readonly maxStorageBuffersInFragmentStage: number;
  readonly maxStorageTexturesPerShaderStage: number;
  readonly maxStorageTexturesInVertexStage: number;
  readonly maxStorageTexturesInFragmentStage: number;
  readonly maxTextureArrayLayers: number;
  readonly maxTextureDimension1D: number;
  readonly maxTextureDimension2D: number;
  readonly maxTextureDimension3D: number;
  readonly maxUniformBufferBindingSize: number;
  readonly maxUniformBuffersPerShaderStage: number;
  readonly maxVertexAttributes: number;
  readonly maxVertexBufferArrayStride: number;
  readonly maxVertexBuffers: number;
  readonly minStorageBufferOffsetAlignment: number;
  readonly minUniformBufferOffsetAlignment: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUSupportedLimits/maxImmediateSize) */
  readonly maxImmediateSize: number;
}
declare var GPUSupportedLimits: {
  prototype: GPUSupportedLimits;
  new(): GPUSupportedLimits;
};
type GPUTextureAspect = "all" | "depth-only" | "stencil-only";
type GPUTextureDimension = "1d" | "2d" | "3d";
type GPUTextureFormat =
  | "astc-10x10-unorm"
  | "astc-10x10-unorm-srgb"
  | "astc-10x5-unorm"
  | "astc-10x5-unorm-srgb"
  | "astc-10x6-unorm"
  | "astc-10x6-unorm-srgb"
  | "astc-10x8-unorm"
  | "astc-10x8-unorm-srgb"
  | "astc-12x10-unorm"
  | "astc-12x10-unorm-srgb"
  | "astc-12x12-unorm"
  | "astc-12x12-unorm-srgb"
  | "astc-4x4-unorm"
  | "astc-4x4-unorm-srgb"
  | "astc-5x4-unorm"
  | "astc-5x4-unorm-srgb"
  | "astc-5x5-unorm"
  | "astc-5x5-unorm-srgb"
  | "astc-6x5-unorm"
  | "astc-6x5-unorm-srgb"
  | "astc-6x6-unorm"
  | "astc-6x6-unorm-srgb"
  | "astc-8x5-unorm"
  | "astc-8x5-unorm-srgb"
  | "astc-8x6-unorm"
  | "astc-8x6-unorm-srgb"
  | "astc-8x8-unorm"
  | "astc-8x8-unorm-srgb"
  | "bc1-rgba-unorm"
  | "bc1-rgba-unorm-srgb"
  | "bc2-rgba-unorm"
  | "bc2-rgba-unorm-srgb"
  | "bc3-rgba-unorm"
  | "bc3-rgba-unorm-srgb"
  | "bc4-r-snorm"
  | "bc4-r-unorm"
  | "bc5-rg-snorm"
  | "bc5-rg-unorm"
  | "bc6h-rgb-float"
  | "bc6h-rgb-ufloat"
  | "bc7-rgba-unorm"
  | "bc7-rgba-unorm-srgb"
  | "bgra8unorm"
  | "bgra8unorm-srgb"
  | "depth16unorm"
  | "depth24plus"
  | "depth24plus-stencil8"
  | "depth32float"
  | "depth32float-stencil8"
  | "eac-r11snorm"
  | "eac-r11unorm"
  | "eac-rg11snorm"
  | "eac-rg11unorm"
  | "etc2-rgb8a1unorm"
  | "etc2-rgb8a1unorm-srgb"
  | "etc2-rgb8unorm"
  | "etc2-rgb8unorm-srgb"
  | "etc2-rgba8unorm"
  | "etc2-rgba8unorm-srgb"
  | "r16float"
  | "r16sint"
  | "r16snorm"
  | "r16uint"
  | "r16unorm"
  | "r32float"
  | "r32sint"
  | "r32uint"
  | "r8sint"
  | "r8snorm"
  | "r8uint"
  | "r8unorm"
  | "rg11b10ufloat"
  | "rg16float"
  | "rg16sint"
  | "rg16snorm"
  | "rg16uint"
  | "rg16unorm"
  | "rg32float"
  | "rg32sint"
  | "rg32uint"
  | "rg8sint"
  | "rg8snorm"
  | "rg8uint"
  | "rg8unorm"
  | "rgb10a2uint"
  | "rgb10a2unorm"
  | "rgb9e5ufloat"
  | "rgba16float"
  | "rgba16sint"
  | "rgba16snorm"
  | "rgba16uint"
  | "rgba16unorm"
  | "rgba32float"
  | "rgba32sint"
  | "rgba32uint"
  | "rgba8sint"
  | "rgba8snorm"
  | "rgba8uint"
  | "rgba8unorm"
  | "rgba8unorm-srgb"
  | "stencil8";
type GPUTextureSampleType =
  | "depth"
  | "float"
  | "sint"
  | "uint"
  | "unfilterable-float";
type GPUTextureUsageFlags = number;
type GPUTextureViewDimension =
  | "1d"
  | "2d"
  | "2d-array"
  | "3d"
  | "cube"
  | "cube-array";
type GPUVertexFormat =
  | "float16"
  | "float16x2"
  | "float16x4"
  | "float32"
  | "float32x2"
  | "float32x3"
  | "float32x4"
  | "sint16"
  | "sint16x2"
  | "sint16x4"
  | "sint32"
  | "sint32x2"
  | "sint32x3"
  | "sint32x4"
  | "sint8"
  | "sint8x2"
  | "sint8x4"
  | "snorm10-10-10-2"
  | "snorm16"
  | "snorm16x2"
  | "snorm16x4"
  | "snorm8"
  | "snorm8x2"
  | "snorm8x4"
  | "uint16"
  | "uint16x2"
  | "uint16x4"
  | "uint32"
  | "uint32x2"
  | "uint32x3"
  | "uint32x4"
  | "uint8"
  | "uint8x2"
  | "uint8x4"
  | "unorm10-10-10-2"
  | "unorm16"
  | "unorm16x2"
  | "unorm16x4"
  | "unorm8"
  | "unorm8x2"
  | "unorm8x4"
  | "unorm8x4-bgra";
type GPUVertexStepMode = "instance" | "vertex";
type GamepadHapticEffectType = "dual-rumble" | "trigger-rumble";
type GamepadHapticsResult = "complete" | "preempted";
type GamepadMappingType = "" | "standard" | "xr-standard";
type GlobalCompositeOperation =
  | "color"
  | "color-burn"
  | "color-dodge"
  | "copy"
  | "darken"
  | "destination-atop"
  | "destination-in"
  | "destination-out"
  | "destination-over"
  | "difference"
  | "exclusion"
  | "hard-light"
  | "hue"
  | "lighten"
  | "lighter"
  | "luminosity"
  | "multiply"
  | "overlay"
  | "saturation"
  | "screen"
  | "soft-light"
  | "source-atop"
  | "source-in"
  | "source-out"
  | "source-over"
  | "xor";
type HardwareAcceleration =
  | "no-preference"
  | "prefer-hardware"
  | "prefer-software";
type HeadersInit = [string, string][] | Record<string, string> | Headers;
interface IdleRequestCallback {
  (deadline: IdleDeadline): void;
}
type ImageBitmapSource = CanvasImageSource | Blob | ImageData;
type ImageBufferSource = AllowSharedBufferSource | ReadableStream;
type ImageDataArray = Uint8ClampedArray<ArrayBuffer>;
type ImageSmoothingQuality = "high" | "low" | "medium";
type KeyFormat =
  | "jwk"
  | "pkcs8"
  | "raw"
  | "raw-private"
  | "raw-public"
  | "raw-secret"
  | "raw-seed"
  | "spki";
type KeyUsage =
  | "decapsulateBits"
  | "decapsulateKey"
  | "decrypt"
  | "deriveBits"
  | "deriveKey"
  | "encapsulateBits"
  | "encapsulateKey"
  | "encrypt"
  | "sign"
  | "unwrapKey"
  | "verify"
  | "wrapKey";
type OnErrorEventHandler = OnErrorEventHandlerNonNull | null;
interface OnErrorEventHandlerNonNull {
  (
    event: Event | string,
    source?: string,
    lineno?: number,
    colno?: number,
    error?: Error,
  ): any;
}
type OscillatorType = "custom" | "sawtooth" | "sine" | "square" | "triangle";
/**
 * An omitted `real` or `imag` is a zero sequence of the other length.
 * @throws {@link DOMException} `IndexSizeError` when both `real` and `imag`
 * are present and their lengths differ, or when fewer than two coefficients
 * remain.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PeriodicWave)
 */
interface PeriodicWave {
}
declare var PeriodicWave: {
  prototype: PeriodicWave;
  new(context: BaseAudioContext, options?: PeriodicWaveOptions): PeriodicWave;
};

type PredefinedColorSpace = "display-p3" | "srgb";
type CanvasToneMappingMode = "extended" | "standard";
type PresentationStyle = "attachment" | "inline" | "unspecified";
interface QueuingStrategySize<T = any> {
  (chunk: T): number;
}
type ReadableStreamReadResult<T> =
  | ReadableStreamReadValueResult<T>
  | ReadableStreamReadDoneResult<T>;
interface ReadableStreamReadValueResult<T> {
  done: false;
  value: T;
}
interface ReadableStreamReadDoneResult<T> {
  done: true;
  value: T | undefined;
}
type ReadableStreamType = "bytes" | "owning";
type RenderingContext =
  | OffscreenCanvasRenderingContext2D
  | ImageBitmapRenderingContext
  | WebGLRenderingContext
  | WebGL2RenderingContext
  | GPUCanvasContext;
type RequestCache =
  | "default"
  | "force-cache"
  | "no-cache"
  | "no-store"
  | "only-if-cached"
  | "reload";
type RequestCredentials = "include" | "omit" | "same-origin";
type RequestInfo = Request | string;
type RequestPriority = "auto" | "high" | "low";
type RequestRedirect = "error" | "follow" | "manual";
type ResponseType =
  | "basic"
  | "cors"
  | "default"
  | "error"
  | "opaque"
  | "opaqueredirect";
type TimerHandler = string | Function;
type TouchType = "direct" | "stylus";
type Transferable =
  | OffscreenCanvas
  | ImageBitmap
  | MessagePort
  | ReadableStream
  | WritableStream
  | TransformStream
  | AudioData
  | VideoFrame
  | ArrayBuffer;
interface TransformerStartCallback<O> {
  (controller: TransformStreamDefaultController<O>): any;
}
interface UnderlyingSinkStartCallback {
  (controller: WritableStreamDefaultController): any;
}
interface UnderlyingSourceCancelCallback {
  (reason?: any): void | PromiseLike<void>;
}
interface UnderlyingSourcePullCallback<R> {
  (controller: ReadableStreamController<R>): void | PromiseLike<void>;
}
type ReadableStreamController<T> =
  | ReadableStreamDefaultController<T>
  | ReadableByteStreamController;
interface UnderlyingSourceStartCallback<R> {
  (controller: ReadableStreamController<R>): any;
}
type VideoPixelFormat =
  | "BGRA"
  | "BGRX"
  | "I420"
  | "I420A"
  | "I422"
  | "I444"
  | "NV12"
  | "RGBA"
  | "RGBX";
type VideoColorPrimaries =
  | "bt2020"
  | "bt470bg"
  | "bt709"
  | "smpte170m"
  | "smpte432";
type VideoMatrixCoefficients =
  | "bt2020-ncl"
  | "bt470bg"
  | "bt709"
  | "rgb"
  | "smpte170m";
type VideoTransferCharacteristics =
  | "bt709"
  | "hlg"
  | "iec61966-2-1"
  | "linear"
  | "pq"
  | "smpte170m";
type AlphaOption = "discard" | "keep";
/**
 * The **`WGSLLanguageFeatures`** interface of the WebGPU API is a setlike object that reports the WGSL language extensions supported by the WebGPU implementation.
 * Available only in secure contexts.
 *
 * @throws {@link TypeError} Illegal constructor.
 * @throws {@link TypeError} When a method's `this` is not a `WGSLLanguageFeatures`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WGSLLanguageFeatures)
 */
interface WGSLLanguageFeatures {
  forEach(
    callbackfn: (
      value: string,
      key: string,
      parent: WGSLLanguageFeatures,
    ) => void,
    thisArg?: any,
  ): void;
}
declare var WGSLLanguageFeatures: {
  prototype: WGSLLanguageFeatures;
  new(): WGSLLanguageFeatures;
};
interface WGSLLanguageFeatures extends ReadonlySet<string> {
}
interface Window extends EventTarget {
  /**
   * The **`Window.self`** read-only property returns the window itself, as a
   * WindowProxy. It can be used with dot notation on a window object (that is,
   * window.self) or standalone (self). The advantage of the standalone notation
   * is that a similar notation exists for non-window contexts, such as in Web
   * Workers. By using self, you can refer to the global scope in a way that will
   * work not only in a window context (self will resolve to window.self) but also
   * in a worker context (self will then resolve to WorkerGlobalScope.self).
   *
   * This realm's `self` is the same object as `globalThis`. Assignment does not
   * replace it. There is no `window` binding.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/self)
   */
  readonly self: Window & typeof globalThis;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/addEventListener)
   */
  addEventListener<K extends keyof GlobalEventMap>(
    type: K,
    callback: (this: typeof globalThis, ev: GlobalEventMap[K]) => any,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    callback: EventListenerOrEventListenerObject | null,
    options?: AddEventListenerOptions | boolean,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/removeEventListener)
   */
  removeEventListener<K extends keyof GlobalEventMap>(
    type: K,
    callback: (this: typeof globalThis, ev: GlobalEventMap[K]) => any,
    options?: boolean | EventListenerOptions,
  ): void;
  removeEventListener(
    type: string,
    callback: EventListenerOrEventListenerObject | null,
    options?: EventListenerOptions | boolean,
  ): void;
}
type WorkerType = "classic" | "module";
type URLPatternInput = string | URLPatternInit;
type BlobPart = BufferSource | Blob | string;
interface UnderlyingDefaultSource<R = any> {
  cancel?: UnderlyingSourceCancelCallback;
  pull?: (
    controller: ReadableStreamDefaultController<R>,
  ) => void | PromiseLike<void>;
  start?: (controller: ReadableStreamDefaultController<R>) => any;
  type?: undefined;
}
interface QueuingStrategyInit {
  highWaterMark: number;
}
type CompressionFormat = "brotli" | "deflate" | "deflate-raw" | "gzip";
interface VideoDecoderSupport {
  config?: VideoDecoderConfig;
  supported?: boolean;
}
interface AudioDecoderSupport {
  config?: AudioDecoderConfig;
  supported?: boolean;
}
interface MediaQueryListEventInit extends EventInit {
  matches?: boolean;
  media?: string;
}
/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventListener)
 */
interface EventListener {
  (evt: Event): void;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventListenerObject)
 */
interface EventListenerObject {
  handleEvent(object: Event): void;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventListenerOptions)
 */
interface EventListenerOptions {
  capture?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AddEventListenerOptions)
 */
interface AddEventListenerOptions extends EventListenerOptions {
  once?: boolean;
  passive?: boolean;
  signal?: AbortSignal;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/FontFace) */
type BinaryData = ArrayBuffer | ArrayBufferView;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/importKey) */
interface JsonWebKey {
  alg?: string;
  crv?: string;
  d?: string;
  dp?: string;
  dq?: string;
  e?: string;
  ext?: boolean;
  k?: string;
  key_ops?: string[];
  kty?: string;
  n?: string;
  oth?: Array<{ d?: string; r?: string; t?: string }>;
  p?: string;
  priv?: string;
  pub?: string;
  q?: string;
  qi?: string;
  use?: string;
  x?: string;
  y?: string;
}

/**
 * The Yuzuko namespace. `Yuzuko` is one {@link EventTarget} for the process. A
 * menu selection dispatches `menuclick` here. Web-standard objects are not
 * constructed from this namespace.
 */
declare namespace Yuzuko {
  /**
   * Options for {@link Window}.
   *
   * Lengths are CSS pixels. An omitted `width` or `height` is 1280 or 720.
   * An omitted position centers the frame on the primary monitor, or uses
   * `0, 0` when no monitor exists. Setting only one of `x` or `y` uses `0`
   * for the other.
   */
  interface WindowOptions {
    /** Initial client width in CSS pixels. @defaultValue 1280 */
    width?: number;

    /** Initial client height in CSS pixels. @defaultValue 720 */
    height?: number;

    /**
     * Initial OS window title.
     *
     * Read and write the live title on {@link WindowSurface.title}.
     *
     * @defaultValue `"yuzuko"`, or the package `name` when that config is found
     */
    title?: string;

    /**
     * Whether the OS window can be resized.
     *
     * Assigning {@link Window.resizable} updates the live window.
     *
     * @defaultValue false
     */
    resizable?: boolean;

    /** Frame origin on the X axis, in CSS pixels. Positive is to the right. */
    x?: number;

    /** Frame origin on the Y axis, in CSS pixels. Positive is downward. */
    y?: number;

    /**
     * Keep the window above normal windows.
     *
     * @defaultValue false
     */
    alwaysOnTop?: boolean;

    /**
     * Whether the OS window has a title bar and borders.
     *
     * Creation only. The live window does not accept a later change.
     *
     * @defaultValue true
     */
    decorations?: boolean;

    /**
     * Whether the window is focused when it opens.
     *
     * Creation only. `false` skips the initial focus. It does not create a
     * separate non-activating panel.
     *
     * @defaultValue true
     */
    active?: boolean;

    /**
     * Whether the OS window is shown.
     *
     * `false` creates the window hidden until {@link Window.show}.
     *
     * @defaultValue true
     */
    visible?: boolean;

    /**
     * Whether the window opens maximized.
     *
     * This is not fullscreen.
     *
     * @defaultValue false
     */
    maximized?: boolean;

    /** Minimum client width in CSS pixels. Unset when omitted. */
    minWidth?: number;

    /** Minimum client height in CSS pixels. Unset when omitted. */
    minHeight?: number;

    /**
     * Maximum client width in CSS pixels.
     *
     * Unset when omitted. When only one maximum is set, the OS limit for the
     * other edge is 100000 CSS pixels.
     */
    maxWidth?: number;

    /** Maximum client height in CSS pixels. See {@link WindowOptions.maxWidth}. */
    maxHeight?: number;

    /**
     * Ask the OS to composite the window's alpha.
     *
     * Creation only. Unpainted pixels and the area outside the fitted bitmap
     * are clear. macOS clears the window background. Windows uses the Desktop
     * Window Manager. Wayland and X11 need a compositor.
     *
     * @defaultValue false
     */
    transparent?: boolean;
  }

  /**
   * Events dispatched on a {@link Window}.
   *
   * Pointer, mouse, touch, and drag events target {@link Window.surface} and
   * propagate through the window. Key, IME, wheel, focus, blur, resize,
   * close, and `menuclick` target the window only. `focus` and `blur` do not
   * bubble.
   */
  interface WindowEventMap {
    close: Event;
    resize: Event;
    focus: FocusEvent;
    blur: FocusEvent;
    menuclick: MenuClickEvent;
    dragenter: DragEvent;
    dragover: DragEvent;
    dragleave: DragEvent;
    drop: DragEvent;
    keydown: KeyboardEvent;
    keyup: KeyboardEvent;
    wheel: WheelEvent;
    compositionstart: CompositionEvent;
    compositionupdate: CompositionEvent;
    compositionend: CompositionEvent;
    pointerlockchange: Event;
    pointerlockerror: Event;
    pointerdown: PointerEvent;
    pointerup: PointerEvent;
    pointermove: PointerEvent;
    pointerrawupdate: PointerEvent;
    pointercancel: PointerEvent;
    pointerover: PointerEvent;
    pointerout: PointerEvent;
    pointerenter: PointerEvent;
    pointerleave: PointerEvent;
    gotpointercapture: PointerEvent;
    lostpointercapture: PointerEvent;
    touchstart: TouchEvent;
    touchmove: TouchEvent;
    touchend: TouchEvent;
    touchcancel: TouchEvent;
    mousedown: MouseEvent;
    mouseup: MouseEvent;
    mousemove: MouseEvent;
    mouseover: MouseEvent;
    mouseout: MouseEvent;
    mouseenter: MouseEvent;
    mouseleave: MouseEvent;
    click: MouseEvent;
    dblclick: MouseEvent;
    auxclick: MouseEvent;
    contextmenu: MouseEvent;
  }

  type AccessibleTriState = "true" | "false" | "mixed";

  type AccessibleLive = "off" | "polite" | "assertive";

  type AccessibleOrientation = "horizontal" | "vertical";

  /**
   * Recognized ARIA role token.
   *
   * `generic`, `none`, and `presentation` publish a generic container.
   * Any other string is still stored and published as an unknown role.
   */
  type AccessibleRole =
    | "alert"
    | "alertdialog"
    | "application"
    | "article"
    | "banner"
    | "blockquote"
    | "button"
    | "caption"
    | "cell"
    | "checkbox"
    | "code"
    | "columnheader"
    | "combobox"
    | "complementary"
    | "contentinfo"
    | "definition"
    | "dialog"
    | "directory"
    | "document"
    | "emphasis"
    | "feed"
    | "figure"
    | "form"
    | "generic"
    | "grid"
    | "gridcell"
    | "group"
    | "heading"
    | "image"
    | "img"
    | "link"
    | "list"
    | "listbox"
    | "listitem"
    | "log"
    | "main"
    | "marquee"
    | "math"
    | "menu"
    | "menubar"
    | "menuitem"
    | "menuitemcheckbox"
    | "menuitemradio"
    | "meter"
    | "navigation"
    | "none"
    | "note"
    | "option"
    | "paragraph"
    | "presentation"
    | "progressbar"
    | "radio"
    | "radiogroup"
    | "region"
    | "row"
    | "rowgroup"
    | "rowheader"
    | "scrollbar"
    | "search"
    | "searchbox"
    | "separator"
    | "slider"
    | "spinbutton"
    | "status"
    | "strong"
    | "switch"
    | "tab"
    | "table"
    | "tablist"
    | "tabpanel"
    | "term"
    | "textbox"
    | "time"
    | "timer"
    | "toolbar"
    | "tooltip"
    | "tree"
    | "treegrid"
    | "treeitem"
    | "window";

  /**
   * Role token on a {@link ComputedAccessibleNode}.
   *
   * `"unknown"` is the published role when the authored token is not
   * recognized. It is not an {@link AccessibleRole}.
   */
  type ComputedAccessibleRole = AccessibleRole | "unknown";

  /**
   * `accessiblesetvalue` dispatched on an {@link AccessibleNode}.
   *
   * There is no constructor. The event is a {@link CustomEvent} whose
   * `detail` is the requested finite number, or `null` when the request has
   * no number. The event does not change `valueNow` or `valueText`.
   */
  interface AccessibleSetValueEvent extends CustomEvent<number | null> {}

  /** Events dispatched on an {@link AccessibleNode}. */
  interface AccessibleNodeEventMap {
    accessibleclick: Event;
    accessiblecontextmenu: Event;
    accessibledecrement: Event;
    accessiblefocus: Event;
    accessibleincrement: Event;
    accessiblescrollintoview: Event;
    accessiblesetvalue: AccessibleSetValueEvent;
  }

  /**
   * A virtual accessibility node.
   *
   * This is the Accessibility Object Model Phase 3 draft, attached to a
   * {@link WindowSurface} because there is no document. It is not on `globalThis`.
   * A dedicated worker does not have it. `parent` and the sibling getters
   * read the authored tree. The published tree is a
   * {@link ComputedAccessibleNode}.
   *
   * Assistive-technology actions bubble through that tree and are not
   * cancelable. They do not bubble to the window. `dispatchEvent` stays
   * single-target. Each event has an `on*` attribute on the prototype. The
   * attribute starts as `null`. Assigning a function registers it as a
   * listener and replaces the previous handler. Assigning `null`,
   * `undefined`, or any other value removes the handler.
   *
   * `role`, `name`, `description`, `roleDescription`, and `valueText` use
   * `ToString`. `null` or `undefined` clears them. `checked` and `pressed`
   * are `"true"`, `"false"`, or `"mixed"`. `disabled`, `expanded`, `hidden`,
   * `selected`, `busy`, `modal`, `required`, `readOnly`, `multiselectable`,
   * and `multiline` are booleans or `null`. `valueNow`, `valueMin`, and
   * `valueMax` are finite numbers or `null`. Counts and indexes are IDL
   * `long` values or `null`. `role` is an {@link AccessibleRole} or any
   * other string. `live` and `orientation` are the tokens below.
   * `focusable` defaults to `false`.
   *
   * Offsets are CSS pixel lengths. The getter returns `null` or a string
   * such as `"30px"`. The setter accepts `null`, `undefined`, a finite
   * number, or a string that is a bare number or a `px` length.
   */
  class AccessibleNode extends EventTarget {
    /** Creates a node that is not attached to a window. */
    constructor();

    /**
     * Appends `node` and detaches it from its previous parent.
     *
     * @throws {@link TypeError} When `node` is not an `AccessibleNode`, or
     * when the argument is missing.
     * @throws {@link DOMException} `HierarchyRequestError` when `node` is an
     * ancestor, or when it is the accessible root.
     */
    appendChild(node: AccessibleNode): AccessibleNode;

    /**
     * Inserts `node` before `child`. `null` or `undefined` appends.
     *
     * `insertBefore(node, node)` keeps `node` in place when it is already a
     * child.
     *
     * @throws {@link TypeError} When `node` is not an `AccessibleNode`, or
     * when `node` is missing.
     * @throws {@link DOMException} `NotFoundError` when `child` is not a child.
     * @throws {@link DOMException} `HierarchyRequestError` when `node` is an
     * ancestor, or when it is the accessible root.
     */
    insertBefore(
      node: AccessibleNode,
      child?: AccessibleNode | null,
    ): AccessibleNode;

    /**
     * Replaces `child` with `node` and returns `child`.
     *
     * When `node` and `child` are the same child, the tree does not change.
     *
     * @throws {@link TypeError} When either value is not an `AccessibleNode`,
     * or when an argument is missing.
     * @throws {@link DOMException} `NotFoundError` when `child` is not a child.
     * @throws {@link DOMException} `HierarchyRequestError` when `node` is an
     * ancestor, or when it is the accessible root.
     */
    replaceChild(node: AccessibleNode, child: AccessibleNode): AccessibleNode;

    /**
     * Removes `node` and returns it.
     *
     * @throws {@link TypeError} When `node` is not an `AccessibleNode`, or
     * when the argument is missing.
     * @throws {@link DOMException} `NotFoundError` when `node` is not a child.
     */
    removeChild(node: AccessibleNode): AccessibleNode;

    /**
     * Moves accessible focus to this node.
     *
     * This does not move operating-system focus and does not dispatch
     * `focus`, `blur`, or `accessiblefocus`.
     *
     * @throws {@link DOMException} `InvalidStateError` when the node is not
     * focusable, is not connected to a root, or its window is closed.
     */
    focus(): void;

    /**
     * ARIA role token. `null` when unset. `""` when set to an empty string.
     *
     * {@link AccessibleRole} is the recognized set. Any other string is
     * stored and published as an unknown role.
     */
    role: AccessibleRole | (string & {}) | null;

    /** Accessible name. There is no `label` property. */
    name: string | null;

    /** Accessible description. */
    description: string | null;

    /** Author role description. */
    roleDescription: string | null;

    /** Value text. This does not clear `valueNow`. */
    valueText: string | null;

    /**
     * Checked state.
     *
     * @throws {@link TypeError} When the value is not `true`, `false`,
     * `mixed`, `null`, or `undefined`.
     */
    checked: AccessibleTriState | boolean | null;

    /**
     * Pressed state.
     *
     * @throws {@link TypeError} When the value is not `true`, `false`,
     * `mixed`, `null`, or `undefined`.
     */
    pressed: AccessibleTriState | boolean | null;

    /** `null` clears the flag. */
    disabled: boolean | null;

    /** `null` clears the state. `false` is collapsed. */
    expanded: boolean | null;

    /** `null` clears the flag. */
    hidden: boolean | null;

    /** `null` clears the state. `false` is unselected. */
    selected: boolean | null;

    /** `null` clears the flag. */
    busy: boolean | null;

    /** `null` clears the flag. */
    modal: boolean | null;

    /** `null` clears the flag. */
    required: boolean | null;

    /** `null` clears the flag. */
    readOnly: boolean | null;

    /** `null` clears the flag. */
    multiselectable: boolean | null;

    /**
     * When `true`, a `textbox` is published as a multiline text input.
     *
     * `null` clears it.
     */
    multiline: boolean | null;

    /**
     * Current numeric value.
     *
     * @throws {@link TypeError} When the value is not finite.
     */
    valueNow: number | null;

    /**
     * Minimum numeric value.
     *
     * @throws {@link TypeError} When the value is not finite.
     */
    valueMin: number | null;

    /**
     * Maximum numeric value.
     *
     * @throws {@link TypeError} When the value is not finite.
     */
    valueMax: number | null;

    /** `null` clears the count. A negative count is stored and not published. */
    colCount: number | null;

    /** `null` clears the count. */
    rowCount: number | null;

    /** One-based column index, or `null`. `0` stays `0`. */
    colIndex: number | null;

    /** `null` clears the span. */
    colSpan: number | null;

    /** One-based row index, or `null`. `0` stays `0`. */
    rowIndex: number | null;

    /** `null` clears the span. */
    rowSpan: number | null;

    /** One-based level, or `null`. `0` stays `0`. */
    level: number | null;

    /** `null` clears the set size. */
    setSize: number | null;

    /** One-based position in the set, or `null`. `0` stays `0`. */
    posInSet: number | null;

    /**
     * Live-region politeness.
     *
     * @throws {@link TypeError} When the value is not a live token, `null`,
     * or `undefined`.
     */
    live: AccessibleLive | null;

    /**
     * Widget orientation.
     *
     * @throws {@link TypeError} When the value is not an orientation token,
     * `null`, or `undefined`.
     */
    orientation: AccessibleOrientation | null;

    /** @defaultValue false */
    focusable: boolean;

    /**
     * Horizontal offset in CSS pixels, or `null`.
     *
     * @throws {@link TypeError} When the value is not a finite number or a
     * `px` length.
     */
    offsetLeft: string | number | null;

    /**
     * Vertical offset in CSS pixels, or `null`.
     *
     * @throws {@link TypeError} When the value is not a finite number or a
     * `px` length.
     */
    offsetTop: string | number | null;

    /**
     * Width in CSS pixels, or `null`.
     *
     * @throws {@link TypeError} When the value is not a finite number or a
     * `px` length.
     */
    offsetWidth: string | number | null;

    /**
     * Height in CSS pixels, or `null`.
     *
     * @throws {@link TypeError} When the value is not a finite number or a
     * `px` length.
     */
    offsetHeight: string | number | null;

    /**
     * Ancestor the offsets are relative to, or `null` for the parent.
     *
     * @throws {@link TypeError} When the value is not an `AccessibleNode`.
     * @throws {@link DOMException} `HierarchyRequestError` when the node is
     * not a strict ancestor.
     */
    offsetParent: AccessibleNode | null;

    /** Parent in the authored tree, or `null` for a root or a disconnected node. */
    readonly parent: AccessibleNode | null;

    /** First authored child, or `null`. */
    readonly firstChild: AccessibleNode | null;

    /** Last authored child, or `null`. */
    readonly lastChild: AccessibleNode | null;

    /** Previous authored sibling, or `null`. */
    readonly previousSibling: AccessibleNode | null;

    /** Next authored sibling, or `null`. */
    readonly nextSibling: AccessibleNode | null;

    /** Listener for `accessibleclick`. */
    onaccessibleclick: ((this: AccessibleNode, ev: Event) => any) | null;
    /** Listener for `accessiblecontextmenu`. */
    onaccessiblecontextmenu: ((this: AccessibleNode, ev: Event) => any) | null;
    /** Listener for `accessibledecrement`. */
    onaccessibledecrement: ((this: AccessibleNode, ev: Event) => any) | null;
    /** Listener for `accessiblefocus`. */
    onaccessiblefocus: ((this: AccessibleNode, ev: Event) => any) | null;
    /** Listener for `accessibleincrement`. */
    onaccessibleincrement: ((this: AccessibleNode, ev: Event) => any) | null;
    /** Listener for `accessiblescrollintoview`. */
    onaccessiblescrollintoview:
      | ((this: AccessibleNode, ev: Event) => any)
      | null;
    /** Listener for `accessiblesetvalue`. */
    onaccessiblesetvalue:
      | ((this: AccessibleNode, ev: AccessibleSetValueEvent) => any)
      | null;

    addEventListener<K extends keyof AccessibleNodeEventMap>(
      type: K,
      listener: (this: AccessibleNode, ev: AccessibleNodeEventMap[K]) => any,
      options?: boolean | AddEventListenerOptions,
    ): void;
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | AddEventListenerOptions,
    ): void;
    removeEventListener<K extends keyof AccessibleNodeEventMap>(
      type: K,
      listener: (this: AccessibleNode, ev: AccessibleNodeEventMap[K]) => any,
      options?: boolean | EventListenerOptions,
    ): void;
    removeEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | EventListenerOptions,
    ): void;
  }

  /**
   * One node of the published accessibility tree.
   *
   * This is the computed view from
   * {@link Window.getComputedAccessibleNode}. There is no public constructor.
   * It is not an `EventTarget` and it is not on `globalThis`. A dedicated
   * worker does not have it. Reads keep the snapshot until `ensureUpToDate`
   * or another `getComputedAccessibleNode` for that window.
   *
   * The synthetic window node is included. It is not an `AccessibleNode`.
   * The author root's `parent` is that window node. `role` is the published
   * token, so an unknown author role is `"unknown"` and `img` is `"image"`.
   * Indexes are the published zero-based values. Offsets are local CSS pixel
   * strings.
   *
   * @throws {@link TypeError} Illegal constructor.
   */
  class ComputedAccessibleNode {
    /** @throws {@link TypeError} Illegal constructor. */
    constructor();

    /**
     * Replaces this window's snapshot and resolves `undefined`.
     *
     * A node that has left the tree keeps this object. After the snapshot,
     * its string and boolean properties are `null`, `focusable` is `false`,
     * and its links are `null`.
     *
     * @throws {@link TypeError} `illegal invocation` when `this` is not a
     * `ComputedAccessibleNode`. The promise rejects.
     * @throws {@link DOMException} `InvalidStateError` when the window is
     * closed. The promise rejects with `The window is closed.`
     */
    ensureUpToDate(): Promise<void>;

    /** Published role, or `null` when this node has left the tree. */
    readonly role: ComputedAccessibleRole | null;

    /** Published name, or `null` when it was omitted. `""` stays empty. */
    readonly name: string | null;

    /** Published description, or `null`. */
    readonly description: string | null;

    /** Published role description, or `null`. */
    readonly roleDescription: string | null;

    /** Published value text, or `null`. */
    readonly valueText: string | null;

    /** Published checked state, or `null` when pressed was published instead. */
    readonly checked: AccessibleTriState | null;

    /** Published pressed state, or `null` when checked was published instead. */
    readonly pressed: AccessibleTriState | null;

    /** `true` when disabled was published, otherwise `null`. */
    readonly disabled: true | null;

    /** Published expanded state, including `false`, or `null`. */
    readonly expanded: boolean | null;

    /** `true` when hidden was published, otherwise `null`. */
    readonly hidden: true | null;

    /** Published selected state, including `false`, or `null`. */
    readonly selected: boolean | null;

    /** `true` when busy was published, otherwise `null`. */
    readonly busy: true | null;

    /** `true` when modal was published, otherwise `null`. */
    readonly modal: true | null;

    /** `true` when required was published, otherwise `null`. */
    readonly required: true | null;

    /** `true` when read-only was published, otherwise `null`. */
    readonly readOnly: true | null;

    /** `true` when multiselectable was published, otherwise `null`. */
    readonly multiselectable: true | null;

    /**
     * `true` when this text box is published as a multiline text input.
     * Otherwise `null`.
     */
    readonly multiline: true | null;

    /** Published current value, or `null`. */
    readonly valueNow: number | null;

    /** Published minimum, or `null`. */
    readonly valueMin: number | null;

    /** Published maximum, or `null`. */
    readonly valueMax: number | null;

    /** Published column count. `0` stays `0`. A negative count is `null`. */
    readonly colCount: number | null;

    /** Published row count. `0` stays `0`. A negative count is `null`. */
    readonly rowCount: number | null;

    /** Published zero-based column index. An authored `1` is `0`. */
    readonly colIndex: number | null;

    /** Published column span. `0` stays `0`. A negative span is `null`. */
    readonly colSpan: number | null;

    /** Published zero-based row index. An authored `1` is `0`. */
    readonly rowIndex: number | null;

    /** Published row span. `0` stays `0`. A negative span is `null`. */
    readonly rowSpan: number | null;

    /** Published zero-based level. An authored `1` is `0`. */
    readonly level: number | null;

    /** Published set size. `0` stays `0`. A negative size is `null`. */
    readonly setSize: number | null;

    /** Published zero-based position. An authored `1` is `0`. */
    readonly posInSet: number | null;

    /** Published live token, or `null`. */
    readonly live: AccessibleLive | null;

    /** Published orientation, or `null`. */
    readonly orientation: AccessibleOrientation | null;

    /**
     * Published focusable state.
     *
     * @defaultValue false
     */
    readonly focusable: boolean;

    /** Local CSS pixel offset, such as `"0px"`, or `null` outside the tree. */
    readonly offsetLeft: string | null;

    /** Local CSS pixel offset, such as `"0px"`, or `null` outside the tree. */
    readonly offsetTop: string | null;

    /** Local CSS pixel length, such as `"0px"`, or `null` outside the tree. */
    readonly offsetWidth: string | null;

    /** Local CSS pixel length, such as `"0px"`, or `null` outside the tree. */
    readonly offsetHeight: string | null;

    /** Computed offset parent when that node is a strict ancestor, or `null`. */
    readonly offsetParent: ComputedAccessibleNode | null;

    /** Parent in the published tree, or `null`. */
    readonly parent: ComputedAccessibleNode | null;

    /** First published child, or `null`. */
    readonly firstChild: ComputedAccessibleNode | null;

    /** Last published child, or `null`. */
    readonly lastChild: ComputedAccessibleNode | null;

    /** Previous published sibling, or `null`. */
    readonly previousSibling: ComputedAccessibleNode | null;

    /** Next published sibling, or `null`. */
    readonly nextSibling: ComputedAccessibleNode | null;
  }

  /**
   * One file filter for {@link Window.pickFiles}.
   */
  interface FileFilter {
    /**
     * Label shown for this filter on Windows and Linux.
     *
     * macOS does not show a separate choice for each name. Omitted or
     * empty uses `All files` when an extension is `*`, and otherwise the
     * extensions joined by `, `.
     */
    name?: string;

    /**
     * Extensions without a leading dot.
     *
     * A token that is exactly `*` selects every file. It may sit beside
     * other extensions in this filter, and this filter may sit beside
     * other filters. macOS unites every extension into one list, and
     * allows every file when any filter is `*`.
     */
    extensions: string[];
  }

  /**
   * Options for {@link Window.pickFiles}.
   *
   * `mode` selects an open dialog, a save dialog, or a directory dialog.
   * Every accepted dialog returns `string[] | null`.
   */
  interface FilePickerOptions {
    /**
     * Which dialog to show.
     *
     * `"open"` selects existing files. `"save"` asks for one file name.
     * `"directory"` selects one directory and can create one. Any other
     * value throws `TypeError`.
     *
     * @defaultValue "open"
     */
    mode?: "open" | "save" | "directory";

    /**
     * Select more than one file. Only `"open"` accepts this.
     *
     * @defaultValue false
     */
    multiple?: boolean;

    /**
     * Filters for `"open"` and `"save"`. Omitted accepts every file.
     * `"directory"` rejects this field.
     */
    filters?: FileFilter[];

    /**
     * Initial file name for `"save"`. A path separator or NUL is rejected.
     * `.` is a file name. Other modes reject this field.
     */
    suggestedName?: string;
  }

  /**
   * One native window.
   *
   * Startup does not open a window. Each `new Yuzuko.Window()` opens one.
   * `YUZUKO_HEADLESS=1` and `yuzuko test` skip OS window creation. A headless
   * window still runs its drawing buffer and animation frames at 60 Hz. A
   * dedicated worker has no `Window`.
   * The window cannot be transferred.
   *
   * Each event in {@link WindowEventMap} has an `on*` attribute. The
   * attribute starts as `null`. Assigning a function
   * registers it as a listener and replaces the previous handler. Assigning
   * `null`, `undefined`, or any other value removes the handler.
   *
   * @example
   * ```ts
   * const win = new Yuzuko.Window({ title: "yuzuko", width: 1280, height: 720 });
   * const ctx = win.surface.getContext("2d")!;
   * ctx.fillStyle = "black";
   * ctx.fillRect(0, 0, win.clientWidth, win.clientHeight);
   * ```
   */
  class Window extends EventTarget {
    /**
     * Opens a window.
     *
     * @param options - Size, title, and frame flags.
     * @throws {@link TypeError} When `options` is not an object, a length or
     * position is not finite, or a minimum is greater than the matching maximum.
     * `The connection to the window system was lost.` after the Wayland
     * compositor or the X server went away. Every open window has received
     * `close` by then.
     */
    constructor(options?: WindowOptions);

    /** The bitmap presented in this window. It does not follow later resizes. */
    readonly surface: WindowSurface;

    /**
     * Whether the OS window can be resized.
     *
     * @defaultValue false
     */
    resizable: boolean;

    /** Client width in CSS pixels. */
    readonly clientWidth: number;

    /** Client height in CSS pixels. */
    readonly clientHeight: number;

    /** This window's scale factor. */
    readonly devicePixelRatio: number;

    /** Client origin on the X axis, in CSS pixels. Same value as `screenLeft` and `innerX`. */
    readonly screenX: number;

    /** Client origin on the Y axis, in CSS pixels. Same value as `screenTop` and `innerY`. */
    readonly screenY: number;

    /** Alias of {@link Window.screenX}. */
    readonly screenLeft: number;

    /** Alias of {@link Window.screenY}. */
    readonly screenTop: number;

    /** Client origin on the X axis. Same value as {@link Window.screenX}. */
    readonly innerX: number;

    /** Client origin on the Y axis. Same value as {@link Window.screenY}. */
    readonly innerY: number;

    /** Frame origin on the X axis, including the title bar, in CSS pixels. */
    readonly outerX: number;

    /** Frame origin on the Y axis, including the title bar, in CSS pixels. */
    readonly outerY: number;

    /**
     * Whether the OS window is shown.
     *
     * This does not by itself change {@link WindowSurface.visibilityState}.
     */
    readonly visible: boolean;

    /**
     * Keep the window above normal windows.
     *
     * @defaultValue false
     */
    alwaysOnTop: boolean;

    /**
     * Whether the OS window has a title bar and borders.
     *
     * The value is fixed by the constructor.
     *
     * @defaultValue true
     */
    readonly decorations: boolean;

    /**
     * Whether the window took focus when it opened.
     *
     * The value is fixed by the constructor.
     *
     * @defaultValue true
     */
    readonly active: boolean;

    /**
     * Whether the window was created maximized.
     *
     * @defaultValue false
     */
    readonly maximized: boolean;

    /**
     * Whether the window composites alpha.
     *
     * The value is fixed by the constructor.
     *
     * @defaultValue false
     */
    readonly transparent: boolean;

    /** Minimum client width in CSS pixels, or `undefined` when unset. */
    readonly minWidth: number | undefined;

    /** Minimum client height in CSS pixels, or `undefined` when unset. */
    readonly minHeight: number | undefined;

    /** Maximum client width in CSS pixels, or `undefined` when unset. */
    readonly maxWidth: number | undefined;

    /** Maximum client height in CSS pixels, or `undefined` when unset. */
    readonly maxHeight: number | undefined;

    /**
     * Cursor shown over this window.
     *
     * `"none"` hides it. Any other value is a winit cursor name:
     * `"default"`, `"context-menu"`, `"help"`, `"pointer"`, `"progress"`,
     * `"wait"`, `"cell"`, `"crosshair"`, `"text"`, `"vertical-text"`,
     * `"alias"`, `"copy"`, `"move"`, `"no-drop"`, `"not-allowed"`, `"grab"`,
     * `"grabbing"`, `"e-resize"`, `"n-resize"`, `"ne-resize"`, `"nw-resize"`,
     * `"s-resize"`, `"se-resize"`, `"sw-resize"`, `"w-resize"`, `"ew-resize"`,
     * `"ns-resize"`, `"nesw-resize"`, `"nwse-resize"`, `"col-resize"`,
     * `"row-resize"`, `"all-scroll"`, `"zoom-in"`, or `"zoom-out"`.
     *
     * Matching is case-insensitive. An unrecognized name is ignored. The
     * getter returns the canonical keyword.
     *
     * @defaultValue `"default"`
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    cursor: string;

    /**
     * Runs `callback` before this window's next rendering update.
     *
     * A Canvas 2D or bitmaprenderer change is presented on the next
     * event-loop turn without this callback. Use this callback to draw on a
     * later frame.
     *
     * The period is the refresh rate of the monitor this window is on. On
     * macOS that is the screen's maximum, so a variable-refresh display runs
     * at that maximum while a frame is scheduled. Linux and Windows use the
     * monitor's current mode. Moving the window adopts the new monitor on the
     * next frame. A headless window, or a rate that cannot be read, runs at
     * 60 Hz. A rate below 10 Hz or above 1000 Hz is treated as 60 Hz. A
     * visible window starts the frame on the display refresh: the macOS
     * display link, the Windows vertical blank, or a Wayland frame callback.
     * A refresh during a running frame does not start another one. An X11
     * window and a headless window use a timer. There, if this callback is
     * still running when the next frame's deadline has passed, that next
     * frame runs one refresh period after this callback returns. The event
     * loop pumps the operating system before it.
     *
     * The main global has no `requestAnimationFrame`. Frames are not throttled
     * while the surface is hidden. After the window is closed this returns `0`
     * and does not queue `callback`. `0` is not a live handle. During `close`,
     * and during the `visibilitychange` that follows a close that proceeds,
     * the window is still open, so this still queues a callback. That callback
     * is dropped when the window is destroyed.
     *
     * @param callback - Receives the time this frame started, on the
     * `performance.now()` timeline. Every callback in the frame receives the
     * same value.
     * @returns A positive handle for {@link Window.cancelAnimationFrame}, or
     * `0` when the window is already closed.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/requestAnimationFrame)
     */
    requestAnimationFrame(callback: FrameRequestCallback): number;

    /**
     * Cancels a callback scheduled on this window.
     *
     * An unknown handle does nothing. That includes `0` and a handle whose
     * callback was already dropped because the window closed.
     *
     * @param handle - The value returned by {@link Window.requestAnimationFrame}.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/cancelAnimationFrame)
     */
    cancelAnimationFrame(handle: number): void;

    /**
     * Sets the client size in CSS pixels.
     *
     * The size is clamped to the minimum and maximum. `surface` is not resized.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    resizeTo(width: number, height: number): void;

    /**
     * Adds CSS pixels to the client size, with the same clamp as {@link Window.resizeTo}.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    resizeBy(x: number, y: number): void;

    /**
     * Moves the frame origin to `x`, `y` in CSS pixels.
     *
     * Positive `y` is downward.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    moveTo(x: number, y: number): void;

    /**
     * Moves the frame origin by `x`, `y` CSS pixels.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    moveBy(x: number, y: number): void;

    /**
     * Shows the OS window.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    show(): void;

    /**
     * Hides the OS window.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    hide(): void;

    /**
     * Focuses this window.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    focus(): void;

    /**
     * Dispatches a cancelable `close` event.
     *
     * If `preventDefault()` is not called, only this window is destroyed.
     */
    close(): void;

    /**
     * Returns the published accessibility node for `node`.
     *
     * The promise settles on a queued task, so a write made after this call
     * and before the task is included. The same published node returns the
     * same object while that object is reachable. A detached node, or a node
     * attached to another window, resolves `null`.
     *
     * @param node - An authored {@link AccessibleNode}.
     * @throws {@link TypeError} When `this` is not a `Window`, `node` is
     * missing, or `node` is not an `AccessibleNode`. These throw before a
     * promise is returned.
     * @throws {@link DOMException} `InvalidStateError` when the window is
     * closed. This throw happens before a promise is returned, and after the
     * argument checks. If the window closes before the queued task runs, the
     * promise rejects with the same exception.
     */
    getComputedAccessibleNode(
      node: AccessibleNode,
    ): Promise<ComputedAccessibleNode | null>;

    /**
     * A `MediaQueryList` for this window's CSS size, `devicePixelRatio`, and
     * display preferences.
     *
     * The query understands `screen` and `all`, `not` / `and` / `or`, comma
     * lists, `min-` and `max-` prefixes, and level 4 ranges for `width`,
     * `height`, `resolution`, and `device-pixel-ratio`. Also recognized:
     * `orientation`, `color-gamut` (`srgb`, `p3`, `rec2020`),
     * `prefers-color-scheme`, `prefers-reduced-motion`, `prefers-contrast`,
     * and `pointer`. `pointer` is `fine`. `hover`, `any-pointer`, and
     * `scripting` do not match. An unknown feature or a broken query does not
     * match.
     *
     * On macOS, `color-gamut: p3` matches when the main display can represent
     * Display P3. Other platforms report `srgb`. `rec2020` does not match.
     * `prefers-color-scheme` follows the window theme. On macOS,
     * `prefers-reduced-motion: reduce` follows the Reduce Motion setting, and
     * `prefers-contrast` is `more` when Increase Contrast is on. On Windows,
     * `prefers-reduced-motion: reduce` matches when Animation effects is off,
     * `prefers-contrast` is `more` while a contrast theme is on, and the
     * scheme before a window reports its theme is the apps mode. `less` and
     * `custom` do not match. Linux reports `no-preference` for those two
     * features and uses the winit theme when a window exists.
     *
     * A dedicated worker has no `matchMedia`.
     *
     * @param query - The media query text. `media` on the result is this string.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/matchMedia)
     */
    matchMedia(query: string): MediaQueryList;

    /**
     * Shows a native modal dialog with one accept button.
     *
     * The button label starts as `OK`. {@link setDialogLabels} replaces it
     * on macOS and Linux. Windows uses `MessageBox`, so that button stays in
     * the operating-system language.
     *
     * `message` is converted with `ToString`. There is no global `alert` and
     * no `<dialog>`. Linux uses GTK 3 and does not parent the dialog to the
     * winit window.
     *
     * @throws {@link DOMException} `NotSupportedError` when the process is
     * headless, including `YUZUKO_HEADLESS=1` and `yuzuko test`.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    alert(message?: any): void;

    /**
     * Shows a native modal dialog with an accept button and a cancel button.
     *
     * The labels start as `OK` and `Cancel`. {@link setDialogLabels} replaces
     * them on macOS and Linux. Windows uses `MessageBox`, so those buttons
     * stay in the operating-system language.
     *
     * @returns `true` when the user chooses the accept button.
     * @throws {@link DOMException} `NotSupportedError` when the process is
     * headless, including `YUZUKO_HEADLESS=1` and `yuzuko test`.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    confirm(message?: any): boolean;

    /**
     * Shows a native modal dialog with a text field, an accept button, and a
     * cancel button.
     *
     * The labels start as `OK` and `Cancel`. {@link setDialogLabels} replaces
     * them. Windows draws this dialog itself, so the labels apply there too.
     *
     * @param message - Converted with `ToString`.
     * @param defaultValue - The initial field text. An omitted value is `""`.
     * @returns The entered string, `""` when the field is cleared and accepted,
     * or `null` when cancelled.
     * @throws {@link DOMException} `NotSupportedError` when the process is
     * headless, including `YUZUKO_HEADLESS=1` and `yuzuko test`.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    prompt(message?: any, defaultValue?: string): string | null;

    /**
     * Shows a native modal open, save, or directory dialog.
     *
     * `mode` defaults to `"open"`. `"save"` asks for one file name.
     * `"directory"` selects one directory and can create one. Each of those,
     * and `"open"` with `multiple: false`, returns a one-element array.
     * Cancelling, or accepting an empty selection, returns `null`.
     * `filters` selects extensions for `"open"` and `"save"`. An extension
     * has no leading dot. `*` means every file and may be its own filter
     * beside other filters. macOS unites every extension into one
     * allowed-type list. If any filter is `*` or `filters` is omitted,
     * macOS allows every file. Linux uses GTK 3 and does not parent the
     * dialog to the winit window. Windows parents a directory dialog with
     * `SHBrowseForFolder` and sets its caption to the window title.
     * There is no `pickSaveFile`, `pickDirectory`, or File System Access API.
     * On Linux the accept button is `open`, `save`, or `select` from
     * {@link setDialogLabels}, and the cancel button is `cancel`. macOS and
     * Windows file dialogs use the system buttons.
     *
     * @param options - Omitted or `undefined` selects a single file of any type.
     * @returns The selected paths, or `null` when cancelled.
     * @throws {@link TypeError} When `options` is not an object, `mode` is not
     * `"open"`, `"save"`, or `"directory"`, a field does not apply to that
     * mode, or `filters` / `extensions` is not a usable extension list.
     * @throws {@link DOMException} `NotSupportedError` when the process is
     * headless, including `YUZUKO_HEADLESS=1` and `yuzuko test`.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    pickFiles(options?: FilePickerOptions): string[] | null;

    /**
     * Stores the menu an uncancelled `contextmenu` shows.
     *
     * The menu may contain top-level actions. `null` clears it. The call does
     * not show the menu. It works in a headless process and on Linux.
     * {@link Window.showContextMenu} shows a menu without replacing this one.
     *
     * @param menu - The menu to store, or `null` to clear it.
     * @throws {@link TypeError} When `menu` is not a {@link Menu} or `null`.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    setContextMenu(menu: Menu | null): void;

    /**
     * Shows `menu` at CSS pixels in the client area.
     *
     * The argument is the menu displayed. It does not replace the menu stored
     * by {@link Window.setContextMenu}. Non-finite coordinates throw
     * `TypeError` before the window is checked. A closed window throws
     * `InvalidStateError` before `menu` is checked. The popup is synchronous.
     * A selection dispatches `menuclick` on this window before the method
     * returns. On Linux, winit exposes no GTK window, so the call throws
     * `NotSupportedError`.
     *
     * @param menu - The menu to show.
     * @param x - Horizontal CSS pixels from the client origin.
     * @param y - Vertical CSS pixels from the client origin. Positive is down.
     * @throws {@link TypeError} When `x` or `y` is not finite, or `menu` is
     * not a {@link Menu}.
     * @throws {@link DOMException} `NotSupportedError` when the process is
     * headless, including `YUZUKO_HEADLESS=1` and `yuzuko test`.
     * @throws {@link DOMException} `NotSupportedError` on Linux.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    showContextMenu(menu: Menu, x: number, y: number): void;

    /**
     * Enables or disables IME for this window.
     *
     * IME is off by default. Turning it off while a composition is open
     * dispatches `compositionend`.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    setImeAllowed(allowed: boolean): void;

    /**
     * Sets the IME candidate rectangle, in CSS pixels relative to the client origin.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    setCompositionCaret(
      x: number,
      y: number,
      width: number,
      height: number,
    ): void;

    /**
     * Grabs the cursor for this window and hides it.
     *
     * Success dispatches `pointerlockchange` on this window. Failure dispatches
     * `pointerlockerror` and rejects.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed
     * or the OS rejects the grab. The rejection name is `InvalidStateError`.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Element/requestPointerLock)
     */
    requestPointerLock(): Promise<void>;

    /**
     * Releases the pointer grab.
     *
     * A locked pointer dispatches `pointerlockchange` on this window.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Document/exitPointerLock)
     */
    exitPointerLock(): Promise<void>;

    /**
     * Makes this window fullscreen.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed
     * or the OS rejects fullscreen.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Element/requestFullscreen)
     */
    requestFullscreen(): Promise<void>;

    /**
     * Leaves fullscreen.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Document/exitFullscreen)
     */
    exitFullscreen(): Promise<void>;

    /**
     * Captures `pointerId` for this window.
     *
     * A new capture dispatches `gotpointercapture` on the surface, and the
     * event propagates through this window.
     *
     * @throws {@link DOMException} `NotFoundError` when the pointer is not active.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Element/setPointerCapture)
     */
    setPointerCapture(pointerId: number): void;

    /**
     * Releases a pointer capture and dispatches `lostpointercapture`.
     *
     * @throws {@link DOMException} `NotFoundError` when the pointer is not captured.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Element/releasePointerCapture)
     */
    releasePointerCapture(pointerId: number): void;

    /**
     * @returns Whether this window has captured `pointerId`.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Element/hasPointerCapture)
     */
    hasPointerCapture(pointerId: number): boolean;

    /** Listener for `close`. */
    onclose: ((this: Window, ev: Event) => any) | null;
    /** Listener for `resize`. */
    onresize: ((this: Window, ev: Event) => any) | null;
    /** Listener for `focus`. */
    onfocus: ((this: Window, ev: FocusEvent) => any) | null;
    /** Listener for `blur`. */
    onblur: ((this: Window, ev: FocusEvent) => any) | null;
    /** Listener for `menuclick`. */
    onmenuclick: ((this: Window, ev: MenuClickEvent) => any) | null;
    /** Listener for `dragenter`. */
    ondragenter: ((this: Window, ev: DragEvent) => any) | null;
    /** Listener for `dragover`. */
    ondragover: ((this: Window, ev: DragEvent) => any) | null;
    /** Listener for `dragleave`. */
    ondragleave: ((this: Window, ev: DragEvent) => any) | null;
    /** Listener for `drop`. */
    ondrop: ((this: Window, ev: DragEvent) => any) | null;
    /** Listener for `keydown`. */
    onkeydown: ((this: Window, ev: KeyboardEvent) => any) | null;
    /** Listener for `keyup`. */
    onkeyup: ((this: Window, ev: KeyboardEvent) => any) | null;
    /** Listener for `wheel`. */
    onwheel: ((this: Window, ev: WheelEvent) => any) | null;
    /** Listener for `compositionstart`. */
    oncompositionstart: ((this: Window, ev: CompositionEvent) => any) | null;
    /** Listener for `compositionupdate`. */
    oncompositionupdate: ((this: Window, ev: CompositionEvent) => any) | null;
    /** Listener for `compositionend`. */
    oncompositionend: ((this: Window, ev: CompositionEvent) => any) | null;
    /** Listener for `pointerlockchange`. */
    onpointerlockchange: ((this: Window, ev: Event) => any) | null;
    /** Listener for `pointerlockerror`. */
    onpointerlockerror: ((this: Window, ev: Event) => any) | null;
    /** Listener for `pointerdown`. */
    onpointerdown: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointerup`. */
    onpointerup: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointermove`. */
    onpointermove: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointerrawupdate`. */
    onpointerrawupdate: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointercancel`. */
    onpointercancel: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointerover`. */
    onpointerover: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointerout`. */
    onpointerout: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointerenter`. */
    onpointerenter: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `pointerleave`. */
    onpointerleave: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `gotpointercapture`. */
    ongotpointercapture: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `lostpointercapture`. */
    onlostpointercapture: ((this: Window, ev: PointerEvent) => any) | null;
    /** Listener for `touchstart`. */
    ontouchstart: ((this: Window, ev: TouchEvent) => any) | null;
    /** Listener for `touchmove`. */
    ontouchmove: ((this: Window, ev: TouchEvent) => any) | null;
    /** Listener for `touchend`. */
    ontouchend: ((this: Window, ev: TouchEvent) => any) | null;
    /** Listener for `touchcancel`. */
    ontouchcancel: ((this: Window, ev: TouchEvent) => any) | null;
    /** Listener for `mousedown`. */
    onmousedown: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `mouseup`. */
    onmouseup: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `mousemove`. */
    onmousemove: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `mouseover`. */
    onmouseover: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `mouseout`. */
    onmouseout: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `mouseenter`. */
    onmouseenter: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `mouseleave`. */
    onmouseleave: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `click`. */
    onclick: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `dblclick`. */
    ondblclick: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `auxclick`. */
    onauxclick: ((this: Window, ev: MouseEvent) => any) | null;
    /** Listener for `contextmenu`. */
    oncontextmenu: ((this: Window, ev: MouseEvent) => any) | null;

    addEventListener<K extends keyof WindowEventMap>(
      type: K,
      listener: (this: Window, ev: WindowEventMap[K]) => any,
      options?: boolean | AddEventListenerOptions,
    ): void;
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | AddEventListenerOptions,
    ): void;
    removeEventListener<K extends keyof WindowEventMap>(
      type: K,
      listener: (this: Window, ev: WindowEventMap[K]) => any,
      options?: boolean | EventListenerOptions,
    ): void;
    removeEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | EventListenerOptions,
    ): void;
  }

  /**
   * How {@link WindowSurface} maps its bitmap into the window.
   *
   * `"scale-down"` is the default. Pixels outside the fitted rectangle are
   * black, or clear when the window is transparent.
   */
  type ObjectFit = "none" | "contain" | "cover" | "fill" | "scale-down";

  /**
   * How {@link WindowSurface} samples its bitmap when the fitted size differs.
   *
   * `"auto"` and `"smooth"` are bilinear. `"crisp-edges"` is nearest-neighbor.
   * `"pixelated"` uses nearest-neighbor to the nearest integer scale, then
   * bilinear to the final size. The getter returns `"auto"`, `"smooth"`,
   * `"crisp-edges"`, or `"pixelated"`.
   */
  type ImageRendering =
    | "auto"
    | "smooth"
    | "crisp-edges"
    | "pixelated"
    | "optimizeQuality"
    | "optimizeSpeed";

  /**
   * Events dispatched on a {@link WindowSurface}.
   */
  interface WindowSurfaceEventMap {
    visibilitychange: Event;
    beforeinput: InputEvent;
    copy: ClipboardEvent;
    cut: ClipboardEvent;
    paste: ClipboardEvent;
    dragenter: DragEvent;
    dragover: DragEvent;
    dragleave: DragEvent;
    drop: DragEvent;
    pointerdown: PointerEvent;
    pointerup: PointerEvent;
    pointermove: PointerEvent;
    pointerrawupdate: PointerEvent;
    pointercancel: PointerEvent;
    pointerover: PointerEvent;
    pointerout: PointerEvent;
    pointerenter: PointerEvent;
    pointerleave: PointerEvent;
    gotpointercapture: PointerEvent;
    lostpointercapture: PointerEvent;
    touchstart: TouchEvent;
    touchmove: TouchEvent;
    touchend: TouchEvent;
    touchcancel: TouchEvent;
    mousedown: MouseEvent;
    mouseup: MouseEvent;
    mousemove: MouseEvent;
    mouseover: MouseEvent;
    mouseout: MouseEvent;
    mouseenter: MouseEvent;
    mouseleave: MouseEvent;
    click: MouseEvent;
    dblclick: MouseEvent;
    auxclick: MouseEvent;
    contextmenu: MouseEvent;
  }

  /**
   * The bitmap presented by a {@link Window}.
   *
   * Drawing on this surface, replacing its bitmap, or changing
   * {@link WindowSurface.objectFit} or {@link WindowSurface.imageRendering}
   * is presented on the next event-loop turn.
   * {@link Window.requestAnimationFrame} draws a later frame.
   *
   * This is not an {@link OffscreenCanvas} and cannot be transferred.
   * {@link WindowSurface.transferControlToOffscreen} returns the canvas a
   * worker draws. The constructor throws. The initial bitmap is
   * `round(cssWidth * devicePixelRatio)` by `round(cssHeight * devicePixelRatio)`.
   *
   * Each event in {@link WindowSurfaceEventMap} has an `on*` attribute.
   * The attribute starts as `null`. Assigning a function
   * registers it as a listener and replaces the previous handler.
   * Assigning `null`, `undefined`, or any other value removes the handler.
   */
  class WindowSurface extends EventTarget {
    /**
     * @throws {@link TypeError} Illegal constructor.
     */
    constructor();

    /**
     * Bitmap width in device pixels.
     *
     * `[EnforceRange] unsigned long long`. Truncated toward zero. Does not
     * change the window's CSS size.
     *
     * @throws {@link TypeError} When the value is non-finite or outside 0 through `2^53 - 1`.
     */
    width: number;

    /**
     * Bitmap height in device pixels.
     *
     * `[EnforceRange] unsigned long long`. Truncated toward zero. Does not
     * change the window's CSS size.
     *
     * @throws {@link TypeError} When the value is non-finite or outside 0 through `2^53 - 1`.
     */
    height: number;

    /**
     * OS window title.
     *
     * The constructor `title` sets the initial value. The default is `"yuzuko"`.
     * {@link Window} has no `title` attribute.
     */
    title: string;

    /**
     * How the bitmap is fitted into the window.
     *
     * Matching is case-insensitive. An unrecognized value is ignored.
     *
     * @defaultValue `"scale-down"`
     */
    objectFit: ObjectFit;

    /**
     * How the bitmap is sampled when it is scaled.
     *
     * `"optimizeQuality"` is stored as `"smooth"`. `"optimizeSpeed"` is stored
     * as `"pixelated"`. Matching is case-insensitive. An unrecognized value
     * is ignored. A bitmap that is already the size of its fitted rectangle
     * is not resampled.
     *
     * @defaultValue `"auto"`
     */
    imageRendering: ImageRendering;

    /**
     * `"visible"` or `"hidden"`.
     *
     * The value follows OS occlusion. A minimized, hidden, or fully covered
     * window is `"hidden"`. Losing focus does not change it. Platforms without
     * occlusion events stay `"visible"` until the window closes. Closing a
     * visible surface sets `"hidden"` and fires `visibilitychange`.
     *
     * @defaultValue `"visible"`
     */
    readonly visibilityState: "visible" | "hidden";

    /**
     * Returns the drawing context, or `null` when this surface already has a
     * different kind, or when that drawing feature is off.
     *
     * Any other unknown kind throws.
     * After {@link WindowSurface.transferControlToOffscreen}, this throws.
     *
     * @throws {@link TypeError} When `contextType` is not a supported kind.
     * @throws {@link DOMException} `InvalidStateError` when control was transferred.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/getContext)
     */
    getContext(
      contextType: "2d",
      options?: CanvasRenderingContext2DSettings,
    ): OffscreenCanvasRenderingContext2D | null;
    getContext(
      contextType: "webgpu",
      options?: any,
    ): GPUCanvasContext | null;
    getContext(
      contextType: "bitmaprenderer",
      options?: ImageBitmapRenderingContextSettings,
    ): ImageBitmapRenderingContext | null;
    getContext(
      contextType: "webgl",
      options?: WebGLContextAttributes,
    ): WebGLRenderingContext | null;
    getContext(
      contextType: "webgl2",
      options?: WebGLContextAttributes,
    ): WebGL2RenderingContext | null;
    getContext(contextType: string, options?: any): RenderingContext | null;

    /**
     * Moves the bitmap into an {@link ImageBitmap} and clears this surface.
     *
     * @throws {@link DOMException} `InvalidStateError` when control was transferred
     * or a layer is open.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/transferToImageBitmap)
     */
    transferToImageBitmap(): ImageBitmap;

    /**
     * Encodes the bitmap as PNG, JPEG, or WebP.
     *
     * WebP encoding is lossless, so `quality` does not change those bytes.
     * JPEG XL encoding is not available.
     *
     * @param options - `type` is `image/png`, `image/jpeg`, or `image/webp`.
     * `quality` is from 0 to 1.
     * @throws {@link DOMException} `InvalidStateError` when control was transferred.
     * An open layer rejects `InvalidStateError`.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/convertToBlob)
     */
    convertToBlob(options?: ImageEncodeOptions): Promise<Blob>;

    /**
     * Returns the {@link OffscreenCanvas} a worker draws for this window.
     *
     * Calling it again, or calling it after `getContext`, throws. After it
     * returns, drawing methods on this surface throw `InvalidStateError`.
     * A worker `requestAnimationFrame` copies that canvas into this window.
     * The window presents that copy on the next turn of the main event loop.
     *
     * @throws {@link DOMException} `InvalidStateError` when a context already
     * exists or control was already transferred.
     */
    transferControlToOffscreen(): OffscreenCanvas;

    /**
     * Attaches one new virtual accessibility root and returns it.
     *
     * The explainer hangs this tree from a canvas. Children are added with
     * `appendChild` on the returned node. A second call throws
     * `InvalidStateError`. After the window's `close()`, this throws
     * `InvalidStateError` before the already-attached check. Closing keeps
     * the stored root. Further platform updates stop. Tree edits still succeed.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is
     * closed, or when a root is already attached.
     * @throws {@link TypeError} On illegal invocation.
     */
    attachAccessibleRoot(): AccessibleNode;

    /**
     * The attached root, or `null` before one is attached.
     *
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     * @throws {@link TypeError} On illegal invocation.
     */
    readonly accessibleRoot: AccessibleNode | null;

    /** Listener for `visibilitychange`. */
    onvisibilitychange: ((this: WindowSurface, ev: Event) => any) | null;
    /** Listener for `beforeinput`. */
    onbeforeinput: ((this: WindowSurface, ev: InputEvent) => any) | null;
    /** Listener for `copy`. */
    oncopy: ((this: WindowSurface, ev: ClipboardEvent) => any) | null;
    /** Listener for `cut`. */
    oncut: ((this: WindowSurface, ev: ClipboardEvent) => any) | null;
    /** Listener for `paste`. */
    onpaste: ((this: WindowSurface, ev: ClipboardEvent) => any) | null;
    /** Listener for `dragenter`. */
    ondragenter: ((this: WindowSurface, ev: DragEvent) => any) | null;
    /** Listener for `dragover`. */
    ondragover: ((this: WindowSurface, ev: DragEvent) => any) | null;
    /** Listener for `dragleave`. */
    ondragleave: ((this: WindowSurface, ev: DragEvent) => any) | null;
    /** Listener for `drop`. */
    ondrop: ((this: WindowSurface, ev: DragEvent) => any) | null;
    /** Listener for `pointerdown`. */
    onpointerdown: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointerup`. */
    onpointerup: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointermove`. */
    onpointermove: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointerrawupdate`. */
    onpointerrawupdate: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointercancel`. */
    onpointercancel: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointerover`. */
    onpointerover: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointerout`. */
    onpointerout: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointerenter`. */
    onpointerenter: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `pointerleave`. */
    onpointerleave: ((this: WindowSurface, ev: PointerEvent) => any) | null;
    /** Listener for `gotpointercapture`. */
    ongotpointercapture:
      | ((this: WindowSurface, ev: PointerEvent) => any)
      | null;
    /** Listener for `lostpointercapture`. */
    onlostpointercapture:
      | ((this: WindowSurface, ev: PointerEvent) => any)
      | null;
    /** Listener for `touchstart`. */
    ontouchstart: ((this: WindowSurface, ev: TouchEvent) => any) | null;
    /** Listener for `touchmove`. */
    ontouchmove: ((this: WindowSurface, ev: TouchEvent) => any) | null;
    /** Listener for `touchend`. */
    ontouchend: ((this: WindowSurface, ev: TouchEvent) => any) | null;
    /** Listener for `touchcancel`. */
    ontouchcancel: ((this: WindowSurface, ev: TouchEvent) => any) | null;
    /** Listener for `mousedown`. */
    onmousedown: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `mouseup`. */
    onmouseup: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `mousemove`. */
    onmousemove: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `mouseover`. */
    onmouseover: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `mouseout`. */
    onmouseout: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `mouseenter`. */
    onmouseenter: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `mouseleave`. */
    onmouseleave: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `click`. */
    onclick: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `dblclick`. */
    ondblclick: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `auxclick`. */
    onauxclick: ((this: WindowSurface, ev: MouseEvent) => any) | null;
    /** Listener for `contextmenu`. */
    oncontextmenu: ((this: WindowSurface, ev: MouseEvent) => any) | null;

    addEventListener<K extends keyof WindowSurfaceEventMap>(
      type: K,
      listener: (this: WindowSurface, ev: WindowSurfaceEventMap[K]) => any,
      options?: boolean | AddEventListenerOptions,
    ): void;
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | AddEventListenerOptions,
    ): void;
    removeEventListener<K extends keyof WindowSurfaceEventMap>(
      type: K,
      listener: (this: WindowSurface, ev: WindowSurfaceEventMap[K]) => any,
      options?: boolean | EventListenerOptions,
    ): void;
    removeEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | EventListenerOptions,
    ): void;
  }

  /**
   * One menu item.
   *
   * An item has `action` or `submenu`, not both. The application menu's top
   * level must be submenus. A tray, dock, or context menu may contain
   * top-level actions.
   */
  interface MenuItem {
    /** Text shown for the item. */
    label: string;

    /** Value delivered as `action` on `menuclick`. */
    action?: string;

    /** Nested items. Present instead of `action`. */
    submenu?: MenuItem[];
  }

  /**
   * A menu description.
   *
   * The instance has no methods. {@link setMenu}, {@link Tray.setMenu},
   * {@link Dock.setMenu}, and {@link Window.showContextMenu} use it.
   * {@link Window.setContextMenu} stores it for a context click.
   */
  class Menu {
    /**
     * @param items - The menu contents.
     * @throws {@link TypeError} When `items` is not an array, an item is not an
     * object, an item has no label, or an item has both or neither of `action`
     * and `submenu`.
     */
    constructor(items: readonly MenuItem[]);
  }

  /**
   * Installs `menu` as the application menu.
   *
   * macOS uses the application menu. Windows attaches the same menu to the
   * focused window. A selection dispatches `menuclick` on `Yuzuko`. The event
   * is an {@link Event} with an `action` string. A window context menu is
   * {@link Window.setContextMenu}.
   *
   * @param menu - The menu to install. Its top level must be submenus.
   * @throws {@link TypeError} When `menu` is not a {@link Menu}, or its top
   * level is not submenus.
   * @throws {@link DOMException} `NotSupportedError` on Linux. winit does not
   * expose a GTK window, so the menu bar cannot be installed.
   */
  function setMenu(menu: Menu): void;

  /**
   * Labels for buttons the runtime draws on a dialog.
   *
   * Omitted fields keep their current text. The initial values are `OK`,
   * `Cancel`, `Open`, `Save`, and `Select`.
   */
  interface DialogLabels {
    /**
     * Accept button on `alert`, `confirm`, and `prompt`.
     *
     * The initial label is `OK`.
     */
    ok?: string;

    /**
     * Cancel button on `confirm`, `prompt`, and a Linux file chooser.
     *
     * The initial label is `Cancel`.
     */
    cancel?: string;

    /**
     * Accept button on a Linux open dialog.
     *
     * The initial label is `Open`.
     */
    open?: string;

    /**
     * Accept button on a Linux save dialog.
     *
     * The initial label is `Save`.
     */
    save?: string;

    /**
     * Accept button on a Linux directory dialog.
     *
     * The initial label is `Select`.
     */
    select?: string;
  }

  /**
   * Replaces the dialog button labels the runtime draws.
   *
   * The call does not open a dialog. It works in a headless process and does
   * not require a window. A dedicated worker does not have this function.
   * `undefined` changes nothing. Each present field must be a string. An
   * empty string or a string that contains NUL is rejected. Unknown
   * properties are ignored. Fields are read in the order `ok`, `cancel`,
   * `open`, `save`, `select`. A thrown getter leaves every label unchanged.
   *
   * macOS uses `ok` and `cancel` for `alert`, `confirm`, and `prompt`.
   * Windows uses them for `prompt`. Linux uses the labels for `alert`,
   * `confirm`, `prompt`, and the file chooser. Windows `alert` and `confirm`
   * use `MessageBox`, so those buttons stay in the operating-system language.
   * macOS and Windows file and directory dialogs keep the system buttons.
   * The message and the window title are not changed. On Linux `_` is shown
   * as itself. On the Windows prompt `&` is shown as itself.
   *
   * @param labels - The labels to replace. An omitted argument changes nothing.
   * @throws {@link TypeError} When `labels` is not an object, a present field
   * is not a string, or a string is empty or contains NUL.
   */
  function setDialogLabels(labels?: DialogLabels): void;

  /**
   * `menuclick` dispatched on `Yuzuko`, a {@link Tray}, {@link Dock}, or a
   * {@link Window}.
   *
   * There is no `MenuClickEvent` constructor. The event is an {@link Event}
   * with an own `action` getter and no setter. The event is not frozen. In
   * strict mode, assigning `action` throws {@link TypeError} and leaves the
   * value unchanged. A classic script continues with the value unchanged.
   */
  interface MenuClickEvent extends Event {
    /** The `action` of the selected item. */
    readonly action: string;
  }

  /**
   * Rectangle of a tray icon, in CSS pixels.
   *
   * The object is frozen. Assigning a field leaves the value unchanged. In
   * strict mode that assignment throws {@link TypeError}. A classic script
   * continues with the field unchanged. `null` from {@link Tray.bounds} is
   * not an object.
   */
  interface TrayBounds {
    readonly x: number;
    readonly y: number;
    readonly width: number;
    readonly height: number;
  }

  /**
   * Options for {@link Tray.setIcon}.
   */
  interface TrayIconOptions {
    /**
     * Draw the icon as a macOS template image.
     *
     * @defaultValue false
     */
    template?: boolean;
  }

  /** Events dispatched on a {@link Tray}. */
  interface TrayEventMap {
    click: Event;
    menuclick: MenuClickEvent;
  }

  /**
   * A status item.
   *
   * An open tray keeps the process alive. A dedicated worker has no `Tray`.
   * A primary click dispatches `click`. A menu selection dispatches
   * `menuclick` with `action`. `onclick` and `onmenuclick` start as `null`.
   * Assigning a function registers it as a listener and replaces the previous
   * handler. Assigning `null`, `undefined`, or any other value removes the
   * handler.
   */
  class Tray extends EventTarget {
    /**
     * Adds a status item.
     *
     * @throws {@link DOMException} `NotSupportedError` when the system cannot
     * create a status item.
     */
    constructor();

    /**
     * Replaces the icon with a PNG.
     *
     * @param bytes - PNG bytes, as a buffer source.
     * @param options - `template: true` asks macOS to draw a template image.
     * @throws {@link TypeError} When `bytes` is not PNG bytes the decoder accepts.
     * @throws {@link DOMException} `NotSupportedError` when `template` is true
     * on Windows or Linux. Those systems have no template tray icon.
     * @throws {@link DOMException} `NotSupportedError` when the status item
     * rejects the icon.
     * @throws {@link DOMException} `InvalidStateError` when the tray is closed.
     */
    setIcon(bytes: BufferSource, options?: TrayIconOptions): void;

    /**
     * Sets the tooltip, or clears it when `text` is `null`.
     *
     * @throws {@link TypeError} When `text` is not a string or `null`.
     * @throws {@link DOMException} `NotSupportedError` on Linux. The status
     * item has no tooltip.
     * @throws {@link DOMException} `InvalidStateError` when the tray is closed.
     */
    setTooltip(text: string | null): void;

    /**
     * Installs `menu`, or clears it when `menu` is `null`.
     *
     * The menu may contain top-level actions.
     *
     * @throws {@link TypeError} When `menu` is not a {@link Menu} or `null`.
     * @throws {@link DOMException} `NotSupportedError` on Linux when replacing
     * a menu that is already installed, or when clearing a menu.
     * @throws {@link DOMException} `InvalidStateError` when the tray is closed.
     */
    setMenu(menu: Menu | null): void;

    /** Removes the status item. A second call does nothing. */
    close(): void;

    /**
     * The icon rectangle in CSS pixels, or `null`.
     *
     * `null` includes a closed tray, a zero rectangle, and the Linux
     * AppIndicator backend, which does not report the rectangle. The scale is
     * the main screen scale when one exists.
     */
    readonly bounds: TrayBounds | null;

    /** Listener for `click`. The event is a primary click. */
    onclick: ((this: Tray, ev: Event) => any) | null;
    /** Listener for `menuclick`. */
    onmenuclick: ((this: Tray, ev: MenuClickEvent) => any) | null;

    addEventListener<K extends keyof TrayEventMap>(
      type: K,
      listener: (this: Tray, ev: TrayEventMap[K]) => any,
      options?: boolean | AddEventListenerOptions,
    ): void;
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | AddEventListenerOptions,
    ): void;
    removeEventListener<K extends keyof TrayEventMap>(
      type: K,
      listener: (this: Tray, ev: TrayEventMap[K]) => any,
      options?: boolean | EventListenerOptions,
    ): void;
    removeEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | EventListenerOptions,
    ): void;
  }

  /**
   * `reopen` dispatched on {@link Dock}.
   *
   * There is no constructor. The event is an {@link Event} with an own
   * `hasVisibleWindows` getter and no setter. It is delivered only on macOS.
   * The event is not frozen. In strict mode, assigning `hasVisibleWindows`
   * throws {@link TypeError} and leaves the value unchanged. A classic
   * script continues with the value unchanged.
   */
  interface DockReopenEvent extends Event {
    /** Whether the app had a visible window when the Dock icon was clicked. */
    readonly hasVisibleWindows: boolean;
  }

  /** Events dispatched on {@link Dock}. */
  interface DockEventMap {
    menuclick: MenuClickEvent;
    reopen: DockReopenEvent;
  }

  /**
   * The process Dock target.
   *
   * There is one `Yuzuko.dock`. A dedicated worker has no `dock`. Writes the
   * system cannot do throw `NotSupportedError`. `onmenuclick` and `onreopen`
   * start as `null`. Assigning a function registers it as a listener and
   * replaces the previous handler. Assigning `null`, `undefined`, or any
   * other value removes the handler.
   */
  interface Dock extends EventTarget {
    /**
     * Sets the Dock badge.
     *
     * `null` or `""` clears it.
     *
     * @throws {@link TypeError} When `text` is not a string or `null`.
     * @throws {@link DOMException} `NotSupportedError` on Windows and Linux.
     * Those systems have no Dock badge. Also thrown on macOS when the call is
     * not on the main thread.
     */
    setBadge(text: string | null): void;

    /**
     * Shows or hides the app in the macOS Dock and the app switcher.
     *
     * @throws {@link TypeError} When `visible` is not a boolean.
     * @throws {@link DOMException} `NotSupportedError` on Windows and Linux.
     * Also thrown on macOS when the activation policy is rejected.
     */
    setVisible(visible: boolean): void;

    /**
     * Installs the Dock menu, or clears it when `menu` is `null`.
     *
     * The menu may contain top-level actions. A selection dispatches
     * `menuclick` on `Yuzuko.dock`.
     *
     * @throws {@link TypeError} When `menu` is not a {@link Menu} or `null`.
     * @throws {@link DOMException} `NotSupportedError` on Windows and Linux.
     * Those systems have no Dock menu.
     */
    setMenu(menu: Menu | null): void;

    /**
     * Requests attention.
     *
     * On macOS, `bounce()` requests it once and `bounce(true)` requests it
     * until the app is focused. On Windows and Linux, the call requests
     * attention for an open window.
     *
     * @param critical - `true` requests attention until focus. Omitted is `false`.
     * @throws {@link TypeError} When the argument is present and is not a boolean.
     * @throws {@link DOMException} `NotSupportedError` on Windows and Linux
     * when no window is open.
     */
    bounce(critical?: boolean): void;

    /** Listener for `menuclick`. */
    onmenuclick: ((this: Dock, ev: MenuClickEvent) => any) | null;
    /** Listener for `reopen`. Delivered only on macOS. */
    onreopen: ((this: Dock, ev: DockReopenEvent) => any) | null;

    addEventListener<K extends keyof DockEventMap>(
      type: K,
      listener: (this: Dock, ev: DockEventMap[K]) => any,
      options?: boolean | AddEventListenerOptions,
    ): void;
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | AddEventListenerOptions,
    ): void;
    removeEventListener<K extends keyof DockEventMap>(
      type: K,
      listener: (this: Dock, ev: DockEventMap[K]) => any,
      options?: boolean | EventListenerOptions,
    ): void;
    removeEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: boolean | EventListenerOptions,
    ): void;
  }

  /**
   * The process Dock object.
   *
   * Absent in a dedicated worker.
   */
  const dock: Dock;

  /**
   * The main realm's {@link FontFaceSet}.
   *
   * `globalThis.fonts` is absent on the main global. A dedicated worker
   * exposes its own set as `self.fonts` and `globalThis.fonts` instead, and
   * does not use `Yuzuko.fonts`. A face added to one set is not visible in
   * the other.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet)
   */
  const fonts: FontFaceSet;

  /**
   * The Canvas 2D renderer chosen at process startup.
   *
   * `"gpu"` uses the process wgpu device and vello_gpu. `"cpu"` is vello_cpu,
   * selected when no device exists, when that renderer cannot be created, or when
   * `YUZUKO_CANVAS=cpu` or `YUZUKO_SKIP_GPU=1` is set. `YUZUKO_CANVAS=gpu`
   * requests the GPU. A failed GPU request selects `"cpu"`. The value does
   * not change.
   */
  const canvasRenderer: "gpu" | "cpu";

  /**
   * Whether an SVG `createImageBitmap` also uses faces that finished `load()`
   * in this realm's `FontFaceSet`.
   *
   * The default is `false`. System fonts and an in-file `data:` `@font-face`
   * are used either way. `true` also uses faces from `Yuzuko.fonts` on the main
   * global and from `self.fonts` in a dedicated worker, under the CSS family
   * passed to `FontFace`. The value is read when `createImageBitmap` starts. A
   * font URL that is not `data:` still rejects the image.
   */
  let svgUseLoadedFonts: boolean;

  /**
   * Arguments recorded for this process.
   *
   * The array is frozen. `push` and other mutations throw `TypeError`.
   * Assigning this property replaces it in the current realm and leaves
   * another realm's array unchanged. `yuzuko run` records the tokens after
   * the entry. `yuzuko repl` and `yuzuko test` record an empty array. A
   * packaged executable records its arguments except every token whose text
   * starts with `-psn_`. A dedicated worker receives the same strings.
   */
  let args: readonly string[];

  /**
   * Absolute path of this executable.
   *
   * The path is canonical when the operating system can resolve it.
   * `execPath` has length 0. A dedicated worker returns the same path.
   * The call does not take the environment lock.
   *
   * @throws {@link DOMException} `OperationError`
   * `The executable path could not be read.` when the path cannot be read.
   */
  function execPath(): string;

  /**
   * Process id, captured when the realm starts.
   *
   * The property is writable. Assigning it replaces the value in this realm
   * only. A dedicated worker receives the same id.
   */
  let pid: number;

  /**
   * Parent process id, captured when the realm starts.
   *
   * The property is writable. A dedicated worker receives the same id.
   * On Windows, installing the realm throws {@link DOMException}
   * `OperationError` `The parent process could not be read.` when that id
   * cannot be read.
   */
  let ppid: number;

  /**
   * Versions captured when the realm starts.
   *
   * The object is frozen. Its own enumerable names are `yuzuko` and `v8`,
   * in that order. Both strings are non-empty. Assigning this property
   * replaces the object in this realm only. A dedicated worker receives the
   * same strings.
   */
  let version: {
    /** This package's version. */
    readonly yuzuko: string;
    /** The embedded V8 version. */
    readonly v8: string;
  };

  /**
   * Byte counts for one call.
   *
   * `rss` is the process resident set. `heapTotal`, `heapUsed`, and
   * `external` are the V8 heap of the isolate running the call. A dedicated
   * worker reports that worker's heap and the same process `rss`. The object
   * is frozen. Assigning a field leaves the value unchanged. In strict mode
   * that assignment throws {@link TypeError}. A classic script continues
   * with the field unchanged.
   */
  interface MemoryUsage {
    /** Resident set size, in bytes. `0` when the operating system cannot report it. */
    readonly rss: number;
    /** V8 total heap size, in bytes. */
    readonly heapTotal: number;
    /** V8 used heap size, in bytes. */
    readonly heapUsed: number;
    /** V8 external memory, in bytes. */
    readonly external: number;
  }

  /**
   * Current resident set and V8 heap sizes, in bytes.
   *
   * Each call returns a new frozen object. The own enumerable names are
   * `rss`, `heapTotal`, `heapUsed`, and `external`, in that order. Each
   * value is a finite number and is at least 0. Assigning a field leaves
   * the value unchanged. In strict mode that assignment throws
   * {@link TypeError}. A classic script continues with the field unchanged.
   * `memoryUsage` has length 0. A dedicated worker reports that worker's
   * heap. The call does not require a permission.
   */
  function memoryUsage(): MemoryUsage;

  /**
   * Whether `NO_COLOR` was a non-empty value when the process started.
   *
   * An absent or empty value is `false`. `FORCE_COLOR` does not change this
   * boolean. {@link Env.set} and {@link Env.delete} of `NO_COLOR` do not
   * change a later read. The property is writable. Assigning it replaces the
   * value in this realm only. A dedicated worker receives the same boolean.
   * Reading it does not require env access.
   */
  let noColor: boolean;

  /**
   * Marks `id` so that timer keeps the process alive.
   *
   * `id` is the number returned by `setTimeout` or `setInterval`. A value
   * that does not convert with ToInt32, a non-positive id, or an id that is
   * not a pending timer does nothing and does not throw. A call during that
   * timer's callback applies to the interval scheduled after the callback
   * returns. `refTimer` has length 1.
   */
  function refTimer(id: number): void;

  /**
   * Marks `id` so that timer does not keep the process alive.
   *
   * The callback still runs when the event loop stays alive for another
   * reason. A dedicated worker that has not closed is such a reason: an
   * unreferenced timer there still runs, and that worker's next wait
   * includes the deadline. When every pending timer is unreferenced and
   * nothing else keeps the process alive, the process exits without running
   * those callbacks, including one whose delay has already elapsed.
   * `clearTimeout` and `clearInterval` still cancel the timer. `id` follows
   * {@link refTimer}. `unrefTimer` has length 1.
   */
  function unrefTimer(id: number): void;

  /**
   * Environment variables of this process.
   *
   * The methods do not read `this`. `get`, `has`, and iteration may run
   * while a host lookup is inside `getaddrinfo`. Host lookups may overlap.
   * `set` and `delete` wait until those reads and lookups finish, and they
   * do not run at the same time as each other or as {@link chdir}. A change
   * is visible to a later read in
   * every realm. On Windows a lookup ignores ASCII case, and {@link Env.set}
   * of a name that differs only by that case updates the existing variable.
   * On the other targets the name is case-sensitive. Bytes that are not
   * UTF-8 become U+FFFD. `get`, `delete`, and `has` have length 1. `set` has
   * length 2. `[Symbol.iterator]` has length 0.
   */
  interface Env {
    /**
     * Returns the stored string, or `undefined` when `name` is absent.
     *
     * @throws {@link TypeError} `The name must be a string.` when `name` is
     * not a string. `The name must not be empty.` when `name` is empty.
     * ``The name must not contain `=` or NUL.`` when `name` contains `=` or
     * NUL.
     * @throws {@link errors.NotCapable} with
     * ``Requires env access to "<name>", run again with the --allow-env flag``
     * when {@link permissions} does not grant `name`.
     */
    get(name: string): string | undefined;

    /**
     * Stores `value` under `name`.
     *
     * @throws {@link TypeError} for a `name` that {@link Env.get} rejects.
     * `The value must be a string.` when `value` is not a string.
     * `The value must not contain NUL.` when `value` contains NUL.
     * @throws {@link errors.NotCapable} when {@link permissions}
     * does not grant `name`. The message matches {@link Env.get}.
     */
    set(name: string, value: string): void;

    /**
     * Removes `name`. Removing a name that is absent succeeds.
     *
     * @throws {@link TypeError} for a `name` that {@link Env.get} rejects.
     * @throws {@link errors.NotCapable} when {@link permissions}
     * does not grant `name`. The message matches {@link Env.get}.
     */
    delete(name: string): void;

    /**
     * Returns whether `name` is present.
     *
     * @throws {@link TypeError} for a `name` that {@link Env.get} rejects.
     * @throws {@link errors.NotCapable} when {@link permissions}
     * does not grant `name`. The message matches {@link Env.get}.
     */
    has(name: string): boolean;

    /** Returns a new iterator over a snapshot of permitted environment entries. */
    [Symbol.iterator](): EnvIterator;
  }

  /** An iterator over process environment entries in operating-system order. */
  interface EnvIterator extends IteratorObject<[string, string], undefined> {
    [Symbol.iterator](): EnvIterator;
  }

  /** The process environment. See {@link Env}. */
  const env: Env;

  /**
   * Returns the process current directory as an absolute path.
   *
   * The string has no trailing separator except for a root. A component that
   * is not UTF-8 uses U+FFFD for those bytes.
   *
   * @throws {@link DOMException} `OperationError` with
   * `The current directory could not be read.` when the operating system
   * cannot report the directory. This call may run during a host lookup.
   */
  function cwd(): string;

  /**
   * Sets the process current directory.
   *
   * `directory` is a string or a `file:` URL. A relative string is joined
   * to the current directory before the read check, and that absolute path
   * is the directory the call sets. `chdir` waits for a host lookup, for
   * {@link cwd}, and for {@link Env.set} or {@link Env.delete}, and those
   * wait for `chdir`. An empty string names the current
   * directory and succeeds without changing it. The directory may be inside
   * a packaged bundle. The call does not modify the bundle. File-system
   * paths are relative to this directory.
   *
   * @throws {@link TypeError} `The path must be a string or a file URL.`
   * when `directory` is neither. `The URL scheme must be file.` for another
   * scheme. `The URL is invalid.` when the URL cannot be read.
   * `The file URL is invalid.` when a `file:` URL is not a path.
   * `The path must not contain NUL.` when the path contains NUL.
   * @throws {@link DOMException} `NotFoundError` with
   * `The directory was not found.` when the path is missing.
   * `InvalidStateError` with `The path is not a directory.` when the path
   * exists and is not a directory. {@link errors.NotCapable} with
   * ``Requires read access to "<path>", run again with the --allow-read flag``
   * when {@link permissions} does not grant read access to the target.
   * An empty string returns before that check.
   * `NotAllowedError` with `The directory could not be changed.` when the
   * operating system denies the change. `OperationError` with
   * `The current directory could not be read.` when a relative path cannot
   * be resolved. `OperationError` with `The directory could not be changed.`
   * for any other failure.
   */
  function chdir(directory: string | URL): void;

  /**
   * Ends the process with status `code` and does not return.
   *
   * An omitted or `undefined` code is 0. `-0` is 0. The code is a number
   * primitive from 0 through 255 whose fractional part is 0. The function
   * does not apply `ToNumber`. Extra arguments are ignored. `try` / `catch`
   * does not observe a call that ends the process. The first call chooses
   * the status. Open windows, trays, audio, timers, workers, and pending
   * promises do not keep the process alive after the call. A call from a
   * dedicated worker ends the whole process and does not dispatch an error
   * event for that worker.
   *
   * @throws {@link TypeError} `The exit code must be an integer from 0 through 255.`
   * when `code` is not that integer. The process stays alive.
   */
  function exit(code?: number): never;

  /**
   * The target this runtime was built for.
   *
   * Present on the main realm and in a dedicated worker in every build,
   * including `yuzuko run`, `yuzuko repl`, `yuzuko test`, and a packaged
   * application. The object is frozen. Assigning a field leaves the value
   * unchanged. In strict mode that assignment throws {@link TypeError}. A
   * classic script continues with the field unchanged. Assigning
   * {@link build} replaces it in the current realm and leaves another
   * realm's object unchanged. Reading it does not require a permission.
   * An `AudioWorklet` processor realm does not have `Yuzuko`.
   */
  interface Build {
    /**
     * The Rust target triple of this binary.
     *
     * One of `aarch64-apple-darwin`, `x86_64-apple-darwin`,
     * `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu`, or
     * `x86_64-pc-windows-msvc`.
     */
    readonly target:
      | "aarch64-apple-darwin"
      | "x86_64-apple-darwin"
      | "aarch64-unknown-linux-gnu"
      | "x86_64-unknown-linux-gnu"
      | "x86_64-pc-windows-msvc";

    /** `"x86_64"` or `"aarch64"`. */
    readonly arch: "x86_64" | "aarch64";

    /**
     * The operating system.
     *
     * `"darwin"` is macOS. `"linux"` and `"windows"` are those systems.
     */
    readonly os: "darwin" | "linux" | "windows";

    /**
     * The vendor component of {@link Build.target}.
     *
     * `"apple"` on macOS, `"unknown"` on Linux, and `"pc"` on Windows.
     */
    readonly vendor: string;

    /**
     * The environment component of {@link Build.target}, or `undefined`
     * when the triple has none.
     *
     * `"gnu"` on Linux and `"msvc"` on Windows. The property is present
     * when the value is `undefined`.
     */
    readonly env: string | undefined;

    /**
     * `true` when this process is a packaged application.
     *
     * `false` for `yuzuko run`, `yuzuko repl`, `yuzuko test`, and
     * `yuzuko package`. A dedicated worker reports the same value.
     */
    readonly standalone: boolean;
  }

  /** The target this runtime was built for. See {@link Build}. */
  let build: Build;

  /**
   * A permission name checked by {@link permissions}.
   *
   * `read` and `write` cover file-system paths and `chdir`. `net` covers
   * fetch, `XMLHttpRequest`, `EventSource`, `WebSocket`, `WebSocketStream`,
   * `WebTransport`, datagrams, TCP, the HTTP server, an `http:` or `https:`
   * `importScripts`, and {@link autoUpdate}. `env` covers {@link Env}. `run` covers
   * {@link spawn}. `ffi` covers {@link dlopen}.
   */
  type PermissionName = "read" | "write" | "net" | "env" | "run" | "ffi";

  /** `"granted"`, `"denied"`, or `"prompt"`. */
  type PermissionState = "granted" | "denied" | "prompt";

  /**
   * One permission to query, request, or revoke.
   *
   * `name` is a string primitive. The detail field depends on `name`:
   * `path` for `read`, `write`, and `ffi`, `host` for `net`, `variable`
   * for `env`, and `command` for `run`. An omitted detail asks about the
   * whole kind. A present detail is a non-empty string primitive. Another
   * type does not run `ToString`.
   */
  interface PermissionDescriptor {
    /** One of {@link PermissionName}. */
    name: PermissionName;

    /**
     * Path for `read`, `write`, or `ffi`.
     *
     * A check follows a symlink and then applies `..`, including when the
     * final component is missing. A directory grant does not cover the file
     * reached that way. The denial names this path. When the operating
     * system cannot resolve the path, the call is `NotCapable` and
     * does not report whether a component exists.
     *
     * For `ffi`, this names a file. {@link dlopen} of a string with no `/`
     * or `\` is allowed only when `ffi` is granted as a whole, because the
     * loader searches for that name. A directory grant does not cover it.
     */
    path?: string;

    /**
     * Host for `net`.
     *
     * A host with no port matches every port. `host:port` matches that
     * port. `*:port` matches every host on that port. An IPv6 host is
     * `[::1]` or `[::1]:443`. A check treats `[::1]` and `::1` as the same
     * host. The denial shows the brackets once.
     */
    host?: string;

    /** Variable name for `env`. A trailing `*` matches that prefix. */
    variable?: string;

    /**
     * Program for `run`.
     *
     * A value that contains `/` or `\` matches that path. The match is the
     * file the operating system would execute. `..` after a symlink does
     * not match a rule for the collapsed path when that is a different
     * file. A grant of a symlink does not match when its target is a
     * different file. A relative command is resolved from `spawn`'s `cwd`
     * when that option is set. A bare name matches a bare command and does
     * not match a path rule. On Windows a bare `git` matches a bare
     * `git.exe`. `spawn` resolves a bare name through the child's `PATH`
     * and runs it only when that file is the executable the name had on
     * `PATH` when the policy was installed. A prompt answer and `revoke`
     * for a command that contains `/` or `\` store the absolute path
     * resolved when the answer is read. That uses the current directory,
     * or `spawn`'s `cwd` when the check uses it. A later check uses the
     * stored path. A bare command stores the bare name.
     */
    command?: string;
  }

  /**
   * The result of {@link Permissions.query} or {@link Permissions.request}.
   *
   * This is a frozen plain object. `state` is `"granted"`, `"denied"`, or
   * `"prompt"`. Assigning `state` leaves the value unchanged. In strict mode
   * that assignment throws {@link TypeError}. A classic script continues
   * with the field unchanged.
   */
  interface PermissionStatus {
    /** Whether the descriptor is granted, denied, or still promptable. */
    readonly state: PermissionState;
  }

  /**
   * Process permissions for file, network, environment, subprocess, and
   * native-library access.
   *
   * Installed on the main realm and in a dedicated worker in every build.
   * An `AudioWorklet` processor realm does not have it. The policy is
   * process-wide. `query` reports the stored state and does not ask.
   * `request` asks when the policy allows a prompt and stdin is a terminal,
   * and that call can block the calling thread. Unread terminal input is
   * discarded before that line is read. A failure to discard it does not
   * reject the request. `--no-prompt`, and a stdin that is not a terminal,
   * make `request` return `"denied"` and leave the stored state at
   * `"prompt"`. A prompt answer of `y` or `yes` grants that resource for
   * this process. `a` or `all` grants the kind. Any other line stores a
   * session deny. The quoted text in a denial escapes `\`, `"`, control
   * characters, U+061C, U+200E, U+200F, U+202A through U+202E, U+2066
   * through U+2069, U+2028, and U+2029. Other format characters stay. Each
   * function has length 1. Calling one with `new` throws. A returned
   * promise is fulfilled in the same turn.
   *
   * `query` of a name with no detail is `"granted"` only when that kind is
   * allowed as a whole. `revoke` of a kind hides the base allow and clears
   * session grants. A sticky deny from `--deny-*` or from `false` in
   * `yuzuko.json` stays `"denied"`. `revoke` of one resource stores a
   * session deny for that resource. On a process that has not installed a
   * policy, `query` and `request` report `"granted"`, and `revoke` installs
   * an allow-all policy with prompts off before it applies.
   *
   * A denied operation throws {@link errors.NotCapable}. The value is an `Error`, not a `DOMException`. A
   * scoped message is
   * ``Requires read access to "<path>", run again with the --allow-read flag``.
   * An unscoped message is
   * `Requires env access, run again with the --allow-env flag`.
   * The flag name follows the permission.
   */
  interface Permissions {
    /**
     * Reports `descriptor` without asking.
     *
     * @throws {@link TypeError} `The permission descriptor must be an object.`
     * when `descriptor` is not an object.
     * `The permission name must be a string.` when `name` is missing or not
     * a string. `The permission name is not supported.` when `name` is
     * another string. `The permission path must be a string.`,
     * `The permission host must be a string.`,
     * `The permission variable must be a string.`, or
     * `The permission command must be a string.` when the detail is empty
     * or not a string. `The permission path must not contain NUL.` or
     * `The permission name must not contain NUL.` when the detail contains
     * NUL.
     */
    query(descriptor: PermissionDescriptor): Promise<PermissionStatus>;

    /** Synchronous {@link Permissions.query}. */
    querySync(descriptor: PermissionDescriptor): PermissionStatus;

    /**
     * Reports `descriptor`, asking on a terminal when the state is
     * `"prompt"` and the policy allows prompts.
     *
     * @throws {@link TypeError} for a `descriptor` that {@link Permissions.query}
     * rejects.
     */
    request(descriptor: PermissionDescriptor): Promise<PermissionStatus>;

    /** Synchronous {@link Permissions.request}. It can block on the prompt. */
    requestSync(descriptor: PermissionDescriptor): PermissionStatus;

    /**
     * Drops a session grant for `descriptor`.
     *
     * A descriptor with no detail hides the base allow for that kind.
     * A descriptor with a detail stores a session deny for that resource.
     * A sticky deny stays denied.
     *
     * @throws {@link TypeError} for a `descriptor` that {@link Permissions.query}
     * rejects.
     */
    revoke(descriptor: PermissionDescriptor): Promise<void>;

    /** Synchronous {@link Permissions.revoke}. */
    revokeSync(descriptor: PermissionDescriptor): void;
  }

  /** The process permission policy. See {@link Permissions}. */
  const permissions: Permissions;

  /**
   * Bound or remote UDP address.
   *
   * `hostname` is an IP address without brackets, or `localhost` on input.
   * A returned address uses the IP the socket is bound to or the datagram
   * came from.
   */
  interface DatagramAddr {
    /** IP address, or `localhost` when naming a destination or a bind. */
    hostname?: string;

    /**
     * UDP port.
     *
     * `0` on {@link listenDatagram} asks for an ephemeral port. A
     * destination port must be from 1 through 65535.
     */
    port?: number;
  }

  /** Options for {@link listenDatagram}. Omitted fields use the defaults. */
  interface ListenDatagramOptions {
    /**
     * Address to bind.
     *
     * @defaultValue `"127.0.0.1"`
     */
    hostname?: string;

    /**
     * Port to bind. `0` asks the operating system for a free port.
     *
     * @defaultValue 0
     */
    port?: number;

    /**
     * Set `SO_REUSEPORT` before the bind.
     *
     * Omitted, `null`, `undefined`, and `false` leave the bind unchanged.
     * `true` is rejected on Windows.
     */
    reusePort?: boolean;
  }

  /**
   * One received datagram.
   *
   * `hostname` and `port` are the source. `data` is a copy of the payload.
   * The object is frozen, so those fields cannot be replaced. `data` stays
   * a writable view. Assigning a field leaves the value unchanged. In strict
   * mode that assignment throws {@link TypeError}. A classic script
   * continues with the field unchanged.
   */
  interface DatagramMessage {
    /** Payload bytes. Empty when the datagram was empty. */
    readonly data: Uint8Array<ArrayBuffer>;

    /** Source IP address, without brackets. */
    readonly hostname: string;

    /** Source port, from 1 through 65535. */
    readonly port: number;
  }

  /**
   * A bound UDP socket.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `udp` feature, which is enabled by default. Absent from
   * an `AudioWorklet` processor realm. A build that does not enable `udp`
   * leaves `Datagram` and {@link listenDatagram} absent. `listenDatagram`
   * and `send` throw {@link errors.NotCapable} when
   * {@link permissions} does not grant the address.
   *
   * `send`, `connect`, and `receive` run the operating-system call on a
   * background thread. A bad argument throws {@link TypeError} before a
   * promise is returned. A closed socket rejects {@link Error}.
   * `setBroadcast` sets `SO_BROADCAST`. `joinMulticast` and
   * `leaveMulticast` join or leave a multicast group. `connect` stores a
   * default peer so `send` can omit the address.
   */
  class Datagram {
    private constructor();

    /**
     * The bound address.
     *
     * Each read returns a new object. `hostname` is the bound IP, and `port`
     * is not `0` after an ephemeral bind.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `Datagram`.
     */
    readonly addr: DatagramAddr;

    /**
     * Sends one datagram to `addr`.
     *
     * @param data - Payload. A view sends only its own bytes.
     * @param addr - Destination. Omitted or `undefined` uses the connected
     * peer. An omitted hostname is `127.0.0.1`.
     * @returns The number of bytes the operating system accepted.
     * @throws {@link errors.NotConnected} `The socket is not connected.`
     * when `addr` is omitted and the socket has no default peer. This throws
     * before a promise is returned.
     * @throws {@link TypeError} `Not enough arguments` when `data` is
     * missing. `The data must be a BufferSource.` when `data` is not a buffer
     * source. `The buffer is detached.` when it is detached.
     * `The datagram is too large.` when it is longer than 65507 bytes.
     * `The address must be an object.` when a present `addr` is not an object.
     * `The address could not be read.` when `addr` cannot be read.
     * `The hostname must be an IP address or "localhost".` when the hostname
     * is empty or bracketed. A DNS name is allowed.
     * `The port must be an integer from 1 through 65535.` when the port is
     * not in that range. `The address family does not match the socket.` when
     * the destination family differs. `illegal invocation` when the receiver
     * is not a `Datagram`. `The socket operation failed.` when the promise
     * cannot be created.
     */
    send(
      data: AllowSharedBufferSource,
      addr?: DatagramAddr,
    ): Promise<number>;

    /**
     * Stores `addr` as the default peer.
     *
     * The promise resolves `undefined`. This is not a handshake. `addr`
     * uses the same rules as {@link Datagram.send}.
     *
     * @throws {@link TypeError} `Not enough arguments` when `addr` is
     * missing, and the same address errors as {@link Datagram.send}.
     * `The socket operation failed.` when the promise cannot be created.
     * @throws {@link Error} `The socket could not be connected.` when the
     * operating system refuses and the failure has no socket class.
     */
    connect(addr: DatagramAddr): Promise<void>;

    /**
     * Clears the default peer.
     *
     * On macOS and Linux, `EAFNOSUPPORT`, `EINVAL`, and `ENOTCONN` still
     * succeed. On Windows, `WSAEAFNOSUPPORT`, `WSAEINVAL`, and
     * `WSAENOTCONN` still succeed.
     *
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * socket is already closed.
     * @throws {@link Error} `The socket could not be disconnected.` when
     * the operating system refuses for another reason.
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Datagram`.
     */
    disconnect(): void;

    /**
     * Sets `SO_BROADCAST`.
     *
     * `enabled` must be a boolean primitive. The call does not use
     * `ToBoolean`.
     *
     * @throws {@link TypeError} `enabled must be a boolean.` when it is
     * not. `illegal invocation` when the receiver is not a `Datagram`.
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * socket is already closed.
     * @throws {@link Error} `The broadcast option could not be set.` when
     * the operating system refuses.
     */
    setBroadcast(enabled: boolean): void;

    /**
     * Joins `address`.
     *
     * `address` is a multicast IP string. An omitted interface uses
     * `0.0.0.0` for IPv4 and index `0` for IPv6. A string interface is an
     * IPv4 address. A numeric interface is an IPv6 index.
     *
     * @throws {@link TypeError} `The address must be a multicast address.`
     * when it is not. `The address family does not match the socket.` when
     * the group family differs. `The network interface must be an address.`
     * for an IPv4 group. `The network interface must be an index.` for an
     * IPv6 group.
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * socket is already closed.
     * @throws {@link Error} `The multicast group could not be joined.` when
     * the operating system refuses.
     */
    joinMulticast(address: string, networkInterface?: string | number): void;

    /**
     * Leaves `address`. The arguments match {@link Datagram.joinMulticast}.
     *
     * @throws {@link Error} `The multicast group could not be left.` when
     * the operating system refuses. The other failures match
     * {@link Datagram.joinMulticast}.
     */
    leaveMulticast(address: string, networkInterface?: string | number): void;

    /**
     * Receives the next datagram.
     *
     * At most one receive waits. The promise rejects {@link errors.BadResource}
     * with `The socket is closed.` when the socket is closed, including when
     * {@link Datagram.close} runs while this call is waiting, and
     * {@link errors.Busy} with `A receive is already waiting.` when another
     * receive is waiting. An operating-system failure whose kind has a socket class
     * rejects that class. Another failure rejects
     * `The datagram could not be received.`
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `Datagram`. `The socket operation failed.` when the promise cannot
     * be created.
     */
    receive(): Promise<DatagramMessage>;

    /**
     * Closes the socket.
     *
     * A waiting {@link Datagram.receive} rejects. Dropping the last handle
     * also closes it.
     *
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * socket is already closed.
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `Datagram`.
     */
    close(): void;
  }

  /**
   * Lists host audio output names.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `audio` feature. Absent from an `AudioWorklet`
   * processor realm. A build without `audio` leaves this function absent.
   * Each name can be passed to `AudioContext` `sinkId` or `setSinkId`.
   * `""`, the default device, is not included. An empty host name is
   * omitted, and a repeated name is listed once. On Linux, the ALSA
   * `default` PCM is listed by its own name even though ALSA does not
   * enumerate it. The call is synchronous and returns a new array.
   *
   * @throws {@link DOMException} `NotSupportedError`
   * `The audio outputs could not be listed` when the operating system
   * cannot list output devices.
   */
  function audioOutputDevices(): string[];

  /**
   * Binds a UDP socket.
   *
   * An omitted argument, `null`, or `undefined` binds `127.0.0.1` and an
   * ephemeral port. `hostname` defaults to `"127.0.0.1"`. `localhost` means
   * that address. Any other hostname must be an IP address without brackets.
   * There is no DNS lookup. `port` defaults to `0`. The call blocks the
   * caller for the bind. An IPv6 bind is IPv6-only, so `::` does not
   * accept IPv4.
   *
   * @throws {@link TypeError} `Options must be an object.` when `options` is
   * not an object, `null`, or `undefined`.
   * `The options could not be read.` when the options cannot be read.
   * `The hostname must be an IP address or "localhost".` when the hostname
   * is not. `The port must be an integer from 0 through 65535.` when the
   * port is not. `reusePort must be a boolean.` when `reusePort` is not a
   * boolean primitive.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot reuse a listening port.` when `reusePort` is `true`.
   * @throws {@link Error} `The socket could not bind.` when the operating
   * system refuses the address and the failure is not a socket class.
   * `InvalidInput` throws {@link TypeError} with that message. The
   * operating-system error may set `code` to its errno name.
   * @throws {@link errors.AddrInUse} `The address is already in use.`
   * @throws {@link errors.AddrNotAvailable} `The address is not available.`
   * Another kind with a socket class on {@link errors} throws that class.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the address. Omitted options check `127.0.0.1` and port
   * `0`.
   */
  function listenDatagram(options?: ListenDatagramOptions | null): Datagram;

  /**
   * Bound or remote TCP address.
   *
   * `hostname` is an IP address without brackets, or `localhost` on input.
   * A returned address uses the IP the socket is bound to or the peer
   * connected from.
   */
  interface TcpAddr {
    /** IP address, or `localhost` when naming a destination or a bind. */
    hostname?: string;

    /**
     * TCP port.
     *
     * `0` on {@link listenTcp} asks for an ephemeral port. A destination
     * port must be from 1 through 65535.
     */
    port?: number;
  }

  /** Options for {@link listenTcp}. Omitted fields use the defaults. */
  interface ListenTcpOptions {
    /**
     * Address to bind.
     *
     * @defaultValue `"127.0.0.1"`
     */
    hostname?: string;

    /**
     * Port to bind. `0` asks the operating system for a free port.
     *
     * @defaultValue 0
     */
    port?: number;

    /**
     * Set `SO_REUSEPORT` before the bind.
     *
     * Omitted, `null`, `undefined`, and `false` leave the bind unchanged.
     * `true` is rejected on Windows.
     */
    reusePort?: boolean;
  }

  /**
   * A bound TCP listener.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `tcp` feature, which is enabled by default. Absent from
   * an `AudioWorklet` processor realm. A build that does not enable `tcp`
   * leaves this class and {@link listenTcp} absent. `listenTcp` and
   * {@link connectTcp} throw {@link errors.NotCapable} when
   * {@link permissions} does not grant the address.
   */
  class TcpListener {
    private constructor();

    /**
     * The bound address.
     *
     * Each read returns a new object. `hostname` is the bound IP, and `port`
     * is not `0` after an ephemeral bind.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `TcpListener`.
     */
    readonly addr: TcpAddr;

    /**
     * Accepts the next connection.
     *
     * At most one accept waits. The promise rejects {@link errors.BadResource}
     * with `The socket is closed.` when the listener is closed, including
     * when {@link TcpListener.close} runs while this call is waiting, and
     * {@link errors.Busy} with `An accept is already waiting.` when another
     * accept is waiting. An operating-system failure whose kind has a socket class
     * rejects that class. Another failure rejects
     * `The connection could not be accepted.`
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `TcpListener`. `The socket operation failed.` when the promise cannot
     * be created.
     */
    accept(): Promise<TcpConn>;

    /**
     * Closes the listener.
     *
     * A waiting {@link TcpListener.accept} rejects. Dropping the last handle
     * also closes it.
     *
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * listener is already closed.
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `TcpListener`.
     */
    close(): void;
  }

  /**
   * One TCP connection.
   *
   * `read` and `write` run the operating-system call on a background thread.
   * A bad argument throws {@link TypeError} before a promise is returned.
   * Nagle's algorithm is disabled when the operating system allows it.
   * There is no TLS and no half-close.
   */
  class TcpConn {
    private constructor();

    /**
     * The local address. Each read returns a new object.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `TcpConn`.
     */
    readonly localAddr: TcpAddr;

    /**
     * The peer address. Each read returns a new object.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `TcpConn`.
     */
    readonly remoteAddr: TcpAddr;

    /**
     * Reads bytes into `buffer`.
     *
     * Resolves the number of bytes copied, which may be shorter than
     * `buffer`. Resolves `null` when the peer ended the stream. A
     * zero-length buffer resolves `0` and does not wait. At most one read
     * waits. A second read rejects {@link errors.Busy} with
     * `A read is already waiting.` A write may wait at the same time. A
     * closed connection rejects
     * {@link errors.BadResource} with `The socket is closed.` An
     * operating-system failure whose kind has a socket class rejects that
     * class. Another failure rejects `The bytes could not be read.`
     *
     * @param buffer - Destination. A view receives bytes only in its own range.
     * @throws {@link TypeError} `Not enough arguments` when `buffer` is
     * missing. `The data must be a BufferSource.` when it is not a buffer
     * source. `The buffer is detached.` when it is detached.
     * `The buffer is too large.` when it is longer than 2147483647 bytes.
     * `illegal invocation` when the receiver is not a `TcpConn`.
     * `The socket operation failed.` when the promise cannot be created.
     */
    read(buffer: AllowSharedBufferSource): Promise<number | null>;

    /**
     * Writes every byte of `data`.
     *
     * The bytes are copied before the promise is returned. An empty buffer
     * resolves `0`. The promise resolves the number of bytes written, which
     * is `data.byteLength`. At most one write waits. A second write rejects
     * {@link errors.Busy} with `A write is already waiting.` A write that
     * returns zero rejects
     * {@link errors.WriteZero} with `The bytes could not be written.` A
     * closed connection rejects {@link errors.BadResource} with
     * `The socket is closed.`
     *
     * @param data - Payload. A view sends only its own bytes.
     * @throws {@link TypeError} `Not enough arguments` when `data` is
     * missing. `The data must be a BufferSource.` when it is not a buffer
     * source. `The buffer is detached.` when it is detached.
     * `The buffer is too large.` when it is longer than 2147483647 bytes.
     * `illegal invocation` when the receiver is not a `TcpConn`.
     * `The socket operation failed.` when the promise cannot be created.
     */
    write(data: AllowSharedBufferSource): Promise<number>;

    /**
     * Closes the connection.
     *
     * A waiting {@link TcpConn.read} or {@link TcpConn.write} rejects.
     * Dropping the last handle also closes it.
     *
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * connection is already closed.
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * a `TcpConn`.
     */
    close(): void;
  }

  /**
   * Binds a TCP socket.
   *
   * An omitted argument, `null`, or `undefined` binds `127.0.0.1` and an
   * ephemeral port. `hostname` defaults to `"127.0.0.1"`. `localhost` means
   * that address. Any other hostname must be an IP address without brackets.
   * There is no DNS lookup. `port` defaults to `0`. The call blocks the
   * caller for the bind. An IPv6 bind is IPv6-only, so `::` does not
   * accept IPv4.
   *
   * @throws {@link TypeError} `Options must be an object.` when `options` is
   * not an object, `null`, or `undefined`.
   * `The options could not be read.` when the options cannot be read.
   * `The hostname must be an IP address or "localhost".` when the hostname
   * is not. `The port must be an integer from 0 through 65535.` when the
   * port is not. `reusePort must be a boolean.` when `reusePort` is not a
   * boolean primitive.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot reuse a listening port.` when `reusePort` is `true`.
   * @throws {@link Error} `The socket could not bind.` when the operating
   * system refuses the address and the failure is not a socket class.
   * `InvalidInput` throws {@link TypeError} with that message. The
   * operating-system error may set `code` to its errno name.
   * @throws {@link errors.AddrInUse} `The address is already in use.`
   * @throws {@link errors.AddrNotAvailable} `The address is not available.`
   * Another kind with a socket class on {@link errors} throws that class.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the address. Omitted options check `127.0.0.1` and port
   * `0`.
   */
  function listenTcp(options?: ListenTcpOptions | null): TcpListener;

  /**
   * Connects a TCP socket.
   *
   * `addr.hostname` defaults to `"127.0.0.1"`. The exact name `localhost`
   * means that address and is not a DNS lookup. An IP address is that
   * address. Any other non-empty name is resolved. The lookup keeps the
   * trimmed text, including its case and a trailing DNS root dot. An empty
   * or bracketed hostname throws. The call returns a promise and does not
   * block the caller for the connection.
   *
   * @param addr - Destination. An omitted hostname is `127.0.0.1`.
   * @throws {@link TypeError} `Not enough arguments` when `addr` is missing.
   * `The address must be an object.` when it is not an object.
   * `The address could not be read.` when it cannot be read.
   * `The hostname must be an IP address or "localhost".` when the hostname
   * is empty or bracketed. `The port must be an integer from 1 through 65535.`
   * when the port is not. `The socket operation failed.` when the promise
   * cannot be created.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the destination. The check uses the hostname string
   * before `localhost` is rewritten to `127.0.0.1`. A resolved restricted
   * address that is not granted rejects the promise with the same class.
   * @throws {@link Error} `The host could not be resolved.` when the name
   * has no address. `The connection could not be opened.` when the connect
   * fails for a reason that has no socket class.
   * @throws {@link errors.ConnectionRefused} `The connection was refused.`
   * and the other socket classes in {@link errors} for the matching
   * operating-system failure. When several addresses are tried, the
   * rejection is the last failure.
   */
  function connectTcp(addr: TcpAddr): Promise<TcpConn>;

  /**
   * One MX record from {@link resolveDns}.
   *
   * The record and the array that contains it are frozen.
   */
  interface DnsMxRecord {
    readonly preference: number;
    readonly exchange: string;
  }

  /**
   * One SRV record from {@link resolveDns}.
   *
   * The record and the array that contains it are frozen.
   */
  interface DnsSrvRecord {
    readonly priority: number;
    readonly weight: number;
    readonly port: number;
    readonly target: string;
  }

  /**
   * One SOA record from {@link resolveDns}.
   *
   * The record and the array that contains it are frozen.
   */
  interface DnsSoaRecord {
    readonly mname: string;
    readonly rname: string;
    readonly serial: number;
    readonly refresh: number;
    readonly retry: number;
    readonly expire: number;
    readonly minimum: number;
  }

  /**
   * One CAA record from {@link resolveDns}.
   *
   * `critical` is the RFC 8659 Issuer Critical flag, the `0x80` bit of the
   * flags octet. The record and the array that contains it are frozen.
   */
  interface DnsCaaRecord {
    readonly critical: boolean;
    readonly tag: string;
    readonly value: string;
  }

  /**
   * One NAPTR record from {@link resolveDns}.
   *
   * The record and the array that contains it are frozen.
   */
  interface DnsNaptrRecord {
    readonly order: number;
    readonly preference: number;
    readonly flags: string;
    readonly services: string;
    readonly regexp: string;
    readonly replacement: string;
  }

  /**
   * Resolves `host`.
   *
   * Installed when `tcp` or `udp` is enabled. `host` and `type` must be
   * string primitives. The call does not use `ToString`. `"A"` keeps IPv4
   * addresses and `"AAAA"` keeps IPv6. The other types return arrays of
   * records from the system resolver. A `CNAME` in the answer is not
   * followed into another type. A name that exists and has no records of
   * that type resolves `[]`. The lookup keeps the trimmed host, including
   * its case and a trailing DNS root dot, and does not rewrite `localhost`.
   *
   * @param host - Name to resolve.
   * @param type - Record type.
   * @returns Address strings for `"A"` and `"AAAA"`, or typed records.
   * @throws {@link TypeError} `Not enough arguments` when an argument is
   * missing. `The host must be a string.` when `host` is not a string.
   * `The host must not be empty.` when `host` is empty.
   * `The record type must be "A", "AAAA", "CNAME", "NS", "PTR", "MX", "TXT", "SRV", "SOA", "CAA", or "NAPTR".`
   * when `type` is not.
   * @throws {@link errors.NotCapable} when {@link permissions} does not
   * grant `host` with no port. The check runs before a promise is returned.
   * @throws {@link Error} `The host could not be resolved.` when the name
   * cannot be resolved, including a lookup the operating system reports as
   * timed out.
   */
  function resolveDns(host: string, type: "A" | "AAAA"): Promise<string[]>;
  function resolveDns(
    host: string,
    type: "CNAME" | "NS" | "PTR",
  ): Promise<string[]>;
  function resolveDns(host: string, type: "MX"): Promise<DnsMxRecord[]>;
  function resolveDns(host: string, type: "TXT"): Promise<string[][]>;
  function resolveDns(host: string, type: "SRV"): Promise<DnsSrvRecord[]>;
  function resolveDns(host: string, type: "SOA"): Promise<DnsSoaRecord[]>;
  function resolveDns(host: string, type: "CAA"): Promise<DnsCaaRecord[]>;
  function resolveDns(
    host: string,
    type: "NAPTR",
  ): Promise<DnsNaptrRecord[]>;

  /**
   * Options for {@link connectTls}.
   */
  interface TlsOptions {
    /**
     * Server name and connect host.
     *
     * The same destination rules as {@link connectTcp}. The TLS server name
     * is this string after trimming, including when it is `localhost` and
     * the TCP connection uses `127.0.0.1`.
     *
     * @defaultValue `"127.0.0.1"`
     */
    hostname?: string;

    /**
     * TCP port.
     *
     * @defaultValue 443
     */
    port?: number;

    /**
     * Extra PEM certificates trusted in addition to the web PKI roots.
     *
     * `null` or `undefined` adds none. An empty array adds none.
     */
    caCerts?: string[];
  }

  /**
   * Options for {@link startTls}.
   */
  interface StartTlsOptions {
    /**
     * TLS server name.
     *
     * This call does not resolve the name again. The TCP connection is the
     * one `conn` already opened.
     *
     * @defaultValue `"127.0.0.1"`
     */
    hostname?: string;

    /** Extra PEM certificates. The same rules as {@link TlsOptions.caCerts}. */
    caCerts?: string[];
  }

  /**
   * A TLS connection.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `tcp` feature. Absent when `tcp` is off, and absent
   * from an `AudioWorklet` processor realm. `read`, `write`, and `close`
   * follow {@link TcpConn}. A clean read of zero bytes resolves `null`.
   */
  class TlsConn {
    private constructor();

    /** Local address. Each read returns a new object. */
    readonly localAddr: TcpAddr;

    /** Peer address. Each read returns a new object. */
    readonly remoteAddr: TcpAddr;

    /**
     * Reads plaintext into `buffer`.
     *
     * @returns The number of bytes copied, or `null` at the end of the stream.
     */
    read(buffer: AllowSharedBufferSource): Promise<number | null>;

    /**
     * Writes plaintext.
     *
     * @returns The number of bytes written.
     */
    write(data: AllowSharedBufferSource): Promise<number>;

    /** Shuts the socket down. */
    close(): void;
  }

  /**
   * Connects with TLS.
   *
   * The promise resolves after the handshake. Certificate verification is
   * not skipped. `caCerts` is checked before the net permission, so a bad
   * certificate does not prompt.
   *
   * @throws {@link TypeError} `Not enough arguments` when `options` is
   * missing. `Options must be an object.` when it is not an object.
   * `caCerts must be an array of PEM strings.` when `caCerts` is not.
   * `The certificate is not valid PEM.` when a PEM string is empty or cannot
   * be parsed. `The hostname is invalid.` when it cannot be a TLS server name.
   * @throws {@link errors.NotCapable} when {@link permissions} does not
   * grant the destination.
   * @throws {@link Error} `The TLS handshake failed.` when the handshake
   * does not finish. Connect and resolve failures use the same classes as
   * {@link connectTcp}.
   */
  function connectTls(options: TlsOptions): Promise<TlsConn>;

  /**
   * Upgrades an open {@link TcpConn}.
   *
   * The net check uses `options.hostname` and the connection's remote port
   * before the stream is taken. A denial leaves the `TcpConn` open. The call
   * then marks that connection closed without shutting the socket down.
   *
   * @throws {@link TypeError} `Not enough arguments` when an argument is
   * missing. `The connection must be a TcpConn.` when `conn` is not.
   * `Options must be an object.` when `options` is not an object.
   * `The hostname is invalid.` when the server name cannot be used.
   * `caCerts must be an array of PEM strings.` and
   * `The certificate is not valid PEM.` for a bad certificate.
   * @throws {@link errors.Busy} `A read is already waiting.` or
   * `A write is already waiting.` when that call is in progress. The
   * connection stays open.
   * @throws {@link errors.BadResource} `The socket is closed.` when `conn`
   * is closed.
   * @throws {@link Error} `The TLS handshake failed.` when the handshake
   * does not finish. The `TcpConn` is already closed in that case.
   * @throws {@link errors.NotCapable} when {@link permissions} does not
   * grant the hostname and remote port. The `TcpConn` stays open.
   */
  function startTls(conn: TcpConn, options: StartTlsOptions): Promise<TlsConn>;

  /**
   * Bound HTTP server address.
   *
   * `hostname` is an IP address without brackets, or `localhost` on input.
   * A returned address uses the IP the socket is bound to.
   */
  interface HttpAddr {
    /** IP address, or `localhost` when naming a bind. */
    hostname?: string;

    /**
     * TCP port.
     *
     * `0` on {@link listenHttp} asks for an ephemeral port.
     */
    port?: number;
  }

  /** Options for {@link listenHttp}. Omitted fields use the defaults. */
  interface ListenHttpOptions {
    /**
     * Address to bind.
     *
     * @defaultValue `"127.0.0.1"`
     */
    hostname?: string;

    /**
     * Port to bind. `0` asks the operating system for a free port.
     *
     * @defaultValue 0
     */
    port?: number;

    /**
     * Set `SO_REUSEPORT` before the bind.
     *
     * Omitted, `null`, `undefined`, and `false` leave the bind unchanged.
     * `true` is rejected on Windows.
     */
    reusePort?: boolean;
  }

  /**
   * An HTTP/1 server.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `http` feature, which is enabled by default. Absent
   * from an `AudioWorklet` processor realm. A build that does not enable
   * `http` leaves this class and {@link listenHttp} absent. The feature does
   * not enable `tcp` or `fetch`. {@link listenHttp} throws
   * {@link errors.NotCapable} when {@link permissions} does not
   * grant the address. There is no TLS and no HTTP/2.
   */
  class HttpServer {
    private constructor();

    /**
     * The bound address.
     *
     * Each read returns a new object. `hostname` is the bound IP, and `port`
     * is not `0` after an ephemeral bind.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * an `HttpServer`.
     */
    readonly addr: HttpAddr;

    /**
     * Accepts the next HTTP/1 request.
     *
     * At most one accept waits. The promise rejects {@link errors.BadResource}
     * with `The socket is closed.` when the server is closed, including when
     * {@link HttpServer.close} runs while this call is waiting, and
     * {@link errors.Busy} with `An accept is already waiting.` when another
     * accept is waiting. A header block longer than 65536 bytes, or a body longer
     * than 1048576 bytes, rejects {@link Error} with
     * `The request is too large.` A malformed request, or a request that has
     * not fully arrived 10 seconds after its connection was accepted, rejects
     * {@link errors.Http} with `The request could not be read.` An
     * operating-system failure while accepting the connection rejects that
     * socket class, or {@link Error} with
     * `The connection could not be accepted.` when the kind is not listed.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * an `HttpServer`. `The socket operation failed.` when the promise cannot
     * be created.
     */
    accept(): Promise<HttpRequest>;

    /**
     * Closes the listening socket.
     *
     * A waiting {@link HttpServer.accept} rejects. An accepted request stays
     * open. Dropping the last handle also closes the listener.
     *
     * @throws {@link errors.BadResource} `The socket is closed.` when the
     * server is already closed.
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * an `HttpServer`.
     */
    close(): void;
  }

  /**
   * One HTTP request on a connection accepted by {@link HttpServer}.
   *
   * `respond` writes one HTTP/1.1 response and closes the connection.
   * A bad argument throws {@link TypeError} before a promise is returned.
   */
  class HttpRequest {
    private constructor();

    /**
     * The request method.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * an `HttpRequest`.
     */
    readonly method: string;

    /**
     * The origin-form request target, including the query.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * an `HttpRequest`.
     */
    readonly url: string;

    /**
     * The request body.
     *
     * Each read returns a new `Uint8Array`. An absent `Content-Length` is
     * empty.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is not
     * an `HttpRequest`.
     */
    readonly body: Uint8Array<ArrayBuffer>;

    /**
     * Writes the response and closes the connection.
     *
     * A string is encoded as UTF-8 and sent as `text/plain;charset=UTF-8`.
     * A buffer is sent as `application/octet-stream`. The bytes are copied
     * before the promise is returned. A second call while a write is waiting
     * rejects {@link errors.Busy} with `A response is already waiting.`
     * A second call after the write has succeeded throws {@link Error} with
     * `The response was already sent.` `status` defaults to `200`. A closed
     * request rejects {@link errors.BadResource} with
     * `The socket is closed.` A write that returns zero rejects
     * {@link errors.WriteZero} with `The response could not be written.`
     * A listed socket failure rejects that class. Any other failed write
     * rejects {@link Error} with `The response could not be written.`
     *
     * @param body - Response payload. A view sends only its own bytes.
     * @param status - HTTP status from 200 through 599. A `204` or `304`
     * response sends no body, `Content-Length`, or `Content-Type`.
     * @param headers - Extra response headers. A caller `content-type`
     * replaces the default. `content-length`, `transfer-encoding`, and
     * `connection` are rejected.
     * @throws {@link TypeError} `Not enough arguments` when `body` is
     * missing. `The data must be a string or a BufferSource.` when it is
     * neither. `The buffer is detached.` when it is detached.
     * `The data is too large.` when it is longer than 1048576 bytes.
     * `The status must be an integer from 200 through 599.` when `status`
     * is present and is not. `A 204 or 304 response cannot have a body.`
     * when that status has a non-empty `body`. `The headers must be an
     * object.` when
     * `headers` is not an object. `There are too many headers.` when there
     * are more than 64. `The header name is invalid.` when a name is not a
     * token. `The header cannot be set.` for `content-length`,
     * `transfer-encoding`, or `connection`. `The header value is invalid.`
     * when a value is not a string or contains CR, LF, or NUL.
     * `illegal invocation` when the receiver is not
     * an `HttpRequest`. `The socket operation failed.` when the promise
     * cannot be created.
     */
    respond(
      body: string | AllowSharedBufferSource,
      status?: number,
      headers?: Record<string, string> | null,
    ): Promise<void>;
  }

  /**
   * Binds an HTTP/1 server.
   *
   * An omitted argument, `null`, or `undefined` binds `127.0.0.1` and an
   * ephemeral port. `hostname` defaults to `"127.0.0.1"`. `localhost` means
   * that address. Any other hostname must be an IP address without brackets.
   * There is no DNS lookup. `port` defaults to `0`. The call blocks the
   * caller for the bind. An IPv6 bind is IPv6-only, so `::` does not
   * accept IPv4.
   *
   * @throws {@link TypeError} `Options must be an object.` when `options` is
   * not an object, `null`, or `undefined`.
   * `The options could not be read.` when the options cannot be read.
   * `The hostname must be an IP address or "localhost".` when the hostname
   * is not. `The port must be an integer from 0 through 65535.` when the
   * port is not. `reusePort must be a boolean.` when `reusePort` is not a
   * boolean primitive.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot reuse a listening port.` when `reusePort` is `true`.
   * @throws {@link Error} `The socket could not bind.` when the operating
   * system refuses the address and the failure is not a socket class.
   * `InvalidInput` throws {@link TypeError} with that message. The
   * operating-system error may set `code` to its errno name.
   * @throws {@link errors.AddrInUse} `The address is already in use.`
   * @throws {@link errors.AddrNotAvailable} `The address is not available.`
   * Another kind with a socket class on {@link errors} throws that class.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the address. Omitted options check `127.0.0.1` and port
   * `0`.
   */
  function listenHttp(options?: ListenHttpOptions | null): HttpServer;

  /**
   * A process signal {@link addSignalListener} can catch.
   *
   * On Windows only `"SIGINT"` and `"SIGTERM"` succeed. The other names
   * throw {@link errors.NotSupported}.
   */
  type SignalName =
    | "SIGHUP"
    | "SIGINT"
    | "SIGQUIT"
    | "SIGPIPE"
    | "SIGALRM"
    | "SIGTERM"
    | "SIGUSR1"
    | "SIGUSR2"
    | "SIGCHLD"
    | "SIGCONT"
    | "SIGTSTP"
    | "SIGTTIN"
    | "SIGTTOU"
    | "SIGURG"
    | "SIGXCPU"
    | "SIGXFSZ"
    | "SIGVTALRM"
    | "SIGPROF"
    | "SIGWINCH"
    | "SIGIO"
    | "SIGPWR"
    | "SIGSTKFLT"
    | "SIGINFO"
    | "SIGEMT";

  /**
   * A signal {@link Child.kill} can send.
   *
   * `"SIGKILL"`, `"SIGSTOP"`, and `"SIGABRT"` can be sent and cannot be
   * caught. On Windows only an omitted name, `"SIGKILL"`, and `"SIGTERM"`
   * succeed.
   */
  type ChildSignal =
    | SignalName
    | "SIGKILL"
    | "SIGSTOP"
    | "SIGABRT";

  /**
   * Runs `listener` when this process receives `signal`.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `signal` feature, which is enabled by default. Absent
   * from an `AudioWorklet` processor realm. A build that does not enable
   * `signal` leaves this function and {@link removeSignalListener} absent.
   * The feature does not enable `window`. There is no permission prompt.
   * The same function object is registered once for a signal. Listeners run
   * on that realm's thread, with no arguments, and do not keep the process
   * alive. While one is registered, that signal does not terminate the
   * process. On macOS and Linux the names in {@link SignalName} can be
   * caught. Linux accepts `"SIGPWR"` and `"SIGSTKFLT"`. macOS accepts
   * `"SIGINFO"` and `"SIGEMT"`. `"SIGKILL"` and `"SIGSTOP"` cannot be
   * caught. Fatal signals, including `"SIGABRT"`, are not caught. On
   * Windows, `"SIGTERM"` is `CTRL_BREAK_EVENT` and `"SIGINT"` is
   * `CTRL_C_EVENT`. A Windows process without a console does not observe
   * those events.
   *
   * @param signal - A catchable signal name. A string primitive.
   * @param listener - Called once for each delivery, in registration order.
   * @throws {@link TypeError} `Not enough arguments` when an argument is
   * missing. `The signal must be a string.` when `signal` is not a string.
   * `The signal cannot be caught.` for `"SIGKILL"` or `"SIGSTOP"`.
   * `The signal is not supported.` when the name is not catchable.
   * `The listener must be a function.` when `listener` is not a function.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot catch this signal.` when `signal` is a Unix name other
   * than `"SIGINT"` or `"SIGTERM"`.
   * @throws {@link Error} `The signal could not be caught.` when the
   * operating system refuses the handler.
   */
  function addSignalListener(
    signal: SignalName,
    listener: () => void,
  ): void;

  /**
   * Removes a listener registered with {@link addSignalListener}.
   *
   * Removing a function that is not registered succeeds. The last listener
   * for a signal, across every realm, restores that signal's previous
   * disposition. Shutting down one realm does not remove another realm's
   * listeners.
   *
   * @param signal - A catchable signal name. A string primitive.
   * @param listener - The function passed to {@link addSignalListener}.
   * @throws {@link TypeError} `Not enough arguments` when an argument is
   * missing. `The signal must be a string.` when `signal` is not a string.
   * `The signal cannot be caught.` for `"SIGKILL"` or `"SIGSTOP"`.
   * `The signal is not supported.` when the name is not catchable.
   * `The listener must be a function.` when `listener` is not a function.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot catch this signal.` when `signal` is a Unix name other
   * than `"SIGINT"` or `"SIGTERM"`.
   */
  function removeSignalListener(
    signal: SignalName,
    listener: () => void,
  ): void;

  /**
   * Asks the operating system to deliver `signal` to this process.
   *
   * Installed only for `yuzuko test` when the `signal` feature is enabled.
   * Absent during `yuzuko run` and `yuzuko repl`. The call returns after the
   * delivery has been queued for this realm. It does not call `listener`.
   * On Unix this is `raise`. On Windows it is `GenerateConsoleCtrlEvent`
   * for the console process group.
   *
   * @param signal - A catchable signal name. A string primitive.
   * @throws {@link TypeError} `Not enough arguments` when `signal` is
   * missing. `The signal must be a string.` when it is not a string.
   * `The signal cannot be caught.` for `"SIGKILL"` or `"SIGSTOP"`.
   * `The signal is not supported.` when the name is not catchable.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot catch this signal.` when `signal` is a Unix name other
   * than `"SIGINT"` or `"SIGTERM"`.
   * @throws {@link Error} `The signal is not caught.` when this realm has
   * no listener for `signal`. `The signal could not be delivered.` when
   * the operating system does not accept it.
   */
  function raiseSignal(signal: SignalName): void;

  /**
   * Arguments for {@link spawn}.
   *
   * Omitted `args` passes no arguments. Fields other than `args`, `stdin`,
   * `stdout`, `stderr`, `env`, `cwd`, `clearEnv`, `uid`, `gid`, and
   * `signal` are ignored.
   */
  interface SpawnOptions {
    /** Arguments passed to the program. There is no shell. */
    args?: string[] | null;

    /**
     * Standard input.
     *
     * `"null"` closes it, `"inherit"` uses the parent's input, and
     * `"piped"` exposes {@link Child.stdin}. The default is `"null"`.
     * A string primitive. `"collect"` is rejected.
     */
    stdin?: "null" | "inherit" | "piped" | null;

    /**
     * Standard output.
     *
     * `"collect"` retains the bytes for {@link Child.output}. `"null"`
     * discards them, `"inherit"` uses the parent's output, and `"piped"`
     * exposes {@link Child.stdout}. The default is `"collect"`. A string
     * primitive.
     */
    stdout?: "null" | "inherit" | "piped" | "collect" | null;

    /**
     * Standard error. The same modes as {@link SpawnOptions.stdout}.
     *
     * The default is `"collect"`.
     */
    stderr?: "null" | "inherit" | "piped" | "collect" | null;

    /**
     * Environment names to set or remove.
     *
     * A string sets that name. `null` removes it. When {@link clearEnv} is
     * not `true`, the child inherits every variable this object does not
     * replace, and `spawn` requires env access for the whole environment,
     * including when `env` is omitted. When {@link clearEnv} is `true`, the
     * child starts from an empty environment, only these names are
     * assigned, a removal does nothing, and that whole-environment grant
     * is not required. On Windows, names are case-insensitive and removals
     * are applied before assignments. Unless `run` is granted as a whole,
     * a variable whose name begins with `LD_` or `DYLD_` is rejected.
     */
    env?: { [name: string]: string | null } | null;

    /**
     * Starts the child from an empty environment before `env` is applied.
     *
     * Omitted, `null`, `undefined`, and `false` leave the environment
     * inherited. The boolean primitive `true` clears it. Any other value
     * throws. The call does not use `ToBoolean`.
     */
    clearEnv?: boolean | null;

    /**
     * User id for the child.
     *
     * Omitted, `null`, and `undefined` leave the id unchanged. A present
     * value is a number primitive and an integer from 0 through
     * 4294967295. The call does not use `ToNumber`. On Windows a present
     * id throws {@link errors.NotSupported}.
     */
    uid?: number | null;

    /**
     * Group id for the child.
     *
     * The same rules as {@link uid}.
     */
    gid?: number | null;

    /**
     * Aborts the child when this signal aborts.
     *
     * Omitted, `null`, and `undefined` leave the child running until it
     * exits. A signal that is already aborted throws before the process
     * is created. A later `abort` terminates the child the same way as
     * {@link Child.kill} with no argument.
     */
    signal?: AbortSignal | null;

    /**
     * Working directory for the child.
     *
     * A string or a `file:` URL. Omitted, `null`, `undefined`, and `""`
     * inherit the current directory. A relative string is joined to the
     * process current directory before the read check, and the child uses
     * that absolute directory.
     */
    cwd?: string | URL | null;
  }

  /**
   * The exit state and captured output of a {@link Child}.
   *
   * `code` is `null` when a signal terminated the process. `signal` is
   * `null` when the process exited, and it is always `null` on Windows.
   * A stream that was `"null"` or `"inherit"` is an empty `Uint8Array`.
   * The object is frozen. `stdout` and `stderr` stay writable views.
   * Assigning a field leaves the value unchanged. In strict mode that
   * assignment throws {@link TypeError}. A classic script continues with
   * the field unchanged.
   */
  interface ChildOutput {
    readonly code: number | null;
    readonly signal: number | null;
    readonly stdout: Uint8Array<ArrayBuffer>;
    readonly stderr: Uint8Array<ArrayBuffer>;
  }

  /**
   * The exit state of a {@link Child}, without its output.
   *
   * `code` is `null` when a signal terminated the process. `signal` is
   * `null` when the process exited, and it is always `null` on Windows.
   * The object is frozen. Assigning a field leaves the value unchanged.
   * In strict mode that assignment throws {@link TypeError}. A classic
   * script continues with the field unchanged.
   */
  interface ChildStatus {
    readonly code: number | null;
    readonly signal: number | null;
  }

  /**
   * A child process started by {@link spawn}.
   *
   * `output`, `status`, and piped reads and writes run outside the calling
   * thread. A running child keeps the event loop alive until it exits. A
   * collected stream keeps it alive until that collection finishes, and a
   * piped read or write keeps it alive until that promise settles. Dropping
   * this object does not terminate the process. It closes a piped standard
   * input that is still open. Realm shutdown terminates a child that is
   * still running.
   */
  class Child {
    private constructor();

    /**
     * The operating-system process id.
     *
     * The value stays after the process exits.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly pid: number;

    /**
     * How standard input was opened: `"null"`, `"inherit"`, or `"piped"`.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly stdinMode: "null" | "inherit" | "piped";

    /**
     * How standard output was opened.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly stdoutMode: "null" | "inherit" | "piped" | "collect";

    /**
     * How standard error was opened.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly stderrMode: "null" | "inherit" | "piped" | "collect";

    /**
     * Byte sink for piped standard input.
     *
     * `null` unless {@link Child.stdinMode} is `"piped"`. Each read returns
     * the same stream. A chunk that is not a buffer source errors the
     * stream with `The data must be a BufferSource.` A write that returns
     * no bytes errors it with `The write wrote no bytes.` Closing the
     * stream closes standard input.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly stdin: WritableStream<AllowSharedBufferSource> | null;

    /**
     * Byte stream of piped standard output.
     *
     * `null` unless {@link Child.stdoutMode} is `"piped"`. Each read returns
     * the same stream. A pull reads at most 16384 bytes. There is no byte
     * cap.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly stdout: ReadableStream<Uint8Array<ArrayBuffer>> | null;

    /**
     * Byte stream of piped standard error.
     *
     * `null` unless {@link Child.stderrMode} is `"piped"`. Each read returns
     * the same stream. A pull reads at most 16384 bytes.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`.
     */
    readonly stderr: ReadableStream<Uint8Array<ArrayBuffer>> | null;

    /**
     * Collects the exit status and the captured output.
     *
     * A second call returns the same promise. A `"collect"` stream holds at
     * most 1048576 bytes. A larger stream rejects the promise with
     * {@link Error} `The child output is too large.` and terminates the
     * process. {@link Child.status} rejects with that same error. Another
     * collection failure rejects with {@link Error}
     * `The child process failed.` A piped standard input still allows this
     * call.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`. `The child output is not collected.` when standard
     * output or standard error is `"piped"`. `The child process failed.`
     * when the promise cannot be created.
     */
    output(): Promise<ChildOutput>;

    /**
     * Resolves when the process exits.
     *
     * A second call returns the same promise. This does not read the pipes.
     * A collected stream that exceeds 1048576 bytes rejects the promise
     * with {@link Error} `The child output is too large.`
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`. `The child process failed.` when the promise cannot
     * be created.
     */
    status(): Promise<ChildStatus>;

    /**
     * Reads piped standard output into `buffer`.
     *
     * The promise resolves the number of bytes written into `buffer`, or
     * `null` at the end of the stream. A zero-length buffer resolves `0`
     * and does not read. One read can wait.
     *
     * @param buffer - Destination bytes. An `ArrayBuffer`, a
     * `SharedArrayBuffer`, or a view, including a view with a byte offset.
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`. `Not enough arguments` when `buffer` is missing.
     * `The data must be a BufferSource.` when it is not one.
     * `The buffer is detached.` when it is detached.
     * `The buffer is too large.` when it is longer than 2147483647 bytes.
     * `The standard output is not piped.` when standard output is not
     * `"piped"`. `A read is already waiting.` when a read is in progress.
     * `The bytes could not be read.` when the promise cannot be created.
     * @throws {@link Error} `The bytes could not be read.` when the read
     * fails. The process is left running.
     */
    readStdout(buffer: AllowSharedBufferSource): Promise<number | null>;

    /**
     * Reads piped standard error into `buffer`.
     *
     * The promise resolves the number of bytes written into `buffer`, or
     * `null` at the end of the stream. The checks match
     * {@link Child.readStdout}, with `The standard error is not piped.`
     * when standard error is not `"piped"`.
     *
     * @param buffer - Destination bytes.
     * @throws {@link TypeError} The same failures as {@link Child.readStdout}
     * for a missing receiver, a missing or unusable buffer, a read that is
     * already waiting, or a promise that cannot be created.
     * `The standard error is not piped.` when standard error is not
     * `"piped"`.
     * @throws {@link Error} `The bytes could not be read.` when the read
     * fails.
     */
    readStderr(buffer: AllowSharedBufferSource): Promise<number | null>;

    /**
     * Writes `data` to piped standard input.
     *
     * The bytes are copied before the call returns. The promise resolves
     * the number of bytes written. One write can wait.
     *
     * @param data - Bytes to write.
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`. `Not enough arguments` when `data` is missing.
     * `The data must be a BufferSource.` when it is not one.
     * `The buffer is detached.` when it is detached.
     * `The buffer is too large.` when it is longer than 2147483647 bytes.
     * `The standard input is not piped.` when standard input is not
     * `"piped"`. `The standard input is closed.` when it is already closed.
     * `A write is already waiting.` when a write is in progress.
     * `The bytes could not be written.` when the promise cannot be created.
     * @throws {@link Error} `The bytes could not be written.` when the
     * write fails.
     */
    writeStdin(data: AllowSharedBufferSource): Promise<number>;

    /**
     * Closes piped standard input.
     *
     * A write that is already waiting finishes first, and the pipe then
     * closes. Dropping the {@link Child} closes an input that is still open.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`. `The standard input is not piped.` when it is not
     * `"piped"`. `The standard input is closed.` when it is already closed.
     */
    closeStdin(): void;

    /**
     * Terminates the process if it is still running.
     *
     * An omitted argument or `undefined` sends `SIGKILL` on Unix and calls
     * `TerminateProcess` with exit code 1 on Windows. A process that has
     * already exited is left alone. That call still checks a present
     * signal name. Calling `kill` again with no argument succeeds. On Unix
     * `signal` is a catchable name, `"SIGKILL"`, `"SIGSTOP"`, or
     * `"SIGABRT"`. On Windows `"SIGKILL"` and `"SIGTERM"` call
     * `TerminateProcess` with exit code 1. The pipes close, so a blocked
     * read ends.
     *
     * @param signal - Signal name. A string primitive. Omitted and
     * `undefined` use the default termination.
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Child`. `The signal must be a string.` when `signal` is
     * `null` or not a string primitive. On Unix,
     * `The signal is not supported.` when the name cannot be sent.
     * @throws {@link errors.NotSupported} On Windows,
     * `Windows cannot signal a child with this signal.` when `signal` is
     * a string other than `"SIGKILL"` or `"SIGTERM"`.
     */
    kill(signal?: ChildSignal): void;
  }

  /**
   * Starts `command` as a child process.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `child` feature, which is enabled by default. Absent
   * from an `AudioWorklet` processor realm. A build that does not enable
   * `child` leaves this function and {@link Child} absent. The feature does
   * not enable `window`. There is no shell. The call throws
   * {@link errors.NotCapable} when {@link permissions} does not
   * grant the program, the working directory, or a name in `env`. Unless
   * `clearEnv` is `true`, it also requires env access for the whole
   * environment. When `clearEnv` is `true`, the child starts from an empty
   * environment and only the names in `env` are assigned. Otherwise the
   * child inherits every variable `options.env` does not replace. A bare
   * run grant matches a bare
   * command name. A command that contains `/` or `\` needs a path grant
   * for the file the operating system would execute. A relative command is
   * resolved from `cwd` when that option is set. When `run` is not granted
   * as a whole, that command is passed as an absolute path, including when
   * the file cannot be resolved. Read access to `cwd` is
   * checked before the directory is queried. Standard input defaults to
   * closed. Standard output and standard error are collected unless a
   * mode selects another disposition. The call blocks only while the
   * operating system creates the process.
   *
   * @param command - Program path or name. A non-empty string primitive.
   * @param options - Arguments, standard streams, environment, user and
   * group ids, an abort signal, and the working directory. Omitted,
   * `null`, and `undefined` pass no arguments and use the defaults.
   * @throws {@link TypeError} `Not enough arguments` when `command` is
   * missing. `The command must be a string.` when it is not a string.
   * `The command must not be empty.` when it is empty.
   * `Options must be an object.` when `options` is not an object, `null`,
   * or `undefined`. `The options could not be read.` when the options
   * cannot be read. `The arguments must be an array of strings.` when
   * `args` is not an array of string primitives.
   * `There are too many arguments.` when `args` has more than 4096
   * elements. `The command and arguments must not contain a null
   * character.` when one does.
   * `The standard input must be "null", "inherit", or "piped".` when
   * `stdin` is another value. `The standard stream must be "null",
   * "inherit", "piped", or "collect".` when `stdout` or `stderr` is
   * another value. `The environment must be an object.` when `env` is not
   * an object. `The name must be a string.`, `The name must not be empty.`,
   * and `The name must not contain `=` or NUL.` for an environment name.
   * `The value must be a string or null.` and `The value must not contain
   * NUL.` for an environment value. `The path must be a string or a file
   * URL.`, `The URL scheme must be file.`, `The URL is invalid.`,
   * `The file URL is invalid.`, and `The path must not contain NUL.` for
   * `cwd`. `clearEnv must be a boolean.` when `clearEnv` is not a boolean.
   * `The user id must be an integer from 0 through 4294967295.` and
   * `The group id must be an integer from 0 through 4294967295.` when
   * `uid` or `gid` is not that integer. `The signal must be an
   * AbortSignal.` when `signal` is not an `AbortSignal`.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the program, read access to `cwd`, or a name in `env`.
   * Unless `clearEnv` is `true`, env access for the whole environment is
   * also required. A bare run grant matches a bare
   * command name only when `PATH` finds the executable recorded for that
   * name. A command with no `/` or `\` does not match a path grant. A
   * command that contains `/` or `\` needs a path grant for the file that
   * would run. Unless `run` is granted as a whole, an `LD_` or `DYLD_`
   * variable in the child environment is rejected with the unscoped run
   * message. A missing grant for `cwd` does not report whether that
   * directory exists.
   * @throws {@link errors.NotSupported} On Windows,
   * `Windows cannot set a user or group id.` when `uid` or `gid` is a
   * valid id.
   * @throws {@link DOMException} `AbortError` with
   * `The signal has already been aborted.` when `signal` is already
   * aborted. The process is not created.
   * @throws {@link errors.NotFound} `The directory was not found.` when a
   * granted `cwd` is missing.
   * @throws {@link errors.NotADirectory} `The path is not a directory.`
   * when a granted `cwd` is not a directory.
   * @throws {@link Error} `The child process could not be started.` when
   * the operating system refuses the program and that failure has no
   * dedicated class. `InvalidInput` throws {@link TypeError} with that
   * message. Another operating-system failure throws the class Deno uses
   * for that error, with the same message. `code` is the errno name when
   * Deno would set one.
   */
  function spawn(
    command: string,
    options?: SpawnOptions | null,
  ): Child;

  /**
   * A parameter type {@link dlopen} can pass to a C function.
   *
   * `"i32"`, `"pointer"`, `"buffer"`, and `"cstring"` are the integer class
   * and may be mixed, up to 4. `"f64"` cannot be mixed with them, and at
   * most two `"f64"` parameters are accepted.
   */
  type ForeignType = "i32" | "f64" | "pointer" | "buffer" | "cstring";

  /**
   * A result type {@link dlopen} can return from a C function.
   *
   * `"buffer"` is not a result. An `"f64"` function returns `"void"` or
   * `"f64"`. An integer-class function returns `"void"`, `"i32"`,
   * `"pointer"`, or `"cstring"`.
   */
  type ForeignResult = "void" | "i32" | "f64" | "pointer" | "cstring";

  /**
   * The `extern "C"` shape of one symbol passed to {@link dlopen}.
   *
   * Omitted `parameters` means no arguments. Omitted `result` means `void`.
   * An array longer than 4 is rejected before its elements are read.
   * `"f64"` shapes are `() -> void`, `() -> f64`, `(f64) -> f64`,
   * `(f64, f64) -> f64`, `(f64) -> void`, and `(f64, f64) -> void`. Every
   * other accepted shape is an integer-class combination of up to 4
   * parameters with a `void`, `"i32"`, `"pointer"`, or `"cstring"` result.
   */
  interface ForeignFunction {
    /**
     * Argument types. Each entry is a string primitive `"i32"`, `"f64"`,
     * `"pointer"`, `"buffer"`, or `"cstring"`.
     */
    parameters?: ForeignType[] | null;
    /**
     * Return type. A string primitive `"void"`, `"i32"`, `"f64"`,
     * `"pointer"`, or `"cstring"`.
     */
    result?: ForeignResult | null;
  }

  /**
   * A native library opened by {@link dlopen}.
   *
   * `symbols` and `close` run on the caller thread. An open library does
   * not keep the event loop alive. Dropping this object unloads the
   * library, so it must stay reachable while a symbol function runs.
   * Realm shutdown unloads a library that is still open.
   */
  class Library {
    private constructor();

    /**
     * The functions resolved when the library was opened.
     *
     * Each read returns the same object. Its own properties are host
     * functions named by the C symbol. A function's `length` is its
     * parameter count. `i32` arguments use `ToInt32`. `f64` arguments use
     * `ToNumber`. A `pointer` is `null`, a bigint primitive, or a
     * non-negative integer number primitive, and the result is a bigint
     * (`0n` for the null pointer). A `buffer` is an `ArrayBuffer`, a
     * `SharedArrayBuffer`, or a view. A `cstring` argument is a string
     * primitive, and a `cstring` result is a string or `null`. A `void`
     * result is `undefined`. An `i32` or `f64` result is a number. A buffer
     * or C-string pointer is valid only for that call. Extra arguments are
     * ignored.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Library`, or when the called function is not one of these
     * symbols. `Not enough arguments` when a symbol call omits a
     * parameter. `The argument could not be converted.` when a number,
     * bigint, or pointer cannot be converted. `The data must be a
     * BufferSource.`, `The buffer is detached.`, and `The buffer is too
     * large.` for a buffer argument. `The string must be a string.` and
     * `The string must not contain a null character.` for a C string.
     * @throws {@link Error} `The library is closed.` when a symbol is
     * called after {@link Library.close} or after this object is dropped.
     * `The result is not a C string.` when a string result has no NUL
     * within 1048576 bytes.
     */
    readonly symbols: {
      [name: string]: (
        ...args: Array<
          number | bigint | null | AllowSharedBufferSource | string
        >
      ) => number | bigint | string | null | undefined;
    };

    /**
     * Unloads the library.
     *
     * On Unix this is `dlclose`. On Windows this is `FreeLibrary`. A
     * second call throws. Calls through `symbols` then throw as well.
     * If the operating system refuses to unload, the library still stays
     * closed to JavaScript.
     *
     * @throws {@link TypeError} `illegal invocation` when the receiver is
     * not a `Library`.
     * @throws {@link Error} `The library is closed.` when the library was
     * already closed.
     */
    close(): void;
  }

  /**
   * Loads a native library and returns functions for its C symbols.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `ffi` feature, which is enabled by default. Absent
   * from an `AudioWorklet` processor realm. A build that does not enable
   * `ffi` leaves this function and {@link Library} absent. The feature does
   * not enable `window`. The call throws {@link DOMException}
   * `NotCapable` when {@link permissions} does not grant `path`. A
   * path that contains `/` or `\` is that file. A path with no separator
   * is allowed only when `ffi` is granted as a whole. A directory grant
   * does not cover it. The call blocks while the operating system loads
   * `path` and resolves every symbol. On Unix this is `dlopen` with
   * `RTLD_NOW` and `RTLD_LOCAL`, then `dlsym`. A path that contains `/` or
   * `\` is the absolute path from the permission check. A name with no
   * separator is passed through and searched by the loader. The C name has no Mach-O
   * underscore. On Windows a path with no separator is `LoadLibraryW`. A
   * path that contains `/` or `\` is the absolute path from the permission
   * check, opened with `LoadLibraryExW` and `LOAD_WITH_ALTERED_SEARCH_PATH`,
   * so the loader does not search for another file of that relative name.
   * `GetProcAddress` resolves each symbol. Symbol definitions are checked
   * before the library is opened.
   *
   * @param path - Library path. A non-empty string primitive.
   * @param symbols - Own enumerable string keys are C names. Each value
   * describes that function's parameters and result.
   * @throws {@link TypeError} `Not enough arguments` when an argument is
   * missing. `The path must be a string.` when `path` is not a string.
   * `The path must not be empty.` when it is empty.
   * `The path must not contain a null character.` when it contains one.
   * `The symbols must be an object.` when `symbols` is not an object.
   * `The symbols could not be read.` when the object cannot be read.
   * `The symbol name must be a string.` when a name is not a string.
   * `The symbol name must not be empty.` when a name is empty.
   * `The symbol name must not contain a null character.` when it contains
   * one. `There are too many symbols.` when there are more than 256.
   * `The symbol definition must be an object.` when a value is not an
   * object. `The function type is not supported.` when the parameters and
   * result are not one of the supported shapes.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant `path`. A path with no `/` or `\` needs `ffi` granted
   * as a whole. The message is
   * `Requires ffi access, run again with the --allow-ffi flag`. A path
   * that contains a separator and is outside the grant names that path.
   * @throws {@link Error} `The library could not be opened.` when the
   * operating system refuses the library or a symbol is missing. No
   * library is returned.
   */
  function dlopen(
    path: string,
    symbols: { [name: string]: ForeignFunction },
  ): Library;

  /**
   * Reads the first supported video track and the first supported audio
   * track from one media file.
   *
   * {@link demux} returns this object. There is no public constructor. An
   * MP4 file contributes its first `avc1`, `avc3`, or `av01` track and its
   * first `mp4a` track. A WebM or Matroska file contributes its first
   * `V_AV1` track and its first `A_OPUS` or `A_VORBIS` track. A later track
   * of the same type is omitted. `getDecoderConfig` does not copy a sample.
   * `seek` copies one sample. `read` returns a stream that copies one
   * sample when the consumer reads it. Chunk timestamps are microseconds.
   * The times passed to `seek` and `read` are seconds.
   *
   * @throws {@link TypeError} `Illegal constructor`.
   */
  class Demuxer {
    private constructor();

    /**
     * A new decoder configuration for the first track of `type`.
     *
     * `description` is a new `Uint8Array` each call. Changing it does not
     * change the file or a later call. A video configuration has `codec`,
     * `description`, `codedWidth`, and `codedHeight`. An audio
     * configuration has `codec`, `description`, `sampleRate`, and
     * `numberOfChannels`. An empty track still returns this configuration.
     *
     * @param type - `"video"` or `"audio"`.
     * @throws {@link TypeError} `Not enough arguments` when `type` is
     * missing. `The media type is not video or audio` when `type` is
     * another string. A thrown `toString` propagates. `illegal invocation`
     * when the receiver is not a demuxer.
     * @throws {@link DOMException} `EncodingError`
     * `The file has no video track` or `The file has no audio track` when
     * that track is absent. `The media samples could not be returned` when
     * the configuration cannot be built.
     */
    getDecoderConfig(type: "video"): VideoDecoderConfig;
    getDecoderConfig(type: "audio"): AudioDecoderConfig;

    /**
     * Copies the sample at `time` into a new chunk.
     *
     * `time` is seconds. It is rounded to microseconds. A video sample is
     * the key sample at or before that time. An audio sample is the sample
     * at or before that time. A time before the first sample uses the first
     * sample. A time past the last sample uses the last sample, and a video
     * time then walks back to a key sample. Each call returns a new chunk.
     *
     * @param type - `"video"` or `"audio"`.
     * @param time - Seconds on the media timeline.
     * @throws {@link TypeError} `Not enough arguments` when an argument is
     * missing. `The media type is not video or audio` when `type` is
     * another string. `The time is not a finite number` when `time` is not
     * finite. A thrown `toString` or `valueOf` propagates.
     * `illegal invocation` when the receiver is not a demuxer.
     * @throws {@link RangeError} `The time is negative` when `time` is
     * negative. `The time is out of range` when the microsecond value does
     * not fit in a 64-bit integer.
     * @throws {@link DOMException} `EncodingError`
     * `The file has no video track` or `The file has no audio track` when
     * that track is absent. `The track has no samples` when the track is
     * empty. `The media samples could not be returned` when the sample
     * cannot be copied.
     */
    seek(type: "video", time: number): EncodedVideoChunk;
    seek(type: "audio", time: number): EncodedAudioChunk;

    /**
     * A stream of samples from `start` until `end`, in decode order.
     *
     * `start` and `end` are seconds. An omitted `start`, or `undefined`,
     * is 0. An omitted `end`, `undefined`, or a value that rounds to 0
     * microseconds, including `null`, reads through the last sample. A
     * sample whose timestamp is greater than or equal to `end` is excluded.
     * A video stream starts at the key sample at or before `start`. An
     * audio stream starts at the sample at or before `start`. The stream
     * is constructed with `highWaterMark` 0. It copies one sample when the
     * consumer reads it, and it does not pull while it is constructed.
     * Each read returns a new chunk. An empty track closes on the first
     * read.
     *
     * @param type - `"video"` or `"audio"`.
     * @param start - First time, in seconds. The default is 0.
     * @param end - Exclusive end, in seconds. The default reads through
     * the last sample.
     * @throws {@link TypeError} `Not enough arguments` when `type` is
     * missing. `The media type is not video or audio` when `type` is
     * another string. `The time is not a finite number` when `start` or
     * `end` is present and not finite. A thrown `toString` or `valueOf`
     * propagates. `illegal invocation` when the receiver is not a demuxer.
     * @throws {@link RangeError} `The time is negative` when `start` or
     * `end` is negative. `The time is out of range` when the microsecond
     * value does not fit in a 64-bit integer.
     * @throws {@link DOMException} `EncodingError`
     * `The file has no video track` or `The file has no audio track` when
     * that track is absent. `The media samples could not be returned` when
     * the stream cannot be opened. A failed copy while the consumer reads
     * errors the stream with that same `EncodingError`.
     */
    read(
      type: "video",
      start?: number,
      end?: number,
    ): ReadableStream<EncodedVideoChunk>;
    read(
      type: "audio",
      start?: number,
      end?: number,
    ): ReadableStream<EncodedAudioChunk>;
  }

  /**
   * Reads an MP4, WebM, or Matroska file into a {@link Demuxer}.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `codec` feature. Absent from an `AudioWorklet`
   * processor realm. A build without `codec` leaves this function absent.
   * The call is synchronous and does not decode a frame or start a clock.
   * A leading EBML header selects WebM or Matroska. Any other bytes are
   * read as MP4. A failed WebM parse is not read again as MP4.
   *
   * When the runtime is built with `fs`, `data` may be a branded
   * {@link FsFile}. Recognition uses that brand. `Symbol.hasInstance`, the
   * prototype, and the file's methods are not consulted. A regular file is
   * read from offset 0, and the caller's position stays where it was. The
   * demuxer keeps its own descriptor, so {@link FsFile.close} on the
   * original does not close it. On Windows that descriptor is a new open
   * of the same file, because a duplicated handle shares the file pointer.
   * Fast Start MP4, a file whose
   * `moov` precedes the first `mdat` or `moof`, and WebM or Matroska are
   * indexed by ranged reads. Those sample bytes stay in the file until
   * `seek` or a `read` pull copies that one sample. A later write can
   * change a sample that has not been copied. An MP4 whose first `mdat` or
   * `moof` precedes `moov`, and a descriptor that is not a regular file, is
   * copied entirely and then behaves as a buffer. A non-regular file is
   * read from the current position through the end. A build without `fs`
   * does not accept {@link FsFile}. The same rules apply in a dedicated
   * worker.
   *
   * An MP4 file returns the first `avc1`, `avc3`, or `av01` track and the
   * first `mp4a` track. Opus and Vorbis in MP4 are omitted. Sample bytes
   * stay as stored. Timestamps are microseconds on the media timeline. One
   * edit-list entry with media rate 1 shifts them. Each `moof` appends its
   * runs, in file order, to the track with the same `tkhd` id, including a
   * `moof` placed before `moov`.
   *
   * A WebM or Matroska file, `DocType` `webm` or `matroska`, returns the
   * first `V_AV1` track and the first `A_OPUS` or `A_VORBIS` track. VP8,
   * VP9, and H.264 in Matroska are omitted. `V_AV1` `CodecPrivate` is an
   * `av1C`. Opus without a sampling frequency uses 48000 Hz. Another audio
   * track without one uses 8000 Hz. A block without a duration uses the
   * gap to the next sample. Laced blocks are rejected.
   *
   * @param data - The file bytes, or a branded {@link FsFile} when `fs` is
   * enabled. A view contributes its own bytes. A buffer is copied, so a
   * later change to that buffer does not change a chunk.
   * @throws {@link TypeError} `The media data is not a BufferSource` when
   * `data` is missing, not a buffer source, and not a branded file.
   * `The media data is detached` when the buffer is detached.
   * @throws {@link errors.BadResource} `The file is closed.` when the file
   * is closed.
   * @throws {@link errors.IsADirectory} `The path is a directory.` when the
   * descriptor is a directory.
   * @throws {@link DOMException} `EncodingError` `The media data is empty`
   * when the buffer or the file has no bytes. `The MP4 file has no movie`
   * when `moov` is absent. `The MP4 file has no H.264, AV1, or AAC track`
   * when no supported MP4 track is present. `The MP4 sample is outside the
   * file` when a sample extends past the buffer. `The MP4 samples are larger
   * than the file` when the samples of every track together add up to more
   * bytes than the buffer. `The MP4 track changes sample entries` when one
   * track uses more than one sample entry. `Encrypted MP4 is not supported`
   * when a sample entry is encrypted. `The H.264 track has no avcC` when
   * that box is missing. `The AV1 track has no av1C` when that box is
   * missing. `The AAC track has no AudioSpecificConfig` when `esds` has
   * none. `The MP4 track has too many samples` when one track declares more
   * than 2,000,000 samples. `The MP4 file is not a valid container` for any
   * other malformed MP4 file. `The WebM file has no AV1, Opus, or Vorbis
   * track` when no supported WebM track is present. `The WebM AV1 track has
   * no av1C` when that record is missing. `The WebM Opus track has no
   * CodecPrivate` when that element is missing. `The WebM Vorbis track has
   * no CodecPrivate` when that element is missing. `Laced WebM blocks are
   * not supported` when a block is laced. `The WebM track has too many
   * samples` when one track has more than 2,000,000 samples.
   * `The WebM file is not a valid container` for any other malformed WebM
   * file. `The media samples could not be returned` when the demuxer cannot
   * be built. `InvalidStateError` `The MP4 parser panicked` or
   * `The WebM parser panicked` when that parser panics.
   */
  function demux(data: AllowSharedBufferSource | FsFile): Demuxer;

  /**
   * Packaged application version.
   *
   * The manifest `version` captured when the realm starts. `null` for
   * `yuzuko run`, `yuzuko repl`, and `yuzuko test`, and when that version
   * cannot be read. Absent in a dedicated worker. Assigning to this property
   * does not change the version {@link autoUpdate} compares.
   */
  const appVersion: string | null;

  /**
   * Options for {@link autoUpdate}.
   */
  interface AutoUpdateOptions {
    /**
     * Absolute `http:` or `https:` URL of the release feed.
     *
     * A string or a `URL`. The check reads `{url}/feed.json`. A query, a
     * fragment, and userinfo are not sent. Omitted on a packaged app, the
     * check fails with `InvalidStateError` and does not open a connection.
     * Omitted when the process is not packaged, the call still resolves
     * without contacting a host. A later version of the application passes
     * its own URL.
     */
    url?: string | URL;

    /**
     * Standard base64, with padding, of the 32-byte Ed25519 public key.
     *
     * The key verifies the payload. The same call stores those bytes with
     * the stage, and the next launch verifies with that stored key. A later
     * version of the application passes its own key. Omitted on a packaged
     * app, the check fails with `InvalidStateError` and does not open a
     * connection. Omitted when the process is not packaged, the call still
     * resolves without contacting a host.
     */
    publicKey?: string;

    /**
     * Milliseconds from one successful check to the next.
     *
     * Omitted, the call checks once. A finite number from 1 through
     * 2147483647. The fractional part is truncated toward zero.
     */
    interval?: number;

    /**
     * Called with the feed version when a payload is staged.
     *
     * A throw on the first check rejects the returned promise and leaves the
     * stage in place. A throw on a later check is reported with `reportError`.
     */
    onUpdateReady?: (version: string) => void;
  }

  /**
   * Checks the packaged release feed and stages a newer payload.
   *
   * Installed on the main global. Absent in a dedicated worker. When this
   * process is not packaged, the promise resolves and no host is contacted.
   * A packaged app reads `{url}/feed.json` from the `url` option. A payload
   * is downloaded and staged when its version is strictly greater than the
   * installed version and any readable staged version, and its identifier
   * is this application's. The running process is not replaced. The next
   * launch applies the stage.
   *
   * The promise is the first check. `interval` repeats later checks. A later
   * call cancels the previous interval. Only the latest call's
   * `onUpdateReady` runs. An already staged payload is not downloaded again
   * when the stored signature and the stored public key both match this call.
   *
   * @param options - Feed URL, public key, callback, and poll interval.
   * Omitted, one check. A packaged check needs `url` and `publicKey`.
   * @returns A promise that resolves when the first check finishes.
   * @throws {@link TypeError} `Yuzuko.autoUpdate expects an options object.`
   * when the argument is present and is not an options object.
   * `url must be an absolute http or https URL.` when `url` is present and is
   * not a string or a `URL` whose `href` is an absolute `http:` or `https:`
   * URL with a host. This includes a process that is not packaged.
   * `publicKey must be standard base64 of a 32-byte Ed25519 public key.`
   * when `publicKey` is present and is not that string. This includes a
   * process that is not packaged. `onUpdateReady must be a function.` when that
   * field is present and is not a function.
   * `The update interval must be a finite number of milliseconds from 1 through 2147483647.`
   * when `interval` is present and is not that number.
   * @throws {@link DOMException} `InvalidStateError` when a packaged call
   * omits `url`, the call omits `publicKey`, a version that cannot be
   * compared, or a feed document, version, payload path, or signature
   * encoding that is not valid. The messages are `There is no update feed.`,
   * `There is no update trust anchor.`,
   * `The packaged version cannot be compared.`, and
   * `The update feed is not valid.`
   * `The update signature is not valid.` when the signature does not verify.
   * `The update payload is not valid.` when the payload framing does not
   * match, its identifier is not this application's, or the packaged
   * identifier is missing or not well formed.
   * @throws {@link DOMException} `NetworkError` when the status is not 200,
   * the connection fails, the body is chunked, a limit is exceeded, or the
   * response times out. The message is `The update could not be downloaded.`
   * A connection that closes before `Content-Length` bytes arrive uses
   * `The connection closed before the body ended.`
   * @throws {@link errors.NotCapable}
   * `Requires net access, run again with the --allow-net flag`
   * when the net permission is not granted.
   */
  function autoUpdate(options?: AutoUpdateOptions): Promise<void>;

  /**
   * Options shared by the {@link test} call forms.
   */
  interface TestOptions {
    /** When true, the test is reported and not run. */
    ignore?: boolean;

    /**
     * When true, the run executes only tests marked `only`, then exits 1.
     */
    only?: boolean;
  }

  /**
   * Object form of {@link test}.
   */
  interface TestDefinition extends TestOptions {
    /** Name reported by the runner. */
    name: string;

    /** Test body. It may be async and receives a {@link TestContext}. */
    fn: (t: TestContext) => void | Promise<void>;
  }

  /**
   * Argument passed to a test function.
   */
  interface TestContext {
    /**
     * Runs `fn` as a nested step.
     *
     * A thrown step fails the test.
     *
     * @throws {@link TypeError} When the name or function is missing.
     */
    step(name: string, fn: () => void | Promise<void>): void;
  }

  /**
   * Registers a test.
   *
   * Installed only for `yuzuko test`. Absent during `yuzuko run` and
   * `yuzuko repl`. Registration happens while the module evaluates. A nested
   * call throws. `fn` may be async.
   *
   * @throws {@link TypeError} When the arguments do not match a call form, or
   * when called from inside a running test.
   *
   * @example
   * ```ts
   * Yuzuko.test("addition", () => {
   *   if (1 + 1 !== 2) throw new Error("bad sum");
   * });
   * ```
   */
  function test(fn: (t: TestContext) => void | Promise<void>): void;
  function test(
    name: string,
    fn: (t: TestContext) => void | Promise<void>,
  ): void;
  function test(
    name: string,
    options: TestOptions,
    fn: (t: TestContext) => void | Promise<void>,
  ): void;
  function test(definition: TestDefinition): void;

  namespace test {
    /**
     * Registers a test that is reported and not run.
     */
    function ignore(
      name: string,
      fn: (t: TestContext) => void | Promise<void>,
    ): void;
    function ignore(definition: TestDefinition): void;

    /**
     * Registers a focused test.
     *
     * If any test sets `only`, the run executes only those tests and exits 1.
     */
    function only(
      name: string,
      fn: (t: TestContext) => void | Promise<void>,
    ): void;
    function only(definition: TestDefinition): void;
  }

  /**
   * Input injection for `yuzuko test`.
   *
   * Installed only when that command runs with `YUZUKO_TEST_INPUT=1`.
   * Absent from `yuzuko run`, `yuzuko repl`, and `yuzuko test` otherwise.
   *
   * @internal
   */
  namespace __test {
    /**
     * Delivers events to `window` and flushes that window's input.
     *
     * `events` is an array of records. `kind` is `"pointer"`, `"key"`,
     * `"ime"`, `"wheel"`, `"focus"`, `"blur"`, `"resize"`, `"visibility"`,
     * or `"trayclick"`.
     *
     * @throws {@link TypeError} When `window` is not a {@link Window} or
     * `events` is not an array of objects.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    function inject(
      window: Window,
      events: readonly Record<string, unknown>[],
    ): void;

    /**
     * Replaces the gamepad snapshot used by `yuzuko test`.
     */
    function gamepad(devices: unknown): void;

    /**
     * Runs a full collection of the JavaScript and host-object heaps.
     */
    function collectGarbage(): void;

    /**
     * The number of `MediaQueryList` objects that `window` still holds and
     * that have not been collected.
     *
     * @throws {@link TypeError} When `window` is not a {@link Window}.
     */
    function mediaListCount(window: Window): number;

    /**
     * The number of `AccessibleNode` objects whose weak handles this realm
     * still holds.
     */
    function accessibleNodeCount(): number;

    /**
     * The number of window accessibility records still stored.
     */
    function accessibleWindowCount(): number;
  }

  /**
   * Open file. There is no public constructor. {@link open} and
   * {@link create} return one.
   *
   * Installed on the main realm and on a dedicated worker when the runtime
   * is built with the `fs` feature, which is enabled by default. Absent from
   * an `AudioWorklet` processor realm. A build that does not enable `fs`
   * leaves `FsFile` and the other file-system members absent.
   *
   * A synchronous method blocks the calling thread. An asynchronous method
   * runs the operating-system call on a background thread. A bad argument
   * throws {@link TypeError}. An operating-system `InvalidInput` throws
   * {@link TypeError}. An operating-system failure throws, or rejects
   * with, one of {@link errors.NotFound}, {@link errors.AlreadyExists},
   * {@link errors.PermissionDenied}, {@link errors.IsADirectory},
   * {@link errors.NotADirectory}, {@link errors.Interrupted},
   * {@link errors.InvalidData}, {@link errors.BadResource},
   * {@link errors.FilesystemLoop}, {@link errors.ConnectionRefused},
   * {@link errors.ConnectionReset}, {@link errors.ConnectionAborted},
   * {@link errors.NotConnected}, {@link errors.AddrInUse},
   * {@link errors.AddrNotAvailable}, {@link errors.BrokenPipe},
   * {@link errors.TimedOut}, {@link errors.WriteZero},
   * {@link errors.UnexpectedEof}, {@link errors.WouldBlock}, or
   * {@link errors.NetworkUnreachable}. The message for those kinds is the
   * operating-system text. `code` is the errno name when one is known. A
   * symbolic-link loop is {@link errors.FilesystemLoop}. An unsupported
   * operation, a seek on a file that cannot seek, a read-only file system,
   * a busy resource, a directory that is not empty, and any other
   * operating-system failure, is a plain {@link Error}. Modifying a
   * packaged application bundle throws {@link errors.NotSupported}.
   *
   * A path string is absolute or relative to the process current directory.
   * A {@link URL} must be `file:`. On Windows, `mode` on {@link open},
   * {@link writeFile}, and {@link mkdir} is ignored. {@link chmod} uses the
   * owner write bit as the read-only attribute. {@link FileInfo} reports `0`
   * for `mode`, `dev`, `ino`, `nlink`, `uid`, `gid`, `blksize`, and `blocks`,
   * and `false` for the device-type flags.
   *
   * `[Symbol.dispose]` and `[Symbol.asyncDispose]` are installed when those
   * symbols exist. Both close the file.
   */
  class FsFile {
    private constructor();

    /**
     * Reads into `buffer`.
     *
     * @returns The number of bytes read, or `null` at the end of the file.
     * A zero-length view returns `0`.
     * @throws {@link TypeError} When `buffer` is not an {@link ArrayBufferView},
     * including when it is a bare {@link ArrayBuffer}, or when it is detached
     * or longer than 2147483647 bytes.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    read(buffer: ArrayBufferView<ArrayBufferLike>): Promise<number | null>;

    /** Synchronous {@link FsFile.read}. It blocks the caller. */
    readSync(buffer: ArrayBufferView<ArrayBufferLike>): number | null;

    /**
     * Writes `data` once. The result can be a short write.
     *
     * @throws {@link TypeError} When `data` is not a buffer source, or when
     * it is detached or longer than 2147483647 bytes.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    write(data: AllowSharedBufferSource): Promise<number>;

    /** Synchronous {@link FsFile.write}. It blocks the caller. */
    writeSync(data: AllowSharedBufferSource): number;

    /**
     * Moves the position by `offset` from `whence`.
     *
     * `whence` is {@link SeekMode.Start}, {@link SeekMode.Current}, or
     * {@link SeekMode.End}. The offset is a finite integer. A seek from the
     * start cannot be negative.
     *
     * @returns The new position, which can be above 2^53.
     * @throws {@link TypeError} When `offset` or `whence` is not one of those
     * values.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    seek(offset: number, whence: number): Promise<number>;

    /** Synchronous {@link FsFile.seek}. It blocks the caller. */
    seekSync(offset: number, whence: number): number;

    /**
     * Describes the open descriptor.
     *
     * @throws {@link errors.BadResource} When the file is closed.
     */
    stat(): Promise<FileInfo>;

    /** Synchronous {@link FsFile.stat}. It blocks the caller. */
    statSync(): FileInfo;

    /**
     * Sets the file length. An omitted length is `0`.
     *
     * @throws {@link TypeError} When `len` is not a finite integer of at least 0.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    truncate(len?: number): Promise<void>;

    /** Synchronous {@link FsFile.truncate}. It blocks the caller. */
    truncateSync(len?: number): void;

    /**
     * Flushes the file and its metadata.
     *
     * @throws {@link errors.BadResource} When the file is closed.
     */
    sync(): Promise<void>;

    /** Synchronous {@link FsFile.sync}. It blocks the caller. */
    syncSync(): void;

    /**
     * Flushes the file data.
     *
     * @throws {@link errors.BadResource} When the file is closed.
     */
    syncData(): Promise<void>;

    /** Synchronous {@link FsFile.syncData}. It blocks the caller. */
    syncDataSync(): void;

    /**
     * Acquires an advisory lock on the whole file.
     *
     * An omitted `exclusive` is a shared lock. `null` is shared. The call
     * waits until the lock is available. {@link FsFile.close} waits for it.
     * On Unix a second lock in the same process succeeds.
     *
     * @throws {@link TypeError} When `exclusive` cannot be read.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    lock(exclusive?: boolean): Promise<void>;

    /** Synchronous {@link FsFile.lock}. It blocks the caller. */
    lockSync(exclusive?: boolean): void;

    /**
     * Tries to acquire an advisory lock on the whole file.
     *
     * @returns `true` when this call acquired the lock.
     * @throws {@link TypeError} When `exclusive` cannot be read.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    tryLock(exclusive?: boolean): Promise<boolean>;

    /** Synchronous {@link FsFile.tryLock}. It blocks the caller. */
    tryLockSync(exclusive?: boolean): boolean;

    /**
     * Releases an advisory lock.
     *
     * On Unix, unlocking a file that is not locked succeeds. On Windows, that
     * unlock throws a plain {@link Error}.
     *
     * @throws {@link errors.BadResource} When the file is closed.
     */
    unlock(): Promise<void>;

    /** Synchronous {@link FsFile.unlock}. It blocks the caller. */
    unlockSync(): void;

    /**
     * Sets the access and modification times of the open descriptor.
     *
     * Each time is a {@link Date} or a finite number of seconds since the
     * Unix epoch. A string, boolean, `null`, or `undefined` is rejected.
     *
     * @throws {@link TypeError} When a time is not a {@link Date} or a finite
     * number, or when it is out of range.
     * @throws {@link errors.BadResource} When the file is closed.
     * @throws {@link errors.NotSupported} When a bundle root is set and the
     * descriptor is inside the application bundle, or its path cannot be
     * resolved.
     */
    utime(atime: Date | number, mtime: Date | number): Promise<void>;

    /** Synchronous {@link FsFile.utime}. It blocks the caller. */
    utimeSync(atime: Date | number, mtime: Date | number): void;

    /**
     * Reports whether this descriptor is a terminal.
     *
     * A regular file returns `false`.
     *
     * @throws {@link errors.BadResource} When the file is closed.
     */
    isTerminal(): boolean;

    /**
     * Puts a terminal into raw mode, or restores the saved mode.
     *
     * The first `true` saves the terminal mode. A later `true` starts from
     * that saved mode. `false` restores it. `false` with nothing saved does
     * nothing. {@link FsFile.close} restores a saved mode. `cbreak` keeps
     * signal processing.
     *
     * @throws {@link TypeError} When `options` is not an object. A `mode`
     * conversion that throws is rethrown.
     * @throws {@link errors.NotSupported} When `mode` is `true` and the file
     * is not a terminal.
     * @throws {@link errors.BadResource} When the file is closed.
     */
    setRaw(mode: boolean, options?: SetRawOptions): void;

    /**
     * Byte stream of this file.
     *
     * Each pull reads at most 16384 bytes. The same stream is returned for
     * the life of the file. Cancelling the stream does not close the file.
     * Calling this getter on a value that is not an {@link FsFile} throws
     * {@link TypeError}.
     */
    readonly readable: ReadableStream<Uint8Array<ArrayBuffer>>;

    /**
     * Byte sink for this file.
     *
     * A short write is repeated. An empty chunk writes nothing. The same
     * stream is returned for the life of the file. Closing the stream does
     * not close the file. A chunk that is not a buffer source errors the
     * stream with `Data must be a BufferSource.` A write that returns 0
     * errors it with `The write wrote no bytes.`
     */
    readonly writable: WritableStream<AllowSharedBufferSource>;

    /**
     * Closes the descriptor.
     *
     * @throws {@link errors.BadResource} When the file is already closed.
     */
    close(): void;

    /** Closes the file. Installed when `Symbol.dispose` exists. */
    [Symbol.dispose](): void;

    /**
     * Closes the file and returns a promise. Installed when
     * `Symbol.asyncDispose` exists.
     */
    [Symbol.asyncDispose](): Promise<void>;
  }

  /**
   * Options for {@link FsFile.setRaw}.
   */
  interface SetRawOptions {
    /**
     * Keep the terminal's signal processing.
     *
     * @defaultValue false
     */
    cbreak?: boolean;
  }

  /**
   * One record from {@link FsWatcher.next}.
   *
   * `flag` is present only for a rescan. The event and `paths` are frozen.
   * The iterator result `{ value, done }` is not. Assigning a field leaves
   * the value unchanged. In strict mode that assignment throws
   * {@link TypeError}. A classic script continues with the field unchanged.
   */
  interface FsEvent {
    readonly kind:
      | "access"
      | "create"
      | "modify"
      | "remove"
      | "rename"
      | "any"
      | "other";
    /** Absolute paths. A directory watch on macOS names the directory. */
    readonly paths: readonly string[];
    readonly flag?: "rescan";
  }

  /**
   * Directory watcher returned by {@link watchFs}. There is no public
   * constructor.
   *
   * Installed with {@link FsFile} when the runtime is built with `fs`. An
   * open watcher keeps the process alive until {@link FsWatcher.close} or
   * {@link FsWatcher.return}. On macOS a directory event names the watched
   * directory. On Windows, more than 60 paths throws {@link errors.NotSupported}.
   */
  class FsWatcher {
    private constructor();

    /**
     * Resolves the next event, or `{ done: true }` after the watcher is
     * closed and its queue is empty.
     *
     * Queued events are returned before `done`.
     */
    next(): Promise<IteratorResult<FsEvent>>;

    /**
     * Stops the watcher and resolves `{ done: true }`.
     *
     * A watcher that is already closed still resolves `{ done: true }`.
     * This call does not consume a queued event.
     */
    return(value?: unknown): Promise<IteratorResult<FsEvent>>;

    /**
     * Stops the watcher.
     *
     * @throws {@link errors.BadResource} When the watcher is already closed.
     */
    close(): void;

    /**
     * Returns this watcher. Installed when `Symbol.asyncIterator` exists.
     *
     * Calling it on a value that is not an {@link FsWatcher} throws
     * {@link TypeError}.
     */
    [Symbol.asyncIterator](): FsWatcher;
  }

  /**
   * Where {@link FsFile.seek} measures `offset` from.
   *
   * This is a plain object. `typeof Yuzuko.SeekMode` is `"object"`.
   */
  enum SeekMode {
    Start = 0,
    Current = 1,
    End = 2,
  }

  /**
   * Standard input.
   *
   * An {@link FsFile} for a duplicate of the process descriptor. `close`
   * closes the duplicate and does not close the process stream. A second
   * `close` throws {@link errors.BadResource}. The duplicate shares the file
   * offset. There is no path permission check. The runtime does not call
   * {@link FsFile.setRaw}. A pipe is not a terminal.
   */
  const stdin: FsFile;

  /** Standard output. The same rules as {@link stdin}. */
  const stdout: FsFile;

  /** Standard error. The same rules as {@link stdin}. */
  const stderr: FsFile;

  /**
   * Error classes captured when the realm starts.
   *
   * Every class is present in every build, on the main realm and in a
   * dedicated worker. An `AudioWorklet` processor realm does not have
   * `Yuzuko`. Each class extends `Error`. `name` is the class name. The
   * constructor takes a message and the optional options object `Error`
   * uses for `cause`. An omitted or `undefined` message is `""`. An
   * operating-system failure may set `code` to the errno name Deno uses,
   * such as `ENOENT`. `new` does not set `code`. `code` is a getter with no
   * setter. In strict mode, assigning it throws {@link TypeError} and leaves
   * the value unchanged. A classic script continues with the value unchanged.
   * The error object is not frozen. The thrown object is an instance of the
   * constructor installed at startup. Replacing a property later does not
   * change it.
   */
  namespace errors {
    /** The path was not found. The message is operating-system text. */
    class NotFound extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /**
     * The operating system refused access.
     *
     * This is an `Error`. A host permission denial is {@link NotCapable}.
     */
    class PermissionDenied extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The connection was refused. */
    class ConnectionRefused extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The connection was reset. */
    class ConnectionReset extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The connection was aborted. */
    class ConnectionAborted extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The socket is not connected. */
    class NotConnected extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The address is already in use. */
    class AddrInUse extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The address is not available. */
    class AddrNotAvailable extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The socket pipe is broken. */
    class BrokenPipe extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The path already exists. The message is operating-system text. */
    class AlreadyExists extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The data is not valid. The message is operating-system text. */
    class InvalidData extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The socket operation timed out. */
    class TimedOut extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The call was interrupted. The message is operating-system text. */
    class Interrupted extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /**
     * A write returned no bytes.
     *
     * A socket write uses `The bytes could not be written.` An HTTP response
     * write uses `The response could not be written.`
     */
    class WriteZero extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The call would block. The message is operating-system text. */
    class WouldBlock extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The socket reached the end of the stream. */
    class UnexpectedEof extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The socket or file is already closed. */
    class BadResource extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The HTTP request could not be read. */
    class Http extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /**
     * A socket or HTTP call is already waiting, or `startTls` found a
     * waiting read or write.
     *
     * An operating-system busy failure is a plain {@link Error}.
     */
    class Busy extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /**
     * The operation is explicitly not supported.
     *
     * A packaged application bundle, `chown` on Windows, `setRaw` on a
     * file that is not a terminal, and a lock the platform does not
     * support throw this. An operating-system unsupported error is a
     * plain {@link Error}.
     */
    class NotSupported extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** A symbolic link loop was encountered. */
    class FilesystemLoop extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The path is a directory. */
    class IsADirectory extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The network is unreachable. */
    class NetworkUnreachable extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /** The path is not a directory. */
    class NotADirectory extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
    /**
     * A host permission was not granted.
     *
     * This is an `Error`, not a {@link DOMException}.
     */
    class NotCapable extends Error {
      constructor(message?: string, options?: ErrorOptions);
      /** Errno name, such as `ENOENT`, when the operating system set one. */
      readonly code?: string;
    }
  }

  /**
   * Result of {@link stat} and {@link FsFile.stat}.
   *
   * The object is frozen. A {@link Date} stored here can still be changed
   * with {@link Date} methods. Assigning a field leaves the value unchanged.
   * In strict mode that assignment throws {@link TypeError}. A classic
   * script continues with the field unchanged.
   */
  interface FileInfo {
    readonly isFile: boolean;
    readonly isDirectory: boolean;
    readonly isSymlink: boolean;
    /** Length in bytes. */
    readonly size: number;
    /** Modification time, or `null` when it is missing or before the Unix epoch. */
    readonly mtime: Date | null;
    /** Access time, or `null` when it is missing or before the Unix epoch. */
    readonly atime: Date | null;
    /** Creation time, or `null` when it is missing or before the Unix epoch. */
    readonly birthtime: Date | null;
    /**
     * Unix mode bits.
     *
     * On Windows this is `0`.
     */
    readonly mode: number;
    /** On Windows this is `0`. */
    readonly dev: number;
    /** On Windows this is `0`. */
    readonly ino: number;
    /** On Windows this is `0`. */
    readonly nlink: number;
    /** On Windows this is `0`. */
    readonly uid: number;
    /** On Windows this is `0`. */
    readonly gid: number;
    /** On Windows this is `0`. */
    readonly blksize: number;
    /** On Windows this is `0`. */
    readonly blocks: number;
    /** On Windows this is `false`. */
    readonly isBlockDevice: boolean;
    /** On Windows this is `false`. */
    readonly isCharDevice: boolean;
    /** On Windows this is `false`. */
    readonly isFifo: boolean;
    /** On Windows this is `false`. */
    readonly isSocket: boolean;
  }

  /**
   * One {@link readDir} result.
   *
   * The entry and the array that contains it are frozen.
   */
  interface DirEntry {
    readonly name: string;
    readonly isFile: boolean;
    readonly isDirectory: boolean;
    readonly isSymlink: boolean;
  }

  /**
   * Options for {@link open}.
   *
   * Omitted options read. On an object, `read` defaults to true and the other
   * booleans default to false. `signal` is ignored.
   */
  interface OpenOptions {
    /** @defaultValue true */
    read?: boolean;
    /** @defaultValue false */
    write?: boolean;
    /** @defaultValue false */
    append?: boolean;
    /** @defaultValue false */
    truncate?: boolean;
    /** @defaultValue false */
    create?: boolean;
    /** @defaultValue false */
    createNew?: boolean;
    /**
     * Unix permission bits, from 0 through 262143. The process umask still
     * applies. Ignored on Windows.
     */
    mode?: number;
    /** Ignored. */
    signal?: unknown;
  }

  /**
   * Options for {@link writeFile} and {@link writeTextFile}.
   *
   * The file is created and truncated unless `append` is set. `signal` is
   * ignored.
   */
  interface WriteFileOptions {
    /** @defaultValue false */
    append?: boolean;
    /** @defaultValue true */
    create?: boolean;
    /** @defaultValue false */
    createNew?: boolean;
    /**
     * Unix permission bits, from 0 through 262143. The process umask still
     * applies. Ignored on Windows.
     */
    mode?: number;
    /** Ignored. */
    signal?: unknown;
  }

  /** Options for {@link mkdir}. */
  interface MkdirOptions {
    /**
     * Create missing parents. Succeeds when the directory already exists.
     *
     * @defaultValue false
     */
    recursive?: boolean;
    /**
     * Unix permission bits, from 0 through 262143. The process umask still
     * applies. Ignored on Windows.
     */
    mode?: number;
  }

  /** Options for {@link remove}. */
  interface RemoveOptions {
    /**
     * Delete a directory tree. A symlink is still removed as a file.
     *
     * @defaultValue false
     */
    recursive?: boolean;
  }

  /**
   * Options for {@link symlink}.
   *
   * Unix ignores `type`. Windows creates that kind of link.
   */
  interface SymlinkOptions {
    /**
     * @defaultValue `"file"`
     */
    type?: "file" | "dir" | "junction";
  }

  /** Options for {@link watchFs}. */
  interface WatchOptions {
    /**
     * Watch nested directories.
     *
     * @defaultValue true
     */
    recursive?: boolean;
  }

  /** Options for {@link makeTempDir} and {@link makeTempFile}. */
  interface MakeTempOptions {
    /** Directory that receives the new path. The default is the system temporary directory. */
    dir?: string | URL;
    /** @defaultValue `""` */
    prefix?: string;
    /** @defaultValue `""` */
    suffix?: string;
  }

  /**
   * Opens `path`.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, when
   * `options` is not an object, or when the flags disagree.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the path. `read` checks read access. A flag that writes,
   * appends, truncates, or creates checks write access. The opened file is
   * checked again, and a different file is not returned.
   * @throws {@link errors.NotSupported} When a write would modify the
   * application bundle.
   */
  function open(path: string | URL, options?: OpenOptions): Promise<FsFile>;

  /** Synchronous {@link open}. It blocks the caller. */
  function openSync(path: string | URL, options?: OpenOptions): FsFile;

  /**
   * Opens `path` for write, creating or truncating it.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   */
  function create(path: string | URL): Promise<FsFile>;

  /** Synchronous {@link create}. It blocks the caller. */
  function createSync(path: string | URL): FsFile;

  /**
   * Reads `path` as bytes.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the path. The opened file is checked again, and a
   * different file is not read.
   * @throws {@link errors.IsADirectory} When `path` is a directory.
   * @throws {@link errors.NotFound} When no file is at `path`.
   */
  function readFile(path: string | URL): Promise<Uint8Array<ArrayBuffer>>;

  /** Synchronous {@link readFile}. It blocks the caller. */
  function readFileSync(path: string | URL): Uint8Array<ArrayBuffer>;

  /**
   * Reads `path` as UTF-8 text.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the path. The opened file is checked again, and a
   * different file is not read.
   * @throws {@link errors.InvalidData} When the bytes are not UTF-8.
   * @throws {@link errors.IsADirectory} When `path` is a directory.
   */
  function readTextFile(path: string | URL): Promise<string>;

  /** Synchronous {@link readTextFile}. It blocks the caller. */
  function readTextFileSync(path: string | URL): string;

  /**
   * Writes `data` to `path`.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, when
   * `data` is not a buffer source, or when `options` is not an object.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the path. The opened file is checked again, and a
   * different file is not written.
   * @throws {@link errors.NotSupported} When the resolved path is inside the
   * application bundle.
   */
  function writeFile(
    path: string | URL,
    data: AllowSharedBufferSource,
    options?: WriteFileOptions,
  ): Promise<void>;

  /** Synchronous {@link writeFile}. It blocks the caller. */
  function writeFileSync(
    path: string | URL,
    data: AllowSharedBufferSource,
    options?: WriteFileOptions,
  ): void;

  /**
   * Writes `text` to `path` as UTF-8.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, when
   * `text` is not a string, or when `options` is not an object.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant the path. The opened file is checked again, and a
   * different file is not written.
   */
  function writeTextFile(
    path: string | URL,
    text: string,
    options?: WriteFileOptions,
  ): Promise<void>;

  /** Synchronous {@link writeTextFile}. It blocks the caller. */
  function writeTextFileSync(
    path: string | URL,
    text: string,
    options?: WriteFileOptions,
  ): void;

  /**
   * Creates a directory at `path`.
   *
   * The path is resolved, including symlinks and `..`, before anything is
   * created.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, or
   * when `options` is not an object.
   * @throws {@link errors.AlreadyExists} When the directory exists and
   * `recursive` is not set, or when the resolved path exists and is not a
   * directory.
   */
  function mkdir(path: string | URL, options?: MkdirOptions): Promise<void>;

  /** Synchronous {@link mkdir}. It blocks the caller. */
  function mkdirSync(path: string | URL, options?: MkdirOptions): void;

  /**
   * Removes `path`.
   *
   * A symlink is removed as a file and is not followed. The write check names
   * that directory entry and does not require write of the target. A parent
   * symlink is still followed. `recursive: true` is denied when a descendant
   * is denied, and that denial names `path`.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, or
   * when `options` is not an object.
   */
  function remove(path: string | URL, options?: RemoveOptions): Promise<void>;

  /** Synchronous {@link remove}. It blocks the caller. */
  function removeSync(path: string | URL, options?: RemoveOptions): void;

  /**
   * Renames `oldPath` to `newPath`.
   *
   * @throws {@link TypeError} When either path is not a string or a file URL.
   */
  function rename(oldPath: string | URL, newPath: string | URL): Promise<void>;

  /** Synchronous {@link rename}. It blocks the caller. */
  function renameSync(oldPath: string | URL, newPath: string | URL): void;

  /**
   * Describes `path`, following a final symlink.
   *
   * The read check names that directory entry and does not require read of
   * the target, so the result can describe a file outside the grant. A parent
   * symlink is still followed. `lstat` reports the link itself.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   * @throws {@link errors.NotFound} When `path` does not exist.
   */
  function stat(path: string | URL): Promise<FileInfo>;

  /** Synchronous {@link stat}. It blocks the caller. */
  function statSync(path: string | URL): FileInfo;

  /**
   * Describes `path` without following a final symlink.
   *
   * The read check names that directory entry. A parent symlink is still
   * followed.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   */
  function lstat(path: string | URL): Promise<FileInfo>;

  /** Synchronous {@link lstat}. It blocks the caller. */
  function lstatSync(path: string | URL): FileInfo;

  /**
   * Lists `path`.
   *
   * The array is not sorted.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   * @throws {@link errors.NotADirectory} When `path` is not a directory.
   */
  function readDir(path: string | URL): Promise<DirEntry[]>;

  /** Synchronous {@link readDir}. It blocks the caller. */
  function readDirSync(path: string | URL): DirEntry[];

  /**
   * Copies `from` onto `to`, overwriting `to`.
   *
   * When the opened source and destination are the same file, including two
   * hard links, the file is left unchanged.
   *
   * @throws {@link TypeError} When either path is not a string or a file URL.
   * @throws {@link errors.NotSupported} When `to` resolves inside the
   * application bundle.
   */
  function copyFile(from: string | URL, to: string | URL): Promise<void>;

  /** Synchronous {@link copyFile}. It blocks the caller. */
  function copyFileSync(from: string | URL, to: string | URL): void;

  /**
   * Returns the canonical path of `path` when that path is granted.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   * @throws {@link errors.NotFound} When `path` does not exist.
   * @throws {@link errors.NotCapable} when the canonical path
   * is not granted. The message names the requested path.
   */
  function realPath(path: string | URL): Promise<string>;

  /** Synchronous {@link realPath}. It blocks the caller. */
  function realPathSync(path: string | URL): string;

  /**
   * Sets the length of the file at `path`. The file must already exist.
   * An omitted length is `0`.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, or
   * when `len` is not a finite integer of at least 0.
   */
  function truncate(path: string | URL, len?: number): Promise<void>;

  /** Synchronous {@link truncate}. It blocks the caller. */
  function truncateSync(path: string | URL, len?: number): void;

  /**
   * Creates an empty directory with a new name and returns its absolute path.
   * On Unix, creation requests mode `0700` subject to the process umask.
   *
   * @throws {@link TypeError} When `options` is not an object, or when
   * `prefix` or `suffix` is not a string or contains a path separator or NUL.
   * @throws {@link errors.AlreadyExists} When a unique name cannot be created.
   */
  function makeTempDir(options?: MakeTempOptions): Promise<string>;

  /** Synchronous {@link makeTempDir}. It blocks the caller. */
  function makeTempDirSync(options?: MakeTempOptions): string;

  /**
   * Creates an empty file with a new name and returns its absolute path.
   * On Unix, creation requests mode `0600` subject to the process umask.
   *
   * @throws {@link TypeError} When `options` is not an object, or when
   * `prefix` or `suffix` is not a string or contains a path separator or NUL.
   */
  function makeTempFile(options?: MakeTempOptions): Promise<string>;

  /** Synchronous {@link makeTempFile}. It blocks the caller. */
  function makeTempFileSync(options?: MakeTempOptions): string;

  /**
   * Sets the permissions of `path`. The process umask does not apply.
   *
   * On Unix the operating system may store fewer than 18 bits. On macOS the
   * stored mode is 16 bits. On Windows only the owner write bit is used, as
   * the read-only attribute.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, or
   * when `mode` is not an integer from 0 through 262143.
   * @throws {@link errors.NotSupported} When the resolved path is inside the
   * application bundle.
   */
  function chmod(path: string | URL, mode: number): Promise<void>;

  /** Synchronous {@link chmod}. It blocks the caller. */
  function chmodSync(path: string | URL, mode: number): void;

  /**
   * Changes the owner of `path`. `null` leaves that id unchanged.
   *
   * On Windows this throws {@link errors.NotSupported} with
   * `Changing the owner is not supported on Windows.` and does not touch the
   * file system.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, or
   * when `uid` or `gid` is not `null` or an integer from 0 through 4294967295.
   * @throws {@link errors.NotSupported} On Windows.
   */
  function chown(
    path: string | URL,
    uid: number | null,
    gid: number | null,
  ): Promise<void>;

  /** Synchronous {@link chown}. It blocks the caller. */
  function chownSync(
    path: string | URL,
    uid: number | null,
    gid: number | null,
  ): void;

  /**
   * Returns the process file-creation mask.
   *
   * An omitted mask is left in place. On Unix, reading the mask sets it to 0
   * and restores it, and another thread can observe that window. On Windows
   * the result is `0` and a mask in range is ignored.
   *
   * @throws {@link TypeError} When `mask` is present and is not an integer
   * from 0 through 262143.
   */
  function umask(mask?: number): number;

  /**
   * Creates a hard link from `oldPath` to `newPath`.
   *
   * The final component of neither path is followed. The new name is the
   * same file, so a later write through `newPath` changes `oldPath`.
   *
   * @throws {@link TypeError} When either path is not a string or a file URL.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant read and write access to `oldPath`, or write access to
   * `newPath`.
   * @throws {@link errors.NotSupported} When either resolved directory entry
   * is inside the application bundle.
   */
  function link(oldPath: string | URL, newPath: string | URL): Promise<void>;

  /** Synchronous {@link link}. It blocks the caller. */
  function linkSync(oldPath: string | URL, newPath: string | URL): void;

  /**
   * Creates a symbolic link at `newPath` whose text is `oldPath`.
   *
   * A string is stored as that string. A file URL is stored as its
   * file-system path. The target does not have to exist. The permission
   * check for a relative target uses the parent of `newPath`. A junction
   * is checked from the current directory. Unix ignores `options.type`.
   * On Windows, creating a symlink can throw
   * {@link errors.PermissionDenied} when the process may not create one.
   *
   * @throws {@link TypeError} When either path is not a string or a file URL,
   * when `options` is not an object, or when `type` is not `"file"`,
   * `"dir"`, or `"junction"`.
   * @throws {@link errors.NotCapable} when {@link permissions}
   * does not grant read access to the path the link will name, or write
   * access to `newPath`.
   * @throws {@link errors.NotSupported} When `newPath` is inside the
   * application bundle.
   */
  function symlink(
    oldPath: string | URL,
    newPath: string | URL,
    options?: SymlinkOptions,
  ): Promise<void>;

  /** Synchronous {@link symlink}. It blocks the caller. */
  function symlinkSync(
    oldPath: string | URL,
    newPath: string | URL,
    options?: SymlinkOptions,
  ): void;

  /**
   * Returns the text stored in the symbolic link at `path`.
   *
   * The text is not canonicalized. A NUL becomes U+FFFD.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL.
   */
  function readLink(path: string | URL): Promise<string>;

  /** Synchronous {@link readLink}. It blocks the caller. */
  function readLinkSync(path: string | URL): string;

  /**
   * Sets the access and modification times of `path`, following a final
   * symlink.
   *
   * Each time is a {@link Date} or a finite number of seconds since the Unix
   * epoch. A string, boolean, `null`, or `undefined` is rejected.
   *
   * @throws {@link TypeError} When `path` is not a string or a file URL, when
   * a time is not a {@link Date} or a finite number, or when a time is out of
   * range.
   * @throws {@link errors.NotSupported} When the resolved path is inside the
   * application bundle.
   */
  function utime(
    path: string | URL,
    atime: Date | number,
    mtime: Date | number,
  ): Promise<void>;

  /** Synchronous {@link utime}. It blocks the caller. */
  function utimeSync(
    path: string | URL,
    atime: Date | number,
    mtime: Date | number,
  ): void;

  /**
   * Watches `paths` and returns immediately.
   *
   * `paths` is a string, a file URL, or an array of those. The paths must
   * exist. `recursive` defaults to true. On macOS a directory watch reports
   * the watched directory. On Windows, more than 60 paths throws
   * {@link errors.NotSupported} before existence is checked.
   *
   * @throws {@link TypeError} When `paths` is empty or not a path, or when
   * `options` is not an object.
   * @throws {@link errors.NotFound} When a path does not exist.
   * @throws {@link errors.NotSupported} On Windows, when more than 60 paths
   * are given or a file path has no parent directory. On an operating system
   * other than Linux, macOS, and Windows, `watchFs` throws
   * {@link errors.NotSupported}.
   */
  function watchFs(
    paths: string | URL | readonly (string | URL)[],
    options?: WatchOptions,
  ): FsWatcher;

  /**
   * Listener for an application-menu `menuclick` on this object.
   *
   * The value starts as `null`. Assigning a function registers it as a
   * listener and replaces the previous handler. Assigning `null`,
   * `undefined`, or any other value removes the handler. A dedicated worker
   * does not have this attribute.
   */
  let onmenuclick: ((ev: MenuClickEvent) => any) | null;

  /**
   * Registers a listener on the `Yuzuko` object.
   *
   * The object is an {@link EventTarget}. A menu selection dispatches
   * `menuclick`. The event is an {@link Event} with an `action` string.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/addEventListener)
   */
  function addEventListener(
    type: "menuclick",
    listener: (ev: MenuClickEvent) => any,
    options?: boolean | AddEventListenerOptions,
  ): void;
  function addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | null,
    options?: boolean | AddEventListenerOptions,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/removeEventListener)
   */
  function removeEventListener(
    type: "menuclick",
    listener: (ev: MenuClickEvent) => any,
    options?: boolean | EventListenerOptions,
  ): void;
  function removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | null,
    options?: boolean | EventListenerOptions,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/dispatchEvent)
   */
  function dispatchEvent(event: Event): boolean;
}

/**
 * The **`Window.self`** read-only property returns the window itself, as a
 * WindowProxy. It can be used with dot notation on a window object (that is,
 * window.self) or standalone (self). The advantage of the standalone notation
 * is that a similar notation exists for non-window contexts, such as in Web
 * Workers. By using self, you can refer to the global scope in a way that will
 * work not only in a window context (self will resolve to window.self) but also
 * in a worker context (self will then resolve to WorkerGlobalScope.self).
 *
 * This realm's `self` is the same object as `globalThis`. Assignment does not
 * replace it. There is no `window` binding.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/self)
 */
declare const self: Window & typeof globalThis;

/**
 * Events dispatched on `globalThis`.
 *
 * `error`, `unhandledrejection`, and `rejectionhandled` are reported on this
 * realm. `postMessage` dispatches `message`. `languagechange` fires when the
 * language list changes. `online` and `offline` fire when `navigator.onLine`
 * changes. `gamepadconnected` and `gamepaddisconnected` fire on the main
 * realm. Pointer and key events are delivered to {@link Yuzuko.Window}.
 */
interface GlobalEventMap {
  error: ErrorEvent;
  unhandledrejection: PromiseRejectionEvent;
  rejectionhandled: PromiseRejectionEvent;
  message: MessageEvent;
  languagechange: Event;
  online: Event;
  offline: Event;
  gamepadconnected: GamepadEvent;
  gamepaddisconnected: GamepadEvent;
}

/**
 * `globalThis` inherits {@link EventTarget}. Pointer and key events are
 * delivered to {@link Yuzuko.Window}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/addEventListener)
 */
declare function addEventListener<K extends keyof GlobalEventMap>(
  type: K,
  callback: (this: typeof globalThis, ev: GlobalEventMap[K]) => any,
  options?: boolean | AddEventListenerOptions,
): void;
declare function addEventListener(
  type: string,
  callback: EventListenerOrEventListenerObject | null,
  options?: AddEventListenerOptions | boolean,
): void;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/removeEventListener) */
declare function removeEventListener<K extends keyof GlobalEventMap>(
  type: K,
  callback: (this: typeof globalThis, ev: GlobalEventMap[K]) => any,
  options?: boolean | EventListenerOptions,
): void;
declare function removeEventListener(
  type: string,
  callback: EventListenerOrEventListenerObject | null,
  options?: EventListenerOptions | boolean,
): void;

/**
 * @returns `false` when `preventDefault()` was called on a cancelable event.
 * @throws {@link TypeError} When `event` is not an {@link Event}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/dispatchEvent)
 */
declare function dispatchEvent(event: Event): boolean;

/**
 * Whether this agent is cross-origin isolated. There is no document and no COOP
 * or COEP policy, so this is `false` in every realm. `structuredClone` of a
 * {@link SharedArrayBuffer} throws `DataCloneError`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/crossOriginIsolated)
 */
declare const crossOriginIsolated: false;

/**
 * Reports an error on `globalThis`. The handler is called as
 * `onerror(message, filename, lineno, colno, error)`. Returning `true` prevents
 * the default report.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/error_event)
 */
declare var onerror: OnErrorEventHandler;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/unhandledrejection_event) */
declare var onunhandledrejection:
  | ((this: Window, ev: PromiseRejectionEvent) => any)
  | null;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/rejectionhandled_event) */
declare var onrejectionhandled:
  | ((this: Window, ev: PromiseRejectionEvent) => any)
  | null;

/**
 * Fired on the main global when a gamepad connects. There is no secure-context
 * gate. An already-connected device is exposed without waiting for a button
 * press. A dedicated worker does not have this handler.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/gamepadconnected_event)
 */
declare var ongamepadconnected:
  | ((this: Window, ev: GamepadEvent) => any)
  | null;

/**
 * Fired on the main global when a gamepad disconnects.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/gamepaddisconnected_event)
 */
declare var ongamepaddisconnected:
  | ((this: Window, ev: GamepadEvent) => any)
  | null;

/**
 * The event currently being dispatched. Replaceable.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/event)
 */
declare var event: Event | undefined;

/**
 * Extra arguments are passed to a function handler. A string handler is
 * evaluated as code. A negative or non-finite timeout is clamped to 0. Nested
 * timeouts below 4ms are clamped.
 *
 * @returns A handle for {@link clearTimeout}.
 * @throws {@link TypeError} When the callback is missing.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/setTimeout)
 */
declare function setTimeout(
  handler: TimerHandler,
  timeout?: number,
  ...arguments: any[]
): number;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/clearTimeout) */
declare function clearTimeout(id?: number): void;

/**
 * @returns A handle for {@link clearInterval}.
 * @throws {@link TypeError} When the callback is missing.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/setInterval)
 */
declare function setInterval(
  handler: TimerHandler,
  timeout?: number,
  ...arguments: any[]
): number;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/clearInterval) */
declare function clearInterval(id?: number): void;

/**
 * Queues `callback` as a microtask. A throw is reported with {@link reportError}
 * on this realm. During `yuzuko test` it fails the test.
 *
 * @throws {@link TypeError} When `callback` is not a function.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/queueMicrotask)
 */
declare function queueMicrotask(callback: () => void): void;

/**
 * Reports `error` on `globalThis` as an {@link ErrorEvent}. Returning `true`
 * from `onerror` suppresses the console report.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/reportError)
 */
declare function reportError(error: any): void;

/**
 * Copies the WinterTC built-ins in this runtime, plus `Blob`, `File`, DOM
 * geometry, `CryptoKey`, `ImageData`, `ImageBitmap`, `AudioData`, `VideoFrame`,
 * and encoded chunks. `OffscreenCanvas`, `ImageBitmap`, `AudioData`,
 * `VideoFrame`, and streams can be transferred. A `SharedArrayBuffer` throws
 * `DataCloneError`. A {@link Yuzuko.Window} cannot be cloned.
 *
 * @param value - The value to clone.
 * @param options - `transfer` moves an `ArrayBuffer`, a `MessagePort`, an
 * `OffscreenCanvas`, an `ImageBitmap`, an `AudioData`, a `VideoFrame`, a
 * `ReadableStream`, a `WritableStream`, or a `TransformStream`. A moved
 * `ArrayBuffer` keeps `byteLength`, `resizable`, and `maxByteLength`. A moved
 * `ImageBitmap`, `AudioData`, or `VideoFrame` keeps the source pixels or
 * samples.
 * @throws {@link DOMException} `DataCloneError` when `value` contains a host
 * object this runtime cannot clone, including a {@link SharedArrayBuffer},
 * a {@link Yuzuko.Window}, a {@link Yuzuko.WindowSurface}, a closed
 * {@link VideoFrame} or {@link AudioData}, a detached {@link ImageBitmap},
 * a locked stream, a stream left out of `transfer`, or a listed value that
 * cannot be transferred. A `SharedArrayBuffer` is not shared: this agent is
 * not cross-origin isolated.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/structuredClone)
 */
declare function structuredClone<T = any>(
  value: T,
  options?: StructuredSerializeOptions,
): T;

/**
 * The **`window.postMessage()`** method safely enables cross-origin
 * communication between Window objects; e.g., between a page and a pop-up that
 * it spawned, or between a page and an iframe embedded within it.
 *
 * Installed on the main global. A dedicated worker uses
 * {@link DedicatedWorkerGlobalScope.postMessage}. `targetOrigin` defaults to
 * `"/"`, including a call with one argument and an omitted `targetOrigin`.
 * `"/"` is the entry origin and delivers. `"*"` delivers. A string that is
 * neither `"/"` nor `"*"` and does not parse as a URL throws before the value
 * is cloned. A parsed origin that is not the entry origin still clones
 * `message` and neuters a reachable transferable, then does not dispatch
 * `message`. `source` is null.
 *
 * @throws {@link DOMException} `SyntaxError` when `targetOrigin` is neither
 * `"/"` nor `"*"` and does not parse as a URL.
 * @throws {@link DOMException} `DataCloneError` when `message` cannot be
 * cloned, including a locked stream or a stream left out of `transfer`.
 * A parsed origin that will not receive the event still throws.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/postMessage)
 */
declare function postMessage(
  message: any,
  targetOrigin: string,
  transfer?: Transferable[],
): void;
declare function postMessage(
  message: any,
  options?: WindowPostMessageOptions,
): void;

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/structuredClone)
 */
interface StructuredSerializeOptions {
  transfer?: Transferable[];
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/postMessage)
 */
interface WindowPostMessageOptions extends StructuredSerializeOptions {
  targetOrigin?: string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/atob) */
declare function atob(data: string): string;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/btoa) */
declare function btoa(data: string): string;

/**
 * The **`window.requestIdleCallback()`** method queues a function to be called
 * during a browser's idle periods. This enables developers to perform background
 * and low priority work on the main thread, without impacting latency-critical
 * events such as animation and input response. Functions are generally called in
 * first-in-first-out order; however, callbacks which have a timeout specified
 * may be called out-of-order if necessary in order to run them before the
 * timeout elapses.
 *
 * Main global only. A dedicated worker does not have this function. The idle
 * period is at most 50 ms and ends at the next timer or animation frame. A
 * hidden window does not throttle it.
 *
 * @param callback - Receives an {@link IdleDeadline}.
 * @param options - `timeout` still runs the callback when no idle period starts.
 * `didTimeout` is then true and `timeRemaining()` is 0.
 * @returns A handle for {@link cancelIdleCallback}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/requestIdleCallback)
 */
declare function requestIdleCallback(
  callback: IdleRequestCallback,
  options?: IdleRequestOptions,
): number;

/**
 * Cancels an idle callback. Main global only.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/cancelIdleCallback)
 */
declare function cancelIdleCallback(handle: number): void;

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/requestIdleCallback)
 */
interface IdleRequestOptions {
  timeout?: number;
}

/**
 * The **`IdleDeadline`** interface is used as the data type of the input
 * parameter to idle callbacks established by calling
 * Window.requestIdleCallback(). It offers a method, timeRemaining(), which lets
 * you determine how much longer the user agent estimates it will remain idle and
 * a property, didTimeout, which lets you determine if your callback is executing
 * because its timeout duration expired.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/IdleDeadline)
 */
interface IdleDeadline {
  /**
   * The **`timeRemaining()`** method on the IdleDeadline interface returns the
   * estimated number of milliseconds remaining in the current idle period. The
   * callback can call this method at any time to determine how much time it can
   * continue to work before it must return. For example, if the callback finishes
   * a task and has another one to begin, it can call timeRemaining() to see if
   * there's enough time to complete the next task. If there isn't, the callback
   * can just return immediately, or look for other work to do with the remaining
   * time.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/IdleDeadline/timeRemaining)
   */
  timeRemaining(): number;

  /**
   * The read-only **`didTimeout`** property on the IdleDeadline interface is a
   * Boolean value which indicates whether or not the idle callback is being
   * invoked because the timeout interval specified when
   * Window.requestIdleCallback() was called has expired.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/IdleDeadline/didTimeout)
   */
  readonly didTimeout: boolean;
}
declare var IdleDeadline: {
  prototype: IdleDeadline;
  new(): IdleDeadline;
};

/**
 * The **`console`** object provides access to the debugging console (e.g., the
 * Web console in Firefox).
 *
 * `dirxml` and `table` print like `log`, and `table` does not draw a grid.
 * `clear` does not erase a surface. Objects print their own contents. The
 * printer does not call a user inspection hook.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/console)
 */
declare var console: Console;

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/console)
 */
interface Console {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/log_static) */
  log(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/info_static) */
  info(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/debug_static) */
  debug(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/warn_static) */
  warn(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/error_static) */
  error(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/trace_static) */
  trace(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/assert_static) */
  assert(condition?: boolean, ...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/time_static) */
  time(label?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/timeLog_static) */
  timeLog(label?: string, ...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/timeEnd_static) */
  timeEnd(label?: string): void;

  /**
   * The **`console.timeStamp()`** static method adds a marker to a performance recording in developer tools that support it, such as the Chrome Performance panel and Firefox Profiler. This lets you correlate a point in your code with recorded events such as layout and painting.
   *
   * There is no performance panel, so the call prints a stdout marker.
   */
  timeStamp(label?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/count_static) */
  count(label?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/countReset_static) */
  countReset(label?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/group_static) */
  group(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/groupCollapsed_static) */
  groupCollapsed(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/groupEnd_static) */
  groupEnd(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/dir_static) */
  dir(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/dirxml_static) */
  dirxml(...data: any[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/table_static) */
  table(tabularData?: any, properties?: readonly string[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/console/clear_static) */
  clear(): void;
}

type PerformanceEntryList = PerformanceEntry[];

/**
 * Milliseconds since the time origin. `now()` and event `timeStamp` are not
 * coarsened. This process is not a cross-origin browser context. `toJSON()`
 * returns `{ timeOrigin }`.
 *
 * `mark`, `measure`, `clearMarks`, `clearMeasures`, `getEntries`,
 * `getEntriesByName`, and `getEntriesByType` record user timing. A
 * `PerformanceTiming` attribute name is a valid mark name. Measuring with that
 * name throws `TypeError`.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance)
 */
interface Performance extends EventTarget {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/now)
   */
  now(): DOMHighResTimeStamp;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/timeOrigin)
   */
  readonly timeOrigin: DOMHighResTimeStamp;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/toJSON)
   */
  toJSON(): { timeOrigin: DOMHighResTimeStamp };

  /**
   * The **`clearMarks()`** method removes all or specific PerformanceMark objects from the browser's performance timeline.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/clearMarks)
   */
  clearMarks(markName?: string): void;

  /**
   * The **`clearMeasures()`** method removes all or specific PerformanceMeasure objects from the browser's performance timeline.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/clearMeasures)
   */
  clearMeasures(measureName?: string): void;

  /**
   * The **`getEntries()`** method returns an array of all PerformanceEntry objects currently present in the performance timeline.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/getEntries)
   */
  getEntries(): PerformanceEntryList;

  /**
   * The **`getEntriesByName()`** method returns an array of PerformanceEntry objects currently present in the performance timeline with the given name and type.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/getEntriesByName)
   */
  getEntriesByName(name: string, type: "mark"): PerformanceMark[];
  getEntriesByName(name: string, type: "measure"): PerformanceMeasure[];
  getEntriesByName(name: string, type?: string): PerformanceEntryList;

  /**
   * The **`getEntriesByType()`** method returns an array of PerformanceEntry objects currently present in the performance timeline for a given type.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/getEntriesByType)
   */
  getEntriesByType(type: "mark"): PerformanceMark[];
  getEntriesByType(type: "measure"): PerformanceMeasure[];
  getEntriesByType(type: string): PerformanceEntryList;

  /**
   * The **`mark()`** method creates a named PerformanceMark object representing a high resolution timestamp marker in the browser's performance timeline.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/mark)
   */
  mark(markName: string, markOptions?: PerformanceMarkOptions): PerformanceMark;

  /**
   * The **`measure()`** method creates a named PerformanceMeasure object representing a time measurement between two marks in the browser's performance timeline.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Performance/measure)
   */
  measure(
    measureName: string,
    startOrMeasureOptions?: string | PerformanceMeasureOptions,
    endMark?: string,
  ): PerformanceMeasure;
}
declare var Performance: {
  prototype: Performance;
  new(): Performance;
};

/**
 * The realm's performance object.
 *
 * An `AudioWorklet` processor realm exposes {@link WorkletPerformance} on a
 * replaceable `performance` attribute.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/performance)
 */
declare var performance: Performance;

/**
 * High-resolution time in an `AudioWorklet` processor realm. The constructor
 * exists only there. The main realm and a dedicated worker leave the name
 * absent. `now()` uses the same clock as {@link Performance.now} and is not
 * coarsened. `timeOrigin` and `toJSON` are absent. The prototype parent is
 * `Object.prototype`. `performance` in that realm is one instance. Assigning
 * `performance` replaces the attribute with a data property.
 *
 * @throws {@link TypeError} Illegal constructor.
 */
interface WorkletPerformance {
  /** Milliseconds since the time origin. The value is not coarsened. */
  now(): DOMHighResTimeStamp;
}

interface PerformanceMarkOptions {
  detail?: any;
  startTime?: DOMHighResTimeStamp;
}

interface PerformanceMeasureOptions {
  detail?: any;
  duration?: DOMHighResTimeStamp;
  end?: string | DOMHighResTimeStamp;
  start?: string | DOMHighResTimeStamp;
}

interface PerformanceObserverInit {
  buffered?: boolean;
  entryTypes?: string[];
  type?: string;
}

interface PerformanceObserverCallback {
  (entries: PerformanceObserverEntryList, observer: PerformanceObserver): void;
}

/**
 * The **`PerformanceEntry`** object encapsulates a single performance metric that is part of the browser's performance timeline.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry)
 */
interface PerformanceEntry {
  /**
   * The read-only **`duration`** property returns a timestamp that is the duration of the performance entry. The meaning of this property depends on the value of this entry's entryType.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/duration)
   */
  readonly duration: DOMHighResTimeStamp;

  /**
   * The read-only **`entryType`** property returns a string representing the type of performance metric that this entry represents.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/entryType)
   */
  readonly entryType: string;

  /**
   * Identifier for this performance entry.
   *
   * `id` increases by 1 for each entry created in the realm, starting at 1.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/id)
   */
  readonly id: number;

  /**
   * The read-only **`name`** property of the PerformanceEntry interface is a string representing the name for a performance entry. It acts as an identifier, but it does not have to be unique. The value depends on the subclass.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/name)
   */
  readonly name: string;

  /**
   * Navigation identifier for this entry.
   *
   * There is no document, so the value is 0.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/navigationId)
   */
  readonly navigationId: number;

  /**
   * The read-only **`startTime`** property returns the first timestamp recorded for this PerformanceEntry. The meaning of this property depends on the value of this entry's entryType.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/startTime)
   */
  readonly startTime: DOMHighResTimeStamp;

  /**
   * The **`toJSON()`** method of the PerformanceEntry interface returns a JSON-serializable plain object representing the PerformanceEntry object.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceEntry/toJSON)
   */
  toJSON(): any;
}
declare var PerformanceEntry: {
  prototype: PerformanceEntry;
  new(): PerformanceEntry;
};

/**
 * **`PerformanceMark`** is an interface for PerformanceEntry objects with an entryType of "mark".
 *
 * `new PerformanceMark` does not record the entry. `performance.mark` does.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceMark)
 */
interface PerformanceMark extends PerformanceEntry {
  /**
   * The read-only **`detail`** property returns arbitrary metadata that was included in the mark upon construction (either when using performance.mark() or the PerformanceMark() constructor).
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceMark/detail)
   */
  readonly detail: any;
}
declare var PerformanceMark: {
  prototype: PerformanceMark;
  new(markName: string, markOptions?: PerformanceMarkOptions): PerformanceMark;
};

/**
 * **`PerformanceMeasure`** is an abstract interface for PerformanceEntry objects with an entryType of "measure". Entries of this type are created by calling performance.measure() to add a named DOMHighResTimeStamp (the measure) between two marks to the browser's performance timeline.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceMeasure)
 */
interface PerformanceMeasure extends PerformanceEntry {
  /**
   * The read-only **`detail`** property returns arbitrary metadata that was included in the measure upon construction (when using performance.measure()).
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceMeasure/detail)
   */
  readonly detail: any;
}
declare var PerformanceMeasure: {
  prototype: PerformanceMeasure;
  new(): PerformanceMeasure;
};

/**
 * The **`PerformanceObserverEntryList`** interface is a list of performance events that were explicitly observed via the observe() method.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserverEntryList)
 */
interface PerformanceObserverEntryList {
  /**
   * The **`getEntries()`** method of the PerformanceObserverEntryList interface returns a list of explicitly observed performance entry objects. The list's members are determined by the set of entry types specified in the call to the observe() method. The list is available in the observer's callback function (as the first parameter in the callback).
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserverEntryList/getEntries)
   */
  getEntries(): PerformanceEntryList;

  /**
   * The **`getEntriesByName()`** method of the PerformanceObserverEntryList interface returns a list of explicitly observed PerformanceEntry objects for a given name and entryType. The list's members are determined by the set of entry types specified in the call to the observe() method. The list is available in the observer's callback function (as the first parameter in the callback).
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserverEntryList/getEntriesByName)
   */
  getEntriesByName(name: string, type: "mark"): PerformanceMark[];
  getEntriesByName(name: string, type: "measure"): PerformanceMeasure[];
  getEntriesByName(name: string, type?: string): PerformanceEntryList;

  /**
   * The **`getEntriesByType()`** method of the PerformanceObserverEntryList returns a list of explicitly observed performance entry objects for a given performance entry type. The list's members are determined by the set of entry types specified in the call to the observe() method. The list is available in the observer's callback function (as the first parameter in the callback).
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserverEntryList/getEntriesByType)
   */
  getEntriesByType(type: "mark"): PerformanceMark[];
  getEntriesByType(type: "measure"): PerformanceMeasure[];
  getEntriesByType(type: string): PerformanceEntryList;
}
declare var PerformanceObserverEntryList: {
  prototype: PerformanceObserverEntryList;
  new(): PerformanceObserverEntryList;
};

/**
 * The **`PerformanceObserver`** interface is used to observe performance measurement events and be notified of new performance entries as they are recorded in the browser's performance timeline.
 *
 * `supportedEntryTypes` is a frozen array of `"mark"` and `"measure"`. An unknown type is ignored and does not throw.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserver)
 */
interface PerformanceObserver {
  /**
   * The **`disconnect()`** method of the PerformanceObserver interface is used to stop the performance observer from receiving any performance entry events.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserver/disconnect)
   */
  disconnect(): void;

  /**
   * The **`observe()`** method of the PerformanceObserver interface is used to specify the set of performance entry types to observe.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserver/observe)
   */
  observe(options?: PerformanceObserverInit): void;

  /**
   * The **`takeRecords()`** method of the PerformanceObserver interface returns the current list of PerformanceEntry objects stored in the performance observer, emptying it out.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserver/takeRecords)
   */
  takeRecords(): PerformanceEntryList;
}
declare var PerformanceObserver: {
  prototype: PerformanceObserver;
  new(callback: PerformanceObserverCallback): PerformanceObserver;

  /**
   * The static **`supportedEntryTypes`** read-only property of the PerformanceObserver interface returns an array of the entryType values supported by the user agent.
   *
   * The array is frozen and is the same object on each read. The values are `"mark"` and `"measure"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PerformanceObserver/supportedEntryTypes_static)
   */
  readonly supportedEntryTypes: ReadonlyArray<string>;
};

/**
 * The **`Navigator`** interface represents the state and the identity of the
 * user agent. It allows scripts to query it and to register themselves to carry
 * on some activities.
 *
 * `userAgent` is `Yuzuko/` followed by the runtime version. `platform` is
 * `"Win32"`, `"MacIntel"`, or `"Linux"`. `appCodeName` is `"Mozilla"`,
 * `appName` is `"Netscape"`, `appVersion` is `"5.0"`, and `product` is
 * `"Gecko"`. `onLine` follows host connectivity. A worker navigator has the
 * same values. `languagechange` fires when the language list changes.
 * `online` and `offline` fire when `onLine` changes. A waiting event loop
 * samples the host about once a second, including while the REPL is awaiting
 * a top-level promise, so those events do not depend on another task waking
 * the realm.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator)
 */
interface Navigator {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/userAgent)
   */
  readonly userAgent: string;

  /**
   * Historical platform token: `"Win32"`, `"MacIntel"`, or `"Linux"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/platform)
   */
  readonly platform: string;

  /**
   * Number of logical processors available to this process. The value is an
   * integer and is at least 1. When the operating system does not report a count,
   * the value is 1. A dedicated worker reports the same count.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/hardwareConcurrency)
   */
  readonly hardwareConcurrency: number;

  /**
   * The first preferred language tag. `languages` is a new frozen array of the
   * operating-system list on each read. An empty list is `en`. A dedicated
   * worker reports the same tags. The list is not fixed at process start.
   * `languagechange` fires on this realm when the list changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/language)
   */
  readonly language: string;

  /**
   * A new frozen array of the preferred language tags on each read. The first
   * tag is `language`. An empty operating-system list is `en`. A dedicated
   * worker reports the same tags. The list is not fixed at process start.
   * `languagechange` fires on this realm when the list changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/languages)
   */
  readonly languages: ReadonlyArray<string>;

  /**
   * The value is `"Mozilla"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/appCodeName)
   */
  readonly appCodeName: string;

  /**
   * The value is `"Netscape"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/appName)
   */
  readonly appName: string;

  /**
   * The value is `"5.0"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/appVersion)
   */
  readonly appVersion: string;

  /**
   * The value is `"Gecko"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/product)
   */
  readonly product: string;

  /**
   * True when a non-loopback network interface is up, and false when the host
   * has none. A failure to read the interfaces leaves it true. The value is
   * not fixed at process start. `online` or `offline` fires on this realm
   * when it changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/onLine)
   */
  readonly onLine: boolean;

  /**
   * The **`maxTouchPoints`** read-only property of the Navigator interface returns
   * the maximum number of simultaneous touch contact points that are supported by
   * the current device.
   *
   * Reads the maximum contact count from connected touch screens. A trackpad is
   * not a touch screen. Main global only.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/maxTouchPoints)
   */
  readonly maxTouchPoints: number;

  /**
   * The process clipboard. Main global only.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/clipboard)
   */
  readonly clipboard: Clipboard;

  /**
   * Screen wake lock for this realm. Main global only. Absent without the `window`
   * feature, and absent on a dedicated worker. There is no permission prompt and
   * no document. Hiding a window does not release a sentinel.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/wakeLock)
   */
  readonly wakeLock: WakeLock;

  /**
   * Keyboard lock for the focused window. Main global only. Absent without the
   * `window` feature, and absent on a dedicated worker. A headless process records
   * the reservation and does not change operating-system shortcuts. There is no
   * permission prompt. `getLayoutMap` is absent.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/keyboard)
   */
  readonly keyboard: Keyboard;

  /**
   * The process WebGPU entry. A dedicated worker has it on `navigator` too.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/gpu)
   */
  readonly gpu: GPU;

  /**
   * Connected gamepads. Empty slots are `null`. There is no secure-context gate,
   * permissions policy, or document. `touches` stays empty, `pose` is null, and
   * `hand` is `""`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/getGamepads)
   */
  getGamepads(): (Gamepad | null)[];
}
declare var Navigator: {
  prototype: Navigator;
  new(): Navigator;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/navigator)
 */
declare var navigator: Navigator;

/**
 * `lock` reserves UI Events `code` values for the focused window. An omitted
 * list reserves every key. `getLayoutMap` and `layoutchange` are absent. A
 * headless process does not change operating-system shortcuts.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link Navigator.keyboard}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Keyboard)
 */
interface Keyboard extends EventTarget {
  /**
   * Reserves keys for the focused window.
   *
   * @param keyCodes UI Events `code` values. Omitted or empty reserves every key.
   * @returns `undefined` when the reservation is stored.
   * @throws {@link TypeError} `The key code list is not a sequence` when
   * `keyCodes` is not iterable, and `The key code list is too long` when it
   * yields more than 1024 codes.
   * @throws {@link DOMException} `InvalidStateError` with
   * `No window is focused` when no window is focused. The previous
   * reservation stays.
   * @throws {@link DOMException} `InvalidAccessError` with
   * `The key code is not a valid code` when a code is not one this runtime
   * reports. That rejection clears the reservation.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Keyboard/lock)
   */
  lock(keyCodes?: Iterable<string>): Promise<void>;

  /**
   * Clears the reservation.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Keyboard/unlock)
   */
  unlock(): void;
}

declare var Keyboard: {
  prototype: Keyboard;
  new(): Keyboard;
};

/**
 * The **`WakeLock`** interface of the Screen Wake Lock API can be used to
 * request a lock that prevents device screens from dimming or locking when an
 * application needs to keep running. Available only in secure contexts.
 *
 * Screen wake lock for the main realm. macOS uses an IOPMAssertion, Windows uses
 * `SetThreadExecutionState`, and Linux uses `systemd-inhibit`.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link Navigator.wakeLock}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLock)
 */
interface WakeLock {
  /**
   * Acquires a screen wake lock. An omitted type, or `"screen"`, resolves a
   * sentinel. Any other type rejects `TypeError`.
   *
   * @param type Wake lock type. The only accepted value is `"screen"`.
   * @returns A sentinel while the operating system holds the display awake.
   * @throws {@link TypeError} `The wake lock type is invalid` when `type` is
   * not `"screen"`.
   * @throws {@link DOMException} `NotAllowedError` with
   * `The platform refused the screen wake lock` when the operating system
   * refuses the request. On Linux this includes a missing `systemd-inhibit`
   * and a host where logind is not running, such as a container or WSL
   * without systemd.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLock/request)
   */
  request(type?: WakeLockType): Promise<WakeLockSentinel>;
}

/**
 * The only wake lock type is `"screen"`.
 */
type WakeLockType = "screen";

declare var WakeLock: {
  prototype: WakeLock;
  new(): WakeLock;
};

/**
 * The **`WakeLockSentinel`** interface of the Screen Wake Lock API can be used
 * to monitor the status of the platform screen wake lock, and manually release
 * the lock when needed. Available only in secure contexts.
 *
 * One hold on the screen wake lock. `release()` sets `released` and dispatches
 * `release` before the promise resolves. A second call resolves and does not
 * dispatch again. The operating system assertion stays until the last held
 * sentinel releases.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLockSentinel)
 */
interface WakeLockSentinel extends EventTarget {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLockSentinel/released)
   */
  readonly released: boolean;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLockSentinel/type)
   */
  readonly type: WakeLockType;

  /**
   * Ends this sentinel's hold.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLockSentinel/release)
   */
  release(): Promise<void>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WakeLockSentinel/release_event)
   */
  onrelease: ((this: WakeLockSentinel, ev: Event) => any) | null;
}
declare var WakeLockSentinel: {
  prototype: WakeLockSentinel;
  new(): WakeLockSentinel;
};

/**
 * Target of events. `globalThis` inherits this prototype. Pointer and key events
 * are delivered to {@link Yuzuko.Window}, not to `globalThis`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget)
 */
declare class EventTarget {
  constructor();

  /**
   * `options` may be a capture boolean or a dictionary with `capture`, `once`,
   * `passive`, and `signal`. A null `signal` throws. `null` or `undefined` as
   * `callback` registers nothing.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/addEventListener)
   */
  addEventListener(
    type: string,
    callback: EventListenerOrEventListenerObject | null,
    options?: AddEventListenerOptions | boolean,
  ): void;

  /**
   * The **`removeEventListener()`** method of the EventTarget interface removes an
   * event listener previously registered with EventTarget.addEventListener() from
   * the target. The event listener to be removed is identified using a combination
   * of the event type, the event listener function itself, and various optional
   * options that may affect the matching process; see Matching event listeners for
   * removal.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/removeEventListener)
   */
  removeEventListener(
    type: string,
    callback: EventListenerOrEventListenerObject | null,
    options?: EventListenerOptions | boolean,
  ): void;

  /**
   * The **`dispatchEvent()`** method of the EventTarget sends an Event to the
   * object, (synchronously) invoking the affected event listeners in the
   * appropriate order. The normal event processing rules (including the capturing
   * and optional bubbling phase) also apply to events dispatched manually with
   * dispatchEvent().
   *
   * @returns `false` when `preventDefault()` was called on a cancelable event.
   * @throws {@link TypeError} When `event` is not an {@link Event}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventTarget/dispatchEvent)
   */
  dispatchEvent(event: Event): boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/Event) */
interface EventInit {
  bubbles?: boolean;
  cancelable?: boolean;
  composed?: boolean;
}

/**
 * The **`Event`** interface represents an event which takes place on an
 * EventTarget.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event)
 */
interface Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/type) */
  readonly type: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/bubbles) */
  readonly bubbles: boolean;

  /**
   * The **`cancelBubble`** property of the Event interface is deprecated. Use Event.stopPropagation() instead. Setting its value to true before returning from an event handler prevents propagation of the event. In later implementations, setting this to false does nothing. See Browser compatibility for details.
   *
   * A true value does not skip another listener on the same target.
   *
   * @deprecated
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/cancelBubble)
   */
  cancelBubble: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/cancelable) */
  readonly cancelable: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/composed) */
  readonly composed: boolean;

  /**
   * Milliseconds from the time origin. Not coarsened.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/timeStamp)
   */
  readonly timeStamp: DOMHighResTimeStamp;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/defaultPrevented) */
  readonly defaultPrevented: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/eventPhase) */
  readonly eventPhase: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/target) */
  readonly target: EventTarget | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/currentTarget) */
  readonly currentTarget: EventTarget | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/srcElement) */
  readonly srcElement: EventTarget | null;

  /**
   * False after `preventDefault()`. Assigning `false` calls `preventDefault()`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/returnValue)
   */
  returnValue: boolean;

  /**
   * The **`isTrusted`** read-only property of the Event interface is a boolean
   * value that is true when the event was generated by the user agent (including
   * via user actions and programmatic methods such as HTMLElement.focus()), and
   * false when the event was dispatched via EventTarget.dispatchEvent(). The click
   * event fired through HTMLElement.click() sets the isTrusted property to false.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/isTrusted)
   */
  readonly isTrusted: boolean;

  readonly NONE: 0;
  readonly CAPTURING_PHASE: 1;
  readonly AT_TARGET: 2;
  readonly BUBBLING_PHASE: 3;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/preventDefault)
   */
  preventDefault(): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/stopPropagation)
   */
  stopPropagation(): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/stopImmediatePropagation)
   */
  stopImmediatePropagation(): void;

  /**
   * The dispatch path. For a pointer event this is `[surface, window]`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/composedPath)
   */
  composedPath(): EventTarget[];

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Event/initEvent)
   */
  initEvent(type: string, bubbles?: boolean, cancelable?: boolean): void;
}
declare var Event: {
  prototype: Event;
  new(type: string, eventInitDict?: EventInit): Event;
  readonly NONE: 0;
  readonly CAPTURING_PHASE: 1;
  readonly AT_TARGET: 2;
  readonly BUBBLING_PHASE: 3;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CustomEvent/CustomEvent)
 */
interface CustomEventInit<T = any> extends EventInit {
  detail?: T;
}

/**
 * The **`CustomEvent`** interface can be used to attach custom data to an event
 * generated by an application.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CustomEvent)
 */
interface CustomEvent<T = any> extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CustomEvent/detail) */
  readonly detail: T;

  /**
   * Legacy initializer. An omitted `detail` is null. The call does nothing
   * while the event is dispatching.
   *
   * @throws {@link TypeError} When called with no arguments.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CustomEvent/initCustomEvent)
   */
  initCustomEvent(
    type: string,
    bubbles?: boolean,
    cancelable?: boolean,
    detail?: T,
  ): void;
}
declare var CustomEvent: {
  prototype: CustomEvent;
  new<T>(type: string, eventInitDict?: CustomEventInit<T>): CustomEvent<T>;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent/ErrorEvent)
 */
interface ErrorEventInit extends EventInit {
  message?: string;
  filename?: string;
  lineno?: number;
  colno?: number;
  error?: any;
}

/**
 * An uncaught exception reported on `globalThis` or a worker.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent)
 */
interface ErrorEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent/message) */
  readonly message: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent/filename) */
  readonly filename: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent/lineno) */
  readonly lineno: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent/colno) */
  readonly colno: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ErrorEvent/error) */
  readonly error: any;
}
declare var ErrorEvent: {
  prototype: ErrorEvent;
  new(type: string, eventInitDict?: ErrorEventInit): ErrorEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PromiseRejectionEvent/PromiseRejectionEvent)
 */
interface PromiseRejectionEventInit extends EventInit {
  promise: Promise<any>;
  reason?: any;
}

/**
 * An unhandled or later-handled rejection.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PromiseRejectionEvent)
 */
interface PromiseRejectionEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PromiseRejectionEvent/promise) */
  readonly promise: Promise<any>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PromiseRejectionEvent/reason) */
  readonly reason: any;
}
declare var PromiseRejectionEvent: {
  prototype: PromiseRejectionEvent;
  new(
    type: string,
    eventInitDict: PromiseRejectionEventInit,
  ): PromiseRejectionEvent;
};

/**
 * A DOM exception. `name` selects the legacy `code`. Unknown names use code 0.
 * The prototype inherits from `Error`. An omitted `message` is `""`. An omitted
 * `name` is `"Error"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMException)
 */
declare class DOMException extends Error {
  constructor(message?: string, name?: string);
  static readonly INDEX_SIZE_ERR: 1;
  static readonly DOMSTRING_SIZE_ERR: 2;
  static readonly HIERARCHY_REQUEST_ERR: 3;
  static readonly WRONG_DOCUMENT_ERR: 4;
  static readonly INVALID_CHARACTER_ERR: 5;
  static readonly NO_DATA_ALLOWED_ERR: 6;
  static readonly NO_MODIFICATION_ALLOWED_ERR: 7;
  static readonly NOT_FOUND_ERR: 8;
  static readonly NOT_SUPPORTED_ERR: 9;
  static readonly INUSE_ATTRIBUTE_ERR: 10;
  static readonly INVALID_STATE_ERR: 11;
  static readonly SYNTAX_ERR: 12;
  static readonly INVALID_MODIFICATION_ERR: 13;
  static readonly NAMESPACE_ERR: 14;
  static readonly INVALID_ACCESS_ERR: 15;
  static readonly VALIDATION_ERR: 16;
  static readonly TYPE_MISMATCH_ERR: 17;
  static readonly SECURITY_ERR: 18;
  static readonly NETWORK_ERR: 19;
  static readonly ABORT_ERR: 20;
  static readonly URL_MISMATCH_ERR: 21;
  static readonly QUOTA_EXCEEDED_ERR: 22;
  static readonly TIMEOUT_ERR: 23;
  static readonly INVALID_NODE_TYPE_ERR: 24;
  static readonly DATA_CLONE_ERR: 25;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMException/name) */
  readonly name: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMException/message) */
  readonly message: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMException/code) */
  readonly code: number;

  readonly INDEX_SIZE_ERR: 1;
  readonly DOMSTRING_SIZE_ERR: 2;
  readonly HIERARCHY_REQUEST_ERR: 3;
  readonly WRONG_DOCUMENT_ERR: 4;
  readonly INVALID_CHARACTER_ERR: 5;
  readonly NO_DATA_ALLOWED_ERR: 6;
  readonly NO_MODIFICATION_ALLOWED_ERR: 7;
  readonly NOT_FOUND_ERR: 8;
  readonly NOT_SUPPORTED_ERR: 9;
  readonly INUSE_ATTRIBUTE_ERR: 10;
  readonly INVALID_STATE_ERR: 11;
  readonly SYNTAX_ERR: 12;
  readonly INVALID_MODIFICATION_ERR: 13;
  readonly NAMESPACE_ERR: 14;
  readonly INVALID_ACCESS_ERR: 15;
  readonly VALIDATION_ERR: 16;
  readonly TYPE_MISMATCH_ERR: 17;
  readonly SECURITY_ERR: 18;
  readonly NETWORK_ERR: 19;
  readonly ABORT_ERR: 20;
  readonly URL_MISMATCH_ERR: 21;
  readonly QUOTA_EXCEEDED_ERR: 22;
  readonly TIMEOUT_ERR: 23;
  readonly INVALID_NODE_TYPE_ERR: 24;
  readonly DATA_CLONE_ERR: 25;
}

/**
 * A quota failure. `quota` and `requested` are null. `code` is 22.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/QuotaExceededError)
 */
declare class QuotaExceededError extends DOMException {
  /**
   * @param message - Stored as `message`. Omitted is `""`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/QuotaExceededError/QuotaExceededError)
   */
  constructor(message?: string);

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/QuotaExceededError/quota) */
  readonly quota: null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/QuotaExceededError/requested) */
  readonly requested: null;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/UIEvent/UIEvent)
 */
interface UIEventInit extends EventInit {
  view?: Window | null;
  detail?: number;
  /** @deprecated */
  which?: number;
}

/**
 * Base of the input events. `view` is null. There is no browser window.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/UIEvent)
 */
interface UIEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/UIEvent/view) */
  readonly view: Window | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/UIEvent/detail) */
  readonly detail: number;

  /**
   * The **`UIEvent.which`** read-only property of the UIEvent interface returns a number that indicates which button was pressed on the mouse, or the numeric keyCode or the character code (charCode) of the key pressed on the keyboard.
   *
   * A constructed `UIEvent` uses {@link UIEventInit.which}. The default is 0.
   *
   * @deprecated
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/UIEvent/which)
   */
  readonly which: number;

  /**
   * Legacy initializer. Omitted arguments use false, null, or 0. The call
   * does nothing while the event is dispatching. It does not change `which`,
   * `composed`, or `isTrusted`. `view` must be this realm's global or null.
   *
   * @throws {@link TypeError} When called with no arguments, or when `view`
   * is not this realm's global or null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/UIEvent/initUIEvent)
   */
  initUIEvent(
    type: string,
    bubbles?: boolean,
    cancelable?: boolean,
    view?: Window | null,
    detail?: number,
  ): void;
}
declare var UIEvent: {
  prototype: UIEvent;
  new(type: string, eventInitDict?: UIEventInit): UIEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FocusEvent/FocusEvent)
 */
interface FocusEventInit extends UIEventInit {
  relatedTarget?: EventTarget | null;
}

/**
 * Focus moving to or from a {@link Yuzuko.Window}. The events do not bubble or
 * cancel, and `relatedTarget` from the host is null.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FocusEvent)
 */
interface FocusEvent extends UIEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FocusEvent/relatedTarget) */
  readonly relatedTarget: EventTarget | null;
}
declare var FocusEvent: {
  prototype: FocusEvent;
  new(type: string, eventInitDict?: FocusEventInit): FocusEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/MouseEvent)
 */
interface MouseEventInit extends UIEventInit {
  screenX?: number;
  screenY?: number;
  clientX?: number;
  clientY?: number;
  button?: number;
  buttons?: number;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  metaKey?: boolean;
  modifierAltGraph?: boolean;
  modifierCapsLock?: boolean;
  modifierFn?: boolean;
  modifierFnLock?: boolean;
  modifierHyper?: boolean;
  modifierNumLock?: boolean;
  modifierScrollLock?: boolean;
  modifierSuper?: boolean;
  modifierSymbol?: boolean;
  modifierSymbolLock?: boolean;
  relatedTarget?: EventTarget | null;
  movementX?: number;
  movementY?: number;
}

/**
 * The **`MouseEvent`** interface represents events that occur due to the user
 * interacting with a pointing device (such as a mouse). Common events using this
 * interface include click, dblclick, mouseup, mousedown.
 *
 * Host pointer events target {@link Yuzuko.Window.surface} and propagate through
 * the window. Coordinates are CSS pixels from that window's top-left. There is
 * no stacking context, so `layerX` matches `offsetX`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent)
 */
interface MouseEvent extends UIEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/screenX) */
  readonly screenX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/screenY) */
  readonly screenY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/clientX) */
  readonly clientX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/clientY) */
  readonly clientY: number;

  /**
   * The **`MouseEvent.x`** property is an alias for the MouseEvent.clientX property.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/x)
   */
  readonly x: number;

  /**
   * The **`MouseEvent.y`** property is an alias for the MouseEvent.clientY property.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/y)
   */
  readonly y: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/pageX) */
  readonly pageX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/pageY) */
  readonly pageY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/offsetX) */
  readonly offsetX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/offsetY) */
  readonly offsetY: number;

  /**
   * Same CSS pixels as {@link MouseEvent.offsetX}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/layerX)
   */
  readonly layerX: number;

  /**
   * Same CSS pixels as {@link MouseEvent.offsetY}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/layerY)
   */
  readonly layerY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/movementX) */
  readonly movementX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/movementY) */
  readonly movementY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/button) */
  readonly button: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/buttons) */
  readonly buttons: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/ctrlKey) */
  readonly ctrlKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/shiftKey) */
  readonly shiftKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/altKey) */
  readonly altKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/metaKey) */
  readonly metaKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/relatedTarget) */
  readonly relatedTarget: EventTarget | null;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/getModifierState)
   */
  getModifierState(key: string): boolean;

  /**
   * Legacy initializer. The tenth argument is `altKey` and the eleventh is
   * `shiftKey`. Omitted arguments use false, 0, or null. The call does nothing
   * while the event is dispatching. It does not change `buttons`, `movementX`,
   * `movementY`, or `isTrusted`. `view` must be this realm's global or null.
   *
   * @throws {@link TypeError} When called with no arguments, when `view` is
   * not this realm's global or null, or when `relatedTarget` is not an
   * object or null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MouseEvent/initMouseEvent)
   */
  initMouseEvent(
    type: string,
    bubbles?: boolean,
    cancelable?: boolean,
    view?: Window | null,
    detail?: number,
    screenX?: number,
    screenY?: number,
    clientX?: number,
    clientY?: number,
    ctrlKey?: boolean,
    altKey?: boolean,
    shiftKey?: boolean,
    metaKey?: boolean,
    button?: number,
    relatedTarget?: EventTarget | null,
  ): void;
  initMouseEvent(
    typeArg: string,
    canBubbleArg: boolean,
    cancelableArg: boolean,
    viewArg: Window,
    detailArg: number,
    screenXArg: number,
    screenYArg: number,
    clientXArg: number,
    clientYArg: number,
    ctrlKeyArg: boolean,
    altKeyArg: boolean,
    shiftKeyArg: boolean,
    metaKeyArg: boolean,
    buttonArg: number,
    relatedTargetArg: EventTarget | null,
  ): void;
}
declare var MouseEvent: {
  prototype: MouseEvent;
  new(type: string, eventInitDict?: MouseEventInit): MouseEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DragEvent/DragEvent)
 */
interface DragEventInit extends MouseEventInit {
  dataTransfer?: DataTransfer | null;
}

/**
 * The **`DragEvent`** interface is a DOM event that represents a drag and drop
 * interaction. The user initiates a drag by placing a pointer device (such as a
 * mouse) on the touch surface and then dragging the pointer to a new location
 * (such as another DOM element). Applications are free to interpret a drag and
 * drop interaction in an application-specific way.
 *
 * An operating-system file drag dispatches `dragenter`, `dragover`,
 * `dragleave`, and `drop` on {@link Yuzuko.WindowSurface}. They bubble through
 * the window. Each carries its own {@link DataTransfer}. Coordinates are 0.
 * Reading a dropped {@link File} does not check read permission and does not
 * store a grant. A constructed event does not start a session. `dataTransfer`
 * is null unless the dictionary passes one. A dedicated worker has this
 * constructor and does not have `DataTransfer`.
 *
 * @throws {@link TypeError} When `dataTransfer` is not a `DataTransfer`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DragEvent)
 */
interface DragEvent extends MouseEvent {
  /**
   * The store passed to the constructor, or null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DragEvent/dataTransfer)
   */
  readonly dataTransfer: DataTransfer | null;
}
declare var DragEvent: {
  prototype: DragEvent;
  new(type: string, eventInitDict?: DragEventInit): DragEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent/WheelEvent)
 */
interface WheelEventInit extends MouseEventInit {
  deltaX?: number;
  deltaY?: number;
  deltaZ?: number;
  deltaMode?: number;

  /**
   * When true, the event is inertial. A host `wheel` event leaves this false.
   */
  momentum?: boolean;
}

/**
 * A wheel event dispatched on a {@link Yuzuko.Window}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent)
 */
interface WheelEvent extends MouseEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent/deltaX) */
  readonly deltaX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent/deltaY) */
  readonly deltaY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent/deltaZ) */
  readonly deltaZ: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent/deltaMode) */
  readonly deltaMode: number;

  /**
   * True when the constructor dictionary sets it. A host `wheel` event is false.
   * The runtime does not synthesize scroll inertia.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WheelEvent)
   */
  readonly momentum: boolean;

  readonly DOM_DELTA_PIXEL: 0;
  readonly DOM_DELTA_LINE: 1;
  readonly DOM_DELTA_PAGE: 2;
}
declare var WheelEvent: {
  prototype: WheelEvent;
  new(type: string, eventInitDict?: WheelEventInit): WheelEvent;
  readonly DOM_DELTA_PIXEL: 0x00;
  readonly DOM_DELTA_LINE: 0x01;
  readonly DOM_DELTA_PAGE: 0x02;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/Touch)
 */
interface TouchInit {
  identifier: number;
  target: EventTarget;
  clientX?: number;
  clientY?: number;
  screenX?: number;
  screenY?: number;
  pageX?: number;
  pageY?: number;
  radiusX?: number;
  radiusY?: number;
  rotationAngle?: number;
  force?: number;
  altitudeAngle?: number;
  azimuthAngle?: number;
  touchType?: TouchType | "";
}

/**
 * The **`Touch`** interface represents a single contact point on a
 * touch-sensitive device. The contact point is commonly a finger or stylus and
 * the device may be a touchscreen or trackpad.
 *
 * One contact point in a {@link TouchEvent}. `identifier` and `target` are
 * required. `clientX`, `clientY`, `screenX`, `screenY`, `pageX`, `pageY`,
 * `radiusX`, `radiusY`, `rotationAngle`, and `force` default to 0. An omitted
 * `altitudeAngle` is `Math.PI / 2`, an omitted `azimuthAngle` is 0, and an
 * omitted `touchType` is `""`. A host touch uses the surface as `target`,
 * keeps the pointer's CSS coordinates, and sets `pageX` and `pageY` to
 * `clientX` and `clientY`. `radiusX`, `radiusY`, and `rotationAngle` are 0.
 * `altitudeAngle`, `azimuthAngle`, and `touchType` use those omitted defaults.
 * `identifier` is the contact's `pointerId`.
 *
 * @throws {@link TypeError} When `identifier` or `target` is missing, or
 * `target` is not an `EventTarget`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch)
 */
interface Touch {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/identifier) */
  readonly identifier: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/target) */
  readonly target: EventTarget;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/screenX) */
  readonly screenX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/screenY) */
  readonly screenY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/clientX) */
  readonly clientX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/clientY) */
  readonly clientY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/pageX) */
  readonly pageX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/pageY) */
  readonly pageY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/radiusX) */
  readonly radiusX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/radiusY) */
  readonly radiusY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/rotationAngle) */
  readonly rotationAngle: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/force) */
  readonly force: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/altitudeAngle) */
  readonly altitudeAngle: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/azimuthAngle) */
  readonly azimuthAngle: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Touch/touchType) */
  readonly touchType: string;
}
declare var Touch: {
  prototype: Touch;
  new(touchInitDict: TouchInit): Touch;
};

/**
 * List of {@link Touch} objects created for a {@link TouchEvent}. An index is
 * that `Touch`. `item` returns `null` when the index is past the end. An index
 * cannot be assigned or deleted.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchList)
 */
interface TouchList {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchList/length) */
  readonly length: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchList/item) */
  item(index: number): Touch | null;

  [index: number]: Touch;
  [Symbol.iterator](): ArrayIterator<Touch>;
}
declare var TouchList: {
  prototype: TouchList;
  new(): TouchList;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/TouchEvent)
 */
interface TouchEventInit extends UIEventInit {
  touches?: Touch[];
  targetTouches?: Touch[];
  changedTouches?: Touch[];
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  metaKey?: boolean;
  modifierAltGraph?: boolean;
  modifierCapsLock?: boolean;
  modifierFn?: boolean;
  modifierFnLock?: boolean;
  modifierHyper?: boolean;
  modifierNumLock?: boolean;
  modifierScrollLock?: boolean;
  modifierSuper?: boolean;
  modifierSymbol?: boolean;
  modifierSymbolLock?: boolean;
}

/**
 * The **`TouchEvent`** interface represents an UIEvent which is sent when the
 * state of contacts with a touch-sensitive surface changes. This surface can
 * be a touch screen or trackpad, for example. The event can describe one or
 * more points of contact with the screen and includes support for detecting
 * movement, addition and removal of contact points, and so forth.
 *
 * A constructed event is not cancelable unless `cancelable` is true.
 * `touches`, `targetTouches`, and `changedTouches` default to empty
 * {@link TouchList} objects. A host touch dispatches a trusted `touchstart`,
 * `touchmove`, `touchend`, or `touchcancel` on the window surface.
 * `touchcancel` is not cancelable. Cancelling `touchstart`, `touchmove`, or
 * `touchend` skips the mouse compatibility events that follow it.
 *
 * @throws {@link TypeError} When a touch list is not a sequence of `Touch`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent)
 */
interface TouchEvent extends UIEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/touches) */
  readonly touches: TouchList;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/targetTouches) */
  readonly targetTouches: TouchList;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/changedTouches) */
  readonly changedTouches: TouchList;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/ctrlKey) */
  readonly ctrlKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/shiftKey) */
  readonly shiftKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/altKey) */
  readonly altKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TouchEvent/metaKey) */
  readonly metaKey: boolean;
}
declare var TouchEvent: {
  prototype: TouchEvent;
  new(type: string, eventInitDict?: TouchEventInit): TouchEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/KeyboardEvent)
 */
interface KeyboardEventInit extends UIEventInit {
  key?: string;
  code?: string;
  location?: number;
  repeat?: boolean;
  isComposing?: boolean;
  /** @deprecated `charCode` is inconsistent across environments, consider using `key` instead. */
  charCode?: number;
  /** @deprecated `keyCode` is inconsistent across environments, consider using `key` instead. */
  keyCode?: number;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  metaKey?: boolean;
  modifierAltGraph?: boolean;
  modifierCapsLock?: boolean;
  modifierFn?: boolean;
  modifierFnLock?: boolean;
  modifierHyper?: boolean;
  modifierNumLock?: boolean;
  modifierScrollLock?: boolean;
  modifierSuper?: boolean;
  modifierSymbol?: boolean;
  modifierSymbolLock?: boolean;
}

/**
 * **`KeyboardEvent`** objects describe a user interaction with the keyboard;
 * each event describes a single interaction between the user and a key (or
 * combination of a key with modifier keys) on the keyboard. The event type
 * (keydown, keypress, or keyup) identifies what kind of keyboard activity
 * occurred.
 *
 * Dispatched on a {@link Yuzuko.Window}. `key` is the winit logical key and
 * `code` is the UI Events code for the physical key. `preventDefault()` on
 * `keydown` suppresses the following text input.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent)
 */
interface KeyboardEvent extends UIEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/key) */
  readonly key: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/code) */
  readonly code: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/location) */
  readonly location: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/repeat) */
  readonly repeat: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/isComposing) */
  readonly isComposing: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/ctrlKey) */
  readonly ctrlKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/shiftKey) */
  readonly shiftKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/altKey) */
  readonly altKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/metaKey) */
  readonly metaKey: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/charCode) */
  readonly charCode: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/keyCode) */
  readonly keyCode: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/which) */
  readonly which: number;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/getModifierState)
   */
  getModifierState(key: string): boolean;

  /**
   * Legacy initializer. Omitted arguments use false, null, `""`, or 0. The
   * call does nothing while the event is dispatching. It does not change
   * `detail`, `code`, `repeat`, `isComposing`, `charCode`, `keyCode`,
   * `which`, or a lock modifier. `view` must be this realm's global or null.
   *
   * @throws {@link TypeError} When called with no arguments, or when `view`
   * is not this realm's global or null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/KeyboardEvent/initKeyboardEvent)
   */
  initKeyboardEvent(
    type: string,
    bubbles?: boolean,
    cancelable?: boolean,
    view?: Window | null,
    key?: string,
    location?: number,
    ctrlKey?: boolean,
    altKey?: boolean,
    shiftKey?: boolean,
    metaKey?: boolean,
  ): void;

  readonly DOM_KEY_LOCATION_STANDARD: 0x00;
  readonly DOM_KEY_LOCATION_LEFT: 0x01;
  readonly DOM_KEY_LOCATION_RIGHT: 0x02;
  readonly DOM_KEY_LOCATION_NUMPAD: 0x03;
}
declare var KeyboardEvent: {
  prototype: KeyboardEvent;
  new(type: string, eventInitDict?: KeyboardEventInit): KeyboardEvent;
  readonly DOM_KEY_LOCATION_STANDARD: 0x00;
  readonly DOM_KEY_LOCATION_LEFT: 0x01;
  readonly DOM_KEY_LOCATION_RIGHT: 0x02;
  readonly DOM_KEY_LOCATION_NUMPAD: 0x03;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompositionEvent/CompositionEvent)
 */
interface CompositionEventInit extends UIEventInit {
  data?: string;
}

/**
 * The DOM **`CompositionEvent`** represents events that occur due to the user
 * indirectly entering text.
 *
 * An IME composition event on a {@link Yuzuko.Window}. IME does not run until
 * {@link Yuzuko.Window.setImeAllowed} is true. `compositionstart` has
 * `data === ""`. `compositionupdate` carries the preedit string.
 * `compositionend` carries the committed string.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompositionEvent)
 */
interface CompositionEvent extends UIEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompositionEvent/data) */
  readonly data: string;

  /**
   * Legacy initializer. An omitted `data` is `""`. The call does nothing
   * while the event is dispatching. It does not change `detail`. `view`
   * must be this realm's global or null.
   *
   * @throws {@link TypeError} When called with no arguments, or when `view`
   * is not this realm's global or null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompositionEvent/initCompositionEvent)
   */
  initCompositionEvent(
    type: string,
    bubbles?: boolean,
    cancelable?: boolean,
    view?: Window | null,
    data?: string,
  ): void;
}
declare var CompositionEvent: {
  prototype: CompositionEvent;
  new(type: string, eventInitDict?: CompositionEventInit): CompositionEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/InputEvent/InputEvent)
 */
interface InputEventInit extends UIEventInit {
  data?: string | null;
  isComposing?: boolean;
  inputType?: string;
}

/**
 * A `beforeinput` event on a {@link Yuzuko.WindowSurface}. After
 * `compositionend`, one event uses `inputType` `"insertText"` and the committed
 * string. Events during composition use `"insertCompositionText"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/InputEvent)
 */
interface InputEvent extends UIEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/InputEvent/data) */
  readonly data: string | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/InputEvent/isComposing) */
  readonly isComposing: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/InputEvent/inputType) */
  readonly inputType: string;
}
declare var InputEvent: {
  prototype: InputEvent;
  new(type: string, eventInitDict?: InputEventInit): InputEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/PointerEvent)
 */
interface PointerEventInit extends MouseEventInit {
  pointerId?: number;
  width?: number;
  height?: number;
  pressure?: number;
  tangentialPressure?: number;
  tiltX?: number;
  tiltY?: number;
  twist?: number;
  altitudeAngle?: number;
  azimuthAngle?: number;
  pointerType?: string;
  isPrimary?: boolean;
  coalescedEvents?: PointerEvent[];
  predictedEvents?: PointerEvent[];
}

/**
 * The **`PointerEvent`** interface represents the state of a DOM event produced
 * by a pointer such as the geometry of the contact point, the device type that
 * generated the event, the amount of pressure that was applied on the contact
 * surface, etc.
 *
 * The host target is {@link Yuzuko.Window.surface}, then the window. `pointerId`
 * is per window. `pointerrawupdate` is dispatched before `pointermove`,
 * including while the pointer is locked.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent)
 */
interface PointerEvent extends MouseEvent {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/pointerId) */
  readonly pointerId: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/width) */
  readonly width: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/height) */
  readonly height: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/pressure) */
  readonly pressure: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/tangentialPressure) */
  readonly tangentialPressure: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/tiltX) */
  readonly tiltX: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/tiltY) */
  readonly tiltY: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/twist) */
  readonly twist: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/azimuthAngle) */
  readonly azimuthAngle: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/altitudeAngle) */
  readonly altitudeAngle: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/pointerType) */
  readonly pointerType: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/isPrimary) */
  readonly isPrimary: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/persistentDeviceId) */
  readonly persistentDeviceId: number;

  /**
   * Moves coalesced into this `pointermove`, or the single move carried by this
   * `pointerrawupdate`. Other types return an empty list.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/getCoalescedEvents)
   */
  getCoalescedEvents(): PointerEvent[];

  /**
   * Predicted events. The host returns an empty list.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PointerEvent/getPredictedEvents)
   */
  getPredictedEvents(): PointerEvent[];
}
declare var PointerEvent: {
  prototype: PointerEvent;
  new(type: string, eventInitDict?: PointerEventInit): PointerEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortSignal/AbortSignal)
 */
interface AbortSignalEventMap {
  abort: Event;
}

/**
 * The **`AbortSignal`** interface represents a signal object that allows you to
 * communicate with an asynchronous operation (such as a fetch request) and abort
 * it if required via an AbortController object.
 *
 * An abort event from {@link AbortController.abort} or {@link AbortSignal.abort}
 * is not trusted.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortSignal)
 */
interface AbortSignal extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortSignal/aborted) */
  readonly aborted: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortSignal/reason) */
  readonly reason: any;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortSignal/abort_event) */
  onabort: ((this: AbortSignal, ev: Event) => any) | null;

  /**
   * Throws `reason` when this signal has aborted.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortSignal/throwIfAborted)
   */
  throwIfAborted(): void;

  addEventListener<K extends keyof AbortSignalEventMap>(
    type: K,
    listener: (this: AbortSignal, ev: AbortSignalEventMap[K]) => any,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | null,
    options?: boolean | AddEventListenerOptions,
  ): void;
}
declare var AbortSignal: {
  prototype: AbortSignal;
  new(): AbortSignal;
  abort(reason?: any): AbortSignal;
  any(signals: AbortSignal[]): AbortSignal;
  timeout(milliseconds: number): AbortSignal;
};

/**
 * The **`AbortController`** interface represents a controller object that allows
 * you to abort one or more Web requests as and when desired.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortController)
 */
interface AbortController {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortController/signal) */
  readonly signal: AbortSignal;

  /**
   * The **`abort()`** method of the AbortController interface aborts an
   * asynchronous operation before it has completed. This is able to abort fetch
   * requests, the consumption of any response bodies, or streams.
   *
   * @param reason - Stored as the signal's `reason`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AbortController/abort)
   */
  abort(reason?: any): void;
}
declare var AbortController: {
  prototype: AbortController;
  new(): AbortController;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/MessageEvent)
 */
interface MessageEventInit<T = any> extends EventInit {
  data?: T;
  origin?: string;
  lastEventId?: string;
  ports?: MessagePort[];
}

/**
 * The **`MessageEvent`** interface represents a message received by a target
 * object.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent)
 */
interface MessageEvent<T = any> extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/data) */
  readonly data: T;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/origin) */
  readonly origin: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/lastEventId) */
  readonly lastEventId: string;

  /**
   * The **`source`** read-only property of the MessageEvent interface is a
   * MessageEventSource (which can be a WindowProxy, MessagePort, or
   * ServiceWorker object) representing the message emitter.
   *
   * A constructed event and a posted message stay null. `initMessageEvent`
   * stores a `MessagePort` or, on the main realm, this realm. A dedicated
   * worker rejects its global. There is no `ServiceWorker`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/source)
   */
  readonly source: Window | MessagePort | null;

  /**
   * The **`ports`** read-only property of the MessageEvent interface is an
   * array of MessagePort objects containing all MessagePort objects sent with
   * the message, in order.
   *
   * On the main global, a port the message does not refer to is that same
   * object and stays open. Each read returns that same frozen array. A port
   * created to carry a transferred stream is not in that array.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/ports)
   */
  readonly ports: readonly MessagePort[];

  /**
   * Legacy initializer. An omitted `data` is null. `source` is a
   * {@link MessagePort}, this realm on the main global, or null. A dedicated
   * worker rejects its global. There is no `ServiceWorker`. `ports` is
   * replaced with a new frozen array. The call does nothing while the event
   * is dispatching. It does not change `isTrusted`.
   *
   * @throws {@link TypeError} When called with no arguments, when `source` is
   * not a `MessagePort`, the main realm, or null, or when `ports` is not a
   * sequence of `MessagePort` objects.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageEvent/initMessageEvent)
   */
  initMessageEvent(
    type: string,
    bubbles?: boolean,
    cancelable?: boolean,
    data?: T,
    origin?: string,
    lastEventId?: string,
    source?: Window | MessagePort | null,
    ports?: MessagePort[],
  ): void;
}
declare var MessageEvent: {
  prototype: MessageEvent;
  new<T>(type: string, eventInitDict?: MessageEventInit<T>): MessageEvent<T>;
};

/**
 * One end of a message channel. `postMessage` carries the values
 * {@link structuredClone} can carry, including a `WebAssembly.Module`.
 * `onmessage` starts the port. `onmessageerror` does not.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link MessageChannel}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessagePort)
 */
interface MessagePort extends EventTarget {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessagePort/postMessage)
   */
  postMessage(message: any, transfer: Transferable[]): void;
  postMessage(message: any, options?: StructuredSerializeOptions): void;

  /**
   * The **`start()`** method of the MessagePort interface starts the sending of
   * messages queued on the port. This method is only needed when using
   * EventTarget.addEventListener; it is implied when using onmessage.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessagePort/start)
   */
  start(): void;

  /**
   * The **`close()`** method of the MessagePort interface disconnects the port, so
   * it is no longer active. This stops the flow of messages to that port.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessagePort/close)
   */
  close(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessagePort/message_event) */
  onmessage: ((this: MessagePort, ev: MessageEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessagePort/messageerror_event) */
  onmessageerror: ((this: MessagePort, ev: MessageEvent) => any) | null;
}
declare var MessagePort: {
  prototype: MessagePort;
  new(): MessagePort;
};

/**
 * The **`MessageChannel`** interface of the Channel Messaging API allows us to
 * create a new message channel and send data through it via its two MessagePort
 * properties.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageChannel)
 */
interface MessageChannel {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageChannel/port1) */
  readonly port1: MessagePort;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MessageChannel/port2) */
  readonly port2: MessagePort;
}
declare var MessageChannel: {
  prototype: MessageChannel;
  new(): MessageChannel;
};

/**
 * A URL. `createObjectURL` accepts a {@link Blob}. `file:` URLs used by `fetch`
 * must stay under the entry module's directory.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URL)
 */
interface URL {
  href: string;
  toString(): string;
  readonly origin: string;
  protocol: string;
  username: string;
  password: string;
  host: string;
  hostname: string;
  port: string;
  pathname: string;
  search: string;
  hash: string;
  readonly searchParams: URLSearchParams;
  toJSON(): string;
}
declare var URL: {
  prototype: URL;
  new(url: string | URL, base?: string | URL): URL;
  canParse(url: string | URL, base?: string | URL): boolean;
  createObjectURL(obj: Blob): string;
  parse(url: string | URL, base?: string | URL): URL | null;
  revokeObjectURL(url: string): void;
};

/**
 * The **`URLSearchParams`** interface defines utility methods to work with the
 * query string of a URL.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams)
 */
interface URLSearchParams {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/size) */
  readonly size: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/append) */
  append(name: string, value: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/delete) */
  delete(name: string, value?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/get) */
  get(name: string): string | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/getAll) */
  getAll(name: string): string[];

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/has) */
  has(name: string, value?: string): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/set) */
  set(name: string, value: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/sort) */
  sort(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/forEach) */
  forEach(
    callback: (value: string, key: string, parent: URLSearchParams) => void,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/entries) */
  entries(): IterableIterator<[string, string]>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/keys) */
  keys(): IterableIterator<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/values) */
  values(): IterableIterator<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLSearchParams/toString) */
  toString(): string;

  [Symbol.iterator](): IterableIterator<[string, string]>;
}
declare var URLSearchParams: {
  prototype: URLSearchParams;
  new(
    init?: string[][] | Record<string, string> | string | URLSearchParams,
  ): URLSearchParams;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/URLPattern)
 */
interface URLPatternInit {
  protocol?: string;
  username?: string;
  password?: string;
  hostname?: string;
  port?: string;
  pathname?: string;
  search?: string;
  hash?: string;
  baseURL?: string;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/URLPattern)
 */
interface URLPatternOptions {
  ignoreCase?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/exec)
 */
interface URLPatternResult {
  inputs: (string | URLPatternInit)[];
  protocol: URLPatternComponentResult;
  username: URLPatternComponentResult;
  password: URLPatternComponentResult;
  hostname: URLPatternComponentResult;
  port: URLPatternComponentResult;
  pathname: URLPatternComponentResult;
  search: URLPatternComponentResult;
  hash: URLPatternComponentResult;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/exec)
 */
interface URLPatternComponentResult {
  input: string;
  groups: Record<string, string | undefined>;
}

/**
 * The **`URLPattern`** interface of the URL Pattern API matches URLs or parts of
 * URLs against a pattern. The pattern can contain capturing groups that extract
 * parts of the matched URL.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern)
 */
interface URLPattern {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/protocol) */
  readonly protocol: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/username) */
  readonly username: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/password) */
  readonly password: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/hostname) */
  readonly hostname: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/port) */
  readonly port: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/pathname) */
  readonly pathname: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/search) */
  readonly search: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/hash) */
  readonly hash: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/hasRegExpGroups) */
  readonly hasRegExpGroups: boolean;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/test)
   */
  test(input?: string | URLPatternInit, baseURL?: string | URL): boolean;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/exec)
   */
  exec(
    input?: string | URLPatternInit,
    baseURL?: string | URL,
  ): URLPatternResult | null;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/URLPattern/generate)
   */
  generate(init?: URLPatternInit): string;
}
declare var URLPattern: {
  prototype: URLPattern;
  new(
    input: URLPatternInput,
    baseURL: string | URL,
    options?: URLPatternOptions,
  ): URLPattern;
  new(input?: URLPatternInput, options?: URLPatternOptions): URLPattern;
};

/**
 * The **`TextEncoder`** interface enables you to encode a JavaScript string
 * using UTF-8.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoder)
 */
interface TextEncoder {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoder/encoding) */
  readonly encoding: "utf-8";

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoder/encode)
   */
  encode(input?: string): Uint8Array<ArrayBuffer>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoder/encodeInto)
   */
  encodeInto(
    source: string,
    destination: Uint8Array<ArrayBufferLike>,
  ): TextEncoderEncodeIntoResult;
}
declare var TextEncoder: {
  prototype: TextEncoder;
  new(): TextEncoder;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoder/encodeInto)
 */
interface TextEncoderEncodeIntoResult {
  read: number;
  written: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder/TextDecoder)
 */
interface TextDecoderOptions {
  fatal?: boolean;
  ignoreBOM?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder/decode)
 */
interface TextDecodeOptions {
  stream?: boolean;
}

/**
 * A text decoder. An omitted label is `"utf-8"`.
 *
 * @throws {@link RangeError} When `label` is unknown or names the replacement
 * encoding, or when `fatal` is used with an encoding that cannot report
 * errors.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder)
 */
interface TextDecoder {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder/encoding) */
  readonly encoding: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder/fatal) */
  readonly fatal: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder/ignoreBOM) */
  readonly ignoreBOM: boolean;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoder/decode)
   */
  decode(input?: AllowSharedBufferSource, options?: TextDecodeOptions): string;
}
declare var TextDecoder: {
  prototype: TextDecoder;
  new(label?: string, options?: TextDecoderOptions): TextDecoder;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/Blob)
 */
interface BlobPropertyBag {
  type?: string;
  endings?: "transparent" | "native";
}

/**
 * The **`Blob`** interface represents a blob, which is a file-like object of
 * immutable, raw data; they can be read as text or binary data, or converted
 * into a ReadableStream so its methods can be used for processing the data.
 *
 * `type` is kept in ASCII lowercase when every character is in the printable
 * ASCII range, and `""` otherwise. `text()` decodes UTF-8 and omits one leading
 * byte order mark.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob)
 */
interface Blob {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/size) */
  readonly size: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/type) */
  readonly type: string;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/slice)
   */
  slice(start?: number, end?: number, contentType?: string): Blob;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/text) */
  text(): Promise<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/arrayBuffer) */
  arrayBuffer(): Promise<ArrayBuffer>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/bytes) */
  bytes(): Promise<Uint8Array<ArrayBuffer>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/stream) */
  stream(): ReadableStream<Uint8Array<ArrayBuffer>>;

  /**
   * UTF-8 text. The blob type's charset is ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Blob/textStream)
   */
  textStream(): ReadableStream<string>;
}
declare var Blob: {
  prototype: Blob;
  new(blobParts?: BlobPart[], options?: BlobPropertyBag): Blob;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/File/File)
 */
interface FilePropertyBag extends BlobPropertyBag {
  lastModified?: number;
}

/**
 * The **`File`** interface provides information about files and allows
 * JavaScript in a web page to access their content.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/File)
 */
interface File extends Blob {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/File/name) */
  readonly name: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/File/lastModified) */
  readonly lastModified: number;

  /**
   * The **`webkitRelativePath`** read-only property of the File interface contains a string which specifies the file's path relative to the directory selected by the user in an <input> element with its webkitdirectory attribute set.
   *
   * Always `""`. There is no directory picker.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/File/webkitRelativePath)
   */
  readonly webkitRelativePath: string;
}
declare var File: {
  prototype: File;
  new(fileBits: BlobPart[], fileName: string, options?: FilePropertyBag): File;
};

/**
 * The **`FileList`** interface represents an object of this type returned by the files property of the HTML <input> element; this lets you access the list of files selected with the <input type="file"> element. It's also used for a list of files dropped into web content when using the drag and drop API; see the DataTransfer object for details on this usage.
 *
 * There is no constructor. `item` returns null when the index is past the end.
 * An index cannot be assigned or deleted.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileList)
 */
interface FileList {
  /**
   * The **`length`** read-only property of the FileList interface returns the number of files in the FileList.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileList/length)
   */
  readonly length: number;

  /**
   * The **`item()`** method of the FileList interface returns a File object representing the file at the specified index in the file list.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileList/item)
   */
  item(index: number): File | null;

  [index: number]: File;
  [Symbol.iterator](): ArrayIterator<File>;
}
declare var FileList: {
  prototype: FileList;
  new(): FileList;
};

/**
 * The **`ProgressEvent`** interface represents events that measure the progress
 * of an underlying process, like an HTTP request (e.g., an XMLHttpRequest, or
 * the loading of the underlying resource of an <img>, <audio>, <video>, <style>
 * or <link>).
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ProgressEvent)
 */
interface ProgressEvent<T extends EventTarget = EventTarget> extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ProgressEvent/lengthComputable) */
  readonly lengthComputable: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ProgressEvent/loaded) */
  readonly loaded: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ProgressEvent/target) */
  readonly target: T | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ProgressEvent/total) */
  readonly total: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ProgressEvent/ProgressEvent) */
interface ProgressEventInit extends EventInit {
  lengthComputable?: boolean;
  loaded?: number;
  total?: number;
}
declare var ProgressEvent: {
  prototype: ProgressEvent;
  new(type: string, eventInitDict?: ProgressEventInit): ProgressEvent;
};

/**
 * The **`FileReader`** interface lets web applications asynchronously read the
 * contents of files (or raw data buffers) stored on the user's computer, using
 * File or Blob objects to specify the file or data to read.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader)
 */
interface FileReader extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/readyState) */
  readonly readyState: 0 | 2 | 1;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/result) */
  readonly result: string | ArrayBuffer | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/error) */
  readonly error: DOMException | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/loadstart_event) */
  onloadstart:
    | ((this: FileReader, ev: ProgressEvent<FileReader>) => any)
    | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/progress_event) */
  onprogress: ((this: FileReader, ev: ProgressEvent<FileReader>) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/load_event) */
  onload: ((this: FileReader, ev: ProgressEvent<FileReader>) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/abort_event) */
  onabort: ((this: FileReader, ev: ProgressEvent<FileReader>) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/error_event) */
  onerror: ((this: FileReader, ev: ProgressEvent<FileReader>) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/loadend_event) */
  onloadend: ((this: FileReader, ev: ProgressEvent<FileReader>) => any) | null;

  readonly EMPTY: 0;
  readonly LOADING: 1;
  readonly DONE: 2;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/readAsArrayBuffer) */
  readAsArrayBuffer(blob: Blob): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/readAsBinaryString) */
  readAsBinaryString(blob: Blob): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/readAsDataURL) */
  readAsDataURL(blob: Blob): void;

  /**
   * @param encoding - A label passed to {@link TextDecoder}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/readAsText)
   */
  readAsText(blob: Blob, encoding?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReader/abort) */
  abort(): void;
}
declare var FileReader: {
  prototype: FileReader;
  new(): FileReader;
  readonly EMPTY: 0;
  readonly LOADING: 1;
  readonly DONE: 2;
};

/**
 * Reads a blob synchronously. The constructor is on a dedicated worker. It is
 * absent on the main global.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReaderSync)
 */
interface FileReaderSync {
  /**
   * @throws {@link TypeError} When `blob` is not a {@link Blob}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReaderSync/readAsArrayBuffer)
   */
  readAsArrayBuffer(blob: Blob): ArrayBuffer;

  /**
   * @throws {@link TypeError} When `blob` is not a {@link Blob}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReaderSync/readAsBinaryString)
   */
  readAsBinaryString(blob: Blob): string;

  /**
   * An empty blob with no type is `data:application/octet-stream;base64,`.
   *
   * @throws {@link TypeError} When `blob` is not a {@link Blob}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReaderSync/readAsDataURL)
   */
  readAsDataURL(blob: Blob): string;

  /**
   * @param encoding - A label passed to {@link TextDecoder}.
   * @throws {@link TypeError} When `blob` is not a {@link Blob}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FileReaderSync/readAsText)
   */
  readAsText(blob: Blob, encoding?: string): string;
}
declare var FileReaderSync: {
  prototype: FileReaderSync;
  new(): FileReaderSync;
};

/**
 * A header list. Forbidden request and response headers are not enforced.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers)
 */
interface Headers {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/get) */
  get(name: string): string | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/has) */
  has(name: string): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/set) */
  set(name: string, value: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/append) */
  append(name: string, value: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/delete) */
  delete(name: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/getSetCookie) */
  getSetCookie(): string[];

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/forEach) */
  forEach(
    callback: (value: string, key: string, parent: Headers) => void,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/entries) */
  entries(): IterableIterator<[string, string]>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/keys) */
  keys(): IterableIterator<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Headers/values) */
  values(): IterableIterator<string>;

  [Symbol.iterator](): IterableIterator<[string, string]>;
}
declare var Headers: {
  prototype: Headers;
  new(init?: HeadersInit): Headers;
};

/**
 * Fields read by the {@link Request} constructor. `mode`, `credentials`,
 * `referrer`, `referrerPolicy`, `destination`, and `keepalive` are not read and
 * have no getters. `cache` defaults to `"no-store"`. `redirect: "manual"`
 * returns the redirect response.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/Request)
 */
interface RequestInit {
  method?: string;
  headers?: HeadersInit;
  body?: BodyInit | null;
  redirect?: RequestRedirect;
  cache?: RequestCache;
  integrity?: string;
  signal?: AbortSignal | null;
  duplex?: "half";
  priority?: RequestPriority;
  /**
   * Must be `null` when present.
   */
  window?: null;
}

/**
 * An HTTP request. Getters for `mode`, `credentials`, `referrer`,
 * `referrerPolicy`, `destination`, and `keepalive` are absent. `duplex` reads
 * back as `"half"`. `input` is a URL or another request. `init` overrides fields
 * of `input`.
 *
 * @throws {@link DOMException} `NotSupportedError` when `integrity` is a
 * non-empty string. Subresource Integrity is not supported.
 * @throws {@link TypeError} When `window` is present and not `null`, or when
 * `duplex` is not `"half"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request)
 */
interface Request {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/method) */
  readonly method: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/url) */
  readonly url: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/redirect) */
  readonly redirect: RequestRedirect;

  /**
   * Defaults to `"no-store"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/cache)
   */
  readonly cache: RequestCache;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/duplex) */
  readonly duplex: "half";

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/headers) */
  readonly headers: Headers;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/signal) */
  readonly signal: AbortSignal;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/bodyUsed) */
  readonly bodyUsed: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/body) */
  readonly body: ReadableStream<Uint8Array<ArrayBuffer>> | null;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/clone)
   */
  clone(): Request;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/text) */
  text(): Promise<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/arrayBuffer) */
  arrayBuffer(): Promise<ArrayBuffer>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/bytes) */
  bytes(): Promise<Uint8Array<ArrayBuffer>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/blob) */
  blob(): Promise<Blob>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/json) */
  json(): Promise<any>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Request/formData) */
  formData(): Promise<FormData>;

  /**
   * A stream of text decoded from the body.
   *
   * @throws {@link TypeError} When the body has already been used.
   */
  textStream(): ReadableStream<string>;
}
declare var Request: {
  prototype: Request;
  new(input: RequestInfo | URL, init?: RequestInit): Request;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/Response)
 */
interface ResponseInit {
  status?: number;
  statusText?: string;
  headers?: HeadersInit;
}

/**
 * An HTTP response. `type` for `fetch` and `new Response()` is `"default"`.
 * There is no CORS enforcement, so `Response.type` is not `"cors"` or
 * `"opaque"`.
 *
 * @throws {@link RangeError} When {@link Response.redirect} is called with a
 * `status` other than 301, 302, 303, 307, or 308.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response)
 */
interface Response {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/status) */
  readonly status: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/statusText) */
  readonly statusText: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/ok) */
  readonly ok: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/url) */
  readonly url: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/redirected) */
  readonly redirected: boolean;

  /**
   * `"default"` for a normal response, or `"error"` from {@link Response.error}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/type)
   */
  readonly type: ResponseType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/headers) */
  readonly headers: Headers;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/bodyUsed) */
  readonly bodyUsed: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/body) */
  readonly body: ReadableStream<Uint8Array<ArrayBuffer>> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/clone) */
  clone(): Response;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/text) */
  text(): Promise<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/arrayBuffer) */
  arrayBuffer(): Promise<ArrayBuffer>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/bytes) */
  bytes(): Promise<Uint8Array<ArrayBuffer>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/blob) */
  blob(): Promise<Blob>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/json) */
  json(): Promise<any>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Response/formData) */
  formData(): Promise<FormData>;

  /**
   * A stream of text decoded from the body.
   *
   * @throws {@link TypeError} When the body has already been used.
   */
  textStream(): ReadableStream<string>;
}
declare var Response: {
  prototype: Response;
  new(body?: BodyInit | null, init?: ResponseInit): Response;
  error(): Response;
  json(data: any, init?: ResponseInit): Response;
  redirect(url: string | URL, status?: number): Response;
};

/**
 * Present with the `fetch` feature. Schemes are `file:`, `blob:`, `data:`,
 * `http:`, and `https:`. CORS, forbidden headers, and forbidden methods are not
 * enforced. A `file:` URL must stay under the entry directory.
 *
 * @throws {@link DOMException} `NotSupportedError` when the URL scheme is not
 * one of those five, or when `init.integrity` is a non-empty string.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/fetch)
 */
declare function fetch(
  input: RequestInfo | URL,
  init?: RequestInit,
): Promise<Response>;

/**
 * The **`FormData`** interface provides a way to construct a set of key/value
 * pairs representing form fields and their values, which can be sent using the
 * fetch(), XMLHttpRequest.send() or navigator.sendBeacon() methods. It uses the
 * same format a form would use if the encoding type were set to
 * "multipart/form-data".
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData)
 */
interface FormData {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/append) */
  append(name: string, value: string | Blob, fileName?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/delete) */
  delete(name: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/get) */
  get(name: string): FormDataEntryValue | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/getAll) */
  getAll(name: string): FormDataEntryValue[];

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/has) */
  has(name: string): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/set) */
  set(name: string, value: string | Blob, fileName?: string): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FormData/forEach) */
  forEach(
    callback: (
      value: FormDataEntryValue,
      key: string,
      parent: FormData,
    ) => void,
  ): void;

  entries(): IterableIterator<[string, FormDataEntryValue]>;
  keys(): IterableIterator<string>;
  values(): IterableIterator<FormDataEntryValue>;
  [Symbol.iterator](): IterableIterator<[string, FormDataEntryValue]>;
}
declare var FormData: {
  prototype: FormData;
  new(): FormData;
};

interface CacheQueryOptions {
  ignoreMethod?: boolean;
  ignoreSearch?: boolean;
  ignoreVary?: boolean;
}

interface MultiCacheQueryOptions extends CacheQueryOptions {
  cacheName?: string;
}

/**
 * A named in-memory cache. One GET `http:` or `https:` URL is one entry, and a
 * later `put` replaces it. A `Vary` header other than `*` is stored and does
 * not select a variant. `ignoreVary` does not change matching. `match` resolves
 * `undefined` when nothing matches.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link caches}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache)
 */
interface Cache {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/add) */
  add(request: RequestInfo | URL): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/addAll) */
  addAll(requests: RequestInfo[]): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/delete) */
  delete(
    request: RequestInfo | URL,
    options?: CacheQueryOptions,
  ): Promise<boolean>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/keys) */
  keys(
    request?: RequestInfo | URL,
    options?: CacheQueryOptions,
  ): Promise<ReadonlyArray<Request>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/match) */
  match(
    request: RequestInfo | URL,
    options?: CacheQueryOptions,
  ): Promise<Response | undefined>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/matchAll) */
  matchAll(
    request?: RequestInfo | URL,
    options?: CacheQueryOptions,
  ): Promise<ReadonlyArray<Response>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Cache/put) */
  put(request: RequestInfo | URL, response: Response): Promise<void>;
}
declare var Cache: {
  prototype: Cache;
  new(): Cache;
};

/**
 * In-memory cache storage for this realm. Names keep insertion order. The
 * storage is cleared when the realm drops.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CacheStorage)
 */
interface CacheStorage {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CacheStorage/open) */
  open(cacheName: string): Promise<Cache>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CacheStorage/has) */
  has(cacheName: string): Promise<boolean>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CacheStorage/match) */
  match(
    request: RequestInfo | URL,
    options?: MultiCacheQueryOptions,
  ): Promise<Response | undefined>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CacheStorage/keys) */
  keys(): Promise<string[]>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CacheStorage/delete) */
  delete(cacheName: string): Promise<boolean>;
}
declare var CacheStorage: {
  prototype: CacheStorage;
  new(): CacheStorage;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/caches)
 */
declare var caches: CacheStorage;

/**
 * **`XMLHttpRequest`** (XHR) objects are used to interact with servers. You can
 * retrieve data from a URL without having to do a full page refresh. This
 * enables a Web page to update just part of a page without disrupting what the
 * user is doing.
 *
 * `send` loads `http:`, `https:`, and `data:`. An asynchronous completion
 * task sets `readyState` to `DONE` and dispatches `readystatechange`,
 * `loadstart`, `progress` when the body is not empty, `load`, `error`, or
 * `timeout`, and `loadend`. A listener assigned after `send()` returns still
 * runs. `send(body)` accepts `null`, a string, a `Blob`, a `BufferSource`,
 * `FormData`, or `URLSearchParams`. A synchronous `send` finishes inside the
 * call and does not dispatch `loadstart` or `progress`.
 * `response`, `responseType`, `responseURL`, `responseXML`, `upload`, and
 * `withCredentials` are absent.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest)
 */
interface XMLHttpRequest extends EventTarget {
  /**
   * The XMLHttpRequest method **`open()`** initializes a newly-created request,
   * or re-initializes an existing one.
   *
   * `open(method, url)` is asynchronous. An explicit `undefined` third
   * argument is synchronous. `CONNECT`, `TRACE`, and `TRACK` throw
   * `SecurityError`. A non-null username or password is stored when the URL
   * has a host. `data:` and `file:` ignore them. An empty password is not
   * stored.
   *
   * @throws {@link DOMException} `SyntaxError` when the method or URL is invalid.
   * @throws {@link DOMException} `SecurityError` when the method is `CONNECT`,
   * `TRACE`, or `TRACK`.
   * @throws {@link TypeError} When the method is not a ByteString.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/open)
   */
  open(method: string, url: string | URL): void;
  open(
    method: string,
    url: string | URL,
    async: boolean,
    username?: string | null,
    password?: string | null,
  ): void;

  /**
   * @throws {@link DOMException} `InvalidStateError` when `open` has not been
   * called or `send` has already been called.
   * @throws {@link DOMException} `SyntaxError` when the name or value is invalid.
   */
  setRequestHeader(name: string, value: string): void;

  /**
   * The XMLHttpRequest method **`send()`** sends the request to the server.
   *
   * `GET` and `HEAD` ignore `body`. There is no `Document`. A platform object
   * other than `Blob`, `File`, `BufferSource`, `FormData`, or
   * `URLSearchParams` throws `TypeError` and does not send. An asynchronous
   * request stays `OPENED` until the completion task. `open(..., false)` sets
   * `DONE` and dispatches `readystatechange`, `load`, and `loadend` before
   * `send` returns, and does not dispatch `loadstart` or `progress`. A
   * synchronous network error throws `NetworkError`. A synchronous timeout
   * throws `TimeoutError`. Neither dispatches an event.
   *
   * @throws {@link DOMException} `InvalidStateError` when the request is not open.
   * @throws {@link TypeError} When `body` is not an `XMLHttpRequestBodyInit`.
   * @throws {@link DOMException} `TimeoutError` when a synchronous request
   * misses its deadline.
   * @throws {@link DOMException} `NetworkError` when a synchronous request fails.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/send)
   */
  send(body?: XMLHttpRequestBodyInit | null): void;

  /**
   * The **`XMLHttpRequest.abort()`** method aborts the request if it has already
   * been sent. When a request is aborted, its readyState is changed to
   * XMLHttpRequest.UNSENT (0) and the request's status code is set to 0.
   *
   * After `send()` returns and before the completion task, this dispatches
   * `readystatechange`, `abort`, and `loadend`, then sets `readyState` to
   * `UNSENT`. It does not dispatch `loadstart`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/abort)
   */
  abort(): void;

  /** The response header, or `null` before the request is done. */
  getResponseHeader(name: string): string | null;

  /**
   * All response headers except `Set-Cookie`, or `""` before the request is done.
   */
  getAllResponseHeaders(): string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/status) */
  readonly status: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/statusText) */
  readonly statusText: string;

  /**
   * The read-only XMLHttpRequest property **`responseText`** returns the text
   * received from a server following a request being sent.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/responseText)
   */
  readonly responseText: string;

  /**
   * The **`readyState`** read-only property of the XMLHttpRequest interface
   * returns the state an XMLHttpRequest client is in. An XHR client exists in
   * one of the following states:
   *
   * This runtime reports `UNSENT`, `OPENED`, or `DONE`. It does not enter
   * `HEADERS_RECEIVED` or `LOADING`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/readyState)
   */
  readonly readyState: number;

  /**
   * The **`XMLHttpRequest.timeout`** property is an unsigned long representing
   * the number of milliseconds a request can take before automatically being
   * terminated. The default value is 0, which means there is no timeout.
   * Timeout shouldn't be used for synchronous XMLHttpRequests requests used in
   * a document environment or it will throw an InvalidAccessError exception.
   * When a timeout happens, a timeout event is fired.
   *
   * `0` does not time out. A non-zero value is measured from the start of
   * `send`. Assigning one after `send()` returns, once that many milliseconds
   * have already passed and the completion task has not run, dispatches
   * `timeout`. A fetch that finishes inside the timeout still loads. A
   * synchronous request does not throw `InvalidAccessError`. A missed
   * deadline throws `TimeoutError` from `send` and does not dispatch
   * `timeout`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/timeout)
   */
  timeout: number;

  /**
   * The XMLHttpRequest method **`overrideMimeType()`** specifies a MIME type other
   * than the one provided by the server to be used instead when interpreting the
   * data being transferred in a request.
   *
   * @throws {@link DOMException} `InvalidStateError` when the response is done.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/XMLHttpRequest/overrideMimeType)
   */
  overrideMimeType(mime: string): void;

  onloadstart: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  onprogress: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  onload: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  onerror: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  onloadend: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  onabort: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  ontimeout: ((this: XMLHttpRequest, ev: ProgressEvent) => any) | null;
  onreadystatechange: ((this: XMLHttpRequest, ev: Event) => any) | null;
  readonly UNSENT: 0;
  readonly OPENED: 1;
  readonly HEADERS_RECEIVED: 2;
  readonly LOADING: 3;
  readonly DONE: 4;
}
declare var XMLHttpRequest: {
  prototype: XMLHttpRequest;
  new(): XMLHttpRequest;
  readonly UNSENT: 0;
  readonly OPENED: 1;
  readonly HEADERS_RECEIVED: 2;
  readonly LOADING: 3;
  readonly DONE: 4;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/ReadableStream)
 */
interface UnderlyingSource<R = any> {
  start?: UnderlyingSourceStartCallback<R>;
  pull?: UnderlyingSourcePullCallback<R>;
  cancel?: UnderlyingSourceCancelCallback;
  type?: ReadableStreamType;
  autoAllocateChunkSize?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/ReadableStream)
 */
interface UnderlyingByteSource {
  start?: (controller: ReadableByteStreamController) => any;
  pull?: (controller: ReadableByteStreamController) => void | PromiseLike<void>;
  cancel?: UnderlyingSourceCancelCallback;
  type: "bytes";
  autoAllocateChunkSize?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/ReadableStream)
 */
interface QueuingStrategy<T = any> {
  highWaterMark?: number;
  size?: QueuingStrategySize<T>;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/getReader)
 */
interface ReadableStreamGetReaderOptions {
  mode?: "byob";
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBReader/read)
 */
interface ReadableStreamBYOBReaderReadOptions {
  min?: number;
}

/**
 * The **`ReadableStream`** interface of the Streams API represents a readable
 * stream of byte data. The Fetch API offers a concrete instance of a
 * ReadableStream through the body property of a Response object.
 *
 * A transfer locks this stream and replaces it with a new one. A transferred
 * byte stream arrives as a default stream.
 *
 * @throws {@link TypeError} When the argument of {@link ReadableStream.from}
 * is not iterable.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream)
 */
interface ReadableStream<R = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/locked) */
  readonly locked: boolean;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/cancel)
   */
  cancel(reason?: any): Promise<void>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/getReader)
   */
  getReader(options: { mode: "byob" }): ReadableStreamBYOBReader;
  getReader(options?: { mode?: undefined }): ReadableStreamDefaultReader<R>;
  getReader(
    options?: ReadableStreamGetReaderOptions,
  ): ReadableStreamDefaultReader<R> | ReadableStreamBYOBReader;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/pipeThrough)
   */
  pipeThrough<T>(
    transform: { readable: ReadableStream<T>; writable: WritableStream<R> },
    options?: StreamPipeOptions,
  ): ReadableStream<T>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/pipeTo)
   */
  pipeTo(
    destination: WritableStream<R>,
    options?: StreamPipeOptions,
  ): Promise<void>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/tee)
   */
  tee(): [ReadableStream<R>, ReadableStream<R>];

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/values)
   */
  values(options?: { preventCancel?: boolean }): AsyncIterableIterator<R>;

  [Symbol.asyncIterator](options?: {
    preventCancel?: boolean;
  }): AsyncIterableIterator<R>;
}
declare var ReadableStream: {
  prototype: ReadableStream;
  new(
    underlyingSource: UnderlyingByteSource,
    strategy?: { highWaterMark?: number },
  ): ReadableStream<Uint8Array<ArrayBuffer>>;
  new<R = any>(
    underlyingSource: UnderlyingDefaultSource<R>,
    strategy?: QueuingStrategy<R>,
  ): ReadableStream<R>;
  new<R = any>(
    underlyingSource?: UnderlyingSource<R>,
    strategy?: QueuingStrategy<R>,
  ): ReadableStream<R>;
  /**
   * The **`ReadableStream.from()`** static method returns a ReadableStream from a provided iterable or async iterable object.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/from_static)
   */
  from(asyncIterable: AsyncIterable<any> | Iterable<any>): ReadableStream;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStream/pipeTo)
 */
interface StreamPipeOptions {
  preventClose?: boolean;
  preventAbort?: boolean;
  preventCancel?: boolean;
  signal?: AbortSignal;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultReader)
 */
interface ReadableStreamDefaultReader<R = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultReader/closed) */
  readonly closed: Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultReader/read) */
  read(): Promise<ReadableStreamReadResult<R>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultReader/cancel) */
  cancel(reason?: any): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultReader/releaseLock) */
  releaseLock(): void;
}
declare var ReadableStreamDefaultReader: {
  prototype: ReadableStreamDefaultReader;
  new<R = any>(stream: ReadableStream<R>): ReadableStreamDefaultReader<R>;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultController)
 */
interface ReadableStreamDefaultController<R = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultController/desiredSize) */
  readonly desiredSize: number | null;

  /**
   * Enqueues `chunk`. On an owning stream the second argument is `{ transfer }`,
   * and that list moves an `ArrayBuffer`, a `MessagePort`, an `ImageBitmap`, an
   * `AudioData`, or a `VideoFrame`.
   *
   * @throws {@link DOMException} `DataCloneError` when a listed value cannot
   * be transferred.
   * @throws {@link TypeError} when a non-owning stream is given a transfer list.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultController/enqueue)
   */
  enqueue(chunk?: R): void;
  enqueue(chunk: R, options: StructuredSerializeOptions): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultController/close) */
  close(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamDefaultController/error) */
  error(e?: any): void;
}
declare var ReadableStreamDefaultController: {
  prototype: ReadableStreamDefaultController;
  new(): ReadableStreamDefaultController;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBReader)
 */
interface ReadableStreamBYOBReader {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBReader/closed) */
  readonly closed: Promise<void>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBReader/read)
   */
  read<T extends Exclude<BufferSource, ArrayBuffer>>(
    view: T,
    options?: ReadableStreamBYOBReaderReadOptions,
  ): Promise<ReadableStreamReadResult<T>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBReader/cancel) */
  cancel(reason?: any): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBReader/releaseLock) */
  releaseLock(): void;
}
declare var ReadableStreamBYOBReader: {
  prototype: ReadableStreamBYOBReader;
  new(
    stream: ReadableStream<Uint8Array<ArrayBuffer>>,
  ): ReadableStreamBYOBReader;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableByteStreamController)
 */
interface ReadableByteStreamController {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableByteStreamController/desiredSize) */
  readonly desiredSize: number | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableByteStreamController/byobRequest) */
  readonly byobRequest: ReadableStreamBYOBRequest | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableByteStreamController/enqueue) */
  enqueue(chunk: ArrayBufferView<ArrayBuffer>): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableByteStreamController/close) */
  close(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableByteStreamController/error) */
  error(e?: any): void;
}
declare var ReadableByteStreamController: {
  prototype: ReadableByteStreamController;
  new(): ReadableByteStreamController;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBRequest)
 */
interface ReadableStreamBYOBRequest {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBRequest/view) */
  readonly view: Uint8Array<ArrayBuffer> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBRequest/respond) */
  respond(bytesWritten: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ReadableStreamBYOBRequest/respondWithNewView) */
  respondWithNewView(view: ArrayBufferView<ArrayBuffer>): void;
}
declare var ReadableStreamBYOBRequest: {
  prototype: ReadableStreamBYOBRequest;
  new(): ReadableStreamBYOBRequest;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStream/WritableStream)
 */
interface UnderlyingSink<W = any> {
  start?: UnderlyingSinkStartCallback;
  type?: undefined;
  write?: (
    chunk: W,
    controller: WritableStreamDefaultController,
  ) => void | PromiseLike<void>;
  close?: () => void | PromiseLike<void>;
  abort?: (reason?: any) => void | PromiseLike<void>;
}

/**
 * A transfer locks this stream. The destination is a new {@link WritableStream}.
 * A locked stream, or a stream left out of the transfer list, throws
 * `DataCloneError`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStream)
 */
interface WritableStream<W = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStream/locked) */
  readonly locked: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStream/abort) */
  abort(reason?: any): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStream/close) */
  close(): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStream/getWriter) */
  getWriter(): WritableStreamDefaultWriter<W>;
}
declare var WritableStream: {
  prototype: WritableStream;
  new<W = any>(
    underlyingSink?: UnderlyingSink<W>,
    strategy?: QueuingStrategy<W>,
  ): WritableStream<W>;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter)
 */
interface WritableStreamDefaultWriter<W = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/closed) */
  readonly closed: Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/ready) */
  readonly ready: Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/desiredSize) */
  readonly desiredSize: number | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/write) */
  write(chunk?: W): Promise<void>;
  write(chunk: W): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/close) */
  close(): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/abort) */
  abort(reason?: any): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultWriter/releaseLock) */
  releaseLock(): void;
}
declare var WritableStreamDefaultWriter: {
  prototype: WritableStreamDefaultWriter;
  new<W = any>(stream: WritableStream<W>): WritableStreamDefaultWriter<W>;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultController)
 */
interface WritableStreamDefaultController {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultController/signal) */
  readonly signal: AbortSignal;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WritableStreamDefaultController/error) */
  error(e?: any): void;
}
declare var WritableStreamDefaultController: {
  prototype: WritableStreamDefaultController;
  new(): WritableStreamDefaultController;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStream/TransformStream)
 */
interface Transformer<I = any, O = any> {
  readableType?: undefined;
  start?: TransformerStartCallback<O>;
  transform?: (
    chunk: I,
    controller: TransformStreamDefaultController<O>,
  ) => void | PromiseLike<void>;
  writableType?: undefined;
  flush?: (
    controller: TransformStreamDefaultController<O>,
  ) => void | PromiseLike<void>;
}

/**
 * A transfer locks both sides. The destination is a new {@link TransformStream}.
 * A locked side, or a stream left out of the transfer list, throws
 * `DataCloneError`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStream)
 */
interface TransformStream<I = any, O = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStream/readable) */
  readonly readable: ReadableStream<O>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStream/writable) */
  readonly writable: WritableStream<I>;
}
declare var TransformStream: {
  prototype: TransformStream;
  new<I = any, O = any>(
    transformer?: Transformer<I, O>,
    writableStrategy?: QueuingStrategy<I>,
    readableStrategy?: QueuingStrategy<O>,
  ): TransformStream<I, O>;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStreamDefaultController)
 */
interface TransformStreamDefaultController<O = any> {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStreamDefaultController/desiredSize) */
  readonly desiredSize: number | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStreamDefaultController/enqueue) */
  enqueue(chunk?: O): void;
  enqueue(chunk: O): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStreamDefaultController/error) */
  error(reason?: any): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TransformStreamDefaultController/terminate) */
  terminate(): void;
}
declare var TransformStreamDefaultController: {
  prototype: TransformStreamDefaultController;
  new(): TransformStreamDefaultController;
};

/**
 * The **`CountQueuingStrategy`** interface of the Streams API provides a
 * built-in chunk counting queuing strategy that can be used when constructing
 * streams.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CountQueuingStrategy)
 */
interface CountQueuingStrategy {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CountQueuingStrategy/highWaterMark) */
  readonly highWaterMark: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CountQueuingStrategy/size) */
  readonly size: QueuingStrategySize;
}
declare var CountQueuingStrategy: {
  prototype: CountQueuingStrategy;
  new(init: QueuingStrategyInit): CountQueuingStrategy;
};

/**
 * The **`ByteLengthQueuingStrategy`** interface of the Streams API provides a
 * built-in byte length queuing strategy that can be used when constructing
 * streams.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ByteLengthQueuingStrategy)
 */
interface ByteLengthQueuingStrategy {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ByteLengthQueuingStrategy/highWaterMark) */
  readonly highWaterMark: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ByteLengthQueuingStrategy/size) */
  readonly size: QueuingStrategySize<ArrayBufferView>;
}
declare var ByteLengthQueuingStrategy: {
  prototype: ByteLengthQueuingStrategy;
  new(init: QueuingStrategyInit): ByteLengthQueuingStrategy;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoderStream)
 */
interface TextEncoderStream {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoderStream/encoding) */
  readonly encoding: "utf-8";

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoderStream/readable) */
  readonly readable: ReadableStream<Uint8Array<ArrayBuffer>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextEncoderStream/writable) */
  readonly writable: WritableStream<string>;
}
declare var TextEncoderStream: {
  prototype: TextEncoderStream;
  new(): TextEncoderStream;
};

/**
 * @throws {@link RangeError} When `label` is unknown or names the replacement
 * encoding.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoderStream)
 */
interface TextDecoderStream {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoderStream/encoding) */
  readonly encoding: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoderStream/fatal) */
  readonly fatal: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoderStream/ignoreBOM) */
  readonly ignoreBOM: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoderStream/readable) */
  readonly readable: ReadableStream<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextDecoderStream/writable) */
  readonly writable: WritableStream<BufferSource>;
}
declare var TextDecoderStream: {
  prototype: TextDecoderStream;
  new(label?: string, options?: TextDecoderOptions): TextDecoderStream;
};

/**
 * The **`CompressionStream`** interface of the Compression Streams API
 * compresses a stream of data. It implements the same shape as a
 * TransformStream, allowing it to be used in ReadableStream.pipeThrough() and
 * similar methods.
 *
 * @throws {@link TypeError} When `format` is not `gzip`, `deflate`, or `deflate-raw`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompressionStream)
 */
interface CompressionStream {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompressionStream/readable) */
  readonly readable: ReadableStream<Uint8Array<ArrayBuffer>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CompressionStream/writable) */
  readonly writable: WritableStream<BufferSource>;
}
declare var CompressionStream: {
  prototype: CompressionStream;
  new(format: CompressionFormat): CompressionStream;
};

/**
 * The **`DecompressionStream`** interface of the Compression Streams API
 * decompresses a stream of data. It implements the same shape as a
 * TransformStream, allowing it to be used in ReadableStream.pipeThrough() and
 * similar methods.
 *
 * @throws {@link TypeError} When `format` is not `gzip`, `deflate`, or `deflate-raw`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DecompressionStream)
 */
interface DecompressionStream {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DecompressionStream/readable) */
  readonly readable: ReadableStream<Uint8Array<ArrayBuffer>>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DecompressionStream/writable) */
  readonly writable: WritableStream<BufferSource>;
}
declare var DecompressionStream: {
  prototype: DecompressionStream;
  new(format: CompressionFormat): DecompressionStream;
};

/**
 * The **`CryptoKey`** interface of the Web Crypto API represents a cryptographic
 * key obtained from one of the SubtleCrypto methods generateKey(), deriveKey(),
 * importKey(), or unwrapKey(). Available only in secure contexts.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKey)
 */
interface CryptoKey {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKey/type) */
  readonly type: "public" | "private" | "secret";

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKey/extractable) */
  readonly extractable: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKey/algorithm) */
  readonly algorithm: KeyAlgorithm;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKey/usages) */
  readonly usages: KeyUsage[];
}
declare var CryptoKey: {
  prototype: CryptoKey;
  new(): CryptoKey;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKey/algorithm) */
interface KeyAlgorithm {
  name: string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/digest) */
interface Algorithm {
  name: string;
}

/**
 * Ciphertext and shared secret from {@link SubtleCrypto.encapsulateBits}.
 */
interface EncapsulatedBits {
  ciphertext: ArrayBuffer;
  sharedKey: ArrayBuffer;
}

/**
 * Ciphertext and shared key from {@link SubtleCrypto.encapsulateKey}.
 */
interface EncapsulatedKey {
  ciphertext: ArrayBuffer;
  sharedKey: CryptoKey;
}

/**
 * The **`SubtleCrypto`** interface of the Web Crypto API provides a number of
 * low-level cryptographic functions. Available only in secure contexts.
 *
 * An operation rejects `NotSupportedError` when the algorithm, hash, curve, or
 * key format is not implemented. HKDF, PBKDF2, Argon2, cSHAKE, TurboSHAKE, and
 * KangarooTwelve are not implemented.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto)
 */
interface SubtleCrypto {
  /**
   * @throws {@link DOMException} `NotSupportedError` when the digest is not
   * SHA-1, SHA-256, SHA-384, SHA-512, SHA3-256, SHA3-384, SHA3-512, SHAKE128,
   * or SHAKE256. SHAKE requires `outputLength`. cSHAKE, TurboSHAKE, and
   * KangarooTwelve throw `NotSupportedError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/digest)
   */
  digest(
    algorithm: AlgorithmIdentifier,
    data: BufferSource,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm cannot
   * generate a key, including HKDF, PBKDF2, and Argon2.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/generateKey)
   */
  generateKey(
    algorithm: AlgorithmIdentifier,
    extractable: boolean,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<CryptoKey | CryptoKeyPair>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the format or
   * algorithm is not implemented for that key.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/importKey)
   */
  importKey(
    format: KeyFormat,
    keyData: BufferSource | JsonWebKey,
    algorithm: AlgorithmIdentifier,
    extractable: boolean,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<CryptoKey>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the format is not
   * supported for that algorithm. That check happens before the extractable check.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/exportKey)
   */
  exportKey(format: "jwk", key: CryptoKey): Promise<JsonWebKey>;
  exportKey(
    format: Exclude<KeyFormat, "jwk">,
    key: CryptoKey,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the wrapping
   * algorithm is not AES-KW, AES-GCM, AES-CBC, AES-CTR, AES-OCB,
   * ChaCha20-Poly1305, or RSA-OAEP.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/wrapKey)
   */
  wrapKey(
    format: KeyFormat,
    key: CryptoKey,
    wrappingKey: CryptoKey,
    wrapAlgorithm: AlgorithmIdentifier,
  ): Promise<ArrayBuffer>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/unwrapKey)
   */
  unwrapKey(
    format: KeyFormat,
    wrappedKey: BufferSource,
    unwrappingKey: CryptoKey,
    unwrapAlgorithm: AlgorithmIdentifier,
    unwrappedKeyAlgorithm: AlgorithmIdentifier,
    extractable: boolean,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<CryptoKey>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * HMAC, KMAC128, KMAC256, RSASSA-PKCS1-v1_5, RSA-PSS, ECDSA, Ed25519, Ed448,
   * ML-DSA-44, ML-DSA-65, ML-DSA-87, or SLH-DSA-SHA2-128f.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/sign)
   */
  sign(
    algorithm: AlgorithmIdentifier,
    key: CryptoKey,
    data: BufferSource,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * one accepted by {@link SubtleCrypto.sign}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/verify)
   */
  verify(
    algorithm: AlgorithmIdentifier,
    key: CryptoKey,
    signature: BufferSource,
    data: BufferSource,
  ): Promise<boolean>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * RSA-OAEP, AES-GCM, AES-CBC, AES-CTR, AES-OCB, or ChaCha20-Poly1305.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/encrypt)
   */
  encrypt(
    algorithm: AlgorithmIdentifier,
    key: CryptoKey,
    data: BufferSource,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * one accepted by {@link SubtleCrypto.encrypt}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/decrypt)
   */
  decrypt(
    algorithm: AlgorithmIdentifier,
    key: CryptoKey,
    data: BufferSource,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * HKDF, PBKDF2, Argon2d, Argon2i, Argon2id, ECDH, X25519, or X448.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/deriveBits)
   */
  deriveBits(
    algorithm: AlgorithmIdentifier,
    baseKey: CryptoKey,
    length?: number | null,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the base algorithm
   * cannot derive or the derived algorithm is not HMAC, AES-GCM, AES-CBC,
   * AES-CTR, or AES-KW.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/SubtleCrypto/deriveKey)
   */
  deriveKey(
    algorithm: AlgorithmIdentifier,
    baseKey: CryptoKey,
    derivedKeyType: AlgorithmIdentifier,
    extractable: boolean,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<CryptoKey>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * ML-KEM-512, ML-KEM-768, ML-KEM-1024, MLKEM768-P256, MLKEM768-X25519, or
   * MLKEM1024-P384.
   */
  encapsulateKey(
    algorithm: AlgorithmIdentifier,
    encapsulationKey: CryptoKey,
    encapsulatedKeyAlgorithm: AlgorithmIdentifier,
    extractable: boolean,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<EncapsulatedKey>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * one accepted by {@link SubtleCrypto.encapsulateKey}.
   */
  encapsulateBits(
    algorithm: AlgorithmIdentifier,
    encapsulationKey: CryptoKey,
  ): Promise<EncapsulatedBits>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * one accepted by {@link SubtleCrypto.encapsulateKey}.
   */
  decapsulateKey(
    algorithm: AlgorithmIdentifier,
    decapsulationKey: CryptoKey,
    ciphertext: BufferSource,
    decapsulatedKeyAlgorithm: AlgorithmIdentifier,
    extractable: boolean,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<CryptoKey>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the algorithm is not
   * one accepted by {@link SubtleCrypto.encapsulateKey}.
   */
  decapsulateBits(
    algorithm: AlgorithmIdentifier,
    decapsulationKey: CryptoKey,
    ciphertext: BufferSource,
  ): Promise<ArrayBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the key is secret or
   * its algorithm has no public key.
   */
  getPublicKey(
    key: CryptoKey,
    keyUsages: Iterable<KeyUsage>,
  ): Promise<CryptoKey>;
}
declare var SubtleCrypto: {
  prototype: SubtleCrypto;
  new(): SubtleCrypto;

  /**
   * Returns whether `operation` can run for `algorithm`. An unknown algorithm or
   * operation returns false.
   *
   * @throws {@link TypeError} When fewer than two arguments are passed.
   */
  supports(
    operation: string,
    algorithm: AlgorithmIdentifier,
    lengthOrAdditionalAlgorithm?: number | AlgorithmIdentifier | null,
  ): boolean;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CryptoKeyPair) */
interface CryptoKeyPair {
  publicKey: CryptoKey;
  privateKey: CryptoKey;
}

/**
 * The realm's crypto object.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Crypto)
 */
interface Crypto {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Crypto/subtle) */
  readonly subtle: SubtleCrypto;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Crypto/getRandomValues)
   */
  getRandomValues<T extends Exclude<BufferSource, ArrayBuffer>>(array: T): T;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Crypto/randomUUID)
   */
  randomUUID(): `${string}-${string}-${string}-${string}-${string}`;
}
declare var Crypto: {
  prototype: Crypto;
  new(): Crypto;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/crypto)
 */
declare var crypto: Crypto;

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/DOMMatrix)
 */
interface DOMMatrix2DInit {
  a?: number;
  b?: number;
  c?: number;
  d?: number;
  e?: number;
  f?: number;
  m11?: number;
  m12?: number;
  m21?: number;
  m22?: number;
  m41?: number;
  m42?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/DOMMatrix)
 */
interface DOMMatrixInit extends DOMMatrix2DInit {
  m13?: number;
  m14?: number;
  m23?: number;
  m24?: number;
  m31?: number;
  m32?: number;
  m33?: number;
  m34?: number;
  m43?: number;
  m44?: number;
  is2D?: boolean;
}

/**
 * A read-only matrix. On the main global, `String(matrix)` uses the CSS matrix
 * form. In a dedicated worker there is no stringifier, no CSS-string
 * constructor, and no `setMatrixValue` on {@link DOMMatrix}. `WebKitCSSMatrix`
 * is absent.
 *
 * @throws {@link TypeError} In a worker, when the argument is a string.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly)
 */
interface DOMMatrixReadOnly {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/a) */
  readonly a: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/b) */
  readonly b: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/c) */
  readonly c: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/d) */
  readonly d: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/e) */
  readonly e: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/f) */
  readonly f: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m11) */
  readonly m11: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m12) */
  readonly m12: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m13) */
  readonly m13: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m14) */
  readonly m14: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m21) */
  readonly m21: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m22) */
  readonly m22: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m23) */
  readonly m23: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m24) */
  readonly m24: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m31) */
  readonly m31: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m32) */
  readonly m32: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m33) */
  readonly m33: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m34) */
  readonly m34: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m41) */
  readonly m41: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m42) */
  readonly m42: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m43) */
  readonly m43: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/m44) */
  readonly m44: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/isIdentity) */
  readonly isIdentity: boolean;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/is2D) */
  readonly is2D: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/translate) */
  translate(tx?: number, ty?: number, tz?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/scale) */
  scale(
    scaleX?: number,
    scaleY?: number,
    scaleZ?: number,
    originX?: number,
    originY?: number,
    originZ?: number,
  ): DOMMatrix;
  scaleNonUniform(scaleX?: number, scaleY?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/scale3d) */
  scale3d(
    scale?: number,
    originX?: number,
    originY?: number,
    originZ?: number,
  ): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/rotate) */
  rotate(rotX?: number, rotY?: number, rotZ?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/rotateFromVector) */
  rotateFromVector(x?: number, y?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/rotateAxisAngle) */
  rotateAxisAngle(
    x?: number,
    y?: number,
    z?: number,
    angle?: number,
  ): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/skewX) */
  skewX(sx?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/skewY) */
  skewY(sy?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/multiply) */
  multiply(other?: DOMMatrixInit): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/flipX) */
  flipX(): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/flipY) */
  flipY(): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/inverse) */
  inverse(): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/transformPoint) */
  transformPoint(point?: DOMPointInit): DOMPoint;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/toFloat32Array) */
  toFloat32Array(): Float32Array<ArrayBuffer>;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/toFloat64Array) */
  toFloat64Array(): Float64Array<ArrayBuffer>;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/toJSON) */
  toJSON(): any;
  /**
   * Absent in a dedicated worker.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrixReadOnly/toString)
   */
  toString(): string;
}
declare var DOMMatrixReadOnly: {
  prototype: DOMMatrixReadOnly;
  new(init?: string | number[]): DOMMatrixReadOnly;
  fromFloat32Array(array32: Float32Array<ArrayBuffer>): DOMMatrixReadOnly;
  fromFloat64Array(array64: Float64Array<ArrayBuffer>): DOMMatrixReadOnly;
  fromMatrix(other?: DOMMatrixInit): DOMMatrixReadOnly;
};

/**
 * A mutable matrix. `setMatrixValue` is absent in a dedicated worker.
 *
 * @throws {@link TypeError} In a worker, when `init` is a string.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix)
 */
interface DOMMatrix extends DOMMatrixReadOnly {
  a: number;
  b: number;
  c: number;
  d: number;
  e: number;
  f: number;
  m11: number;
  m12: number;
  m13: number;
  m14: number;
  m21: number;
  m22: number;
  m23: number;
  m24: number;
  m31: number;
  m32: number;
  m33: number;
  m34: number;
  m41: number;
  m42: number;
  m43: number;
  m44: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/multiplySelf) */
  multiplySelf(other?: DOMMatrixInit): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/preMultiplySelf) */
  preMultiplySelf(other?: DOMMatrixInit): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/translateSelf) */
  translateSelf(tx?: number, ty?: number, tz?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/scaleSelf) */
  scaleSelf(
    scaleX?: number,
    scaleY?: number,
    scaleZ?: number,
    originX?: number,
    originY?: number,
    originZ?: number,
  ): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/scale3dSelf) */
  scale3dSelf(
    scale?: number,
    originX?: number,
    originY?: number,
    originZ?: number,
  ): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/rotateSelf) */
  rotateSelf(rotX?: number, rotY?: number, rotZ?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/rotateFromVectorSelf) */
  rotateFromVectorSelf(x?: number, y?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/rotateAxisAngleSelf) */
  rotateAxisAngleSelf(
    x?: number,
    y?: number,
    z?: number,
    angle?: number,
  ): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/skewXSelf) */
  skewXSelf(sx?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/skewYSelf) */
  skewYSelf(sy?: number): DOMMatrix;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/invertSelf) */
  invertSelf(): DOMMatrix;

  /**
   * Absent in a dedicated worker.
   *
   * @throws {@link TypeError} In a worker this method is not installed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMMatrix/setMatrixValue)
   */
  setMatrixValue(transformList: string): DOMMatrix;
}
declare var DOMMatrix: {
  prototype: DOMMatrix;
  new(init?: string | number[]): DOMMatrix;
  fromFloat32Array(array32: Float32Array<ArrayBuffer>): DOMMatrix;
  fromFloat64Array(array64: Float64Array<ArrayBuffer>): DOMMatrix;
  fromMatrix(other?: DOMMatrixInit): DOMMatrix;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPoint/DOMPoint) */
interface DOMPointInit {
  x?: number;
  y?: number;
  z?: number;
  w?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly)
 */
interface DOMPointReadOnly {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly/x) */
  readonly x: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly/y) */
  readonly y: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly/z) */
  readonly z: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly/w) */
  readonly w: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly/matrixTransform) */
  matrixTransform(matrix?: DOMMatrixInit): DOMPoint;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPointReadOnly/toJSON) */
  toJSON(): any;
}
declare var DOMPointReadOnly: {
  prototype: DOMPointReadOnly;
  new(x?: number, y?: number, z?: number, w?: number): DOMPointReadOnly;
  fromPoint(other?: DOMPointInit): DOMPointReadOnly;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMPoint)
 */
interface DOMPoint extends DOMPointReadOnly {
  x: number;
  y: number;
  z: number;
  w: number;
}
declare var DOMPoint: {
  prototype: DOMPoint;
  new(x?: number, y?: number, z?: number, w?: number): DOMPoint;
  fromPoint(other?: DOMPointInit): DOMPoint;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRect/DOMRect) */
interface DOMRectInit {
  x?: number;
  y?: number;
  width?: number;
  height?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly)
 */
interface DOMRectReadOnly {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/x) */
  readonly x: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/y) */
  readonly y: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/width) */
  readonly width: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/height) */
  readonly height: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/top) */
  readonly top: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/right) */
  readonly right: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/bottom) */
  readonly bottom: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/left) */
  readonly left: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectReadOnly/toJSON) */
  toJSON(): any;
}
declare var DOMRectReadOnly: {
  prototype: DOMRectReadOnly;
  new(x?: number, y?: number, width?: number, height?: number): DOMRectReadOnly;
  fromRect(other?: DOMRectInit): DOMRectReadOnly;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRect)
 */
interface DOMRect extends DOMRectReadOnly {
  x: number;
  y: number;
  width: number;
  height: number;
}
declare var DOMRect: {
  prototype: DOMRect;
  new(x?: number, y?: number, width?: number, height?: number): DOMRect;
  fromRect(other?: DOMRectInit): DOMRect;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad)
 */
interface DOMQuad {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/p1) */
  readonly p1: DOMPoint;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/p2) */
  readonly p2: DOMPoint;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/p3) */
  readonly p3: DOMPoint;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/p4) */
  readonly p4: DOMPoint;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/getBounds) */
  getBounds(): DOMRect;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/toJSON) */
  toJSON(): any;
}
declare var DOMQuad: {
  prototype: DOMQuad;
  new(
    p1?: DOMPointInit,
    p2?: DOMPointInit,
    p3?: DOMPointInit,
    p4?: DOMPointInit,
  ): DOMQuad;
  fromQuad(other?: DOMQuadInit): DOMQuad;
  fromRect(other?: DOMRectInit): DOMQuad;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMQuad/DOMQuad) */
interface DOMQuadInit {
  p1?: DOMPointInit;
  p2?: DOMPointInit;
  p3?: DOMPointInit;
  p4?: DOMPointInit;
}

/**
 * The **`DOMRectList`** interface represents a collection of DOMRect objects,
 * typically used to hold the rectangles associated with a particular element,
 * like bounding boxes returned by methods such as getClientRects(). It provides
 * access to each rectangle in the list via its index, along with a length
 * property that indicates the total number of rectangles in the list.
 *
 * This list is always empty.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectList)
 */
interface DOMRectList {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectList/length) */
  readonly length: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DOMRectList/item) */
  item(index: number): DOMRect | null;

  [index: number]: DOMRect;
  [Symbol.iterator](): ArrayIterator<DOMRect>;
}
declare var DOMRectList: {
  prototype: DOMRectList;
  new(): DOMRectList;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/FontFace)
 */
interface FontFaceDescriptors {
  style?: string;
  weight?: string;
  stretch?: string;
  width?: string;
  unicodeRange?: string;
  featureSettings?: string;
  display?: FontDisplay;
  ascentOverride?: string;
  descentOverride?: string;
  lineGapOverride?: string;
  sizeAdjust?: string;
  variationSettings?: string;
}

/**
 * The **`FontFace`** interface of the CSS Font Loading API represents a single
 * usable font face.
 *
 * A string source is a CSS `src` list or one URL. `format()` accepts `woff2`,
 * `woff`, `truetype`, and `opentype`. `local()` matches an installed font by
 * PostScript, full, family, or typographic family name. CSS `@font-face` is not
 * implemented.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace)
 */
interface FontFace {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/family) */
  family: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/style) */
  style: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/weight) */
  weight: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/stretch) */
  stretch: string;
  /**
   * Alias of {@link FontFace.stretch}.
   */
  width: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/unicodeRange) */
  unicodeRange: string;
  /**
   * The **`variant`** property of the FontFace interface programmatically retrieves or sets font variant values.
   *
   * The value defaults to `"normal"`. Assignment parses the CSS `font-variant`
   * keywords and stores that serialization. An unparsable value, including a
   * function, throws `SyntaxError` and leaves the previous value. The stored
   * value does not change matching or shaping.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/variant)
   */
  variant: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/featureSettings) */
  featureSettings: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/display) */
  display: FontDisplay;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/ascentOverride) */
  ascentOverride: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/descentOverride) */
  descentOverride: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/lineGapOverride) */
  lineGapOverride: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/sizeAdjust) */
  readonly sizeAdjust: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/variationSettings) */
  variationSettings: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/status) */
  readonly status: FontFaceLoadStatus;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/loaded) */
  readonly loaded: Promise<FontFace>;

  /**
   * Starts loading this face. An unparsable `src` list rejects `SyntaxError`. A
   * source that cannot be fetched rejects `NetworkError`. Bytes that are not a
   * font reject `SyntaxError` when nothing remains to try.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFace/load)
   */
  load(): Promise<FontFace>;
}
declare var FontFace: {
  prototype: FontFace;
  new(
    family: string,
    source: string | BufferSource,
    descriptors?: FontFaceDescriptors,
  ): FontFace;
};

/**
 * The **`FontFaceSet`** interface of the CSS Font Loading API manages the
 * loading of font-faces and querying of their download status.
 *
 * On the main global this object is `Yuzuko.fonts`. In a worker it is
 * `self.fonts` and `globalThis.fonts`. A loaded family in the set can be named
 * from the Canvas 2D `font` property.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet)
 */
interface FontFaceSet extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/add) */
  add(font: FontFace): this;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/delete) */
  delete(font: FontFace): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/has) */
  has(font: FontFace): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/clear) */
  clear(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/forEach) */
  forEach(
    callbackfn: (value: FontFace, key: FontFace, parent: FontFaceSet) => void,
    thisArg?: any,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/entries) */
  entries(): SetIterator<[FontFace, FontFace]>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/keys) */
  keys(): SetIterator<FontFace>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/values) */
  values(): SetIterator<FontFace>;

  [Symbol.iterator](): SetIterator<FontFace>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/size) */
  readonly size: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/status) */
  readonly status: FontFaceSetLoadStatus;

  /**
   * `true` when `font` can draw `text` without waiting on a face in this set.
   * `text` defaults to `" "`. An unknown family, or a `unicode-range` that misses
   * `text`, returns `true`. An unparsable shorthand throws `SyntaxError`.
   *
   * @throws {@link DOMException} `SyntaxError` when `font` does not parse.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/check)
   */
  check(font: string, text?: string): boolean;

  /**
   * Loads the faces in this set that `font` would use for `text`. Resolves to
   * those faces in family order. `text` defaults to `" "`. An unparsable shorthand
   * rejects `SyntaxError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/load)
   */
  load(font: string, text?: string): Promise<FontFace[]>;

  /**
   * Fulfills with this set when {@link FontFaceSet.status} is `"loaded"`. The same
   * promise is returned until a load starts.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/ready)
   */
  readonly ready: Promise<FontFaceSet>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/loading_event) */
  onloading: ((this: FontFaceSet, ev: FontFaceSetLoadEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/loadingdone_event) */
  onloadingdone: ((this: FontFaceSet, ev: FontFaceSetLoadEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSet/loadingerror_event) */
  onloadingerror: ((this: FontFaceSet, ev: FontFaceSetLoadEvent) => any) | null;
}
declare var FontFaceSet: {
  prototype: FontFaceSet;
  new(): FontFaceSet;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSetLoadEvent)
 */
interface FontFaceSetLoadEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSetLoadEvent/fontfaces) */
  readonly fontfaces: readonly FontFace[];
}
declare var FontFaceSetLoadEvent: {
  prototype: FontFaceSetLoadEvent;
  new(
    type: string,
    eventInitDict?: FontFaceSetLoadEventInit,
  ): FontFaceSetLoadEvent;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontFaceSetLoadEvent/FontFaceSetLoadEvent) */
interface FontFaceSetLoadEventInit extends EventInit {
  fontfaces?: FontFace[];
}

/**
 * Names prefer `en-US`, then `en`, then the first localization. There is no
 * permission prompt. Present on the main global and in a dedicated worker.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontData)
 */
interface FontData {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontData/postscriptName) */
  readonly postscriptName: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontData/fullName) */
  readonly fullName: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontData/family) */
  readonly family: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontData/style) */
  readonly style: string;

  /**
   * The font file. Resolves to a {@link Blob} with an empty type. Rejects
   * `NotReadableError` when the file cannot be read.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/FontData/blob)
   */
  blob(): Promise<Blob>;
}
declare var FontData: {
  prototype: FontData;
  new(): FontData;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/queryLocalFonts) */
interface QueryOptions {
  /**
   * Exact PostScript names to keep. An empty array matches nothing.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/queryLocalFonts)
   */
  postscriptNames?: string[];
}

/**
 * Present with the `canvas` feature, on the main global and in a dedicated
 * worker. An omitted `postscriptNames` returns every face with a valid
 * PostScript name. There is no permission prompt.
 *
 * @throws {@link TypeError} When `options` is not an object, or when
 * `postscriptNames` is present and is not an array.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/queryLocalFonts)
 */
declare function queryLocalFonts(options?: QueryOptions): Promise<FontData[]>;

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/convertToBlob)
 */
interface ImageEncodeOptions {
  /**
   * `image/png`, `image/jpeg`, or `image/webp`. WebP is lossless, so `quality`
   * does not change those bytes.
   */
  type?: string;
  /**
   * From 0 to 1. Used by JPEG.
   */
  quality?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/getContext)
 */
interface CanvasRenderingContext2DSettings {
  /**
   * `"srgb"` or `"display-p3"`. `"srgb-linear"` and `"display-p3-linear"` throw
   * `TypeError`.
   *
   * @defaultValue `"srgb"`
   * @throws {@link TypeError} When `colorSpace` is not `"srgb"` or `"display-p3"`.
   */
  colorSpace?: PredefinedColorSpace;
  /**
   * `"unorm8"` or `"float16"`. @defaultValue `"unorm8"`
   */
  colorType?: "unorm8" | "float16";
  /**
   * `"standard"` limits bitmap headroom to 0. `"extended"` does not. The mode is
   * stored and returned. Presentation stays the unorm8 swapchain. An omitted
   * dictionary or an omitted `mode` is `"standard"`.
   *
   * @defaultValue `{ mode: "standard" }`
   * @throws {@link TypeError} When `toneMapping` is not an object, or when `mode` is not `"standard"` or `"extended"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2DSettings/toneMapping)
   */
  toneMapping?: { mode?: CanvasToneMappingMode };
  alpha?: boolean;
  desynchronized?: boolean;
  willReadFrequently?: boolean;
}

/**
 * When using the <canvas> element or the Canvas API, rendering, animation, and
 * user interaction usually happen on the main execution thread of a web
 * application. The computation relating to canvas animations and rendering can
 * have a significant impact on application performance.
 *
 * A canvas that is not on screen. `new OffscreenCanvas(w, h)` has no window.
 * `width` and `height` are `[EnforceRange] unsigned long long`: truncated toward
 * zero. Assigning either reallocates the buffer. A window bitmap is
 * {@link Yuzuko.WindowSurface}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas)
 */
interface OffscreenCanvas extends EventTarget {
  /**
   * `[EnforceRange] unsigned long long`. Truncated toward zero.
   *
   * @throws {@link TypeError} When the value is non-finite or outside 0 through `2^53 - 1`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/width)
   */
  width: number;

  /**
   * `[EnforceRange] unsigned long long`. Truncated toward zero.
   *
   * @throws {@link TypeError} When the value is non-finite or outside 0 through `2^53 - 1`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/height)
   */
  height: number;

  /**
   * The context is not lost, so this event is not dispatched.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/contextlost_event)
   */
  oncontextlost: ((this: OffscreenCanvas, ev: Event) => any) | null;

  /**
   * The context is not restored, so this event is not dispatched.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/contextrestored_event)
   */
  oncontextrestored: ((this: OffscreenCanvas, ev: Event) => any) | null;

  /**
   * `"webgl"` and `"webgl2"` return `null` when the runtime is built without
   * `webgl`. A different kind from the one already created returns `null`.
   *
   * @throws {@link TypeError} When `contextType` is not a supported kind.
   * @throws {@link DOMException} `InvalidStateError` when the canvas is detached.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/getContext)
   */
  getContext(
    contextType: "2d",
    options?: CanvasRenderingContext2DSettings,
  ): OffscreenCanvasRenderingContext2D | null;
  getContext(contextType: "webgpu", options?: any): GPUCanvasContext | null;
  getContext(
    contextType: "bitmaprenderer",
    options?: ImageBitmapRenderingContextSettings,
  ): ImageBitmapRenderingContext | null;
  getContext(
    contextType: "webgl",
    options?: WebGLContextAttributes,
  ): WebGLRenderingContext | null;
  getContext(
    contextType: "webgl2",
    options?: WebGLContextAttributes,
  ): WebGL2RenderingContext | null;
  getContext(contextType: string, options?: any): RenderingContext | null;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the canvas is detached
   * or a layer is open.
   * @throws {@link DOMException} `NotSupportedError` when no canvas hooks are installed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/transferToImageBitmap)
   */
  transferToImageBitmap(): ImageBitmap;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the canvas is detached.
   * An open layer rejects `InvalidStateError`.
   * @throws {@link DOMException} `NotSupportedError` when no canvas hooks are installed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvas/convertToBlob)
   */
  convertToBlob(options?: ImageEncodeOptions): Promise<Blob>;
}
declare var OffscreenCanvas: {
  prototype: OffscreenCanvas;
  new(width: number, height: number): OffscreenCanvas;
};

/**
 * The **`OffscreenCanvasRenderingContext2D`** interface is a
 * CanvasRenderingContext2D rendering context for drawing to the bitmap of an
 * OffscreenCanvas object.
 *
 * The GPU rasterizer is vello_gpu and the CPU rasterizer is vello_cpu.
 * `Yuzuko.canvasRenderer` is `"gpu"` or `"cpu"`. A shadow, a filter, or a
 * composite operator other than `source-over` is rasterized on the CPU. A window
 * surface's context exposes that surface as `canvas`.
 *
 * @throws {@link TypeError} Illegal constructor. Use `getContext("2d")`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OffscreenCanvasRenderingContext2D)
 */
interface OffscreenCanvasRenderingContext2D {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/canvas) */
  readonly canvas: OffscreenCanvas | Yuzuko.WindowSurface;

  /**
   * A context is not lost.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/isContextLost)
   */
  isContextLost(): boolean;

  /**
   * Returns `colorSpace`, `colorType`, and `toneMapping` from the context.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/getContextAttributes)
   */
  getContextAttributes(): {
    alpha: boolean;
    colorSpace: PredefinedColorSpace;
    colorType: "unorm8" | "float16";
    desynchronized: boolean;
    toneMapping: { mode: CanvasToneMappingMode };
    willReadFrequently: boolean;
  };

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/save) */
  save(): void;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the top of the stack is a layer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/restore)
   */
  restore(): void;

  /**
   * `null`, `undefined`, and `""` omit the filter. Any other unparsable value
   * throws `TypeError` and does not open a layer. Entering a layer resets alpha,
   * composite operation, shadow, filter, and the clip.
   *
   * @throws {@link TypeError} When `filter` does not parse.
   */
  beginLayer(options?: { filter?: string | null }): void;

  /**
   * Composites the current layer.
   *
   * @throws {@link DOMException} `InvalidStateError` when the top of the stack
   * is a save or the stack is empty.
   */
  endLayer(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/reset) */
  reset(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/resetTransform) */
  resetTransform(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/scale) */
  scale(x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/rotate) */
  rotate(angle: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/translate) */
  translate(x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/transform) */
  transform(
    a: number,
    b: number,
    c: number,
    d: number,
    e: number,
    f: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/setTransform) */
  setTransform(
    a: number,
    b: number,
    c: number,
    d: number,
    e: number,
    f: number,
  ): void;
  setTransform(transform?: DOMMatrix2DInit): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/getTransform) */
  getTransform(): DOMMatrix;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/globalAlpha) */
  globalAlpha: number;

  /**
   * A compositing or blend operator. A recognized value is stored and used,
   * including `"clear"`. Any other value is ignored. `clearRect` and
   * `putImageData` ignore it.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/globalCompositeOperation)
   */
  globalCompositeOperation: GlobalCompositeOperation;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fillStyle) */
  fillStyle: string | CanvasGradient | CanvasPattern;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/strokeStyle) */
  strokeStyle: string | CanvasGradient | CanvasPattern;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/createLinearGradient) */
  createLinearGradient(
    x0: number,
    y0: number,
    x1: number,
    y1: number,
  ): CanvasGradient;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/createRadialGradient) */
  createRadialGradient(
    x0: number,
    y0: number,
    r0: number,
    x1: number,
    y1: number,
    r1: number,
  ): CanvasGradient;

  /**
   * Paints one clockwise turn. Offset 0 is `startAngle` radians from the positive
   * x-axis. A non-finite argument throws `TypeError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/createConicGradient)
   */
  createConicGradient(startAngle: number, x: number, y: number): CanvasGradient;

  /**
   * Sources are {@link ImageBitmap}, {@link OffscreenCanvas}, and
   * {@link VideoFrame}. `null` and `""` repeat on both axes. `undefined` and the
   * string `"null"` throw `SyntaxError`. An {@link OffscreenCanvas} with an open
   * layer throws `InvalidStateError`.
   *
   * @throws {@link DOMException} `SyntaxError` when `repetition` is not a repeat mode.
   * @throws {@link DOMException} `InvalidStateError` when the source canvas has an open layer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/createPattern)
   */
  createPattern(
    image: CanvasImageSource,
    repetition: string | null,
  ): CanvasPattern | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lineWidth) */
  lineWidth: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lineCap) */
  lineCap: CanvasLineCap;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lineJoin) */
  lineJoin: CanvasLineJoin;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/miterLimit) */
  miterLimit: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/setLineDash) */
  setLineDash(segments: number[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/getLineDash) */
  getLineDash(): number[];

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lineDashOffset) */
  lineDashOffset: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fillRect) */
  fillRect(x: number, y: number, w: number, h: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/strokeRect) */
  strokeRect(x: number, y: number, w: number, h: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/clearRect) */
  clearRect(x: number, y: number, w: number, h: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/beginPath) */
  beginPath(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/closePath) */
  closePath(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/moveTo) */
  moveTo(x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lineTo) */
  lineTo(x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/quadraticCurveTo) */
  quadraticCurveTo(cpx: number, cpy: number, x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/bezierCurveTo) */
  bezierCurveTo(
    cp1x: number,
    cp1y: number,
    cp2x: number,
    cp2y: number,
    x: number,
    y: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/rect) */
  rect(x: number, y: number, w: number, h: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/arc) */
  arc(
    x: number,
    y: number,
    radius: number,
    startAngle: number,
    endAngle: number,
    counterclockwise?: boolean,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/ellipse) */
  ellipse(
    x: number,
    y: number,
    radiusX: number,
    radiusY: number,
    rotation: number,
    startAngle: number,
    endAngle: number,
    counterclockwise?: boolean,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/arcTo) */
  arcTo(x1: number, y1: number, x2: number, y2: number, radius: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/roundRect) */
  roundRect(
    x: number,
    y: number,
    w: number,
    h: number,
    radii?: number | DOMPointInit | (number | DOMPointInit)[],
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fill) */
  fill(fillRule?: CanvasFillRule): void;
  fill(path: Path2D, fillRule?: CanvasFillRule): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/stroke) */
  stroke(): void;
  stroke(path: Path2D): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/clip) */
  clip(fillRule?: CanvasFillRule): void;
  clip(path: Path2D, fillRule?: CanvasFillRule): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/isPointInPath) */
  isPointInPath(x: number, y: number, fillRule?: CanvasFillRule): boolean;
  isPointInPath(
    path: Path2D,
    x: number,
    y: number,
    fillRule?: CanvasFillRule,
  ): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/isPointInStroke) */
  isPointInStroke(x: number, y: number): boolean;
  isPointInStroke(path: Path2D, x: number, y: number): boolean;

  /**
   * Sources are {@link ImageBitmap}, {@link OffscreenCanvas}, and
   * {@link VideoFrame}. An {@link OffscreenCanvas} with an open layer throws
   * `InvalidStateError`. An SVG bitmap drawn with `source-over`, no filter, and
   * no shadow stays a picture, so a larger destination stays sharp.
   * `imageSmoothingEnabled` does not apply to that draw. A filter, a shadow, or
   * another composite operator rasterizes that one draw.
   *
   * @throws {@link DOMException} `InvalidStateError` when the source canvas has an open layer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/drawImage)
   */
  drawImage(image: CanvasImageSource, dx: number, dy: number): void;
  drawImage(
    image: CanvasImageSource,
    dx: number,
    dy: number,
    dw: number,
    dh: number,
  ): void;
  drawImage(
    image: CanvasImageSource,
    sx: number,
    sy: number,
    sw: number,
    sh: number,
    dx: number,
    dy: number,
    dw: number,
    dh: number,
  ): void;

  /**
   * `false` samples nearest. `true` uses `imageSmoothingQuality`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/imageSmoothingEnabled)
   */
  imageSmoothingEnabled: boolean;

  /**
   * `"low"` is bilinear, `"medium"` is bicubic, and `"high"` prefilters with
   * Lanczos-3. An unrecognized value is ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/imageSmoothingQuality)
   */
  imageSmoothingQuality: ImageSmoothingQuality;

  /**
   * `createImageData(sw, sh)` defaults to `"srgb"` and `"rgba-unorm8"`.
   * `createImageData(imageData)` copies that object's color space and pixel
   * format.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/createImageData)
   */
  createImageData(
    sw: number,
    sh: number,
    settings?: ImageDataSettings,
  ): ImageData;
  createImageData(imageData: ImageData): ImageData;

  /**
   * An omitted `colorSpace` returns the canvas color space. An omitted
   * `pixelFormat` is `"rgba-unorm8"`.
   * May stall on a GPU readback. An open layer throws `InvalidStateError`. A
   * rectangle that exceeds the bitmap limit throws `TypeError`.
   *
   * @throws {@link DOMException} `InvalidStateError` when a layer is open.
   * @throws {@link TypeError} When the rectangle exceeds the bitmap limit.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/getImageData)
   */
  getImageData(
    sx: number,
    sy: number,
    sw: number,
    sh: number,
    settings?: ImageDataSettings,
  ): ImageData;

  /**
   * A buffer of the other typed-array kind throws `InvalidStateError`. An open
   * layer throws `InvalidStateError`.
   *
   * @throws {@link DOMException} `InvalidStateError` when `imageData.data` does
   * not match `pixelFormat`, or when a layer is open.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/putImageData)
   */
  putImageData(imageData: ImageData, dx: number, dy: number): void;
  putImageData(
    imageData: ImageData,
    dx: number,
    dy: number,
    dirtyX: number,
    dirtyY: number,
    dirtyWidth: number,
    dirtyHeight: number,
  ): void;

  /**
   * The shorthand accepts style, `small-caps`, weight, a `px` or `pt` size, an
   * optional line height, and a family list. `cursive` and `fantasy` resolve to
   * the platform families. A list uses the first family that resolves. A size
   * that names only an unregistered family is stored and shaped as
   * `sans-serif`. A value that does not parse is ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/font)
   */
  font: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/textAlign) */
  textAlign: CanvasTextAlign;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/textBaseline) */
  textBaseline: CanvasTextBaseline;

  /**
   * A BCP 47 tag, `""`, or `"inherit"`. The default is `"inherit"`. There is no
   * document, so `"inherit"` and `""` shape with an unknown language. A tag it
   * cannot parse is stored and shaped as unknown. A parsed tag keeps its language,
   * script, and region.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lang)
   */
  lang: string;

  /**
   * `"ltr"`, `"rtl"`, or `"inherit"`. The default is `"inherit"`. An unrecognized
   * value is ignored. There is no document, so `"inherit"` is shaped left to
   * right.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/direction)
   */
  direction: CanvasDirection;

  /**
   * A CSS length. The default is `"0px"`. The extra advance is added after every
   * character, including a trailing gap.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/letterSpacing)
   */
  letterSpacing: string;

  /**
   * A CSS length. The default is `"0px"`. Parsing matches `letterSpacing`. The
   * extra advance is added after each U+0020. Assigning `font` does not reset this
   * value.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/wordSpacing)
   */
  wordSpacing: string;

  /**
   * `"auto"`, `"normal"`, or `"none"`. The default is `"auto"`. The comparison is
   * case-sensitive. `"none"` disables the kern feature. `"auto"` and `"normal"`
   * leave it on.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fontKerning)
   */
  fontKerning: CanvasFontKerning;

  /**
   * One of the nine CSS `font-stretch` keywords. The default is `"normal"`. The
   * comparison is case-sensitive. An unrecognized value is ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fontStretch)
   */
  fontStretch: CanvasFontStretch;

  /**
   * `"normal"`, `"small-caps"`, `"all-small-caps"`, `"petite-caps"`,
   * `"all-petite-caps"`, `"unicase"`, or `"titling-caps"`. The default is
   * `"normal"`. The comparison is case-sensitive. The keywords select `smcp`,
   * `c2sc`, `pcap`, `c2pc`, `unic`, and `titl`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fontVariantCaps)
   */
  fontVariantCaps: CanvasFontVariantCaps;

  /**
   * `"auto"`, `"optimizeSpeed"`, `"optimizeLegibility"`, or
   * `"geometricPrecision"`. The default is `"auto"`. The comparison is
   * case-sensitive. The value is stored and does not change the paint. Assigning
   * `font` does not reset it.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/textRendering)
   */
  textRendering: CanvasTextRendering;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/fillText) */
  fillText(text: string, x: number, y: number, maxWidth?: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/strokeText) */
  strokeText(text: string, x: number, y: number, maxWidth?: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/measureText) */
  measureText(text: string): TextMetrics;

  /**
   * A CSS filter list. A `url()` reference clears the ink. Lengths are canvas
   * pixels and are not scaled by the current transform.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/filter)
   */
  filter: string;

  /**
   * A non-negative finite value is stored. Any other value is ignored. σ above
   * 128 is downsampled so the kernel stays within 128. The shadow layer extends
   * 384 canvas pixels, and samples outside that margin are clipped.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/shadowBlur)
   */
  shadowBlur: number;

  /**
   * A CSS color is stored. An invalid color is ignored. The default is
   * `"rgba(0, 0, 0, 0)"`. A transparent color draws no shadow.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/shadowColor)
   */
  shadowColor: string;

  /**
   * A finite value is stored, including a negative offset. A non-finite value is
   * ignored. The offset is in canvas pixels and is not transformed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/shadowOffsetX)
   */
  shadowOffsetX: number;

  /**
   * A finite value is stored, including a negative offset. A non-finite value is
   * ignored. The offset is in canvas pixels and is not transformed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/shadowOffsetY)
   */
  shadowOffsetY: number;
}
declare var OffscreenCanvasRenderingContext2D: {
  prototype: OffscreenCanvasRenderingContext2D;
  new(): OffscreenCanvasRenderingContext2D;
};

/**
 * The **`TextMetrics`** interface represents the dimensions of a piece of text
 * in the canvas; a TextMetrics instance can be retrieved using the
 * CanvasRenderingContext2D.measureText() method.
 *
 * `actualBoundingBox*` is the glyph-outline ink. An empty outline reports zeros.
 * U+0009, U+000A, U+000C, and U+000D become U+0020. U+0000 is dropped before
 * shaping.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics)
 */
interface TextMetrics {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/width) */
  readonly width: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/actualBoundingBoxAscent) */
  readonly actualBoundingBoxAscent: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/actualBoundingBoxDescent) */
  readonly actualBoundingBoxDescent: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/fontBoundingBoxAscent) */
  readonly fontBoundingBoxAscent: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/fontBoundingBoxDescent) */
  readonly fontBoundingBoxDescent: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/actualBoundingBoxLeft) */
  readonly actualBoundingBoxLeft: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/actualBoundingBoxRight) */
  readonly actualBoundingBoxRight: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/emHeightAscent) */
  readonly emHeightAscent: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/emHeightDescent) */
  readonly emHeightDescent: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/hangingBaseline) */
  readonly hangingBaseline: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/alphabeticBaseline) */
  readonly alphabeticBaseline: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/TextMetrics/ideographicBaseline) */
  readonly ideographicBaseline: number;
}
declare var TextMetrics: {
  prototype: TextMetrics;
  new(): TextMetrics;
};

/**
 * The **`CanvasGradient`** interface represents an opaque object describing a
 * gradient. It is returned by the methods
 * CanvasRenderingContext2D.createLinearGradient(),
 * CanvasRenderingContext2D.createConicGradient() or
 * CanvasRenderingContext2D.createRadialGradient().
 *
 * A canvas gradient. Stops accept CSS colors, `color(srgb ...)`,
 * `color(display-p3 ...)`, `color(xyz ...)`, `color(xyz-d50 ...)`,
 * `color(xyz-d65 ...)`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`,
 * `color-mix()`, and relative colors. Colors other than `color(display-p3 ...)`
 * serialize as `color(srgb ...)`.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasGradient)
 */
interface CanvasGradient {
  /**
   * A non-finite `offset` throws `TypeError`. An `offset` outside 0 through 1
   * throws `IndexSizeError`. A color that does not parse throws `SyntaxError`.
   *
   * @throws {@link DOMException} `IndexSizeError` when `offset` is finite and
   * outside 0 through 1.
   * @throws {@link DOMException} `SyntaxError` when `color` does not parse.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasGradient/addColorStop)
   */
  addColorStop(offset: number, color: string): void;
}
declare var CanvasGradient: {
  prototype: CanvasGradient;
  new(): CanvasGradient;
};

/**
 * A canvas pattern. Repeat modes are `repeat`, `repeat-x`, `repeat-y`, and
 * `no-repeat`.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasPattern)
 */
interface CanvasPattern {
  /**
   * Throws `TypeError` when a component and its alias disagree. `null` and
   * `undefined` are the identity and do not throw. The pattern is painted with the
   * identity transform.
   *
   * @throws {@link TypeError} when `a` and `m11`, or another alias pair, disagree.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasPattern/setTransform)
   */
  setTransform(transform?: DOMMatrix2DInit): void;
}
declare var CanvasPattern: {
  prototype: CanvasPattern;
  new(): CanvasPattern;
};

/**
 * A path.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Path2D)
 */
interface Path2D {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Path2D/addPath) */
  addPath(path: Path2D, transform?: DOMMatrix2DInit): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/closePath) */
  closePath(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/moveTo) */
  moveTo(x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/lineTo) */
  lineTo(x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/quadraticCurveTo) */
  quadraticCurveTo(cpx: number, cpy: number, x: number, y: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/bezierCurveTo) */
  bezierCurveTo(
    cp1x: number,
    cp1y: number,
    cp2x: number,
    cp2y: number,
    x: number,
    y: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/rect) */
  rect(x: number, y: number, w: number, h: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/arc) */
  arc(
    x: number,
    y: number,
    radius: number,
    startAngle: number,
    endAngle: number,
    counterclockwise?: boolean,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/ellipse) */
  ellipse(
    x: number,
    y: number,
    radiusX: number,
    radiusY: number,
    rotation: number,
    startAngle: number,
    endAngle: number,
    counterclockwise?: boolean,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/arcTo) */
  arcTo(x1: number, y1: number, x2: number, y2: number, radius: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CanvasRenderingContext2D/roundRect) */
  roundRect(
    x: number,
    y: number,
    w: number,
    h: number,
    radii?: number | DOMPointInit | (number | DOMPointInit)[],
  ): void;
}
declare var Path2D: {
  prototype: Path2D;
  new(path?: Path2D | string): Path2D;
};

/**
 * Bitmap renderer context. The constructor is installed as
 * `ImageBitmapRenderingContext`. `getContext("bitmaprenderer")` returns this
 * object.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmapRenderingContext)
 */
declare class ImageBitmapRenderingContext {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmapRenderingContext/canvas) */
  readonly canvas: OffscreenCanvas | Yuzuko.WindowSurface;

  /**
   * `null` clears the bitmap.
   *
   * @throws {@link TypeError} When `bitmap` is not an {@link ImageBitmap} or `null`.
   * @throws {@link DOMException} `InvalidStateError` when the bitmap is detached.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmapRenderingContext/transferFromImageBitmap)
   */
  transferFromImageBitmap(bitmap: ImageBitmap | null): void;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmapRenderingContext/ImageBitmapRenderingContext)
 */
interface ImageBitmapRenderingContextSettings {
  alpha?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData/ImageData)
 */
interface ImageDataSettings {
  /**
   * `"srgb"` or `"display-p3"`. `"srgb-linear"` and `"display-p3-linear"` throw
   * `TypeError`.
   *
   * @throws {@link TypeError} When the value is not `"srgb"` or `"display-p3"`.
   */
  colorSpace?: PredefinedColorSpace;
  pixelFormat?: "rgba-unorm8" | "rgba-float16";
}

/**
 * The **`ImageData`** interface represents the underlying pixel data of an area
 * of a <canvas> element.
 *
 * `rgba-unorm8` is a `Uint8ClampedArray` and `rgba-float16` is a `Float16Array`.
 * `ImageData` is not transferable.
 *
 * @throws {@link DOMException} `InvalidStateError` when the typed array does
 * not match `pixelFormat`.
 * @throws {@link DOMException} `DataCloneError` when an `ImageData` is listed
 * for transfer, or when its data buffer is detached.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData)
 */
interface ImageData {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData/width) */
  readonly width: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData/height) */
  readonly height: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData/colorSpace) */
  readonly colorSpace: PredefinedColorSpace;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData/pixelFormat) */
  readonly pixelFormat: "rgba-unorm8" | "rgba-float16";

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageData/data) */
  readonly data: ImageDataArray;
}
declare var ImageData: {
  prototype: ImageData;
  new(sw: number, sh: number, settings?: ImageDataSettings): ImageData;
  new(
    data: ImageDataArray,
    sw: number,
    sh?: number,
    settings?: ImageDataSettings,
  ): ImageData;
};

/**
 * The **`ImageBitmap`** interface represents a bitmap image which can be drawn
 * to a <canvas> without undue latency. It can be created from a variety of
 * source objects using the Window.createImageBitmap() or
 * WorkerGlobalScope.createImageBitmap() factory method. ImageBitmap provides an
 * asynchronous and resource efficient pathway to prepare textures for rendering
 * in WebGL.
 *
 * Animated images contribute the first frame. The longer edge is at most 16384
 * pixels and the bitmap is at most 100 million pixels. Listing it in a transfer
 * list moves the pixels, or the SVG picture, and detaches it. A clone that does
 * not transfer copies them. `close()` drops the bitmap and sets `width` and
 * `height` to 0.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link createImageBitmap}.
 * @throws {@link DOMException} `DataCloneError` when a detached bitmap is cloned.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmap)
 */
interface ImageBitmap {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmap/width) */
  readonly width: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmap/height) */
  readonly height: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageBitmap/close) */
  close(): void;
}
declare var ImageBitmap: {
  prototype: ImageBitmap;
  new(): ImageBitmap;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/createImageBitmap)
 */
interface ImageBitmapOptions {
  imageOrientation?: "from-image" | "flipY" | "none";
  premultiplyAlpha?: "none" | "premultiply" | "default";
  colorSpaceConversion?: "none" | "default";
  resizeWidth?: number;
  resizeHeight?: number;
  resizeQuality?: "pixelated" | "low" | "medium" | "high";
}

/**
 * A `Blob` is identified by its signature: JPEG, PNG, WebP, JPEG XL, AVIF, GIF,
 * BMP, or SVG. An AVIF blob is the still primary item at profiles 0–2 and 8,
 * 10, or 12 bits. An animated file uses that item, or the first sequence sample
 * when the item is absent. An SVG blob is decoded when the runtime is built
 * with `canvas`. A
 * `<text>` element with `inline-size` wraps in horizontal writing mode. Other
 * SVG text, including a `<textPath>`, keeps the SVG 1.1 layout. A
 * reference other than an empty URL, a fragment, or a `data:` URL rejects
 * `InvalidStateError`. A decoder panic rejects `InvalidStateError`.
 *
 * @throws {@link DOMException} `InvalidStateError` when the input cannot be
 * decoded, a size limit is exceeded, or the source canvas has an open layer.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Window/createImageBitmap)
 */
declare function createImageBitmap(
  image: ImageBitmapSource,
  options?: ImageBitmapOptions,
): Promise<ImageBitmap>;
declare function createImageBitmap(
  image: ImageBitmapSource,
  sx: number,
  sy: number,
  sw: number,
  sh: number,
  options?: ImageBitmapOptions,
): Promise<ImageBitmap>;

/**
 * The **`GPU`** interface of the WebGPU API is the starting point for using
 * WebGPU. It can be used to return a GPUAdapter from which you can request
 * devices, configure features and limits, and more. Available only in secure
 * contexts.
 *
 * One process device is shared with Canvas 2D. `requestAdapter` resolves `null`
 * when `YUZUKO_SKIP_GPU=1`. Every WebGPU feature the adapter supports is
 * enabled, except `immediates`. 16-bit normalized formats are advertised as
 * `texture-formats-tier1` when `rg11b10ufloat-renderable` is also enabled.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link Navigator.gpu}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPU)
 */
interface GPU {
  /**
   * Resolves `null` when no adapter exists.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPU/requestAdapter)
   */
  requestAdapter(
    options?: GPURequestAdapterOptions,
  ): Promise<GPUAdapter | null>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPU/getPreferredCanvasFormat)
   */
  getPreferredCanvasFormat(): GPUTextureFormat;

  /**
   * `readonly_and_readwrite_storage_textures`, `packed_4x8_integer_dot_product`,
   * and `pointer_composite_access`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPU/wgslLanguageFeatures)
   */
  readonly wgslLanguageFeatures: WGSLLanguageFeatures;
}
declare var GPU: {
  prototype: GPU;
  new(): GPU;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPU/requestAdapter) */
interface GPURequestAdapterOptions {
  featureLevel?: string;
  forceFallbackAdapter?: boolean;
  powerPreference?: GPUPowerPreference;
  xrCompatible?: boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo) */
interface GPUAdapterInfo {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/architecture) */
  readonly architecture: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/description) */
  readonly description: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/device) */
  readonly device: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/isFallbackAdapter) */
  readonly isFallbackAdapter: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/subgroupMaxSize) */
  readonly subgroupMaxSize: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/subgroupMinSize) */
  readonly subgroupMinSize: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapterInfo/vendor) */
  readonly vendor: string;
}
declare var GPUAdapterInfo: {
  prototype: GPUAdapterInfo;
  new(): GPUAdapterInfo;
};

/**
 * The shared adapter.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapter)
 */
interface GPUAdapter {
  /**
   * Includes `core-features-and-limits` when the shared device meets the
   * WebGPU core defaults.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapter/features)
   */
  readonly features: GPUSupportedFeatures;

  /**
   * The WebGPU core defaults when the shared device meets them, or that
   * device's own limits when it does not. `maxBindGroupsPlusVertexBuffers`
   * is the wgpu limit. Vertex and fragment storage limits equal the
   * per-shader-stage limits.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapter/limits)
   */
  readonly limits: GPUSupportedLimits;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapter/isFallbackAdapter) */
  readonly isFallbackAdapter: boolean;

  /**
   * `vendor` and `device` are lowercase hexadecimal ids, or `""` when the id
   * is 0. `architecture` is `""`. `description` is the adapter name.
   * `isFallbackAdapter` is false.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapter/info)
   */
  readonly info: GPUAdapterInfo;

  /**
   * The **`requestDevice()`** method of the GPUAdapter interface returns a Promise
   * that fulfills with a GPUDevice object, which is the primary interface for
   * communicating with the GPU.
   *
   * Returns a JavaScript device on the shared wgpu device. A feature or limit the
   * shared device does not have rejects. Properties inherited from
   * `GPUSupportedLimits` are not requests. `destroy` loses that JavaScript device
   * only.
   *
   * @throws {@link TypeError} When a required feature is not enabled on the
   * shared device, the feature name is invalid, or a required limit is
   * outside the shared device.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUAdapter/requestDevice)
   */
  requestDevice(descriptor?: GPUDeviceDescriptor): Promise<GPUDevice>;
}
declare var GPUAdapter: {
  prototype: GPUAdapter;
  new(): GPUAdapter;
};

interface GPUQueueDescriptor {
  label?: string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/GPUDevice) */
interface GPUDeviceDescriptor {
  label?: string;
  defaultQueue?: GPUQueueDescriptor;
  requiredFeatures?: GPUFeatureName[];
  requiredLimits?: Record<string, number | undefined>;
}

/**
 * The **`GPUDevice`** interface of the WebGPU API represents a logical GPU
 * device. This is the main interface through which the majority of WebGPU
 * functionality is accessed. Available only in secure contexts.
 *
 * `lost` resolves from `destroy`, not from garbage collection. An error outside
 * an error scope is dispatched on every live device, because those devices share
 * one wgpu device.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice)
 */
interface GPUDevice extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/label) */
  label: string;

  /**
   * Resolves `{ reason: "destroyed", message }` from {@link GPUDevice.destroy}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/lost)
   */
  readonly lost: Promise<GPUDeviceLostInfo>;

  /**
   * Includes `core-features-and-limits` when the shared device meets the
   * WebGPU core defaults.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/features)
   */
  readonly features: GPUSupportedFeatures;

  /**
   * The WebGPU core defaults when the shared device supports them, and a
   * worse shared-device limit when it does not. An own property of
   * `requiredLimits` raises a limit when that value is better than the
   * default and supported. Properties inherited from `GPUSupportedLimits`
   * are not requests. A requested limit that is worse than the default does
   * not lower it.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/limits)
   */
  readonly limits: GPUSupportedLimits;

  /**
   * `vendor` and `device` are lowercase hexadecimal ids, or `""` when the id
   * is 0. `architecture` is `""`. `description` is the adapter name.
   * `isFallbackAdapter` is false.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/adapterInfo)
   */
  readonly adapterInfo: GPUAdapterInfo;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/queue) */
  readonly queue: GPUQueue;

  /**
   * Handler for `uncapturederror`. The event does not bubble and is not
   * cancelable. `error` is a {@link GPUValidationError}, a
   * {@link GPUOutOfMemoryError}, or a {@link GPUInternalError}.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/uncapturederror_event)
   */
  onuncapturederror:
    | ((this: GPUDevice, ev: GPUUncapturedErrorEvent) => any)
    | null;

  /**
   * Loses this JavaScript device and detaches `ArrayBuffer`s mapped on it.
   * The shared wgpu device stays.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/destroy)
   */
  destroy(): void;

  /**
   * `mappedAtCreation` throws `RangeError` when `size` is not a multiple of 4
   * or is above 4 GiB. A size above the reported `maxBufferSize` is a
   * validation error.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBuffer)
   */
  createBuffer(descriptor: GPUBufferDescriptor): GPUBuffer;

  /**
   * The **`createTexture()`** method of the GPUDevice interface creates a
   * GPUTexture in which to store 1D, 2D, or 3D arrays of data, such as images,
   * to use in GPU rendering operations.
   *
   * A valid texture uses the requested dimension, mip count, and array layers.
   * A zero size, a zero `mipLevelCount`, a zero usage, a usage the format
   * does not allow, a size past the device limit, a mip count the size cannot
   * hold, a `sampleCount` other than 1 or 4, `sampleCount` 4 on a format that
   * cannot be multisampled, a 1D usage that includes `RENDER_ATTACHMENT`, a
   * non-2D usage that includes `TRANSIENT_ATTACHMENT`, a dimension the format
   * cannot use, or a format whose feature is not enabled records a validation
   * error. The GPU resource is then a 1×1 `rgba8unorm` stand-in, and the
   * getters still report the requested descriptor. With
   * `texture-formats-tier1`, the 16-bit normalized formats, `r8snorm`,
   * `rg8snorm`, `rgba8snorm`, and `rg11b10ufloat` accept `RENDER_ATTACHMENT`,
   * `TRANSIENT_ATTACHMENT`, multisampling, and blending. `r8unorm`,
   * `r8snorm`, `r8uint`, `r8sint`, `rg8unorm`, `rg8snorm`, `rg8uint`,
   * `rg8sint`, `r16uint`, `r16sint`, `r16float`, `rg16uint`, `rg16sint`,
   * `rg16float`, `rgb10a2uint`, `rgb10a2unorm`, and `rg11b10ufloat` accept
   * read-only and write-only storage. The allocation keeps only the usages
   * and sample count wgpu's WebGPU table allows, so a render pass that
   * attaches a stripped usage records a validation error. A bind group layout
   * or pipeline whose read-only or write-only storage format is outside that
   * table records a validation error. The format is not rewritten. A texture
   * whose estimated size is above 2 GiB records an out-of-memory error and
   * returns that stand-in.
   * `depth32float-stencil8` throws
   * `NotSupportedError` when that feature is not enabled.
   *
   * @throws {@link TypeError} When the format name is unknown.
   * @throws {@link DOMException} `NotSupportedError` when the format is
   * `depth32float-stencil8` and that feature is not enabled.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createTexture)
   */
  createTexture(descriptor: GPUTextureDescriptor): GPUTexture;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createSampler) */
  createSampler(descriptor?: GPUSamplerDescriptor): GPUSampler;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createShaderModule) */
  createShaderModule(descriptor: GPUShaderModuleDescriptor): GPUShaderModule;

  /**
   * The **`createBindGroupLayout()`** method of the GPUDevice interface creates a
   * GPUBindGroupLayout that defines the structure and purpose of related GPU
   * resources such as buffers that will be used in a pipeline, and is used as a
   * template when creating GPUBindGroups.
   *
   * Storage texture `access` may be `"write-only"`, `"read-only"`, `"read-write"`,
   * or `"atomic"`. An entry with no binding type, or with more than one, is a
   * validation error. The layout is still returned, with no entries.
   * `externalTexture` requires wgpu external textures on the process device.
   *
   * @throws {@link DOMException} `NotSupportedError` when `externalTexture` is
   * set and the process device has no wgpu external textures.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout)
   */
  createBindGroupLayout(
    descriptor: GPUBindGroupLayoutDescriptor,
  ): GPUBindGroupLayout;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createPipelineLayout) */
  createPipelineLayout(
    descriptor: GPUPipelineLayoutDescriptor,
  ): GPUPipelineLayout;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroup) */
  createBindGroup(descriptor: GPUBindGroupDescriptor): GPUBindGroup;

  /**
   * The **`createRenderPipeline()`** method of the GPUDevice interface creates a
   * GPURenderPipeline that can control the vertex and fragment shader stages and
   * be used in a GPURenderPassEncoder or GPURenderBundleEncoder.
   *
   * Blend state and alpha to coverage are applied. Multisample `count` is 1 or 4.
   *
   * @throws {@link DOMException} `NotSupportedError` for `unclippedDepth`
   * without `depth-clip-control`, for `depth32float-stencil8` without that
   * feature, and for a `src1` factor without `dual-source-blending`.
   * @throws {@link TypeError} When the multisample `count` is not 1 or 4.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline)
   */
  createRenderPipeline(
    descriptor: GPURenderPipelineDescriptor,
  ): GPURenderPipeline;

  /**
   * The **`createRenderPipelineAsync()`** method of the GPUDevice interface
   * returns a Promise that fulfills with a GPURenderPipeline, which can
   * control the vertex and fragment shader stages and be used in a
   * GPURenderPassEncoder or GPURenderBundleEncoder, once the pipeline can be
   * used without any stalling.
   *
   * The promise is already settled. Compilation runs on the calling thread. A
   * pipeline validation error rejects `GPUPipelineError` with reason
   * `"validation"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipelineAsync)
   */
  createRenderPipelineAsync(
    descriptor: GPURenderPipelineDescriptor,
  ): Promise<GPURenderPipeline>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createCommandEncoder) */
  createCommandEncoder(
    descriptor?: GPUCommandEncoderDescriptor,
  ): GPUCommandEncoder;

  /**
   * `sampleCount` is 1 or 4. Viewport and scissor stay absent on the encoder.
   * `depth32float-stencil8` throws `NotSupportedError` without that feature.
   *
   * @throws {@link TypeError} When `sampleCount` is not 1 or 4.
   * @throws {@link DOMException} `NotSupportedError` when a format needs a
   * feature the process device does not have.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderBundleEncoder)
   */
  createRenderBundleEncoder(
    descriptor: GPURenderBundleEncoderDescriptor,
  ): GPURenderBundleEncoder;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createComputePipeline) */
  createComputePipeline(
    descriptor: GPUComputePipelineDescriptor,
  ): GPUComputePipeline;

  /**
   * The **`createComputePipelineAsync()`** method of the GPUDevice interface
   * returns a Promise that fulfills with a GPUComputePipeline, which can
   * control the compute shader stage and be used in a GPUComputePassEncoder,
   * once the pipeline can be used without any stalling.
   *
   * The promise is already settled. Compilation runs on the calling thread. A
   * pipeline validation error rejects `GPUPipelineError` with reason
   * `"validation"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createComputePipelineAsync)
   */
  createComputePipelineAsync(
    descriptor: GPUComputePipelineDescriptor,
  ): Promise<GPUComputePipeline>;

  /**
   * A `"timestamp"` query set throws `NotSupportedError` when `timestamp-query` is
   * not enabled.
   *
   * @throws {@link DOMException} `NotSupportedError` when `timestamp-query` is
   * not enabled.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createQuerySet)
   */
  createQuerySet(descriptor: GPUQuerySetDescriptor): GPUQuerySet;

  /**
   * The **`importExternalTexture()`** method of the GPUDevice interface takes an
   * HTMLVideoElement or a VideoFrame object as an input and returns a
   * GPUExternalTexture wrapper object containing a snapshot of the video that can
   * be used as a frame in GPU rendering operations.
   *
   * Copies a `VideoFrame` into an RGBA texture. There is no `HTMLVideoElement`.
   * Without wgpu external textures this throws `NotSupportedError`.
   *
   * @throws {@link DOMException} `NotSupportedError` when the process device
   * has no wgpu external textures.
   * @throws {@link DOMException} `InvalidStateError` when the frame is closed.
   * @throws {@link TypeError} When `source` is not a `VideoFrame`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/importExternalTexture)
   */
  importExternalTexture(
    descriptor: GPUExternalTextureDescriptor,
  ): GPUExternalTexture;

  /**
   * `filter` is `"validation"`, `"out-of-memory"`, or `"internal"`.
   *
   * @throws {@link TypeError} When `filter` is not one of those strings.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/pushErrorScope)
   */
  pushErrorScope(filter: GPUErrorFilter): void;

  /**
   * A validation failure is a {@link GPUValidationError}. An empty stack
   * rejects `OperationError`. A lost device still pops one scope, and the
   * promise resolves `null`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/popErrorScope)
   */
  popErrorScope(): Promise<GPUError | null>;
}
declare var GPUDevice: {
  prototype: GPUDevice;
  new(): GPUDevice;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/lost) */
interface GPUDeviceLostInfo {
  readonly reason: GPUDeviceLostReason;
  readonly message: string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderBundleEncoder) */
interface GPURenderBundleEncoderDescriptor {
  label?: string;
  colorFormats: (GPUTextureFormat | null)[];
  depthStencilFormat?: GPUTextureFormat;
  sampleCount?: GPUSize32;
  depthReadOnly?: boolean;
  stencilReadOnly?: boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createComputePipeline) */
interface GPUComputePipelineDescriptor {
  label?: string;
  layout: GPUPipelineLayout | "auto";
  compute: GPUProgrammableStage;
}

type GPUPipelineConstantValue = number;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createComputePipeline) */
interface GPUProgrammableStage {
  module: GPUShaderModule;
  entryPoint?: string;
  constants?: Record<string, GPUPipelineConstantValue>;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createQuerySet) */
interface GPUQuerySetDescriptor {
  label?: string;
  type: GPUQueryType;
  count: GPUSize32;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUValidationError)
 */
interface GPUValidationError extends GPUError {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUValidationError/message) */
  readonly message: string;
}
declare var GPUValidationError: {
  prototype: GPUValidationError;
  new(message: string): GPUValidationError;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUOutOfMemoryError)
 */
interface GPUOutOfMemoryError extends GPUError {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUOutOfMemoryError/message) */
  readonly message: string;
}
declare var GPUOutOfMemoryError: {
  prototype: GPUOutOfMemoryError;
  new(message: string): GPUOutOfMemoryError;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUInternalError)
 */
interface GPUInternalError extends GPUError {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUInternalError/message) */
  readonly message: string;
}
declare var GPUInternalError: {
  prototype: GPUInternalError;
  new(message: string): GPUInternalError;
};

interface GPUPipelineErrorInit {
  reason: GPUPipelineErrorReason;
}

/**
 * The **`GPUPipelineError`** interface of the WebGPU API describes a pipeline
 * failure. This is the value received when a Promise returned by a
 * GPUDevice.createComputePipelineAsync() or GPUDevice.createRenderPipelineAsync()
 * call rejects. Available only in secure contexts.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUPipelineError)
 */
interface GPUPipelineError extends DOMException {
  /**
   * The **`reason`** read-only property of the GPUPipelineError interface
   * defines the reason the pipeline creation failed in a machine-readable way.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUPipelineError/reason)
   */
  readonly reason: GPUPipelineErrorReason;
}
declare var GPUPipelineError: {
  prototype: GPUPipelineError;
  new(message: string, options: GPUPipelineErrorInit): GPUPipelineError;
};

/**
 * A trusted host event. A script-constructed event is not trusted.
 *
 * @throws {@link TypeError} When `error` is missing or is not a GPU error.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUUncapturedErrorEvent)
 */
interface GPUUncapturedErrorEvent extends Event {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUUncapturedErrorEvent/error)
   */
  readonly error: GPUError;
}
declare var GPUUncapturedErrorEvent: {
  prototype: GPUUncapturedErrorEvent;
  new(
    type: string,
    eventInitDict: GPUUncapturedErrorEventInit,
  ): GPUUncapturedErrorEvent;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUUncapturedErrorEvent/GPUUncapturedErrorEvent) */
interface GPUUncapturedErrorEventInit extends EventInit {
  error: GPUError;
}

/**
 * The **`GPUQueue`** interface of the WebGPU API controls execution of encoded
 * commands on the GPU. Available only in secure contexts.
 *
 * A mapping that sets both read and write is written back on `unmap`, so the
 * buffer also needs `COPY_DST`. `destroy` detaches without writing back.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue)
 */
interface GPUQueue {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/label) */
  label: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/writeBuffer) */
  writeBuffer(
    buffer: GPUBuffer,
    bufferOffset: number,
    data: AllowSharedBufferSource,
    dataOffset?: number,
    size?: number,
  ): void;

  /**
   * The **`onSubmittedWorkDone()`** method of the GPUQueue interface returns a
   * Promise that resolves when all the work submitted to the GPU via this
   * GPUQueue at the point the method is called has been processed.
   *
   * The promise is already settled. The calling thread polls until that work
   * finishes. The promise resolves `undefined`. A lost device resolves
   * `undefined`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/onSubmittedWorkDone)
   */
  onSubmittedWorkDone(): Promise<void>;

  /**
   * A command buffer that was already submitted, is listed twice, belongs to
   * another device, or was finished from an invalid encoder records a
   * validation error. Every buffer in the call becomes invalid.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/submit)
   */
  submit(commandBuffers: Iterable<GPUCommandBuffer>): void;

  /**
   * Writes the 2D texture. A destroyed texture, an invalid texture, or a
   * texture from another device records a validation error. A lost device
   * returns without writing.
   *
   * @throws {@link TypeError} When `destination`, `data`, or `dataLayout` is
   * not the type this method requires.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/writeTexture)
   */
  writeTexture(
    destination: GPUTexelCopyTextureInfo,
    data: AllowSharedBufferSource,
    dataLayout: GPUTexelCopyBufferLayout,
    size: GPUExtent3D,
  ): void;

  /**
   * The **`copyExternalImageToTexture()`** method of the GPUQueue interface copies
   * a snapshot taken from a source image, video, or canvas into a given
   * GPUTexture.
   *
   * Copies an {@link ImageBitmap}, an {@link ImageData}, an {@link OffscreenCanvas}, or a {@link VideoFrame}.
   * Matching unorm8 bytes upload directly. A float16 source, a color-space change,
   * a sub-rectangle, or a `bgra8unorm` destination is converted on the CPU.
   * `colorSpace` is `"srgb"` or `"display-p3"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/copyExternalImageToTexture)
   */
  copyExternalImageToTexture(
    source: GPUCopyExternalImageSourceInfo,
    destination: GPUCopyExternalImageDestInfo,
    copySize: GPUExtent3D,
  ): void;
}
declare var GPUQueue: {
  prototype: GPUQueue;
  new(): GPUQueue;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/copyExternalImageToTexture) */
interface GPUCopyExternalImageSourceInfo {
  source: GPUCopyExternalImageSource;
  origin?: GPUOrigin2D;
  flipY?: boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUQueue/copyExternalImageToTexture) */
interface GPUCopyExternalImageDestInfo {
  texture: GPUTexture;
  mipLevel?: number;
  origin?: GPUOrigin3D;
  aspect?: GPUTextureAspect;
  colorSpace?: PredefinedColorSpace;
  premultipliedAlpha?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer)
 */
interface GPUBuffer {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/label) */
  label: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/size) */
  readonly size: number;

  /**
   * `"pending"` after `mapAsync` until that promise settles, `"mapped"` while
   * a mapping is held, and `"unmapped"` otherwise.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/mapState)
   */
  readonly mapState: GPUBufferMapState;

  /**
   * The usage bits from `createBuffer`. They stay after `destroy`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/usage)
   */
  readonly usage: number;

  /**
   * Detaches mapped `ArrayBuffer` s and drops the mapping without writing the
   * bytes back.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/destroy)
   */
  destroy(): void;
  /**
   * The **`mapAsync()`** method of the GPUBuffer interface maps the specified
   * range of the GPUBuffer. It returns a Promise that resolves when the
   * GPUBuffer's content is ready to be accessed. While the GPUBuffer is mapped it
   * cannot be used in any GPU commands.
   *
   * `offset` is a multiple of 8 and `size` is a multiple of 4, including 0.
   * An omitted `size` is the rest of the buffer. A mode other than `READ` or
   * `WRITE`, a range, a usage, a destroyed buffer, or an invalid buffer
   * rejects `OperationError` on a later turn. `mapState` is `"pending"` until
   * then. A call while `mapState` is `"mapped"` or `"pending"` rejects
   * `OperationError` on the calling stack and leaves `mapState` unchanged. A
   * lost device rejects `AbortError` on a later turn. `unmap` or `destroy`
   * while `"pending"` rejects that promise with `AbortError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/mapAsync)
   */
  mapAsync(
    mode: GPUMapModeFlags,
    offset?: number,
    size?: number,
  ): Promise<void>;
  /**
   * Copies bytes from the mapping. `offset` is measured from the start of the
   * buffer and must fall inside the mapping. An omitted `size` is the rest of
   * the buffer. `unmap`, `destroy`, and `GPUDevice.destroy` detach the returned
   * `ArrayBuffer`. A mapped buffer cannot be transferred.
   *
   * @throws {@link DOMException} `OperationError` when the buffer is not
   * mapped, or when the range is outside the mapping, is not aligned, or
   * overlaps a range already returned.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/getMappedRange)
   */
  getMappedRange(offset?: number, size?: number): ArrayBuffer;
  /**
   * Writes a `WRITE` mapping back, then detaches every `ArrayBuffer` from the
   * mapping. A mapping that includes both `READ` and `WRITE` is written back with
   * {@link GPUQueue.writeBuffer} and needs `COPY_DST`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBuffer/unmap)
   */
  unmap(): void;
}
declare var GPUBuffer: {
  prototype: GPUBuffer;
  new(): GPUBuffer;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBuffer) */
interface GPUBufferDescriptor {
  label?: string;
  size: number;
  usage: GPUBufferUsageFlags;
  mappedAtCreation?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture)
 */
interface GPUTexture {
  label: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/format) */
  readonly format: GPUTextureFormat;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/width) */
  readonly width: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/height) */
  readonly height: number;

  /**
   * The requested array-layer or depth count, including 0.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/depthOrArrayLayers)
   */
  readonly depthOrArrayLayers: number;

  /**
   * The requested dimension: `"1d"`, `"2d"`, or `"3d"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/dimension)
   */
  readonly dimension: GPUTextureDimension;

  /**
   * The requested mip level count, including 0.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/mipLevelCount)
   */
  readonly mipLevelCount: number;

  /**
   * The `sampleCount` from `createTexture`, or 1 for a canvas texture.
   * It stays after `destroy`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/sampleCount)
   */
  readonly sampleCount: number;

  /**
   * The usage bits from `createTexture`. A canvas texture also includes
   * `TEXTURE_BINDING`, `COPY_SRC`, and `RENDER_ATTACHMENT`. The bits stay
   * after `destroy`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/usage)
   */
  readonly usage: number;

  /**
   * Undefined when the device has `core-features-and-limits`. Otherwise the
   * `textureBindingViewDimension` from `createTexture`, or `"1d"`, `"3d"`,
   * `"2d"` for one array layer, or `"2d-array"`.
   */
  readonly textureBindingViewDimension?: GPUTextureViewDimension | undefined;

  /**
   * The **`createView()`** method of the GPUTexture interface creates a
   * GPUTextureView representing a specific view of the GPUTexture.
   *
   * An omitted `usage`, or a `usage` of 0, inherits the texture's usage.
   * Dimension, mip levels, and array layers are checked against the requested
   * descriptor, including a cube or cube array that is not square. An
   * allocated texture's view uses the requested dimension, mip range, and
   * layer range. A view of the stand-in that does not fit that 1×1 texture
   * is a default 2D view. A usage the view format does not
   * allow, a usage that is not a subset of the texture usage, or a non-zero
   * usage other than the texture usage when the texture includes
   * `TRANSIENT_ATTACHMENT`, records a validation error. The view is still
   * returned. On a compatibility device without `core-features-and-limits`,
   * `cube-array` records a validation error.
   *
   * @throws {@link DOMException} `NotSupportedError` when `swizzle` is not
   * `"rgba"`.
   * @throws {@link DOMException} `InvalidStateError` when the texture is
   * destroyed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/createView)
   */
  createView(descriptor?: GPUTextureViewDescriptor): GPUTextureView;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/destroy) */
  destroy(): void;
}
declare var GPUTexture: {
  prototype: GPUTexture;
  new(): GPUTexture;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createTexture) */
interface GPUTextureDescriptor {
  label?: string;
  size: GPUExtent3D;
  format: GPUTextureFormat;
  usage: GPUTextureUsageFlags;
  mipLevelCount?: number;
  sampleCount?: number;
  dimension?: GPUTextureDimension;
  viewFormats?: GPUTextureFormat[];
  textureBindingViewDimension?: GPUTextureViewDimension;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTextureView) */
interface GPUTextureView extends GPUObjectBase {}
declare var GPUTextureView: {
  prototype: GPUTextureView;
  new(): GPUTextureView;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTexture/createView) */
interface GPUTextureViewDescriptor {
  label?: string;
  format?: GPUTextureFormat;
  dimension?: GPUTextureViewDimension;
  aspect?: GPUTextureAspect;
  baseMipLevel?: number;
  mipLevelCount?: number;
  baseArrayLayer?: number;
  arrayLayerCount?: number;
  swizzle?: string;
  usage?: GPUTextureUsageFlags;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUSampler) */
interface GPUSampler extends GPUObjectBase {}
declare var GPUSampler: {
  prototype: GPUSampler;
  new(): GPUSampler;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createSampler) */
interface GPUSamplerDescriptor {
  label?: string;
  addressModeU?: GPUAddressMode;
  addressModeV?: GPUAddressMode;
  addressModeW?: GPUAddressMode;
  magFilter?: GPUFilterMode;
  minFilter?: GPUFilterMode;
  mipmapFilter?: GPUMipmapFilterMode;
  lodMinClamp?: number;
  lodMaxClamp?: number;
  maxAnisotropy?: number;
  compare?: GPUCompareFunction;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUShaderModule) */
interface GPUShaderModule extends GPUObjectBase {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUShaderModule/getCompilationInfo) */
  getCompilationInfo(): Promise<GPUCompilationInfo>;
}
declare var GPUShaderModule: {
  prototype: GPUShaderModule;
  new(): GPUShaderModule;
};

type GPUAutoLayoutMode = "auto";

interface GPUShaderModuleCompilationHint {
  entryPoint: string;
  layout?: GPUPipelineLayout | GPUAutoLayoutMode;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createShaderModule) */
interface GPUShaderModuleDescriptor {
  label?: string;
  code: string;
  compilationHints?: GPUShaderModuleCompilationHint[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationInfo) */
interface GPUCompilationInfo {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationInfo/messages) */
  readonly messages: readonly GPUCompilationMessage[];
}
declare var GPUCompilationInfo: {
  prototype: GPUCompilationInfo;
  new(): GPUCompilationInfo;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage) */
interface GPUCompilationMessage {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage/length) */
  readonly length: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage/lineNum) */
  readonly lineNum: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage/linePos) */
  readonly linePos: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage/message) */
  readonly message: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage/offset) */
  readonly offset: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCompilationMessage/type) */
  readonly type: GPUCompilationMessageType;
}
declare var GPUCompilationMessage: {
  prototype: GPUCompilationMessage;
  new(): GPUCompilationMessage;
};

type GPUCompilationMessageType = "error" | "info" | "warning";

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBindGroupLayout) */
interface GPUBindGroupLayout extends GPUObjectBase {}
declare var GPUBindGroupLayout: {
  prototype: GPUBindGroupLayout;
  new(): GPUBindGroupLayout;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUBindGroupLayoutDescriptor {
  label?: string;
  entries: GPUBindGroupLayoutEntry[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUBindGroupLayoutEntry {
  binding: number;
  visibility: GPUShaderStageFlags;
  buffer?: GPUBufferBindingLayout;
  sampler?: GPUSamplerBindingLayout;
  texture?: GPUTextureBindingLayout;
  storageTexture?: GPUStorageTextureBindingLayout;
  externalTexture?: GPUExternalTextureBindingLayout;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUExternalTextureBindingLayout {}

/**
 * A `VideoFrame` imported as an external texture. The host keeps the sampled
 * plane until this object is collected.
 *
 * @throws {@link TypeError} Illegal constructor. Use
 * {@link GPUDevice.importExternalTexture}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUExternalTexture)
 */
interface GPUExternalTexture extends GPUObjectBase {}
declare var GPUExternalTexture: {
  prototype: GPUExternalTexture;
  new(): GPUExternalTexture;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/importExternalTexture) */
interface GPUExternalTextureDescriptor {
  label?: string;
  source: VideoFrame;
  colorSpace?: PredefinedColorSpace;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUStorageTextureBindingLayout {
  access?: GPUStorageTextureAccess;
  format: GPUTextureFormat;
  viewDimension?: GPUTextureViewDimension;
}

type GPUStorageTextureAccess =
  | "atomic"
  | "read-only"
  | "read-write"
  | "write-only";

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUBufferBindingLayout {
  type?: GPUBufferBindingType;
  hasDynamicOffset?: boolean;
  minBindingSize?: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUSamplerBindingLayout {
  type?: GPUSamplerBindingType;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroupLayout) */
interface GPUTextureBindingLayout {
  sampleType?: GPUTextureSampleType;
  viewDimension?: GPUTextureViewDimension;
  multisampled?: boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBindGroup) */
interface GPUBindGroup extends GPUObjectBase {}
declare var GPUBindGroup: {
  prototype: GPUBindGroup;
  new(): GPUBindGroup;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroup) */
interface GPUBindGroupDescriptor {
  label?: string;
  layout: GPUBindGroupLayout;
  entries: GPUBindGroupEntry[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroup) */
interface GPUBindGroupEntry {
  binding: number;
  resource: GPUBindingResource;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createBindGroup) */
interface GPUBufferBinding {
  buffer: GPUBuffer;
  offset?: number;
  size?: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUPipelineLayout) */
interface GPUPipelineLayout extends GPUObjectBase {}
declare var GPUPipelineLayout: {
  prototype: GPUPipelineLayout;
  new(): GPUPipelineLayout;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createPipelineLayout) */
interface GPUPipelineLayoutDescriptor {
  label?: string;
  bindGroupLayouts: (GPUBindGroupLayout | null)[];
  immediateSize?: GPUSize32;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPipeline)
 */
interface GPURenderPipeline {
  label: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPipeline/getBindGroupLayout) */
  getBindGroupLayout(index: number): GPUBindGroupLayout;
}
declare var GPURenderPipeline: {
  prototype: GPURenderPipeline;
  new(): GPURenderPipeline;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPURenderPipelineDescriptor {
  label?: string;
  layout: GPUPipelineLayout | "auto";
  vertex: GPUVertexState;
  fragment?: GPUFragmentState;
  primitive?: GPUPrimitiveState;
  depthStencil?: GPUDepthStencilState;
  multisample?: GPUMultisampleState;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDepthStencilState) */
interface GPUDepthStencilState {
  format: GPUTextureFormat;
  depthWriteEnabled?: boolean;
  depthCompare?: GPUCompareFunction;
  stencilFront?: GPUStencilFaceState;
  stencilBack?: GPUStencilFaceState;
  stencilReadMask?: number;
  stencilWriteMask?: number;
  depthBias?: number;
  depthBiasSlopeScale?: number;
  depthBiasClamp?: number;
}

type GPUCompareFunction =
  | "always"
  | "equal"
  | "greater"
  | "greater-equal"
  | "less"
  | "less-equal"
  | "never"
  | "not-equal";

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUStencilFaceState) */
interface GPUStencilFaceState {
  compare?: GPUCompareFunction;
  failOp?: GPUStencilOperation;
  depthFailOp?: GPUStencilOperation;
  passOp?: GPUStencilOperation;
}

type GPUStencilOperation =
  | "decrement-clamp"
  | "decrement-wrap"
  | "increment-clamp"
  | "increment-wrap"
  | "invert"
  | "keep"
  | "replace"
  | "zero";

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUVertexState {
  module: GPUShaderModule;
  entryPoint?: string;
  constants?: Record<string, GPUPipelineConstantValue>;
  buffers?: (GPUVertexBufferLayout | null)[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUVertexBufferLayout {
  arrayStride: number;
  stepMode?: GPUVertexStepMode;
  attributes: GPUVertexAttribute[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUVertexAttribute {
  format: GPUVertexFormat;
  offset: number;
  shaderLocation: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUFragmentState {
  module: GPUShaderModule;
  entryPoint?: string;
  constants?: Record<string, GPUPipelineConstantValue>;
  targets: (GPUColorTargetState | null)[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUColorTargetState {
  format: GPUTextureFormat;
  blend?: GPUBlendState;
  writeMask?: GPUColorWriteFlags;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUBlendState {
  color: GPUBlendComponent;
  alpha: GPUBlendComponent;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUBlendComponent {
  operation?: GPUBlendOperation;
  srcFactor?: GPUBlendFactor;
  dstFactor?: GPUBlendFactor;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUPrimitiveState {
  topology?: GPUPrimitiveTopology;
  stripIndexFormat?: GPUIndexFormat;
  frontFace?: GPUFrontFace;
  cullMode?: GPUCullMode;
  /**
   * Requires `depth-clip-control` when true.
   *
   * @throws {@link DOMException} `NotSupportedError` from
   * {@link GPUDevice.createRenderPipeline} when this is true and the process
   * device does not have `depth-clip-control`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUPrimitiveState/unclippedDepth)
   */
  unclippedDepth?: boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUDevice/createRenderPipeline) */
interface GPUMultisampleState {
  count?: number;
  mask?: number;
  alphaToCoverageEnabled?: boolean;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder)
 */
interface GPUCommandEncoder {
  label: string;

  /**
   * A color attachment may set `resolveTarget`. `depthSlice` throws
   * `NotSupportedError`.
   *
   * @throws {@link DOMException} `InvalidStateError` when the encoder is finished
   * or a pass is already open.
   * @throws {@link DOMException} `NotSupportedError` when a color attachment
   * sets `depthSlice`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/beginRenderPass)
   */
  beginRenderPass(descriptor: GPURenderPassDescriptor): GPURenderPassEncoder;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the encoder is finished
   * or a pass is already open.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/beginComputePass)
   */
  beginComputePass(
    descriptor?: GPUComputePassDescriptor,
  ): GPUComputePassEncoder;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/copyBufferToBuffer)
   */
  copyBufferToBuffer(
    source: GPUBuffer,
    destination: GPUBuffer,
    size?: GPUSize64,
  ): void;
  copyBufferToBuffer(
    source: GPUBuffer,
    sourceOffset: GPUSize64,
    destination: GPUBuffer,
    destinationOffset: GPUSize64,
    size?: GPUSize64,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/copyTextureToBuffer)
   */
  copyTextureToBuffer(
    source: GPUImageCopyTexture,
    destination: GPUImageCopyBuffer,
    copySize: GPUExtent3D,
  ): void;

  /**
   * A buffer from another device or an invalid buffer invalidates the encoder.
   * A destroyed buffer records the error when the command buffer is submitted.
   * A range or usage wgpu rejects is a validation error.
   *
   * @throws {@link DOMException} `InvalidStateError` when the encoder is finished
   * or a pass is already open.
   * @throws {@link TypeError} When `buffer` is not a `GPUBuffer`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/clearBuffer)
   */
  clearBuffer(buffer: GPUBuffer, offset?: number, size?: number): void;

  /**
   * The **`copyBufferToTexture()`** method of the GPUCommandEncoder interface
   * encodes a command that copies data from a GPUBuffer to a GPUTexture.
   *
   * The destination is the 2D texture. `bytesPerRow`, `rowsPerImage`,
   * `mipLevel`, `origin`, and `aspect` are applied. An invalid copy is a
   * validation error.
   *
   * @throws {@link DOMException} `InvalidStateError` when the encoder is
   * finished, a pass is open, or the buffer or texture is destroyed.
   * @throws {@link TypeError} When the source is not a buffer or the
   * destination is not a texture.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/copyBufferToTexture)
   */
  copyBufferToTexture(
    source: GPUTexelCopyBufferInfo,
    destination: GPUTexelCopyTextureInfo,
    copySize: GPUExtent3D,
  ): void;

  /**
   * Copies a 3D extent from one texture to another. `mipLevel`, `origin`,
   * and `aspect` are applied. An invalid copy is a validation error.
   *
   * @throws {@link DOMException} `InvalidStateError` when the encoder is
   * finished, a pass is open, or a texture is destroyed.
   * @throws {@link TypeError} When the source or the destination is not a
   * texture.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/copyTextureToTexture)
   */
  copyTextureToTexture(
    source: GPUTexelCopyTextureInfo,
    destination: GPUTexelCopyTextureInfo,
    copySize: GPUExtent3D,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/resolveQuerySet)
   */
  resolveQuerySet(
    querySet: GPUQuerySet,
    firstQuery: number,
    queryCount: number,
    destination: GPUBuffer,
    destinationOffset: number,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/pushDebugGroup)
   */
  pushDebugGroup(groupLabel: string): void;

  /**
   * An empty stack is a validation error, reported when `finish()` encodes this
   * encoder.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/popDebugGroup)
   */
  popDebugGroup(): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/insertDebugMarker)
   */
  insertDebugMarker(markerLabel: string): void;

  /**
   * Records a timestamp query. The device needs `timestamp-query` and wgpu's
   * inside-encoder capability.
   *
   * @throws {@link DOMException} `NotSupportedError` when `timestamp-query`
   * is not enabled or the adapter cannot write timestamps inside an encoder.
   * @throws {@link TypeError} When `querySet` is not a timestamp query set.
   * @throws {@link DOMException} `InvalidStateError` when the encoder is
   * finished or a pass is open.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/writeTimestamp)
   */
  writeTimestamp(querySet: GPUQuerySet, queryIndex: GPUSize32): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/finish)
   */
  finish(descriptor?: GPUCommandBufferDescriptor): GPUCommandBuffer;
}
declare var GPUCommandEncoder: {
  prototype: GPUCommandEncoder;
  new(): GPUCommandEncoder;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder) */
interface GPUCommandEncoderDescriptor {
  label?: string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/beginRenderPass) */
interface GPURenderPassDescriptor {
  label?: string;
  colorAttachments: (GPURenderPassColorAttachment | null)[];
  depthStencilAttachment?: GPURenderPassDepthStencilAttachment;
  occlusionQuerySet?: GPUQuerySet;
  timestampWrites?: GPURenderPassTimestampWrites;
  maxDrawCount?: GPUSize64;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/beginRenderPass) */
interface GPURenderPassColorAttachment {
  view: GPUTexture | GPUTextureView;
  resolveTarget?: GPUTexture | GPUTextureView;
  clearValue?: GPUColor;
  loadOp: GPULoadOp;
  storeOp: GPUStoreOp;
  depthSlice?: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/beginComputePass) */
interface GPUComputePassDescriptor {
  label?: string;
  timestampWrites?: GPUComputePassTimestampWrites;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/beginComputePass) */
interface GPUComputePassTimestampWrites {
  beginningOfPassWriteIndex?: GPUSize32;
  endOfPassWriteIndex?: GPUSize32;
  querySet: GPUQuerySet;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandBuffer) */
interface GPUCommandBuffer extends GPUObjectBase {}
declare var GPUCommandBuffer: {
  prototype: GPUCommandBuffer;
  new(): GPUCommandBuffer;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCommandEncoder/finish) */
interface GPUCommandBufferDescriptor {
  label?: string;
}

/**
 * The **`GPURenderPassEncoder`** interface of the WebGPU API encodes commands
 * related to controlling the vertex and fragment shader stages, as issued by a
 * GPURenderPipeline. It forms part of the overall encoding activity of a
 * GPUCommandEncoder. Available only in secure contexts.
 *
 * `setViewport` and `setScissorRect` restrict later draws. An empty
 * `popDebugGroup` is reported when `finish()` encodes the pass.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder)
 */
interface GPURenderPassEncoder {
  label: string;

  /**
   * @throws {@link TypeError} When an argument is not finite.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setViewport)
   */
  setViewport(
    x: number,
    y: number,
    width: number,
    height: number,
    minDepth: number,
    maxDepth: number,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setScissorRect)
   */
  setScissorRect(
    x: GPUIntegerCoordinate,
    y: GPUIntegerCoordinate,
    width: GPUIntegerCoordinate,
    height: GPUIntegerCoordinate,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setPipeline) */
  setPipeline(pipeline: GPURenderPipeline): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setIndexBuffer) */
  setIndexBuffer(
    buffer: GPUBuffer,
    indexFormat: GPUIndexFormat,
    offset?: number,
    size?: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setVertexBuffer) */
  setVertexBuffer(
    slot: number,
    buffer: GPUBuffer | null,
    offset?: number,
    size?: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setBindGroup) */
  setBindGroup(
    index: number,
    bindGroup: GPUBindGroup | null,
    dynamicOffsets?: Iterable<number>,
  ): void;
  setBindGroup(
    index: number,
    bindGroup: GPUBindGroup | null,
    dynamicOffsetsData: Uint32Array<ArrayBufferLike>,
    dynamicOffsetsDataStart: number,
    dynamicOffsetsDataLength: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setImmediates) */
  setImmediates(
    rangeOffset: number,
    data: AllowSharedBufferSource,
    dataOffset?: number,
    size?: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/draw) */
  draw(
    vertexCount: number,
    instanceCount?: number,
    firstVertex?: number,
    firstInstance?: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/drawIndexed) */
  drawIndexed(
    indexCount: number,
    instanceCount?: number,
    firstIndex?: number,
    baseVertex?: number,
    firstInstance?: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/drawIndirect) */
  drawIndirect(indirectBuffer: GPUBuffer, indirectOffset: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/drawIndexedIndirect) */
  drawIndexedIndirect(indirectBuffer: GPUBuffer, indirectOffset: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/beginOcclusionQuery) */
  beginOcclusionQuery(queryIndex: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/endOcclusionQuery) */
  endOcclusionQuery(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/executeBundles) */
  executeBundles(bundles: GPURenderBundle[]): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/end) */
  end(): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/pushDebugGroup)
   */
  pushDebugGroup(groupLabel: string): void;

  /**
   * An empty stack is a validation error, reported when `finish()` encodes the
   * command buffer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/popDebugGroup)
   */
  popDebugGroup(): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/insertDebugMarker)
   */
  insertDebugMarker(markerLabel: string): void;

  /**
   * Records a timestamp query. The device needs `timestamp-query` and wgpu's
   * inside-pass capability.
   *
   * @throws {@link DOMException} `NotSupportedError` when `timestamp-query`
   * is not enabled or the adapter cannot write timestamps inside a pass.
   * @throws {@link TypeError} When `querySet` is not a timestamp query set.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/writeTimestamp)
   */
  writeTimestamp(querySet: GPUQuerySet, queryIndex: GPUSize32): void;

  /**
   * A sequence has three or four finite components. A dictionary requires
   * finite `r`, `g`, and `b`. `a` defaults to 1.
   *
   * @throws {@link TypeError} When `color` is not that sequence or dictionary,
   * or a component is not finite.
   * @throws {@link DOMException} `InvalidStateError` when the pass has ended.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setBlendConstant)
   */
  setBlendConstant(color: GPUColor): void;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the pass has ended.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPURenderPassEncoder/setStencilReference)
   */
  setStencilReference(reference: number): void;
}
declare var GPURenderPassEncoder: {
  prototype: GPURenderPassEncoder;
  new(): GPURenderPassEncoder;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLObject)
 */
interface WebGLObject {
  /**
   * An unpaired surrogate is replaced with U+FFFD. The default is `""`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLObject/label)
   */
  label: string;
}
declare var WebGLObject: {
  prototype: WebGLObject;
  new(): WebGLObject;
};

interface WebGLBuffer extends WebGLObject {}
declare var WebGLBuffer: {
  prototype: WebGLBuffer;
  new(): WebGLBuffer;
};

interface WebGLTexture extends WebGLObject {}
declare var WebGLTexture: {
  prototype: WebGLTexture;
  new(): WebGLTexture;
};

interface WebGLProgram extends WebGLObject {}
declare var WebGLProgram: {
  prototype: WebGLProgram;
  new(): WebGLProgram;
};

interface WebGLShader extends WebGLObject {}
declare var WebGLShader: {
  prototype: WebGLShader;
  new(): WebGLShader;
};

interface WebGLFramebuffer extends WebGLObject {}
declare var WebGLFramebuffer: {
  prototype: WebGLFramebuffer;
  new(): WebGLFramebuffer;
};

interface WebGLRenderbuffer extends WebGLObject {}
declare var WebGLRenderbuffer: {
  prototype: WebGLRenderbuffer;
  new(): WebGLRenderbuffer;
};

interface WebGLUniformLocation {}
declare var WebGLUniformLocation: {
  prototype: WebGLUniformLocation;
  new(): WebGLUniformLocation;
};

interface WebGLVertexArrayObject extends WebGLObject {}
declare var WebGLVertexArrayObject: {
  prototype: WebGLVertexArrayObject;
  new(): WebGLVertexArrayObject;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLVertexArrayObject) */
interface WebGLVertexArrayObjectOES {}

/**
 * The **`WebGLQuery`** interface is part of the WebGL 2 API and provides ways to asynchronously query for information. By default, occlusion queries and primitive queries are available.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLQuery)
 */
interface WebGLQuery extends WebGLObject {}
declare var WebGLQuery: {
  prototype: WebGLQuery;
  new(): WebGLQuery;
};

/**
 * The **`WebGLSampler`** interface is part of the WebGL 2 API and stores sampling parameters for WebGLTexture access inside of a shader.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLSampler)
 */
interface WebGLSampler extends WebGLObject {}
declare var WebGLSampler: {
  prototype: WebGLSampler;
  new(): WebGLSampler;
};

/**
 * The **`WebGLSync`** interface is part of the WebGL 2 API and is used to synchronize activities between the GPU and the application.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLSync)
 */
interface WebGLSync extends WebGLObject {}
declare var WebGLSync: {
  prototype: WebGLSync;
  new(): WebGLSync;
};

/**
 * The **`WebGLTransformFeedback`** interface is part of the WebGL 2 API and enables transform feedback, which is the process of capturing primitives generated by vertex processing. It allows you to preserve the post-transform rendering state of an object and resubmit this data multiple times.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLTransformFeedback)
 */
interface WebGLTransformFeedback extends WebGLObject {}
declare var WebGLTransformFeedback: {
  prototype: WebGLTransformFeedback;
  new(): WebGLTransformFeedback;
};

/**
 * The **`WebGLContextEvent`** interface is part of the WebGL API and is an interface for an event that is generated in response to a status change to the WebGL rendering context.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLContextEvent)
 */
interface WebGLContextEvent extends Event {
  /**
   * The read-only **`WebGLContextEvent.statusMessage`** property contains additional event status information, or is an empty string if no additional information is available.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLContextEvent/statusMessage)
   */
  readonly statusMessage: string;
}
declare var WebGLContextEvent: {
  prototype: WebGLContextEvent;
  new(type: string, eventInit?: WebGLContextEventInit): WebGLContextEvent;
};

interface WebGLContextEventInit extends EventInit {
  statusMessage?: string;
}
declare var WebGLVertexArrayObjectOES: {
  prototype: WebGLVertexArrayObjectOES;
  new(): WebGLVertexArrayObjectOES;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLShaderPrecisionFormat)
 */
interface WebGLShaderPrecisionFormat {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLShaderPrecisionFormat/rangeMin) */
  readonly rangeMin: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLShaderPrecisionFormat/rangeMax) */
  readonly rangeMax: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLShaderPrecisionFormat/precision) */
  readonly precision: number;
}
declare var WebGLShaderPrecisionFormat: {
  prototype: WebGLShaderPrecisionFormat;
  new(): WebGLShaderPrecisionFormat;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ANGLE_instanced_arrays)
 */
interface ANGLE_instanced_arrays {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ANGLE_instanced_arrays/drawArraysInstancedANGLE) */
  drawArraysInstancedANGLE(
    mode: number,
    first: number,
    count: number,
    primcount: number,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ANGLE_instanced_arrays/drawElementsInstancedANGLE) */
  drawElementsInstancedANGLE(
    mode: number,
    count: number,
    type: number,
    offset: number,
    primcount: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ANGLE_instanced_arrays/vertexAttribDivisorANGLE)
   */
  vertexAttribDivisorANGLE(index: number, divisor: number): void;
  readonly VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE: 0x88FE;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_blend_minmax)
 */
interface EXT_blend_minmax {
  readonly MIN_EXT: 0x8007;
  readonly MAX_EXT: 0x8008;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_frag_depth) */
interface EXT_frag_depth {}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_shader_texture_lod) */
interface EXT_shader_texture_lod {}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_sRGB) */
interface EXT_sRGB {
  readonly SRGB_EXT: 0x8C40;
  readonly SRGB_ALPHA_EXT: 0x8C42;
  readonly SRGB8_ALPHA8_EXT: 0x8C43;
  readonly FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING_EXT: 0x8210;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_color_buffer_float) */
interface EXT_color_buffer_float {}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_color_buffer_half_float)
 */
interface EXT_color_buffer_half_float {
  readonly RGBA16F_EXT: 0x881A;
  readonly RGB16F_EXT: 0x881B;
  readonly FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT: 0x8211;
  readonly UNSIGNED_NORMALIZED_EXT: 0x8C17;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_float_blend) */
interface EXT_float_blend {}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_texture_float) */
interface OES_texture_float {}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_texture_float_linear)
 */
interface OES_texture_float_linear {}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_texture_half_float) */
interface OES_texture_half_float {
  readonly HALF_FLOAT_OES: 0x8D61;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_texture_half_float_linear)
 */
interface OES_texture_half_float_linear {}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_color_buffer_float)
 */
interface WEBGL_color_buffer_float {
  readonly RGBA32F_EXT: 0x8814;
  readonly FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT: 0x8211;
  readonly UNSIGNED_NORMALIZED_EXT: 0x8C17;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_element_index_uint) */
interface OES_element_index_uint {}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_fbo_render_mipmap) */
interface OES_fbo_render_mipmap {}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_standard_derivatives)
 */
interface OES_standard_derivatives {
  readonly FRAGMENT_SHADER_DERIVATIVE_HINT_OES: 0x8B8B;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_vertex_array_object)
 */
interface OES_vertex_array_object {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_vertex_array_object/bindVertexArrayOES) */
  bindVertexArrayOES(arrayObject: WebGLVertexArrayObjectOES | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_vertex_array_object/createVertexArrayOES) */
  createVertexArrayOES(): WebGLVertexArrayObjectOES;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_vertex_array_object/deleteVertexArrayOES) */
  deleteVertexArrayOES(arrayObject: WebGLVertexArrayObjectOES | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OES_vertex_array_object/isVertexArrayOES) */
  isVertexArrayOES(arrayObject: WebGLVertexArrayObjectOES | null): boolean;
  readonly VERTEX_ARRAY_BINDING_OES: 0x85B5;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_debug_renderer_info)
 */
interface WEBGL_debug_renderer_info {
  readonly UNMASKED_VENDOR_WEBGL: 0x9245;
  readonly UNMASKED_RENDERER_WEBGL: 0x9246;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_draw_buffers)
 */
interface WEBGL_draw_buffers {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_draw_buffers/drawBuffersWEBGL) */
  drawBuffersWEBGL(buffers: Iterable<number>): void;
  readonly COLOR_ATTACHMENT0_WEBGL: 0x8CE0;
  readonly COLOR_ATTACHMENT1_WEBGL: 0x8CE1;
  readonly COLOR_ATTACHMENT2_WEBGL: 0x8CE2;
  readonly COLOR_ATTACHMENT3_WEBGL: 0x8CE3;
  readonly COLOR_ATTACHMENT4_WEBGL: 0x8CE4;
  readonly COLOR_ATTACHMENT5_WEBGL: 0x8CE5;
  readonly COLOR_ATTACHMENT6_WEBGL: 0x8CE6;
  readonly COLOR_ATTACHMENT7_WEBGL: 0x8CE7;
  readonly COLOR_ATTACHMENT8_WEBGL: 0x8CE8;
  readonly COLOR_ATTACHMENT9_WEBGL: 0x8CE9;
  readonly COLOR_ATTACHMENT10_WEBGL: 0x8CEA;
  readonly COLOR_ATTACHMENT11_WEBGL: 0x8CEB;
  readonly COLOR_ATTACHMENT12_WEBGL: 0x8CEC;
  readonly COLOR_ATTACHMENT13_WEBGL: 0x8CED;
  readonly COLOR_ATTACHMENT14_WEBGL: 0x8CEE;
  readonly COLOR_ATTACHMENT15_WEBGL: 0x8CEF;
  readonly DRAW_BUFFER0_WEBGL: 0x8825;
  readonly DRAW_BUFFER1_WEBGL: 0x8826;
  readonly DRAW_BUFFER2_WEBGL: 0x8827;
  readonly DRAW_BUFFER3_WEBGL: 0x8828;
  readonly DRAW_BUFFER4_WEBGL: 0x8829;
  readonly DRAW_BUFFER5_WEBGL: 0x882A;
  readonly DRAW_BUFFER6_WEBGL: 0x882B;
  readonly DRAW_BUFFER7_WEBGL: 0x882C;
  readonly DRAW_BUFFER8_WEBGL: 0x882D;
  readonly DRAW_BUFFER9_WEBGL: 0x882E;
  readonly DRAW_BUFFER10_WEBGL: 0x882F;
  readonly DRAW_BUFFER11_WEBGL: 0x8830;
  readonly DRAW_BUFFER12_WEBGL: 0x8831;
  readonly DRAW_BUFFER13_WEBGL: 0x8832;
  readonly DRAW_BUFFER14_WEBGL: 0x8833;
  readonly DRAW_BUFFER15_WEBGL: 0x8834;
  readonly MAX_COLOR_ATTACHMENTS_WEBGL: 0x8CDF;
  readonly MAX_DRAW_BUFFERS_WEBGL: 0x8824;
}

/**
 * `loseContext` and `restoreContext` dispatch on the calling stack.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_lose_context)
 */
interface WEBGL_lose_context {
  /**
   * Fires `webglcontextlost` on the canvas before returning. The event is a
   * trusted `WebGLContextEvent`. Unless that event is canceled,
   * `webglcontextrestored` follows on the same stack.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_lose_context/loseContext)
   */
  loseContext(): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_lose_context/restoreContext) */
  restoreContext(): void;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_texture_compression_bptc) */
interface EXT_texture_compression_bptc {
  readonly COMPRESSED_RGBA_BPTC_UNORM_EXT: 0x8E8C;
  readonly COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT: 0x8E8D;
  readonly COMPRESSED_RGB_BPTC_SIGNED_FLOAT_EXT: 0x8E8E;
  readonly COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT_EXT: 0x8E8F;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_texture_compression_rgtc) */
interface EXT_texture_compression_rgtc {
  readonly COMPRESSED_RED_RGTC1_EXT: 0x8DBB;
  readonly COMPRESSED_SIGNED_RED_RGTC1_EXT: 0x8DBC;
  readonly COMPRESSED_RED_GREEN_RGTC2_EXT: 0x8DBD;
  readonly COMPRESSED_SIGNED_RED_GREEN_RGTC2_EXT: 0x8DBE;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EXT_texture_filter_anisotropic) */
interface EXT_texture_filter_anisotropic {
  readonly TEXTURE_MAX_ANISOTROPY_EXT: 0x84FE;
  readonly MAX_TEXTURE_MAX_ANISOTROPY_EXT: 0x84FF;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/KHR_parallel_shader_compile) */
interface KHR_parallel_shader_compile {
  readonly COMPLETION_STATUS_KHR: 0x91B1;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_compressed_texture_astc) */
interface WEBGL_compressed_texture_astc {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_compressed_texture_astc/getSupportedProfiles) */
  getSupportedProfiles(): string[];
  readonly COMPRESSED_RGBA_ASTC_4x4_KHR: 0x93B0;
  readonly COMPRESSED_RGBA_ASTC_5x4_KHR: 0x93B1;
  readonly COMPRESSED_RGBA_ASTC_5x5_KHR: 0x93B2;
  readonly COMPRESSED_RGBA_ASTC_6x5_KHR: 0x93B3;
  readonly COMPRESSED_RGBA_ASTC_6x6_KHR: 0x93B4;
  readonly COMPRESSED_RGBA_ASTC_8x5_KHR: 0x93B5;
  readonly COMPRESSED_RGBA_ASTC_8x6_KHR: 0x93B6;
  readonly COMPRESSED_RGBA_ASTC_8x8_KHR: 0x93B7;
  readonly COMPRESSED_RGBA_ASTC_10x5_KHR: 0x93B8;
  readonly COMPRESSED_RGBA_ASTC_10x6_KHR: 0x93B9;
  readonly COMPRESSED_RGBA_ASTC_10x8_KHR: 0x93BA;
  readonly COMPRESSED_RGBA_ASTC_10x10_KHR: 0x93BB;
  readonly COMPRESSED_RGBA_ASTC_12x10_KHR: 0x93BC;
  readonly COMPRESSED_RGBA_ASTC_12x12_KHR: 0x93BD;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_4x4_KHR: 0x93D0;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_5x4_KHR: 0x93D1;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_5x5_KHR: 0x93D2;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_6x5_KHR: 0x93D3;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_6x6_KHR: 0x93D4;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_8x5_KHR: 0x93D5;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_8x6_KHR: 0x93D6;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_8x8_KHR: 0x93D7;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_10x5_KHR: 0x93D8;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_10x6_KHR: 0x93D9;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_10x8_KHR: 0x93DA;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_10x10_KHR: 0x93DB;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_12x10_KHR: 0x93DC;
  readonly COMPRESSED_SRGB8_ALPHA8_ASTC_12x12_KHR: 0x93DD;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_compressed_texture_etc) */
interface WEBGL_compressed_texture_etc {
  readonly COMPRESSED_R11_EAC: 0x9270;
  readonly COMPRESSED_SIGNED_R11_EAC: 0x9271;
  readonly COMPRESSED_RG11_EAC: 0x9272;
  readonly COMPRESSED_SIGNED_RG11_EAC: 0x9273;
  readonly COMPRESSED_RGB8_ETC2: 0x9274;
  readonly COMPRESSED_SRGB8_ETC2: 0x9275;
  readonly COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2: 0x9276;
  readonly COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2: 0x9277;
  readonly COMPRESSED_RGBA8_ETC2_EAC: 0x9278;
  readonly COMPRESSED_SRGB8_ALPHA8_ETC2_EAC: 0x9279;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_compressed_texture_etc1) */
interface WEBGL_compressed_texture_etc1 {
  readonly COMPRESSED_RGB_ETC1_WEBGL: 0x8D64;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_compressed_texture_s3tc) */
interface WEBGL_compressed_texture_s3tc {
  readonly COMPRESSED_RGB_S3TC_DXT1_EXT: 0x83F0;
  readonly COMPRESSED_RGBA_S3TC_DXT1_EXT: 0x83F1;
  readonly COMPRESSED_RGBA_S3TC_DXT3_EXT: 0x83F2;
  readonly COMPRESSED_RGBA_S3TC_DXT5_EXT: 0x83F3;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_compressed_texture_s3tc_srgb) */
interface WEBGL_compressed_texture_s3tc_srgb {
  readonly COMPRESSED_SRGB_S3TC_DXT1_EXT: 0x8C4C;
  readonly COMPRESSED_SRGB_ALPHA_S3TC_DXT1_EXT: 0x8C4D;
  readonly COMPRESSED_SRGB_ALPHA_S3TC_DXT3_EXT: 0x8C4E;
  readonly COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT: 0x8C4F;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_debug_shaders) */
interface WEBGL_debug_shaders {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_debug_shaders/getTranslatedShaderSource) */
  getTranslatedShaderSource(shader: WebGLShader): string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_depth_texture) */
interface WEBGL_depth_texture {
  readonly UNSIGNED_INT_24_8_WEBGL: 0x84FA;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_multi_draw) */
interface WEBGL_multi_draw {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_multi_draw/multiDrawArraysWEBGL) */
  multiDrawArraysWEBGL(
    mode: number,
    firstsList: Int32Array<ArrayBufferLike> | number[],
    firstsOffset: number,
    countsList: Int32Array<ArrayBufferLike> | number[],
    countsOffset: number,
    drawcount: number,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_multi_draw/multiDrawElementsWEBGL) */
  multiDrawElementsWEBGL(
    mode: number,
    countsList: Int32Array<ArrayBufferLike> | number[],
    countsOffset: number,
    type: number,
    offsetsList: Int32Array<ArrayBufferLike> | number[],
    offsetsOffset: number,
    drawcount: number,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_multi_draw/multiDrawArraysInstancedWEBGL) */
  multiDrawArraysInstancedWEBGL(
    mode: number,
    firstsList: Int32Array<ArrayBufferLike> | number[],
    firstsOffset: number,
    countsList: Int32Array<ArrayBufferLike> | number[],
    countsOffset: number,
    instanceCountsList: Int32Array<ArrayBufferLike> | number[],
    instanceCountsOffset: number,
    drawcount: number,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WEBGL_multi_draw/multiDrawElementsInstancedWEBGL) */
  multiDrawElementsInstancedWEBGL(
    mode: number,
    countsList: Int32Array<ArrayBufferLike> | number[],
    countsOffset: number,
    type: number,
    offsetsList: Int32Array<ArrayBufferLike> | number[],
    offsetsOffset: number,
    instanceCountsList: Int32Array<ArrayBufferLike> | number[],
    instanceCountsOffset: number,
    drawcount: number,
  ): void;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLActiveInfo)
 */
interface WebGLActiveInfo {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLActiveInfo/name) */
  readonly name: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLActiveInfo/size) */
  readonly size: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLActiveInfo/type) */
  readonly type: number;
}
declare var WebGLActiveInfo: {
  prototype: WebGLActiveInfo;
  new(): WebGLActiveInfo;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getContextAttributes)
 */
interface WebGLContextAttributes {
  alpha?: boolean;
  depth?: boolean;
  stencil?: boolean;
  antialias?: boolean;
  premultipliedAlpha?: boolean;
  preserveDrawingBuffer?: boolean;
  powerPreference?: "default" | "high-performance" | "low-power";
  failIfMajorPerformanceCaveat?: boolean;
  desynchronized?: boolean;
  xrCompatible?: boolean;
}

/**
 * WebGL 1 context from `getContext("webgl")`.
 *
 * The drawing buffer is presented on the window that shows the canvas.
 * `preserveDrawingBuffer: false` clears it after that present. `readPixels`
 * reads the buffer, including in the same turn before that present. An
 * `OffscreenCanvas` that is not shown on a window is not presented.
 * `WebGL2RenderingContext` does not inherit this interface. WebGL 2-only
 * methods are absent here.
 *
 * @throws {@link TypeError} Illegal constructor. Use `getContext("webgl")`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext)
 */
interface WebGLRenderingContextBase {
  readonly DEPTH_BUFFER_BIT: 0x00000100;
  readonly STENCIL_BUFFER_BIT: 0x00000400;
  readonly COLOR_BUFFER_BIT: 0x00004000;
  readonly POINTS: 0x0000;
  readonly LINES: 0x0001;
  readonly LINE_LOOP: 0x0002;
  readonly LINE_STRIP: 0x0003;
  readonly TRIANGLES: 0x0004;
  readonly TRIANGLE_STRIP: 0x0005;
  readonly TRIANGLE_FAN: 0x0006;
  readonly ZERO: 0;
  readonly ONE: 1;
  readonly SRC_COLOR: 0x0300;
  readonly ONE_MINUS_SRC_COLOR: 0x0301;
  readonly SRC_ALPHA: 0x0302;
  readonly ONE_MINUS_SRC_ALPHA: 0x0303;
  readonly DST_ALPHA: 0x0304;
  readonly ONE_MINUS_DST_ALPHA: 0x0305;
  readonly DST_COLOR: 0x0306;
  readonly ONE_MINUS_DST_COLOR: 0x0307;
  readonly SRC_ALPHA_SATURATE: 0x0308;
  readonly FUNC_ADD: 0x8006;
  readonly BLEND_EQUATION: 0x8009;
  readonly BLEND_EQUATION_RGB: 0x8009;
  readonly BLEND_EQUATION_ALPHA: 0x883D;
  readonly FUNC_SUBTRACT: 0x800A;
  readonly FUNC_REVERSE_SUBTRACT: 0x800B;
  readonly BLEND_DST_RGB: 0x80C8;
  readonly BLEND_SRC_RGB: 0x80C9;
  readonly BLEND_DST_ALPHA: 0x80CA;
  readonly BLEND_SRC_ALPHA: 0x80CB;
  readonly CONSTANT_COLOR: 0x8001;
  readonly ONE_MINUS_CONSTANT_COLOR: 0x8002;
  readonly CONSTANT_ALPHA: 0x8003;
  readonly ONE_MINUS_CONSTANT_ALPHA: 0x8004;
  readonly BLEND_COLOR: 0x8005;
  readonly ARRAY_BUFFER: 0x8892;
  readonly ELEMENT_ARRAY_BUFFER: 0x8893;
  readonly ARRAY_BUFFER_BINDING: 0x8894;
  readonly ELEMENT_ARRAY_BUFFER_BINDING: 0x8895;
  readonly STREAM_DRAW: 0x88E0;
  readonly STATIC_DRAW: 0x88E4;
  readonly DYNAMIC_DRAW: 0x88E8;
  readonly BUFFER_SIZE: 0x8764;
  readonly BUFFER_USAGE: 0x8765;
  readonly CURRENT_VERTEX_ATTRIB: 0x8626;
  readonly FRONT: 0x0404;
  readonly BACK: 0x0405;
  readonly FRONT_AND_BACK: 0x0408;
  readonly CULL_FACE: 0x0B44;
  readonly BLEND: 0x0BE2;
  readonly DITHER: 0x0BD0;
  readonly STENCIL_TEST: 0x0B90;
  readonly DEPTH_TEST: 0x0B71;
  readonly SCISSOR_TEST: 0x0C11;
  readonly POLYGON_OFFSET_FILL: 0x8037;
  readonly SAMPLE_ALPHA_TO_COVERAGE: 0x809E;
  readonly SAMPLE_COVERAGE: 0x80A0;
  readonly NO_ERROR: 0;
  readonly INVALID_ENUM: 0x0500;
  readonly INVALID_VALUE: 0x0501;
  readonly INVALID_OPERATION: 0x0502;
  readonly OUT_OF_MEMORY: 0x0505;
  readonly CW: 0x0900;
  readonly CCW: 0x0901;
  readonly LINE_WIDTH: 0x0B21;
  readonly ALIASED_POINT_SIZE_RANGE: 0x846D;
  readonly ALIASED_LINE_WIDTH_RANGE: 0x846E;
  readonly CULL_FACE_MODE: 0x0B45;
  readonly FRONT_FACE: 0x0B46;
  readonly DEPTH_RANGE: 0x0B70;
  readonly DEPTH_WRITEMASK: 0x0B72;
  readonly DEPTH_CLEAR_VALUE: 0x0B73;
  readonly DEPTH_FUNC: 0x0B74;
  readonly STENCIL_CLEAR_VALUE: 0x0B91;
  readonly STENCIL_FUNC: 0x0B92;
  readonly STENCIL_FAIL: 0x0B94;
  readonly STENCIL_PASS_DEPTH_FAIL: 0x0B95;
  readonly STENCIL_PASS_DEPTH_PASS: 0x0B96;
  readonly STENCIL_REF: 0x0B97;
  readonly STENCIL_VALUE_MASK: 0x0B93;
  readonly STENCIL_WRITEMASK: 0x0B98;
  readonly STENCIL_BACK_FUNC: 0x8800;
  readonly STENCIL_BACK_FAIL: 0x8801;
  readonly STENCIL_BACK_PASS_DEPTH_FAIL: 0x8802;
  readonly STENCIL_BACK_PASS_DEPTH_PASS: 0x8803;
  readonly STENCIL_BACK_REF: 0x8CA3;
  readonly STENCIL_BACK_VALUE_MASK: 0x8CA4;
  readonly STENCIL_BACK_WRITEMASK: 0x8CA5;
  readonly VIEWPORT: 0x0BA2;
  readonly SCISSOR_BOX: 0x0C10;
  readonly COLOR_CLEAR_VALUE: 0x0C22;
  readonly COLOR_WRITEMASK: 0x0C23;
  readonly UNPACK_ALIGNMENT: 0x0CF5;
  readonly PACK_ALIGNMENT: 0x0D05;
  readonly MAX_TEXTURE_SIZE: 0x0D33;
  readonly MAX_VIEWPORT_DIMS: 0x0D3A;
  readonly SUBPIXEL_BITS: 0x0D50;
  readonly RED_BITS: 0x0D52;
  readonly GREEN_BITS: 0x0D53;
  readonly BLUE_BITS: 0x0D54;
  readonly ALPHA_BITS: 0x0D55;
  readonly DEPTH_BITS: 0x0D56;
  readonly STENCIL_BITS: 0x0D57;
  readonly POLYGON_OFFSET_UNITS: 0x2A00;
  readonly POLYGON_OFFSET_FACTOR: 0x8038;
  readonly TEXTURE_BINDING_2D: 0x8069;
  readonly SAMPLE_BUFFERS: 0x80A8;
  readonly SAMPLES: 0x80A9;
  readonly SAMPLE_COVERAGE_VALUE: 0x80AA;
  readonly SAMPLE_COVERAGE_INVERT: 0x80AB;
  readonly COMPRESSED_TEXTURE_FORMATS: 0x86A3;
  readonly DONT_CARE: 0x1100;
  readonly FASTEST: 0x1101;
  readonly NICEST: 0x1102;
  readonly GENERATE_MIPMAP_HINT: 0x8192;
  readonly BYTE: 0x1400;
  readonly UNSIGNED_BYTE: 0x1401;
  readonly SHORT: 0x1402;
  readonly UNSIGNED_SHORT: 0x1403;
  readonly INT: 0x1404;
  readonly UNSIGNED_INT: 0x1405;
  readonly FLOAT: 0x1406;
  readonly DEPTH_COMPONENT: 0x1902;
  readonly ALPHA: 0x1906;
  readonly RGB: 0x1907;
  readonly RGBA: 0x1908;
  readonly LUMINANCE: 0x1909;
  readonly LUMINANCE_ALPHA: 0x190A;
  readonly UNSIGNED_SHORT_4_4_4_4: 0x8033;
  readonly UNSIGNED_SHORT_5_5_5_1: 0x8034;
  readonly UNSIGNED_SHORT_5_6_5: 0x8363;
  readonly FRAGMENT_SHADER: 0x8B30;
  readonly VERTEX_SHADER: 0x8B31;
  readonly MAX_VERTEX_ATTRIBS: 0x8869;
  readonly MAX_VERTEX_UNIFORM_VECTORS: 0x8DFB;
  readonly MAX_VARYING_VECTORS: 0x8DFC;
  readonly MAX_COMBINED_TEXTURE_IMAGE_UNITS: 0x8B4D;
  readonly MAX_VERTEX_TEXTURE_IMAGE_UNITS: 0x8B4C;
  readonly MAX_TEXTURE_IMAGE_UNITS: 0x8872;
  readonly MAX_FRAGMENT_UNIFORM_VECTORS: 0x8DFD;
  readonly SHADER_TYPE: 0x8B4F;
  readonly DELETE_STATUS: 0x8B80;
  readonly LINK_STATUS: 0x8B82;
  readonly VALIDATE_STATUS: 0x8B83;
  readonly ATTACHED_SHADERS: 0x8B85;
  readonly ACTIVE_UNIFORMS: 0x8B86;
  readonly ACTIVE_ATTRIBUTES: 0x8B89;
  readonly SHADING_LANGUAGE_VERSION: 0x8B8C;
  readonly CURRENT_PROGRAM: 0x8B8D;
  readonly NEVER: 0x0200;
  readonly LESS: 0x0201;
  readonly EQUAL: 0x0202;
  readonly LEQUAL: 0x0203;
  readonly GREATER: 0x0204;
  readonly NOTEQUAL: 0x0205;
  readonly GEQUAL: 0x0206;
  readonly ALWAYS: 0x0207;
  readonly KEEP: 0x1E00;
  readonly REPLACE: 0x1E01;
  readonly INCR: 0x1E02;
  readonly DECR: 0x1E03;
  readonly INVERT: 0x150A;
  readonly INCR_WRAP: 0x8507;
  readonly DECR_WRAP: 0x8508;
  readonly VENDOR: 0x1F00;
  readonly RENDERER: 0x1F01;
  readonly VERSION: 0x1F02;
  readonly NEAREST: 0x2600;
  readonly LINEAR: 0x2601;
  readonly NEAREST_MIPMAP_NEAREST: 0x2700;
  readonly LINEAR_MIPMAP_NEAREST: 0x2701;
  readonly NEAREST_MIPMAP_LINEAR: 0x2702;
  readonly LINEAR_MIPMAP_LINEAR: 0x2703;
  readonly TEXTURE_MAG_FILTER: 0x2800;
  readonly TEXTURE_MIN_FILTER: 0x2801;
  readonly TEXTURE_WRAP_S: 0x2802;
  readonly TEXTURE_WRAP_T: 0x2803;
  readonly TEXTURE_2D: 0x0DE1;
  readonly TEXTURE: 0x1702;
  readonly TEXTURE_CUBE_MAP: 0x8513;
  readonly TEXTURE_BINDING_CUBE_MAP: 0x8514;
  readonly TEXTURE_CUBE_MAP_POSITIVE_X: 0x8515;
  readonly TEXTURE_CUBE_MAP_NEGATIVE_X: 0x8516;
  readonly TEXTURE_CUBE_MAP_POSITIVE_Y: 0x8517;
  readonly TEXTURE_CUBE_MAP_NEGATIVE_Y: 0x8518;
  readonly TEXTURE_CUBE_MAP_POSITIVE_Z: 0x8519;
  readonly TEXTURE_CUBE_MAP_NEGATIVE_Z: 0x851A;
  readonly MAX_CUBE_MAP_TEXTURE_SIZE: 0x851C;
  readonly TEXTURE0: 0x84C0;
  readonly TEXTURE1: 0x84C1;
  readonly TEXTURE2: 0x84C2;
  readonly TEXTURE3: 0x84C3;
  readonly TEXTURE4: 0x84C4;
  readonly TEXTURE5: 0x84C5;
  readonly TEXTURE6: 0x84C6;
  readonly TEXTURE7: 0x84C7;
  readonly TEXTURE8: 0x84C8;
  readonly TEXTURE9: 0x84C9;
  readonly TEXTURE10: 0x84CA;
  readonly TEXTURE11: 0x84CB;
  readonly TEXTURE12: 0x84CC;
  readonly TEXTURE13: 0x84CD;
  readonly TEXTURE14: 0x84CE;
  readonly TEXTURE15: 0x84CF;
  readonly TEXTURE16: 0x84D0;
  readonly TEXTURE17: 0x84D1;
  readonly TEXTURE18: 0x84D2;
  readonly TEXTURE19: 0x84D3;
  readonly TEXTURE20: 0x84D4;
  readonly TEXTURE21: 0x84D5;
  readonly TEXTURE22: 0x84D6;
  readonly TEXTURE23: 0x84D7;
  readonly TEXTURE24: 0x84D8;
  readonly TEXTURE25: 0x84D9;
  readonly TEXTURE26: 0x84DA;
  readonly TEXTURE27: 0x84DB;
  readonly TEXTURE28: 0x84DC;
  readonly TEXTURE29: 0x84DD;
  readonly TEXTURE30: 0x84DE;
  readonly TEXTURE31: 0x84DF;
  readonly ACTIVE_TEXTURE: 0x84E0;
  readonly REPEAT: 0x2901;
  readonly CLAMP_TO_EDGE: 0x812F;
  readonly MIRRORED_REPEAT: 0x8370;
  readonly FLOAT_VEC2: 0x8B50;
  readonly FLOAT_VEC3: 0x8B51;
  readonly FLOAT_VEC4: 0x8B52;
  readonly INT_VEC2: 0x8B53;
  readonly INT_VEC3: 0x8B54;
  readonly INT_VEC4: 0x8B55;
  readonly BOOL: 0x8B56;
  readonly BOOL_VEC2: 0x8B57;
  readonly BOOL_VEC3: 0x8B58;
  readonly BOOL_VEC4: 0x8B59;
  readonly FLOAT_MAT2: 0x8B5A;
  readonly FLOAT_MAT3: 0x8B5B;
  readonly FLOAT_MAT4: 0x8B5C;
  readonly SAMPLER_2D: 0x8B5E;
  readonly SAMPLER_CUBE: 0x8B60;
  readonly VERTEX_ATTRIB_ARRAY_ENABLED: 0x8622;
  readonly VERTEX_ATTRIB_ARRAY_SIZE: 0x8623;
  readonly VERTEX_ATTRIB_ARRAY_STRIDE: 0x8624;
  readonly VERTEX_ATTRIB_ARRAY_TYPE: 0x8625;
  readonly VERTEX_ATTRIB_ARRAY_NORMALIZED: 0x886A;
  readonly VERTEX_ATTRIB_ARRAY_POINTER: 0x8645;
  readonly VERTEX_ATTRIB_ARRAY_BUFFER_BINDING: 0x889F;
  readonly IMPLEMENTATION_COLOR_READ_TYPE: 0x8B9A;
  readonly IMPLEMENTATION_COLOR_READ_FORMAT: 0x8B9B;
  readonly COMPILE_STATUS: 0x8B81;
  readonly LOW_FLOAT: 0x8DF0;
  readonly MEDIUM_FLOAT: 0x8DF1;
  readonly HIGH_FLOAT: 0x8DF2;
  readonly LOW_INT: 0x8DF3;
  readonly MEDIUM_INT: 0x8DF4;
  readonly HIGH_INT: 0x8DF5;
  readonly FRAMEBUFFER: 0x8D40;
  readonly RENDERBUFFER: 0x8D41;
  readonly RGBA4: 0x8056;
  readonly RGB5_A1: 0x8057;
  readonly RGBA8: 0x8058;
  readonly RGB565: 0x8D62;
  readonly DEPTH_COMPONENT16: 0x81A5;
  readonly STENCIL_INDEX8: 0x8D48;
  readonly DEPTH_STENCIL: 0x84F9;
  readonly RENDERBUFFER_WIDTH: 0x8D42;
  readonly RENDERBUFFER_HEIGHT: 0x8D43;
  readonly RENDERBUFFER_INTERNAL_FORMAT: 0x8D44;
  readonly RENDERBUFFER_RED_SIZE: 0x8D50;
  readonly RENDERBUFFER_GREEN_SIZE: 0x8D51;
  readonly RENDERBUFFER_BLUE_SIZE: 0x8D52;
  readonly RENDERBUFFER_ALPHA_SIZE: 0x8D53;
  readonly RENDERBUFFER_DEPTH_SIZE: 0x8D54;
  readonly RENDERBUFFER_STENCIL_SIZE: 0x8D55;
  readonly FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE: 0x8CD0;
  readonly FRAMEBUFFER_ATTACHMENT_OBJECT_NAME: 0x8CD1;
  readonly FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL: 0x8CD2;
  readonly FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE: 0x8CD3;
  readonly COLOR_ATTACHMENT0: 0x8CE0;
  readonly DEPTH_ATTACHMENT: 0x8D00;
  readonly STENCIL_ATTACHMENT: 0x8D20;
  readonly DEPTH_STENCIL_ATTACHMENT: 0x821A;
  readonly NONE: 0;
  readonly FRAMEBUFFER_COMPLETE: 0x8CD5;
  readonly FRAMEBUFFER_INCOMPLETE_ATTACHMENT: 0x8CD6;
  readonly FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT: 0x8CD7;
  readonly FRAMEBUFFER_INCOMPLETE_DIMENSIONS: 0x8CD9;
  readonly FRAMEBUFFER_UNSUPPORTED: 0x8CDD;
  readonly FRAMEBUFFER_BINDING: 0x8CA6;
  readonly RENDERBUFFER_BINDING: 0x8CA7;
  readonly MAX_RENDERBUFFER_SIZE: 0x84E8;
  readonly INVALID_FRAMEBUFFER_OPERATION: 0x0506;
  readonly UNPACK_FLIP_Y_WEBGL: 0x9240;
  readonly UNPACK_PREMULTIPLY_ALPHA_WEBGL: 0x9241;
  readonly CONTEXT_LOST_WEBGL: 0x9242;
  readonly UNPACK_COLORSPACE_CONVERSION_WEBGL: 0x9243;
  readonly BROWSER_DEFAULT_WEBGL: 0x9244;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/number) */
  readonly drawingBufferWidth: number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/number) */
  readonly drawingBufferHeight: number;
  /**
   * `RGBA8` (`0x8058`) when the context was created with `alpha: true`, and `RGB8` (`0x8051`) when `alpha` is false. The drawing buffer is stored as RGBA8 either way.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/drawingBufferFormat)
   */
  readonly drawingBufferFormat: number;
  /**
   * Changing the value clears the drawing buffer color to transparent black. The buffer is presented on the window that shows the canvas.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/drawingBufferColorSpace)
   */
  drawingBufferColorSpace: PredefinedColorSpace;
  /**
   * Returns a new object whose `mode` is `"standard"` or `"extended"`. A call with no argument, or with `undefined`, returns the stored mode. An object stores `mode`, and a missing `mode` stores `"standard"`. `"extended"` does not change rasterization or `readPixels`. A non-object argument, and a `mode` other than those two strings, throws `TypeError` and leaves the stored mode.
   */
  drawingBufferToneMapping(toneMapping?: {
    mode?: "standard" | "extended";
  }): { mode: "standard" | "extended" };
  /**
   * `RGBA8` resizes the canvas and the drawing buffer. `alpha: false` is `INVALID_OPERATION`. Any other sized format, including `SRGB8_ALPHA8` and `RGBA16F`, is `INVALID_ENUM`. A side above 4096 is `INVALID_VALUE`. The drawing buffer stays RGBA8.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/drawingBufferStorage)
   */
  drawingBufferStorage(
    sizedFormat: number,
    width: number,
    height: number,
  ): void;
  /**
   * Unsigned-byte uploads convert from this space into `drawingBufferColorSpace` unless `UNPACK_COLORSPACE_CONVERSION_WEBGL` is `NONE`. An sRGB texture stores sRGB.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/unpackColorSpace)
   */
  unpackColorSpace: PredefinedColorSpace;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/Yuzuko.WindowSurface) */
  readonly canvas: OffscreenCanvas | Yuzuko.WindowSurface;
  /**
   * `antialias`, `desynchronized`, and `xrCompatible` are false. `powerPreference` is `"default"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getContextAttributes)
   */
  getContextAttributes(): WebGLContextAttributes | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getError)
   */
  getError(): number;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isContextLost)
   */
  isContextLost(): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isEnabled)
   */
  isEnabled(cap: number): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/enable)
   */
  enable(cap: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/disable)
   */
  disable(cap: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/viewport)
   */
  viewport(x: number, y: number, width: number, height: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/scissor)
   */
  scissor(x: number, y: number, width: number, height: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/clearColor)
   */
  clearColor(red: number, green: number, blue: number, alpha: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/clearDepth)
   */
  clearDepth(depth: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/clearStencil)
   */
  clearStencil(s: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/clear)
   */
  clear(mask: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/colorMask)
   */
  colorMask(red: boolean, green: boolean, blue: boolean, alpha: boolean): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/finish)
   */
  finish(): void;
  /**
   * Polls the device, the same as `finish`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/flush)
   */
  flush(): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/createBuffer)
   */
  createBuffer(): WebGLBuffer | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bindBuffer)
   */
  bindBuffer(target: number, buffer: WebGLBuffer | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/deleteBuffer)
   */
  deleteBuffer(buffer: WebGLBuffer | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isBuffer)
   */
  isBuffer(buffer: WebGLBuffer | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bufferData)
   */
  bufferData(target: number, size: number, usage: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bufferData)
   */
  bufferData(
    target: number,
    data: ArrayBufferView | ArrayBuffer | null,
    usage: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bufferSubData)
   */
  bufferSubData(
    target: number,
    offset: number,
    data: ArrayBufferView | ArrayBuffer,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/createShader)
   */
  createShader(type: number): WebGLShader | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/shaderSource)
   */
  shaderSource(shader: WebGLShader, source: string): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/compileShader)
   */
  compileShader(shader: WebGLShader): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getShaderParameter)
   */
  getShaderParameter(shader: WebGLShader, pname: number): any;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getShaderInfoLog)
   */
  getShaderInfoLog(shader: WebGLShader): string;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/deleteShader)
   */
  deleteShader(shader: WebGLShader | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isShader)
   */
  isShader(shader: WebGLShader | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/createProgram)
   */
  createProgram(): WebGLProgram | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/attachShader)
   */
  attachShader(program: WebGLProgram, shader: WebGLShader): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/detachShader)
   */
  detachShader(program: WebGLProgram, shader: WebGLShader): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bindAttribLocation)
   */
  bindAttribLocation(program: WebGLProgram, index: number, name: string): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/linkProgram)
   */
  linkProgram(program: WebGLProgram): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/useProgram)
   */
  useProgram(program: WebGLProgram | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/deleteProgram)
   */
  deleteProgram(program: WebGLProgram | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isProgram)
   */
  isProgram(program: WebGLProgram | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getProgramParameter)
   */
  getProgramParameter(program: WebGLProgram, pname: number): any;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getProgramInfoLog)
   */
  getProgramInfoLog(program: WebGLProgram): string;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getAttribLocation)
   */
  getAttribLocation(program: WebGLProgram, name: string): number;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getUniformLocation)
   */
  getUniformLocation(
    program: WebGLProgram,
    name: string,
  ): WebGLUniformLocation | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getActiveAttrib)
   */
  getActiveAttrib(program: WebGLProgram, index: number): WebGLActiveInfo | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getActiveUniform)
   */
  getActiveUniform(
    program: WebGLProgram,
    index: number,
  ): WebGLActiveInfo | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getAttachedShaders)
   */
  getAttachedShaders(program: WebGLProgram): WebGLShader[] | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform1f)
   */
  uniform1f(location: WebGLUniformLocation | null, x: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform2f)
   */
  uniform2f(location: WebGLUniformLocation | null, x: number, y: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform3f)
   */
  uniform3f(
    location: WebGLUniformLocation | null,
    x: number,
    y: number,
    z: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform4f)
   */
  uniform4f(
    location: WebGLUniformLocation | null,
    x: number,
    y: number,
    z: number,
    w: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform1i)
   */
  uniform1i(location: WebGLUniformLocation | null, x: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform2i)
   */
  uniform2i(location: WebGLUniformLocation | null, x: number, y: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform3i)
   */
  uniform3i(
    location: WebGLUniformLocation | null,
    x: number,
    y: number,
    z: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform4i)
   */
  uniform4i(
    location: WebGLUniformLocation | null,
    x: number,
    y: number,
    z: number,
    w: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform1iv)
   */
  uniform1iv(
    location: WebGLUniformLocation | null,
    data: Int32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform2iv)
   */
  uniform2iv(
    location: WebGLUniformLocation | null,
    data: Int32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform3iv)
   */
  uniform3iv(
    location: WebGLUniformLocation | null,
    data: Int32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform4iv)
   */
  uniform4iv(
    location: WebGLUniformLocation | null,
    data: Int32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform1fv)
   */
  uniform1fv(
    location: WebGLUniformLocation | null,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform2fv)
   */
  uniform2fv(
    location: WebGLUniformLocation | null,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform3fv)
   */
  uniform3fv(
    location: WebGLUniformLocation | null,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniform4fv)
   */
  uniform4fv(
    location: WebGLUniformLocation | null,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniformMatrix2fv)
   */
  uniformMatrix2fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniformMatrix3fv)
   */
  uniformMatrix3fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/uniformMatrix4fv)
   */
  uniformMatrix4fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttribPointer)
   */
  vertexAttribPointer(
    index: number,
    size: number,
    type: number,
    normalized: boolean,
    stride: number,
    offset: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getVertexAttrib)
   */
  getVertexAttrib(index: number, pname: number): any;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getVertexAttribOffset)
   */
  getVertexAttribOffset(index: number, pname: number): number;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib4f)
   */
  vertexAttrib4f(
    index: number,
    x: number,
    y: number,
    z: number,
    w: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/enableVertexAttribArray)
   */
  enableVertexAttribArray(index: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/disableVertexAttribArray)
   */
  disableVertexAttribArray(index: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/drawArrays)
   */
  drawArrays(mode: number, first: number, count: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/drawElements)
   */
  drawElements(mode: number, count: number, type: number, offset: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/createTexture)
   */
  createTexture(): WebGLTexture | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bindTexture)
   */
  bindTexture(target: number, texture: WebGLTexture | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/deleteTexture)
   */
  deleteTexture(texture: WebGLTexture | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isTexture)
   */
  isTexture(texture: WebGLTexture | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/activeTexture)
   */
  activeTexture(texture: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/texParameteri)
   */
  texParameteri(target: number, pname: number, param: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/pixelStorei)
   */
  pixelStorei(pname: number, param: number): void;
  /**
   * A half-float, float, depth, or compressed destination records `INVALID_OPERATION`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/copyTexImage2D)
   */
  copyTexImage2D(
    target: number,
    level: number,
    internalformat: number,
    x: number,
    y: number,
    width: number,
    height: number,
    border: number,
  ): void;
  /**
   * A half-float, float, depth, or compressed destination records `INVALID_OPERATION`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/copyTexSubImage2D)
   */
  copyTexSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    x: number,
    y: number,
    width: number,
    height: number,
  ): void;
  /**
   * An `OffscreenCanvas`, a `Yuzuko.WindowSurface`, an `ImageData`, an `ImageBitmap`, or a `VideoFrame` uploads that bitmap. The top row is first. A premultiplied bitmap or a WebGL drawing buffer is unpremultiplied first. `UNPACK_FLIP_Y_WEBGL`, `UNPACK_PREMULTIPLY_ALPHA_WEBGL`, `UNPACK_SKIP_PIXELS`, and `UNPACK_SKIP_ROWS` apply. `UNPACK_ALIGNMENT` and `UNPACK_ROW_LENGTH` do not. The bitmap converts into `unpackColorSpace` when `UNPACK_COLORSPACE_CONVERSION_WEBGL` is `BROWSER_DEFAULT_WEBGL`. A float16 bitmap is quantized to unsigned byte. `LUMINANCE` uses the red channel. A detached canvas, a detached `ImageBitmap`, a closed `VideoFrame`, an `ImageData` with detached data, or a canvas with an open layer throws `InvalidStateError`. A type other than `UNSIGNED_BYTE`, or a format other than `RGBA`, `RGB`, `ALPHA`, `LUMINANCE`, or `LUMINANCE_ALPHA`, records `INVALID_OPERATION`. `null` records `INVALID_VALUE`. Any other value throws `TypeError` and its getters are not called.
   *
   * @throws {@link DOMException} `InvalidStateError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/texImage2D)
   */
  texImage2D(
    target: number,
    level: number,
    internalformat: number,
    format: number,
    type: number,
    source:
      | OffscreenCanvas
      | Yuzuko.WindowSurface
      | ImageData
      | ImageBitmap
      | VideoFrame,
  ): void;
  texImage2D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    border: number,
    format: number,
    type: number,
    source:
      | OffscreenCanvas
      | Yuzuko.WindowSurface
      | ImageData
      | ImageBitmap
      | VideoFrame,
  ): void;
  texImage2D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    border: number,
    format: number,
    type: number,
    pixels: ArrayBufferView | null,
  ): void;
  /**
   * An `OffscreenCanvas`, a `Yuzuko.WindowSurface`, an `ImageData`, an `ImageBitmap`, or a `VideoFrame` uploads that bitmap. The top row is first. A premultiplied bitmap or a WebGL drawing buffer is unpremultiplied first. `UNPACK_FLIP_Y_WEBGL`, `UNPACK_PREMULTIPLY_ALPHA_WEBGL`, `UNPACK_SKIP_PIXELS`, and `UNPACK_SKIP_ROWS` apply. `UNPACK_ALIGNMENT` and `UNPACK_ROW_LENGTH` do not. The bitmap converts into `unpackColorSpace` when `UNPACK_COLORSPACE_CONVERSION_WEBGL` is `BROWSER_DEFAULT_WEBGL`. A float16 bitmap is quantized to unsigned byte. `LUMINANCE` uses the red channel. A detached canvas, a detached `ImageBitmap`, a closed `VideoFrame`, an `ImageData` with detached data, or a canvas with an open layer throws `InvalidStateError`. A type other than `UNSIGNED_BYTE`, or a format other than `RGBA`, `RGB`, `ALPHA`, `LUMINANCE`, or `LUMINANCE_ALPHA`, records `INVALID_OPERATION`. `null` records `INVALID_VALUE`. Any other value throws `TypeError` and its getters are not called.
   *
   * @throws {@link DOMException} `InvalidStateError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/texSubImage2D)
   */
  texSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    format: number,
    type: number,
    source:
      | OffscreenCanvas
      | Yuzuko.WindowSurface
      | ImageData
      | ImageBitmap
      | VideoFrame,
  ): void;
  texSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    width: number,
    height: number,
    format: number,
    type: number,
    source:
      | OffscreenCanvas
      | Yuzuko.WindowSurface
      | ImageData
      | ImageBitmap
      | VideoFrame,
  ): void;
  texSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    width: number,
    height: number,
    format: number,
    type: number,
    pixels: ArrayBufferView,
  ): void;
  /**
   * A pixel-unpack buffer offset is `INVALID_OPERATION`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/compressedTexImage2D)
   */
  compressedTexImage2D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    border: number,
    data: ArrayBufferView<ArrayBufferLike>,
  ): void;
  compressedTexImage2D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    border: number,
    imageSize: number,
    offset: number,
  ): void;
  compressedTexImage2D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    border: number,
    srcData: ArrayBufferView<ArrayBufferLike>,
    srcOffset?: number,
    srcLengthOverride?: number,
  ): void;
  /**
   * A pixel-unpack buffer offset is `INVALID_OPERATION`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/compressedTexSubImage2D)
   */
  compressedTexSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    width: number,
    height: number,
    format: number,
    data: ArrayBufferView<ArrayBufferLike>,
  ): void;
  compressedTexSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    width: number,
    height: number,
    format: number,
    imageSize: number,
    offset: number,
  ): void;
  compressedTexSubImage2D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    width: number,
    height: number,
    format: number,
    srcData: ArrayBufferView<ArrayBufferLike>,
    srcOffset?: number,
    srcLengthOverride?: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/generateMipmap)
   */
  generateMipmap(target: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/blendFunc)
   */
  blendFunc(sfactor: number, dfactor: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/blendFuncSeparate)
   */
  blendFuncSeparate(
    srcRGB: number,
    dstRGB: number,
    srcAlpha: number,
    dstAlpha: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/blendEquation)
   */
  blendEquation(mode: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/blendEquationSeparate)
   */
  blendEquationSeparate(modeRGB: number, modeAlpha: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/blendColor)
   */
  blendColor(red: number, green: number, blue: number, alpha: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/depthFunc)
   */
  depthFunc(func: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/depthMask)
   */
  depthMask(flag: boolean): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/stencilFunc)
   */
  stencilFunc(func: number, ref: number, mask: number): void;
  /**
   * When both faces are rasterized, the front reference and masks are used.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/stencilFuncSeparate)
   */
  stencilFuncSeparate(
    face: number,
    func: number,
    ref: number,
    mask: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/stencilMask)
   */
  stencilMask(mask: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/stencilMaskSeparate)
   */
  stencilMaskSeparate(face: number, mask: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/stencilOp)
   */
  stencilOp(fail: number, zfail: number, zpass: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/stencilOpSeparate)
   */
  stencilOpSeparate(
    face: number,
    fail: number,
    zfail: number,
    zpass: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/cullFace)
   */
  cullFace(mode: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/frontFace)
   */
  frontFace(mode: number): void;
  /**
   * The value is stored. The raster width stays 1.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/lineWidth)
   */
  lineWidth(width: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/createFramebuffer)
   */
  createFramebuffer(): WebGLFramebuffer | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bindFramebuffer)
   */
  bindFramebuffer(target: number, framebuffer: WebGLFramebuffer | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/deleteFramebuffer)
   */
  deleteFramebuffer(framebuffer: WebGLFramebuffer | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isFramebuffer)
   */
  isFramebuffer(framebuffer: WebGLFramebuffer | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/framebufferTexture2D)
   */
  framebufferTexture2D(
    target: number,
    attachment: number,
    textarget: number,
    texture: WebGLTexture | null,
    level: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/framebufferRenderbuffer)
   */
  framebufferRenderbuffer(
    target: number,
    attachment: number,
    renderbuffertarget: number,
    renderbuffer: WebGLRenderbuffer | null,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/checkFramebufferStatus)
   */
  checkFramebufferStatus(target: number): number;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/createRenderbuffer)
   */
  createRenderbuffer(): WebGLRenderbuffer | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/bindRenderbuffer)
   */
  bindRenderbuffer(
    target: number,
    renderbuffer: WebGLRenderbuffer | null,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/deleteRenderbuffer)
   */
  deleteRenderbuffer(renderbuffer: WebGLRenderbuffer | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/isRenderbuffer)
   */
  isRenderbuffer(renderbuffer: WebGLRenderbuffer | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/renderbufferStorage)
   */
  renderbufferStorage(
    target: number,
    internalformat: number,
    width: number,
    height: number,
  ): void;
  /**
   * The near and far values are stored. They do not change window depth.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/depthRange)
   */
  depthRange(zNear: number, zFar: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getBufferParameter) */
  getBufferParameter(target: number, pname: number): any;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getFramebufferAttachmentParameter) */
  getFramebufferAttachmentParameter(
    target: number,
    attachment: number,
    pname: number,
  ): any;
  /**
   * Component sizes are the GPU storage. `RGBA4`, `RGB565`, and `RGB5_A1` are
   * 8 bits per channel. A depth format is 24 bits. `STENCIL_INDEX8` is 24
   * depth bits and 8 stencil bits.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getRenderbufferParameter)
   */
  getRenderbufferParameter(target: number, pname: number): any;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getShaderPrecisionFormat) */
  getShaderPrecisionFormat(
    shadertype: number,
    precisiontype: number,
  ): WebGLShaderPrecisionFormat | null;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getShaderSource) */
  getShaderSource(shader: WebGLShader): string | null;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getTexParameter) */
  getTexParameter(target: number, pname: number): any;
  /**
   * An integer uniform is the stored number.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getUniform)
   */
  getUniform(
    program: WebGLProgram,
    location: WebGLUniformLocation,
  ): any;
  /**
   * The hint is stored. It does not change mipmap quality.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/hint)
   */
  hint(target: number, mode: number): void;
  /**
   * The factor and units are stored. They do not change fragments.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/polygonOffset)
   */
  polygonOffset(factor: number, units: number): void;
  /**
   * The value and invert flag are stored. They do not change fragments.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/sampleCoverage)
   */
  sampleCoverage(value: number, invert: boolean): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/texParameter) */
  texParameterf(target: number, pname: number, param: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/validateProgram) */
  validateProgram(program: WebGLProgram): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib1f(index: number, x: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib1fv(
    index: number,
    values: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib2f(index: number, x: number, y: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib2fv(
    index: number,
    values: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib3f(index: number, x: number, y: number, z: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib3fv(
    index: number,
    values: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/vertexAttrib) */
  vertexAttrib4fv(
    index: number,
    values: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * Row 0 is the bottom of the WebGL framebuffer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/readPixels)
   */
  readPixels(
    x: number,
    y: number,
    width: number,
    height: number,
    format: number,
    type: number,
    pixels: Uint8Array | Uint8ClampedArray,
  ): void;
  /**
   * The extensions this context can enable, or `null` when the context is lost.
   *
   * A WebGL 2 context omits a name the specification moved into core.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getSupportedExtensions)
   */
  getSupportedExtensions(): string[] | null;
  /**
   * The same object for a repeated name. `null` when the name is unknown or
   * the context is lost.
   *
   * On WebGL 2, a name that the specification moved into core returns `null`
   * and is absent from `getSupportedExtensions`. The feature works without
   * calling `getExtension`. Those names are `ANGLE_instanced_arrays`,
   * `EXT_blend_minmax`, `EXT_color_buffer_half_float`, `EXT_frag_depth`,
   * `EXT_shader_texture_lod`, `EXT_sRGB`, `OES_element_index_uint`,
   * `OES_fbo_render_mipmap`, `OES_standard_derivatives`, `OES_texture_float`,
   * `OES_texture_half_float`, `OES_texture_half_float_linear`,
   * `OES_vertex_array_object`, `WEBGL_depth_texture`, and `WEBGL_draw_buffers`.
   * `OES_texture_float` is core only when the device can filter 32-bit float.
   * `WEBGL_color_buffer_float` returns `null` on WebGL 2. That context uses
   * `EXT_color_buffer_float`. `OES_texture_float_linear` and `EXT_float_blend`
   * stay extensions, and they are absent when the device cannot filter or
   * blend 32-bit float. Compressed-texture extensions and
   * `EXT_texture_filter_anisotropic` are absent when the device lacks that
   * feature. `OVR_multiview2` and `WEBGL_compressed_texture_pvrtc` are not
   * supported and return `null`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getExtension)
   */
  getExtension(
    extensionName: "ANGLE_instanced_arrays",
  ): ANGLE_instanced_arrays | null;
  getExtension(extensionName: "EXT_blend_minmax"): EXT_blend_minmax | null;
  getExtension(
    extensionName: "EXT_color_buffer_float",
  ): EXT_color_buffer_float | null;
  getExtension(
    extensionName: "EXT_color_buffer_half_float",
  ): EXT_color_buffer_half_float | null;
  getExtension(extensionName: "EXT_float_blend"): EXT_float_blend | null;
  getExtension(extensionName: "EXT_frag_depth"): EXT_frag_depth | null;
  getExtension(extensionName: "EXT_sRGB"): EXT_sRGB | null;
  getExtension(
    extensionName: "EXT_shader_texture_lod",
  ): EXT_shader_texture_lod | null;
  getExtension(
    extensionName: "EXT_texture_compression_bptc",
  ): EXT_texture_compression_bptc | null;
  getExtension(
    extensionName: "EXT_texture_compression_rgtc",
  ): EXT_texture_compression_rgtc | null;
  getExtension(
    extensionName: "EXT_texture_filter_anisotropic",
  ): EXT_texture_filter_anisotropic | null;
  getExtension(
    extensionName: "KHR_parallel_shader_compile",
  ): KHR_parallel_shader_compile | null;
  getExtension(
    extensionName: "OES_element_index_uint",
  ): OES_element_index_uint | null;
  getExtension(
    extensionName: "OES_fbo_render_mipmap",
  ): OES_fbo_render_mipmap | null;
  getExtension(
    extensionName: "OES_standard_derivatives",
  ): OES_standard_derivatives | null;
  getExtension(extensionName: "OES_texture_float"): OES_texture_float | null;
  getExtension(
    extensionName: "OES_texture_float_linear",
  ): OES_texture_float_linear | null;
  getExtension(
    extensionName: "OES_texture_half_float",
  ): OES_texture_half_float | null;
  getExtension(
    extensionName: "OES_texture_half_float_linear",
  ): OES_texture_half_float_linear | null;
  getExtension(
    extensionName: "OES_vertex_array_object",
  ): OES_vertex_array_object | null;
  getExtension(
    extensionName: "WEBGL_color_buffer_float",
  ): WEBGL_color_buffer_float | null;
  getExtension(
    extensionName: "WEBGL_compressed_texture_astc",
  ): WEBGL_compressed_texture_astc | null;
  getExtension(
    extensionName: "WEBGL_compressed_texture_etc",
  ): WEBGL_compressed_texture_etc | null;
  getExtension(
    extensionName: "WEBGL_compressed_texture_etc1",
  ): WEBGL_compressed_texture_etc1 | null;
  getExtension(
    extensionName: "WEBGL_compressed_texture_s3tc",
  ): WEBGL_compressed_texture_s3tc | null;
  getExtension(
    extensionName: "WEBGL_compressed_texture_s3tc_srgb",
  ): WEBGL_compressed_texture_s3tc_srgb | null;
  getExtension(
    extensionName: "WEBGL_debug_renderer_info",
  ): WEBGL_debug_renderer_info | null;
  getExtension(
    extensionName: "WEBGL_debug_shaders",
  ): WEBGL_debug_shaders | null;
  getExtension(
    extensionName: "WEBGL_depth_texture",
  ): WEBGL_depth_texture | null;
  getExtension(extensionName: "WEBGL_draw_buffers"): WEBGL_draw_buffers | null;
  getExtension(extensionName: "WEBGL_lose_context"): WEBGL_lose_context | null;
  getExtension(extensionName: "WEBGL_multi_draw"): WEBGL_multi_draw | null;
  getExtension(extensionName: "OVR_multiview2"): null;
  getExtension(extensionName: "WEBGL_compressed_texture_pvrtc"): null;
  getExtension(name: string): any;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGLRenderingContext/getParameter)
   */
  getParameter(pname: number): any;
}

interface WebGLRenderingContext extends WebGLRenderingContextBase {}
declare var WebGLRenderingContext: {
  prototype: WebGLRenderingContext;
  new(): WebGLRenderingContext;
};

/**
 * WebGL 2 context from `getContext("webgl2")`.
 *
 * This interface does not inherit `WebGLRenderingContext`.
 *
 * @throws {@link TypeError} Illegal constructor. Use `getContext("webgl2")`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext)
 */
interface WebGL2RenderingContext extends WebGLRenderingContextBase {
  readonly READ_BUFFER: 0x0C02;
  readonly UNPACK_ROW_LENGTH: 0x0CF2;
  readonly UNPACK_SKIP_ROWS: 0x0CF3;
  readonly UNPACK_SKIP_PIXELS: 0x0CF4;
  readonly PACK_ROW_LENGTH: 0x0D02;
  readonly PACK_SKIP_ROWS: 0x0D03;
  readonly PACK_SKIP_PIXELS: 0x0D04;
  readonly COLOR: 0x1800;
  readonly DEPTH: 0x1801;
  readonly STENCIL: 0x1802;
  readonly RED: 0x1903;
  readonly RGB8: 0x8051;
  readonly RGB10_A2: 0x8059;
  readonly TEXTURE_BINDING_3D: 0x806A;
  readonly UNPACK_SKIP_IMAGES: 0x806D;
  readonly UNPACK_IMAGE_HEIGHT: 0x806E;
  readonly TEXTURE_3D: 0x806F;
  readonly TEXTURE_WRAP_R: 0x8072;
  readonly MAX_3D_TEXTURE_SIZE: 0x8073;
  readonly UNSIGNED_INT_2_10_10_10_REV: 0x8368;
  readonly MAX_ELEMENTS_VERTICES: 0x80E8;
  readonly MAX_ELEMENTS_INDICES: 0x80E9;
  readonly TEXTURE_MIN_LOD: 0x813A;
  readonly TEXTURE_MAX_LOD: 0x813B;
  readonly TEXTURE_BASE_LEVEL: 0x813C;
  readonly TEXTURE_MAX_LEVEL: 0x813D;
  readonly MIN: 0x8007;
  readonly MAX: 0x8008;
  readonly DEPTH_COMPONENT24: 0x81A6;
  readonly MAX_TEXTURE_LOD_BIAS: 0x84FD;
  readonly TEXTURE_COMPARE_MODE: 0x884C;
  readonly TEXTURE_COMPARE_FUNC: 0x884D;
  readonly CURRENT_QUERY: 0x8865;
  readonly QUERY_RESULT: 0x8866;
  readonly QUERY_RESULT_AVAILABLE: 0x8867;
  readonly STREAM_READ: 0x88E1;
  readonly STREAM_COPY: 0x88E2;
  readonly STATIC_READ: 0x88E5;
  readonly STATIC_COPY: 0x88E6;
  readonly DYNAMIC_READ: 0x88E9;
  readonly DYNAMIC_COPY: 0x88EA;
  readonly MAX_DRAW_BUFFERS: 0x8824;
  readonly DRAW_BUFFER0: 0x8825;
  readonly DRAW_BUFFER1: 0x8826;
  readonly DRAW_BUFFER2: 0x8827;
  readonly DRAW_BUFFER3: 0x8828;
  readonly DRAW_BUFFER4: 0x8829;
  readonly DRAW_BUFFER5: 0x882A;
  readonly DRAW_BUFFER6: 0x882B;
  readonly DRAW_BUFFER7: 0x882C;
  readonly DRAW_BUFFER8: 0x882D;
  readonly DRAW_BUFFER9: 0x882E;
  readonly DRAW_BUFFER10: 0x882F;
  readonly DRAW_BUFFER11: 0x8830;
  readonly DRAW_BUFFER12: 0x8831;
  readonly DRAW_BUFFER13: 0x8832;
  readonly DRAW_BUFFER14: 0x8833;
  readonly DRAW_BUFFER15: 0x8834;
  readonly MAX_FRAGMENT_UNIFORM_COMPONENTS: 0x8B49;
  readonly MAX_VERTEX_UNIFORM_COMPONENTS: 0x8B4A;
  readonly FRAGMENT_SHADER_DERIVATIVE_HINT: 0x8B8B;
  readonly SAMPLER_3D: 0x8B5F;
  readonly SAMPLER_2D_SHADOW: 0x8B62;
  readonly FLOAT_MAT2x3: 0x8B65;
  readonly FLOAT_MAT2x4: 0x8B66;
  readonly FLOAT_MAT3x2: 0x8B67;
  readonly FLOAT_MAT3x4: 0x8B68;
  readonly FLOAT_MAT4x2: 0x8B69;
  readonly FLOAT_MAT4x3: 0x8B6A;
  readonly PIXEL_PACK_BUFFER: 0x88EB;
  readonly PIXEL_UNPACK_BUFFER: 0x88EC;
  readonly PIXEL_PACK_BUFFER_BINDING: 0x88ED;
  readonly PIXEL_UNPACK_BUFFER_BINDING: 0x88EF;
  readonly COMPARE_REF_TO_TEXTURE: 0x884E;
  readonly SRGB: 0x8C40;
  readonly SRGB8: 0x8C41;
  readonly SRGB8_ALPHA8: 0x8C43;
  readonly RGBA32F: 0x8814;
  readonly RGB32F: 0x8815;
  readonly RGBA16F: 0x881A;
  readonly RGB16F: 0x881B;
  readonly VERTEX_ATTRIB_ARRAY_INTEGER: 0x88FD;
  readonly MAX_ARRAY_TEXTURE_LAYERS: 0x88FF;
  readonly MIN_PROGRAM_TEXEL_OFFSET: 0x8904;
  readonly MAX_PROGRAM_TEXEL_OFFSET: 0x8905;
  readonly MAX_VARYING_COMPONENTS: 0x8B4B;
  readonly TEXTURE_2D_ARRAY: 0x8C1A;
  readonly TEXTURE_BINDING_2D_ARRAY: 0x8C1D;
  readonly R11F_G11F_B10F: 0x8C3A;
  readonly UNSIGNED_INT_10F_11F_11F_REV: 0x8C3B;
  readonly RGB9_E5: 0x8C3D;
  readonly UNSIGNED_INT_5_9_9_9_REV: 0x8C3E;
  readonly TRANSFORM_FEEDBACK_BUFFER_MODE: 0x8C7F;
  readonly MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS: 0x8C80;
  readonly TRANSFORM_FEEDBACK_VARYINGS: 0x8C83;
  readonly TRANSFORM_FEEDBACK_BUFFER_START: 0x8C84;
  readonly TRANSFORM_FEEDBACK_BUFFER_SIZE: 0x8C85;
  readonly TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN: 0x8C88;
  readonly RASTERIZER_DISCARD: 0x8C89;
  readonly MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS: 0x8C8A;
  readonly MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS: 0x8C8B;
  readonly INTERLEAVED_ATTRIBS: 0x8C8C;
  readonly SEPARATE_ATTRIBS: 0x8C8D;
  readonly TRANSFORM_FEEDBACK_BUFFER: 0x8C8E;
  readonly TRANSFORM_FEEDBACK_BUFFER_BINDING: 0x8C8F;
  readonly RGBA32UI: 0x8D70;
  readonly RGB32UI: 0x8D71;
  readonly RGBA16UI: 0x8D76;
  readonly RGB16UI: 0x8D77;
  readonly RGBA8UI: 0x8D7C;
  readonly RGB8UI: 0x8D7D;
  readonly RGBA32I: 0x8D82;
  readonly RGB32I: 0x8D83;
  readonly RGBA16I: 0x8D88;
  readonly RGB16I: 0x8D89;
  readonly RGBA8I: 0x8D8E;
  readonly RGB8I: 0x8D8F;
  readonly RED_INTEGER: 0x8D94;
  readonly RGB_INTEGER: 0x8D98;
  readonly RGBA_INTEGER: 0x8D99;
  readonly SAMPLER_2D_ARRAY: 0x8DC1;
  readonly SAMPLER_2D_ARRAY_SHADOW: 0x8DC4;
  readonly SAMPLER_CUBE_SHADOW: 0x8DC5;
  readonly UNSIGNED_INT_VEC2: 0x8DC6;
  readonly UNSIGNED_INT_VEC3: 0x8DC7;
  readonly UNSIGNED_INT_VEC4: 0x8DC8;
  readonly INT_SAMPLER_2D: 0x8DCA;
  readonly INT_SAMPLER_3D: 0x8DCB;
  readonly INT_SAMPLER_CUBE: 0x8DCC;
  readonly INT_SAMPLER_2D_ARRAY: 0x8DCF;
  readonly UNSIGNED_INT_SAMPLER_2D: 0x8DD2;
  readonly UNSIGNED_INT_SAMPLER_3D: 0x8DD3;
  readonly UNSIGNED_INT_SAMPLER_CUBE: 0x8DD4;
  readonly UNSIGNED_INT_SAMPLER_2D_ARRAY: 0x8DD7;
  readonly DEPTH_COMPONENT32F: 0x8CAC;
  readonly DEPTH32F_STENCIL8: 0x8CAD;
  readonly FLOAT_32_UNSIGNED_INT_24_8_REV: 0x8DAD;
  readonly FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING: 0x8210;
  readonly FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE: 0x8211;
  readonly FRAMEBUFFER_ATTACHMENT_RED_SIZE: 0x8212;
  readonly FRAMEBUFFER_ATTACHMENT_GREEN_SIZE: 0x8213;
  readonly FRAMEBUFFER_ATTACHMENT_BLUE_SIZE: 0x8214;
  readonly FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE: 0x8215;
  readonly FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE: 0x8216;
  readonly FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE: 0x8217;
  readonly FRAMEBUFFER_DEFAULT: 0x8218;
  readonly UNSIGNED_INT_24_8: 0x84FA;
  readonly DEPTH24_STENCIL8: 0x88F0;
  readonly UNSIGNED_NORMALIZED: 0x8C17;
  readonly DRAW_FRAMEBUFFER_BINDING: 0x8CA6;
  readonly READ_FRAMEBUFFER: 0x8CA8;
  readonly DRAW_FRAMEBUFFER: 0x8CA9;
  readonly READ_FRAMEBUFFER_BINDING: 0x8CAA;
  readonly RENDERBUFFER_SAMPLES: 0x8CAB;
  readonly FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER: 0x8CD4;
  readonly MAX_COLOR_ATTACHMENTS: 0x8CDF;
  readonly COLOR_ATTACHMENT1: 0x8CE1;
  readonly COLOR_ATTACHMENT2: 0x8CE2;
  readonly COLOR_ATTACHMENT3: 0x8CE3;
  readonly COLOR_ATTACHMENT4: 0x8CE4;
  readonly COLOR_ATTACHMENT5: 0x8CE5;
  readonly COLOR_ATTACHMENT6: 0x8CE6;
  readonly COLOR_ATTACHMENT7: 0x8CE7;
  readonly COLOR_ATTACHMENT8: 0x8CE8;
  readonly COLOR_ATTACHMENT9: 0x8CE9;
  readonly COLOR_ATTACHMENT10: 0x8CEA;
  readonly COLOR_ATTACHMENT11: 0x8CEB;
  readonly COLOR_ATTACHMENT12: 0x8CEC;
  readonly COLOR_ATTACHMENT13: 0x8CED;
  readonly COLOR_ATTACHMENT14: 0x8CEE;
  readonly COLOR_ATTACHMENT15: 0x8CEF;
  readonly FRAMEBUFFER_INCOMPLETE_MULTISAMPLE: 0x8D56;
  readonly MAX_SAMPLES: 0x8D57;
  readonly HALF_FLOAT: 0x140B;
  readonly RG: 0x8227;
  readonly RG_INTEGER: 0x8228;
  readonly R8: 0x8229;
  readonly RG8: 0x822B;
  readonly R16F: 0x822D;
  readonly R32F: 0x822E;
  readonly RG16F: 0x822F;
  readonly RG32F: 0x8230;
  readonly R8I: 0x8231;
  readonly R8UI: 0x8232;
  readonly R16I: 0x8233;
  readonly R16UI: 0x8234;
  readonly R32I: 0x8235;
  readonly R32UI: 0x8236;
  readonly RG8I: 0x8237;
  readonly RG8UI: 0x8238;
  readonly RG16I: 0x8239;
  readonly RG16UI: 0x823A;
  readonly RG32I: 0x823B;
  readonly RG32UI: 0x823C;
  readonly VERTEX_ARRAY_BINDING: 0x85B5;
  readonly R8_SNORM: 0x8F94;
  readonly RG8_SNORM: 0x8F95;
  readonly RGB8_SNORM: 0x8F96;
  readonly RGBA8_SNORM: 0x8F97;
  readonly SIGNED_NORMALIZED: 0x8F9C;
  readonly COPY_READ_BUFFER: 0x8F36;
  readonly COPY_WRITE_BUFFER: 0x8F37;
  readonly COPY_READ_BUFFER_BINDING: 0x8F36;
  readonly COPY_WRITE_BUFFER_BINDING: 0x8F37;
  readonly UNIFORM_BUFFER: 0x8A11;
  readonly UNIFORM_BUFFER_BINDING: 0x8A28;
  readonly UNIFORM_BUFFER_START: 0x8A29;
  readonly UNIFORM_BUFFER_SIZE: 0x8A2A;
  readonly MAX_VERTEX_UNIFORM_BLOCKS: 0x8A2B;
  readonly MAX_FRAGMENT_UNIFORM_BLOCKS: 0x8A2D;
  readonly MAX_COMBINED_UNIFORM_BLOCKS: 0x8A2E;
  readonly MAX_UNIFORM_BUFFER_BINDINGS: 0x8A2F;
  readonly MAX_UNIFORM_BLOCK_SIZE: 0x8A30;
  readonly MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS: 0x8A31;
  readonly MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS: 0x8A33;
  readonly UNIFORM_BUFFER_OFFSET_ALIGNMENT: 0x8A34;
  readonly ACTIVE_UNIFORM_BLOCKS: 0x8A36;
  readonly UNIFORM_TYPE: 0x8A37;
  readonly UNIFORM_SIZE: 0x8A38;
  readonly UNIFORM_BLOCK_INDEX: 0x8A3A;
  readonly UNIFORM_OFFSET: 0x8A3B;
  readonly UNIFORM_ARRAY_STRIDE: 0x8A3C;
  readonly UNIFORM_MATRIX_STRIDE: 0x8A3D;
  readonly UNIFORM_IS_ROW_MAJOR: 0x8A3E;
  readonly UNIFORM_BLOCK_BINDING: 0x8A3F;
  readonly UNIFORM_BLOCK_DATA_SIZE: 0x8A40;
  readonly UNIFORM_BLOCK_ACTIVE_UNIFORMS: 0x8A42;
  readonly UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES: 0x8A43;
  readonly UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER: 0x8A44;
  readonly UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER: 0x8A46;
  readonly INVALID_INDEX: 0xFFFFFFFF;
  readonly MAX_VERTEX_OUTPUT_COMPONENTS: 0x9122;
  readonly MAX_FRAGMENT_INPUT_COMPONENTS: 0x9125;
  readonly MAX_SERVER_WAIT_TIMEOUT: 0x9111;
  readonly OBJECT_TYPE: 0x9112;
  readonly SYNC_CONDITION: 0x9113;
  readonly SYNC_STATUS: 0x9114;
  readonly SYNC_FLAGS: 0x9115;
  readonly SYNC_FENCE: 0x9116;
  readonly SYNC_GPU_COMMANDS_COMPLETE: 0x9117;
  readonly UNSIGNALED: 0x9118;
  readonly SIGNALED: 0x9119;
  readonly ALREADY_SIGNALED: 0x911A;
  readonly TIMEOUT_EXPIRED: 0x911B;
  readonly CONDITION_SATISFIED: 0x911C;
  readonly WAIT_FAILED: 0x911D;
  readonly SYNC_FLUSH_COMMANDS_BIT: 0x00000001;
  readonly VERTEX_ATTRIB_ARRAY_DIVISOR: 0x88FE;
  readonly ANY_SAMPLES_PASSED: 0x8C2F;
  readonly ANY_SAMPLES_PASSED_CONSERVATIVE: 0x8D6A;
  readonly SAMPLER_BINDING: 0x8919;
  readonly RGB10_A2UI: 0x906F;
  readonly INT_2_10_10_10_REV: 0x8D9F;
  readonly TRANSFORM_FEEDBACK: 0x8E22;
  readonly TRANSFORM_FEEDBACK_PAUSED: 0x8E23;
  readonly TRANSFORM_FEEDBACK_ACTIVE: 0x8E24;
  readonly TRANSFORM_FEEDBACK_BINDING: 0x8E25;
  readonly TIMEOUT_IGNORED: -1;
  readonly MAX_CLIENT_WAIT_TIMEOUT_WEBGL: 0x9247;
  readonly TEXTURE_IMMUTABLE_FORMAT: 0x912F;
  readonly MAX_ELEMENT_INDEX: 0x8D6B;
  readonly TEXTURE_IMMUTABLE_LEVELS: 0x82DF;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/createVertexArray)
   */
  createVertexArray(): WebGLVertexArrayObject | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/bindVertexArray)
   */
  bindVertexArray(array: WebGLVertexArrayObject | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/deleteVertexArray)
   */
  deleteVertexArray(array: WebGLVertexArrayObject | null): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/isVertexArray)
   */
  isVertexArray(array: WebGLVertexArrayObject | null): boolean;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/drawArraysInstanced)
   */
  drawArraysInstanced(
    mode: number,
    first: number,
    count: number,
    instanceCount: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/drawElementsInstanced)
   */
  drawElementsInstanced(
    mode: number,
    count: number,
    type: number,
    offset: number,
    instanceCount: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/vertexAttribDivisor)
   */
  vertexAttribDivisor(index: number, divisor: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/vertexAttribI4i)
   */
  vertexAttribI4i(
    index: number,
    x: number,
    y: number,
    z: number,
    w: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/vertexAttribI4iv)
   */
  vertexAttribI4iv(
    index: number,
    values: Int32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/vertexAttribI4ui)
   */
  vertexAttribI4ui(
    index: number,
    x: number,
    y: number,
    z: number,
    w: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/vertexAttribI4uiv)
   */
  vertexAttribI4uiv(
    index: number,
    values: Uint32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getUniformBlockIndex)
   */
  getUniformBlockIndex(program: WebGLProgram, uniformBlockName: string): number;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformBlockBinding)
   */
  uniformBlockBinding(
    program: WebGLProgram,
    uniformBlockIndex: number,
    uniformBlockBinding: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/bindBufferBase)
   */
  bindBufferBase(
    target: number,
    index: number,
    buffer: WebGLBuffer | null,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/bindBufferRange)
   */
  bindBufferRange(
    target: number,
    index: number,
    buffer: WebGLBuffer | null,
    offset: number,
    size: number,
  ): void;
  /**
   * Copies between the bound `ARRAY_BUFFER`, `ELEMENT_ARRAY_BUFFER`, and `UNIFORM_BUFFER`. Any other target is `INVALID_ENUM`. An element-array buffer cannot be copied to or from another target.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/copyBufferSubData)
   */
  copyBufferSubData(
    readTarget: number,
    writeTarget: number,
    readOffset: number,
    writeOffset: number,
    size: number,
  ): void;
  /**
   * Copies bytes from the bound `ARRAY_BUFFER`, `ELEMENT_ARRAY_BUFFER`, or `UNIFORM_BUFFER` into an `ArrayBufferView`. Any other target is `INVALID_ENUM`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getBufferSubData)
   */
  getBufferSubData(
    target: number,
    srcByteOffset: number,
    dstBuffer: ArrayBufferView<ArrayBufferLike>,
    dstOffset?: number,
    length?: number,
  ): void;
  /**
   * Attaches one color layer of a 2D-array texture. A 3D texture and a depth image are `INVALID_OPERATION`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/framebufferTextureLayer)
   */
  framebufferTextureLayer(
    target: number,
    attachment: number,
    texture: WebGLTexture | null,
    level: number,
    layer: number,
  ): void;
  /**
   * Checks the target and the attachments and leaves the texels unchanged.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/invalidateFramebuffer)
   */
  invalidateFramebuffer(target: number, attachments: number[]): void;
  /**
   * Checks the target and the attachments and leaves the texels unchanged.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/invalidateSubFramebuffer)
   */
  invalidateSubFramebuffer(
    target: number,
    attachments: number[],
    x: number,
    y: number,
    width: number,
    height: number,
  ): void;
  /**
   * `RENDERBUFFER` and `SAMPLES` return the sample counts among 4, 3, 2, and 1 that the device supports. `DEPTH_STENCIL` returns an empty array. Any other target or pname is `INVALID_ENUM`, and the call returns null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getInternalformatParameter)
   */
  getInternalformatParameter(
    target: number,
    internalformat: number,
    pname: number,
  ): any;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/drawRangeElements)
   */
  drawRangeElements(
    mode: number,
    start: number,
    end: number,
    count: number,
    type: number,
    offset: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform1ui)
   */
  uniform1ui(location: WebGLUniformLocation | null, v0: number): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform2ui)
   */
  uniform2ui(
    location: WebGLUniformLocation | null,
    v0: number,
    v1: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform3ui)
   */
  uniform3ui(
    location: WebGLUniformLocation | null,
    v0: number,
    v1: number,
    v2: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform4ui)
   */
  uniform4ui(
    location: WebGLUniformLocation | null,
    v0: number,
    v1: number,
    v2: number,
    v3: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform1uiv)
   */
  uniform1uiv(
    location: WebGLUniformLocation | null,
    data: Uint32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform2uiv)
   */
  uniform2uiv(
    location: WebGLUniformLocation | null,
    data: Uint32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform3uiv)
   */
  uniform3uiv(
    location: WebGLUniformLocation | null,
    data: Uint32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniform4uiv)
   */
  uniform4uiv(
    location: WebGLUniformLocation | null,
    data: Uint32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformMatrix2x3fv)
   */
  uniformMatrix2x3fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformMatrix2x4fv)
   */
  uniformMatrix2x4fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformMatrix3x2fv)
   */
  uniformMatrix3x2fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformMatrix3x4fv)
   */
  uniformMatrix3x4fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformMatrix4x2fv)
   */
  uniformMatrix4x2fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/uniformMatrix4x3fv)
   */
  uniformMatrix4x3fv(
    location: WebGLUniformLocation | null,
    transpose: boolean,
    data: Float32Array<ArrayBufferLike> | number[],
  ): void;
  /**
   * Reads one of the eight uniform-buffer slots. Any other target is `INVALID_ENUM`. An index of 8 or more is `INVALID_VALUE`, and the call returns null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getIndexedParameter)
   */
  getIndexedParameter(target: number, index: number): any;
  /**
   * Returns a `Uint32Array`. A missing name is `INVALID_INDEX`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getUniformIndices)
   */
  getUniformIndices(
    program: WebGLProgram,
    uniformNames: string[],
  ): Uint32Array<ArrayBuffer> | null;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getActiveUniformBlockName)
   */
  getActiveUniformBlockName(
    program: WebGLProgram,
    uniformBlockIndex: number,
  ): string | null;
  /**
   * Returns the binding, the active-uniform count, the active-uniform indices, and the name length. The data size and the stage-reference pnames are `INVALID_ENUM`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getActiveUniformBlockParameter)
   */
  getActiveUniformBlockParameter(
    program: WebGLProgram,
    uniformBlockIndex: number,
    pname: number,
  ): any;
  /**
   * Returns the type, the size, the name length, the block index, and row-major, which is 0. Offset and stride pnames are `INVALID_ENUM`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getActiveUniforms)
   */
  getActiveUniforms(
    program: WebGLProgram,
    uniformIndices: number[],
    pname: number,
  ): any;
  /**
   * Stores an integer fetch. `FLOAT` and `HALF_FLOAT` are `INVALID_ENUM`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/vertexAttribIPointer)
   */
  vertexAttribIPointer(
    index: number,
    size: number,
    type: number,
    stride: number,
    offset: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/texStorage2D)
   */
  texStorage2D(
    target: number,
    levels: number,
    internalformat: number,
    width: number,
    height: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/texStorage3D)
   */
  texStorage3D(
    target: number,
    levels: number,
    internalformat: number,
    width: number,
    height: number,
    depth: number,
  ): void;
  /**
   * An `OffscreenCanvas`, a `Yuzuko.WindowSurface`, an `ImageData`, an `ImageBitmap`, or a `VideoFrame` uploads that bitmap as one image. A detached source throws `InvalidStateError`. A call with too few arguments throws `TypeError`.
   *
   * @throws {@link DOMException} `InvalidStateError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/texImage3D)
   */
  texImage3D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    depth: number,
    border: number,
    format: number,
    type: number,
    source:
      | OffscreenCanvas
      | Yuzuko.WindowSurface
      | ImageData
      | ImageBitmap
      | VideoFrame,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/texImage3D)
   */
  texImage3D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    depth: number,
    border: number,
    format: number,
    type: number,
    pixels: ArrayBufferView | null,
  ): void;
  /**
   * An `OffscreenCanvas`, a `Yuzuko.WindowSurface`, an `ImageData`, an `ImageBitmap`, or a `VideoFrame` uploads that bitmap as one image. A detached source throws `InvalidStateError`. A call with too few arguments throws `TypeError`.
   *
   * @throws {@link DOMException} `InvalidStateError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/texSubImage3D)
   */
  texSubImage3D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    zoffset: number,
    width: number,
    height: number,
    depth: number,
    format: number,
    type: number,
    source:
      | OffscreenCanvas
      | Yuzuko.WindowSurface
      | ImageData
      | ImageBitmap
      | VideoFrame,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/texSubImage3D)
   */
  texSubImage3D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    zoffset: number,
    width: number,
    height: number,
    depth: number,
    format: number,
    type: number,
    pixels: ArrayBufferView,
  ): void;
  /**
   * A half-float, float, depth, or compressed destination records `INVALID_OPERATION`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/copyTexSubImage3D)
   */
  copyTexSubImage3D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    zoffset: number,
    x: number,
    y: number,
    width: number,
    height: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/blitFramebuffer)
   */
  blitFramebuffer(
    srcX0: number,
    srcY0: number,
    srcX1: number,
    srcY1: number,
    dstX0: number,
    dstY0: number,
    dstX1: number,
    dstY1: number,
    mask: number,
    filter: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/drawBuffers)
   */
  drawBuffers(buffers: number[]): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/renderbufferStorageMultisample)
   */
  renderbufferStorageMultisample(
    target: number,
    samples: number,
    internalformat: number,
    width: number,
    height: number,
  ): void;
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/readBuffer)
   */
  readBuffer(src: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/createSampler) */
  createSampler(): WebGLSampler;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/bindSampler) */
  bindSampler(unit: number, sampler: WebGLSampler | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/deleteSampler) */
  deleteSampler(sampler: WebGLSampler | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/isSampler) */
  isSampler(sampler: WebGLSampler | null): boolean;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/samplerParameteri) */
  samplerParameteri(sampler: WebGLSampler, pname: number, param: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/samplerParameterf) */
  samplerParameterf(sampler: WebGLSampler, pname: number, param: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getSamplerParameter) */
  getSamplerParameter(sampler: WebGLSampler, pname: number): any;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/fenceSync) */
  fenceSync(condition: number, flags: number): WebGLSync | null;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/clientWaitSync) */
  clientWaitSync(sync: WebGLSync, flags: number, timeout: number): number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/waitSync) */
  waitSync(sync: WebGLSync, flags: number, timeout: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/deleteSync) */
  deleteSync(sync: WebGLSync | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/isSync) */
  isSync(sync: WebGLSync | null): boolean;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getSyncParameter) */
  getSyncParameter(sync: WebGLSync, pname: number): any;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/clearBufferfv) */
  clearBufferfv(
    buffer: number,
    drawbuffer: number,
    values: Float32Array<ArrayBufferLike> | number[],
    srcOffset?: number,
  ): void;
  clearBufferfv(
    buffer: number,
    drawbuffer: number,
    values: Iterable<number>,
    srcOffset?: number,
  ): void;
  /**
   * A stencil clear uses the front stencil write mask for both faces.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/clearBufferiv)
   */
  clearBufferiv(
    buffer: number,
    drawbuffer: number,
    values: Int32Array<ArrayBufferLike> | number[],
    srcOffset?: number,
  ): void;
  clearBufferiv(
    buffer: number,
    drawbuffer: number,
    values: Iterable<number>,
    srcOffset?: number,
  ): void;
  /**
   * A stencil clear uses the front stencil write mask for both faces.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/clearBufferuiv)
   */
  clearBufferuiv(
    buffer: number,
    drawbuffer: number,
    values: Uint32Array<ArrayBufferLike> | number[],
    srcOffset?: number,
  ): void;
  clearBufferuiv(
    buffer: number,
    drawbuffer: number,
    values: Iterable<number>,
    srcOffset?: number,
  ): void;
  /**
   * A stencil clear uses the front stencil write mask for both faces.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/clearBufferfi)
   */
  clearBufferfi(
    buffer: number,
    drawbuffer: number,
    depth: number,
    stencil: number,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getFragDataLocation) */
  getFragDataLocation(program: WebGLProgram, name: string): number;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/createQuery) */
  createQuery(): WebGLQuery;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/deleteQuery) */
  deleteQuery(query: WebGLQuery | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/isQuery) */
  isQuery(query: WebGLQuery | null): boolean;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/beginQuery) */
  beginQuery(target: number, query: WebGLQuery): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/endQuery) */
  endQuery(target: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getQuery) */
  getQuery(target: number, pname: number): WebGLQuery | null;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getQueryParameter) */
  getQueryParameter(query: WebGLQuery, pname: number): any;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/createTransformFeedback) */
  createTransformFeedback(): WebGLTransformFeedback;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/deleteTransformFeedback) */
  deleteTransformFeedback(tf: WebGLTransformFeedback | null): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/isTransformFeedback) */
  isTransformFeedback(tf: WebGLTransformFeedback | null): boolean;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/bindTransformFeedback) */
  bindTransformFeedback(
    target: number,
    tf: WebGLTransformFeedback | null,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/beginTransformFeedback) */
  beginTransformFeedback(primitiveMode: number): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/endTransformFeedback) */
  endTransformFeedback(): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/pauseTransformFeedback) */
  pauseTransformFeedback(): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/resumeTransformFeedback) */
  resumeTransformFeedback(): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/transformFeedbackVaryings) */
  transformFeedbackVaryings(
    program: WebGLProgram,
    varyings: string[],
    bufferMode: number,
  ): void;
  transformFeedbackVaryings(
    program: WebGLProgram,
    varyings: Iterable<string>,
    bufferMode: number,
  ): void;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/getTransformFeedbackVarying) */
  getTransformFeedbackVarying(
    program: WebGLProgram,
    index: number,
  ): WebGLActiveInfo | null;
  /**
   * A pixel-unpack buffer offset is `INVALID_OPERATION`. `TEXTURE_3D` of BC or ASTC is `INVALID_OPERATION` unless the device enabled the matching sliced-3D feature. ETC2 has no 3D image.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/compressedTexImage3D)
   */
  compressedTexImage3D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    depth: number,
    border: number,
    imageSize: number,
    offset: number,
  ): void;
  compressedTexImage3D(
    target: number,
    level: number,
    internalformat: number,
    width: number,
    height: number,
    depth: number,
    border: number,
    srcData: ArrayBufferView<ArrayBufferLike>,
    srcOffset?: number,
    srcLengthOverride?: number,
  ): void;
  /**
   * A pixel-unpack buffer offset is `INVALID_OPERATION`. `TEXTURE_3D` of BC or ASTC is `INVALID_OPERATION` unless the device enabled the matching sliced-3D feature. ETC2 has no 3D image.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebGL2RenderingContext/compressedTexSubImage3D)
   */
  compressedTexSubImage3D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    zoffset: number,
    width: number,
    height: number,
    depth: number,
    format: number,
    imageSize: number,
    offset: number,
  ): void;
  compressedTexSubImage3D(
    target: number,
    level: number,
    xoffset: number,
    yoffset: number,
    zoffset: number,
    width: number,
    height: number,
    depth: number,
    format: number,
    srcData: ArrayBufferView<ArrayBufferLike>,
    srcOffset?: number,
    srcLengthOverride?: number,
  ): void;
}
declare var WebGL2RenderingContext: {
  prototype: WebGL2RenderingContext;
  new(): WebGL2RenderingContext;
};

/**
 * The **`GPUCanvasContext`** interface of the WebGPU API represents the WebGPU
 * rendering context of a <canvas> element, returned via an
 * HTMLCanvasElement.getContext() call with a contextType of "webgpu". Available
 * only in secure contexts.
 *
 * `getCurrentTexture` returns the same texture until that surface's rendering
 * update. An {@link OffscreenCanvas} that is not a window surface has no frame.
 * Presentation blits stored texels. A window surface's context exposes that
 * surface as `canvas`.
 *
 * @throws {@link TypeError} Illegal constructor. Use `getContext("webgpu")`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext)
 */
interface GPUCanvasContext {
  /**
   * Always `""`.
   */
  readonly label: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext/canvas) */
  readonly canvas: OffscreenCanvas | Yuzuko.WindowSurface;

  /**
   * `depth32float-stencil8` throws `NotSupportedError` without that feature.
   *
   * @throws {@link DOMException} `NotSupportedError` when a format needs a
   * feature the process device does not have, or when `toneMapping.mode` is
   * `"extended"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext/configure)
   */
  configure(configuration: GPUCanvasConfiguration): void;

  /**
   * `null` before `configure` and after `unconfigure`. Otherwise the stored
   * configuration, with `toneMapping.mode` `"standard"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext/getConfiguration)
   */
  getConfiguration(): GPUCanvasConfiguration | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext/unconfigure) */
  unconfigure(): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext/getCurrentTexture)
   */
  getCurrentTexture(): GPUTexture;
}
declare var GPUCanvasContext: {
  prototype: GPUCanvasContext;
  new(): GPUCanvasContext;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasContext/configure) */
interface GPUCanvasConfiguration {
  device: GPUDevice;
  format: GPUTextureFormat;
  usage?: GPUTextureUsageFlags;
  viewFormats?: GPUTextureFormat[];
  colorSpace?: PredefinedColorSpace;
  alphaMode?: GPUCanvasAlphaMode;
  toneMapping?: GPUCanvasToneMapping;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUCanvasToneMapping) */
interface GPUCanvasToneMapping {
  mode?: GPUCanvasToneMappingMode;
}

type GPUCanvasToneMappingMode = "extended" | "standard";

type GPUImageCopyTexture = {
  texture: GPUTexture;
  mipLevel?: number;
  origin?: GPUOrigin3D;
  aspect?: GPUTextureAspect;
};
type GPUImageCopyBuffer = {
  buffer: GPUBuffer;
  offset?: number;
  bytesPerRow?: number;
  rowsPerImage?: number;
};
type GPUTexelCopyBufferLayout = {
  offset?: number;
  bytesPerRow?: number;
  rowsPerImage?: number;
};
type GPUTexelCopyBufferInfo = GPUImageCopyBuffer;
type GPUTexelCopyTextureInfo = GPUImageCopyTexture;

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUBufferUsage) */
declare const GPUBufferUsage: {
  readonly MAP_READ: 0x0001;
  readonly MAP_WRITE: 0x0002;
  readonly COPY_SRC: 0x0004;
  readonly COPY_DST: 0x0008;
  readonly INDEX: 0x0010;
  readonly VERTEX: 0x0020;
  readonly UNIFORM: 0x0040;
  readonly STORAGE: 0x0080;
  readonly INDIRECT: 0x0100;
  readonly QUERY_RESOLVE: 0x0200;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUTextureUsage) */
declare const GPUTextureUsage: {
  readonly COPY_SRC: 0x01;
  readonly COPY_DST: 0x02;
  readonly TEXTURE_BINDING: 0x04;
  readonly STORAGE_BINDING: 0x08;
  readonly RENDER_ATTACHMENT: 0x10;
  readonly TRANSIENT_ATTACHMENT: 0x20;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUShaderStage) */
declare const GPUShaderStage: {
  readonly VERTEX: 0x1;
  readonly FRAGMENT: 0x2;
  readonly COMPUTE: 0x4;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUColorWrite) */
declare const GPUColorWrite: {
  readonly RED: 0x1;
  readonly GREEN: 0x2;
  readonly BLUE: 0x4;
  readonly ALPHA: 0x8;
  readonly ALL: 0xf;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GPUMapMode) */
declare const GPUMapMode: {
  readonly READ: 0x0001;
  readonly WRITE: 0x0002;
};

/**
 * Omitted and `"default"` are 128 frames. Realtime `"hardware"` uses the output
 * device's buffer size on macOS, and 128 on Windows and Linux.
 */
type AudioRenderSizeHint = "default" | "hardware" | number;

type AudioSinkType = "none";

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioSinkOptions)
 */
interface AudioSinkOptions {
  type: AudioSinkType;
}

/**
 * Returned by {@link AudioContext.sinkId} when no device is selected. Each read
 * allocates a new object.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioSinkInfo)
 */
interface AudioSinkInfo {
  readonly type: AudioSinkType;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/AudioContext)
 */
interface AudioContextOptions {
  sampleRate?: number;
  latencyHint?: AudioContextLatencyCategory | number;
  renderSizeHint?: AudioRenderSizeHint;
  sinkId?: string | AudioSinkOptions;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext/OfflineAudioContext)
 */
interface OfflineAudioContextOptions {
  numberOfChannels?: number;
  length: number;
  sampleRate: number;
  renderSizeHint?: AudioRenderSizeHint;
}

/**
 * The **`BaseAudioContext`** interface of the Web Audio API acts as a base
 * definition for online and offline audio-processing graphs, as represented by
 * AudioContext and OfflineAudioContext respectively. You wouldn't use
 * BaseAudioContext directly — you'd use its features via one of these two
 * inheriting interfaces.
 *
 * There is no secure-context gate. Media-element sources, media-stream nodes,
 * and `ScriptProcessorNode` are absent.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext)
 */
interface BaseAudioContext extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/destination) */
  readonly destination: AudioDestinationNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/sampleRate) */
  readonly sampleRate: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/currentTime) */
  readonly currentTime: number;

  /**
   * The block length chosen by `renderSizeHint`. `baseLatency` is this value
   * divided by `sampleRate`.
   */
  readonly renderQuantumSize: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/state) */
  readonly state: AudioContextState;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/statechange_event) */
  onstatechange: ((this: BaseAudioContext, ev: Event) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/audioWorklet) */
  readonly audioWorklet: AudioWorklet;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/listener) */
  readonly listener: AudioListener;

  /**
   * Decodes WAV, FLAC, MP3, Ogg Vorbis, or Ogg Opus. Ogg Opus becomes an
   * `AudioBuffer` at 48000 Hz. The channel count comes from the Opus header. The
   * `ArrayBuffer` is detached. A panic rejects `InvalidStateError`.
   * The buffer keeps the file's sample rate and is not resampled. A file
   * with more than 32 channels, a rate outside 3000 through 768000 Hz, more
   * than 20000000 frames, or more than 160000000 samples rejects
   * `EncodingError`.
   *
   * @throws {@link TypeError} When `audioData` is not an `ArrayBuffer`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/decodeAudioData)
   */
  decodeAudioData(
    audioData: ArrayBuffer,
    successCallback?: DecodeSuccessCallback | null,
    errorCallback?: DecodeErrorCallback | null,
  ): Promise<AudioBuffer>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when `numberOfChannels`
   * is outside 1 through 32, `length` is outside 1 through 20000000, or
   * `sampleRate` is outside 3000 through 768000.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createBuffer)
   */
  createBuffer(
    numberOfChannels: number,
    length: number,
    sampleRate: number,
  ): AudioBuffer;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createBufferSource) */
  createBufferSource(): AudioBufferSourceNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createConstantSource) */
  createConstantSource(): ConstantSourceNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createGain) */
  createGain(): GainNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createOscillator) */
  createOscillator(): OscillatorNode;

  /**
   * @throws {@link DOMException} `IndexSizeError` when `real` and `imag` have
   * different lengths or fewer than two coefficients.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createPeriodicWave)
   */
  createPeriodicWave(
    real: Float32Array<ArrayBufferLike>,
    imag: Float32Array<ArrayBufferLike>,
    constraints?: PeriodicWaveConstraints,
  ): PeriodicWave;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createAnalyser) */
  createAnalyser(): AnalyserNode;

  /**
   * @throws {@link DOMException} `NotSupportedError` when `maxDelayTime` is
   * not greater than 0 and less than 180.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createDelay)
   */
  createDelay(maxDelayTime?: number): DelayNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createBiquadFilter) */
  createBiquadFilter(): BiquadFilterNode;

  /**
   * @throws {@link TypeError} When a coefficient list is missing.
   * @throws {@link DOMException} `NotSupportedError` when either coefficient
   * list length is outside 1 through 20.
   * @throws {@link DOMException} `InvalidStateError` when every feedforward
   * coefficient is 0 or the first feedback coefficient is 0.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createIIRFilter)
   */
  createIIRFilter(feedforward: number[], feedback: number[]): IIRFilterNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createWaveShaper) */
  createWaveShaper(): WaveShaperNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createPanner) */
  createPanner(): PannerNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createStereoPanner) */
  createStereoPanner(): StereoPannerNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createConvolver) */
  createConvolver(): ConvolverNode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createDynamicsCompressor) */
  createDynamicsCompressor(): DynamicsCompressorNode;

  /**
   * @throws {@link DOMException} `IndexSizeError` when `numberOfInputs` is
   * outside 1 through 32.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createChannelMerger)
   */
  createChannelMerger(numberOfInputs?: number): ChannelMergerNode;

  /**
   * @throws {@link DOMException} `IndexSizeError` when `numberOfOutputs` is
   * outside 1 through 32.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createChannelSplitter)
   */
  createChannelSplitter(numberOfOutputs?: number): ChannelSplitterNode;
}
declare var BaseAudioContext: {
  prototype: BaseAudioContext;
  new(): BaseAudioContext;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BaseAudioContext/createPeriodicWave) */
interface PeriodicWaveConstraints {
  disableNormalization?: boolean;
}

interface AudioTimestamp {
  contextTime?: number;
  performanceTime?: DOMHighResTimeStamp;
}

/**
 * The **`AudioContext`** interface represents an audio-processing graph built
 * from audio modules linked together, each represented by an AudioNode.
 *
 * `currentTime` stays 0 until a source starts. While the context is running
 * it increases with elapsed time, including between playback turns, and it
 * does not step by the playback buffer. `suspend` and `close` park it on
 * the rendered sample position. `resume` continues from that position.
 * Playback opens the device named by `sinkId`.
 * `{ type: "none" }` does not open a device. When no device is open, a timer
 * renders one quantum at a time.
 *
 * @throws {@link DOMException} `NotSupportedError` when `sampleRate` is outside
 * 3000 through 768000, or when `renderSizeHint` is an integer outside 1 through
 * `floor(6 * sampleRate)`.
 * @throws {@link DOMException} `NotFoundError` when `sinkId` names an output
 * device that is not present. `""` does not require a device.
 * @throws {@link TypeError} When `sinkId` is an object whose `type` is not
 * `"none"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext)
 */
interface AudioContext extends BaseAudioContext {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/baseLatency) */
  readonly baseLatency: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/outputLatency) */
  readonly outputLatency: number;

  /**
   * The requested output. `""` is the default device. `{ type: "none" }` does not
   * open a device. Each read of that object allocates a new one.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/sinkId)
   */
  readonly sinkId: string | AudioSinkInfo;

  /**
   * `""` is the default device and `{ type: "none" }` selects no device. A device
   * that is already open stays open until the next start.
   *
   * @throws {@link DOMException} `NotFoundError` when the device name is
   * unknown. The promise rejects and the previous sink stays.
   * @throws {@link TypeError} When `type` is not `"none"`, or when `sinkId`
   * is missing. The promise rejects.
   * @throws {@link DOMException} `InvalidStateError` after `close()`. The
   * promise rejects.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/setSinkId)
   */
  setSinkId(sinkId: string | AudioSinkOptions): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/suspend) */
  suspend(): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/resume) */
  resume(): Promise<void>;

  /**
   * The **`getOutputTimestamp()`** method of the AudioContext interface returns a new AudioTimestamp object containing two audio timestamp values relating to the current audio context.
   *
   * `contextTime` is `currentTime`. `performanceTime` is `performance.now()`.
   * `outputLatency` is not subtracted. The call does not open a device.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/getOutputTimestamp)
   */
  getOutputTimestamp(): AudioTimestamp;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioContext/close) */
  close(): Promise<void>;
}
declare var AudioContext: {
  prototype: AudioContext;
  new(contextOptions?: AudioContextOptions): AudioContext;
};

/**
 * Fired when an {@link OfflineAudioContext} finishes rendering. `renderedBuffer`
 * is the same `AudioBuffer` the `startRendering` promise receives. A zero-delay
 * task dispatches the event before that promise resolves.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioCompletionEvent)
 */
interface OfflineAudioCompletionEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioCompletionEvent/renderedBuffer) */
  readonly renderedBuffer: AudioBuffer;
}
declare var OfflineAudioCompletionEvent: {
  prototype: OfflineAudioCompletionEvent;
  new(
    type: string,
    eventInitDict: OfflineAudioCompletionEventInit,
  ): OfflineAudioCompletionEvent;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioCompletionEvent/OfflineAudioCompletionEvent) */
interface OfflineAudioCompletionEventInit extends EventInit {
  renderedBuffer: AudioBuffer;
}

/**
 * `startRendering` renders on the calling stack. A zero-delay task then
 * dispatches `complete` and resolves with the same buffer.
 *
 * @throws {@link DOMException} `NotSupportedError` for the same channel,
 * length, rate, and `renderSizeHint` limits as {@link BaseAudioContext.createBuffer}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext)
 */
interface OfflineAudioContext extends BaseAudioContext {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext/length) */
  readonly length: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext/oncomplete) */
  oncomplete:
    | ((this: OfflineAudioContext, ev: OfflineAudioCompletionEvent) => any)
    | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext/startRendering) */
  startRendering(): Promise<AudioBuffer>;

  /**
   * Pauses at a render quantum boundary.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext/suspend)
   */
  suspend(suspendTime: number): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OfflineAudioContext/resume) */
  resume(): Promise<void>;
}
declare var OfflineAudioContext: {
  prototype: OfflineAudioContext;
  new(contextOptions: OfflineAudioContextOptions): OfflineAudioContext;
  new(
    numberOfChannels: number,
    length: number,
    sampleRate: number,
  ): OfflineAudioContext;
};

/**
 * PCM samples.
 *
 * @throws {@link DOMException} `NotSupportedError` when the channel count,
 * length, or sample rate is outside the limits documented on
 * {@link BaseAudioContext.createBuffer}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer)
 */
interface AudioBuffer {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/sampleRate) */
  readonly sampleRate: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/length) */
  readonly length: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/duration) */
  readonly duration: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/numberOfChannels) */
  readonly numberOfChannels: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/getChannelData) */
  getChannelData(channel: number): Float32Array<ArrayBuffer>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/copyFromChannel) */
  copyFromChannel(
    destination: Float32Array<ArrayBuffer>,
    channelNumber: number,
    bufferOffset?: number,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/copyToChannel) */
  copyToChannel(
    source: Float32Array<ArrayBuffer>,
    channelNumber: number,
    bufferOffset?: number,
  ): void;
}
declare var AudioBuffer: {
  prototype: AudioBuffer;
  new(options: AudioBufferOptions): AudioBuffer;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBuffer/AudioBuffer) */
interface AudioBufferOptions {
  numberOfChannels?: number;
  length: number;
  sampleRate: number;
}

/**
 * The Web Audio API's **`AudioParam`** interface represents an audio-related
 * parameter, usually a parameter of an AudioNode (such as GainNode.gain).
 *
 * Reading `value` returns the timeline at `currentTime` and does not include
 * samples connected to the parameter. `NaN` is ignored. A ramp with no earlier
 * event throws `InvalidStateError`.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam)
 */
interface AudioParam {
  /**
   * The computed value at `currentTime`. Audio-rate inputs are not included.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/value)
   */
  value: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/defaultValue) */
  readonly defaultValue: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/minValue) */
  readonly minValue: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/maxValue) */
  readonly maxValue: number;

  /**
   * `"a-rate"` or `"k-rate"`.
   *
   * @throws {@link TypeError} When the assigned value is neither.
   * @throws {@link DOMException} `InvalidStateError` when this parameter is
   * k-rate only and the value is `"a-rate"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/automationRate)
   */
  automationRate: AutomationRate;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/setValueAtTime) */
  setValueAtTime(value: number, startTime: number): AudioParam;

  /**
   * Throws `InvalidStateError` when no event is strictly earlier than `endTime`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/linearRampToValueAtTime)
   */
  linearRampToValueAtTime(value: number, endTime: number): AudioParam;

  /**
   * Throws `RangeError` when `value` is not positive or the previous value is not
   * positive, and `InvalidStateError` when no event is strictly earlier.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/exponentialRampToValueAtTime)
   */
  exponentialRampToValueAtTime(value: number, endTime: number): AudioParam;

  /**
   * Throws `RangeError` when `timeConstant` is not positive.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/setTargetAtTime)
   */
  setTargetAtTime(
    target: number,
    startTime: number,
    timeConstant: number,
  ): AudioParam;

  /**
   * Throws `InvalidStateError` when `values` has fewer than two samples or the
   * curve overlaps an event. Throws `RangeError` when `duration` is not positive.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/setValueCurveAtTime)
   */
  setValueCurveAtTime(
    values: Iterable<number>,
    startTime: number,
    duration: number,
  ): AudioParam;

  /**
   * Removes events at or after `cancelTime`. An in-progress curve stays.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/cancelScheduledValues)
   */
  cancelScheduledValues(cancelTime: number): AudioParam;

  /**
   * Holds the value at `cancelTime`. A following ramp is shortened to that time.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParam/cancelAndHoldAtTime)
   */
  cancelAndHoldAtTime(cancelTime: number): AudioParam;
}
declare var AudioParam: {
  prototype: AudioParam;
  new(): AudioParam;
};

/**
 * The **`AudioParamMap`** interface of the Web Audio API represents an iterable and read-only set of multiple audio parameters.
 *
 * @throws {@link TypeError} Illegal constructor.
 * @throws {@link TypeError} When a method's `this` is not an `AudioParamMap`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap)
 */
interface AudioParamMap {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/size) */
  readonly size: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/get) */
  get(name: string): AudioParam | undefined;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/has) */
  has(name: string): boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/forEach) */
  forEach(
    callbackfn: (value: AudioParam, key: string, parent: AudioParamMap) => void,
    thisArg?: any,
  ): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/entries) */
  entries(): IterableIterator<[string, AudioParam]>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/keys) */
  keys(): IterableIterator<string>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap/values) */
  values(): IterableIterator<AudioParam>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioParamMap) */
  [Symbol.iterator](): IterableIterator<[string, AudioParam]>;
}
declare var AudioParamMap: {
  prototype: AudioParamMap;
  new(): AudioParamMap;
};

/**
 * The **`AudioNode`** interface is a generic interface for representing an audio
 * processing module.
 *
 * A node in the audio graph. `connect` to an {@link AudioParam} returns
 * `undefined`. The output index passed to `connect` contributes samples, summed
 * into one channel. `disconnect` with an output index removes only that output.
 * An input index removes only that input.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode)
 */
interface AudioNode extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/context) */
  readonly context: BaseAudioContext;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/numberOfInputs) */
  readonly numberOfInputs: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/numberOfOutputs) */
  readonly numberOfOutputs: number;

  /**
   * @throws {@link DOMException} `NotSupportedError` when the count is 0 or
   * greater than 32, or when this node cannot use that count.
   * @throws {@link DOMException} `IndexSizeError` when the count exceeds the
   * node's maximum and that node reports the limit as an index error.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/channelCount)
   */
  channelCount: number;

  /**
   * An unrecognized value leaves the previous mode.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/channelCountMode)
   */
  channelCountMode: ChannelCountMode;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/channelInterpretation) */
  channelInterpretation: ChannelInterpretation;

  /**
   * @throws {@link DOMException} `InvalidAccessError` when the parameter
   * belongs to a different context.
   * @throws {@link DOMException} `IndexSizeError` when `output` is out of range.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/connect)
   */
  connect(
    destinationNode: AudioNode,
    output?: number,
    input?: number,
  ): AudioNode;
  connect(destinationParam: AudioParam, output?: number): void;

  /**
   * An out-of-range `output` or `input` throws `IndexSizeError` before the
   * connection is checked.
   *
   * @throws {@link DOMException} `IndexSizeError` when `output` or `input` is
   * out of range.
   * @throws {@link DOMException} `InvalidAccessError` when this node is not
   * connected to the destination.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/disconnect)
   */
  disconnect(): void;
  disconnect(output: number): void;
  disconnect(destinationNode: AudioNode): void;
  disconnect(destinationNode: AudioNode, output: number): void;
  disconnect(destinationNode: AudioNode, output: number, input: number): void;
  disconnect(destinationParam: AudioParam): void;
  disconnect(destinationParam: AudioParam, output: number): void;
}
declare var AudioNode: {
  prototype: AudioNode;
  new(): AudioNode;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDestinationNode)
 */
interface AudioDestinationNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDestinationNode/maxChannelCount) */
  readonly maxChannelCount: number;
}
declare var AudioDestinationNode: {
  prototype: AudioDestinationNode;
  new(): AudioDestinationNode;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioScheduledSourceNode)
 */
interface AudioScheduledSourceNode extends AudioNode {
  /**
   * On a realtime context, `when` follows `currentTime`. A `when` later than
   * `currentTime` stays on that clock, so slices scheduled while the render
   * head is paused still meet. While rendering lags and `when` is at or
   * before `currentTime`, the time is measured from the rendered sample
   * position, so a start at `currentTime` plays on the sample being rendered.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioScheduledSourceNode/start)
   */
  start(when?: number): void;

  /**
   * `when` uses the same clock as `start`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioScheduledSourceNode/stop)
   */
  stop(when?: number): void;

  /**
   * A null `AudioBufferSourceNode` buffer fires this during `start()`. Any other
   * stop dispatches the event as a zero-delay task.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioScheduledSourceNode/ended_event)
   */
  onended: ((this: AudioScheduledSourceNode, ev: Event) => any) | null;
}
declare var AudioScheduledSourceNode: {
  prototype: AudioScheduledSourceNode;
  new(): AudioScheduledSourceNode;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GainNode)
 */
interface GainNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GainNode/gain) */
  readonly gain: AudioParam;
}
declare var GainNode: {
  prototype: GainNode;
  new(context: BaseAudioContext, options?: GainOptions): GainNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GainNode/GainNode) */
interface GainOptions extends AudioNodeOptions {
  gain?: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioNode/AudioNode) */
interface AudioNodeOptions {
  channelCount?: number;
  channelCountMode?: ChannelCountMode;
  channelInterpretation?: ChannelInterpretation;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConstantSourceNode)
 */
interface ConstantSourceNode extends AudioScheduledSourceNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConstantSourceNode/offset) */
  readonly offset: AudioParam;
}
declare var ConstantSourceNode: {
  prototype: ConstantSourceNode;
  new(
    context: BaseAudioContext,
    options?: ConstantSourceOptions,
  ): ConstantSourceNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConstantSourceNode/ConstantSourceNode) */
interface ConstantSourceOptions {
  offset?: number;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/OscillatorNode)
 */
interface OscillatorNode extends AudioScheduledSourceNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OscillatorNode/type) */
  type: OscillatorType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OscillatorNode/frequency) */
  readonly frequency: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OscillatorNode/detune) */
  readonly detune: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OscillatorNode/setPeriodicWave) */
  setPeriodicWave(periodicWave: PeriodicWave): void;
}
declare var OscillatorNode: {
  prototype: OscillatorNode;
  new(context: BaseAudioContext, options?: OscillatorOptions): OscillatorNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/OscillatorNode/OscillatorNode) */
interface OscillatorOptions extends AudioNodeOptions {
  type?: OscillatorType;
  frequency?: number;
  detune?: number;
  periodicWave?: PeriodicWave;
}

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode)
 */
interface AudioBufferSourceNode extends AudioScheduledSourceNode {
  /**
   * The **`buffer`** property of the AudioBufferSourceNode interface provides the
   * ability to play back audio using an AudioBuffer as the source of the sound
   * data.
   *
   * Only one non-null assignment is kept. The first non-null assignment is still
   * accepted after `start()`.
   *
   * @throws {@link DOMException} `InvalidStateError` when a non-null buffer
   * is assigned after one has already been set.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/buffer)
   */
  buffer: AudioBuffer | null;

  /**
   * k-rate. Setting `automationRate` to `"a-rate"` throws `InvalidStateError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/playbackRate)
   */
  readonly playbackRate: AudioParam;

  /**
   * k-rate. Setting `automationRate` to `"a-rate"` throws `InvalidStateError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/detune)
   */
  readonly detune: AudioParam;

  /**
   * The **`start()`** method of the AudioBufferSourceNode Interface is used to schedule playback of the audio data contained in the buffer, or to begin playback immediately.
   *
   * `offset` and `duration` are seconds. An omitted `offset` is 0. An omitted
   * `duration` plays through. A negative `when`, `offset`, or `duration` throws
   * `RangeError`. On a realtime context, `when` follows `currentTime`. A
   * `when` later than `currentTime` stays on that clock, so slices scheduled
   * while the render head is paused still meet. While rendering lags and
   * `when` is at or before `currentTime`, the time is measured from the
   * rendered sample position, so a start at `currentTime` plays on the sample
   * being rendered.
   *
   * @throws {@link RangeError} When `when`, `offset`, or `duration` is negative.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/start)
   */
  start(when?: number, offset?: number, duration?: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/loop) */
  loop: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/loopStart) */
  loopStart: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/loopEnd) */
  loopEnd: number;
}
declare var AudioBufferSourceNode: {
  prototype: AudioBufferSourceNode;
  new(
    context: BaseAudioContext,
    options?: AudioBufferSourceOptions,
  ): AudioBufferSourceNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioBufferSourceNode/AudioBufferSourceNode) */
interface AudioBufferSourceOptions {
  buffer?: AudioBuffer | null;
  detune?: number;
  loop?: boolean;
  loopEnd?: number;
  loopStart?: number;
  playbackRate?: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PeriodicWave/PeriodicWave) */
interface PeriodicWaveOptions extends PeriodicWaveConstraints {
  real?: number[] | Float32Array<ArrayBufferLike>;
  imag?: number[] | Float32Array<ArrayBufferLike>;
}

/**
 * Loads worklet processors.
 *
 * The processor realm has {@link WorkletPerformance} and a replaceable
 * `performance`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorklet)
 */
interface AudioWorklet extends EventTarget {
  /**
   * The processor realm does not define `AudioData` or `VideoFrame`. A
   * {@link SharedArrayBuffer} is shared with the peer.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorklet/port)
   */
  readonly port: MessagePort;

  /**
   * Evaluates the fetched source as a module script. `import.meta.url` is
   * that URL. A static import is fetched the same way. A URL already
   * evaluated in this context resolves without running the module again.
   * Dynamic `import()`, `import.defer()`, and `import.source()` reject.
   * Top-level await rejects this promise. `options` are ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorklet/addModule)
   */
  addModule(moduleURL: string | URL, options?: WorkletOptions): Promise<void>;
}
declare var AudioWorklet: {
  prototype: AudioWorklet;
  new(): AudioWorklet;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worklet/addModule) */
interface WorkletOptions {
  credentials?: RequestCredentials;
}

/**
 * The **`AudioWorkletNode`** interface of the Web Audio API represents a base
 * class for a user-defined AudioNode, which can be connected to an audio routing
 * graph along with other nodes. It has an associated AudioWorkletProcessor,
 * which does the actual audio processing in a Web Audio rendering thread.
 * Available only in secure contexts.
 *
 * `process` sees `Float32Array` channels of length `renderQuantumSize`. An empty
 * or duplicate processor name throws `NotSupportedError`. A throw from the
 * processor dispatches `processorerror`.
 *
 * @throws {@link DOMException} `NotSupportedError` when `name` is empty or
 * `outputChannelCount` contains 0 or a count above 32.
 * @throws {@link DOMException} `InvalidStateError` when `name` is not
 * registered.
 * @throws {@link DOMException} `IndexSizeError` when `outputChannelCount`
 * length does not match `numberOfOutputs`.
 * @throws {@link DOMException} `DataCloneError` when `processorOptions` or
 * `parameterData` contains a `SharedArrayBuffer`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorkletNode)
 */
interface AudioWorkletNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorkletNode/port) */
  readonly port: MessagePort;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorkletNode/processorerror_event)
   */
  onprocessorerror: ((this: AudioWorkletNode, ev: ErrorEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorkletNode/parameters) */
  readonly parameters: AudioParamMap;
}
declare var AudioWorkletNode: {
  prototype: AudioWorkletNode;
  new(
    context: BaseAudioContext,
    name: string,
    options?: AudioWorkletNodeOptions,
  ): AudioWorkletNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioWorkletNode/AudioWorkletNode) */
interface AudioWorkletNodeOptions extends AudioNodeOptions {
  numberOfInputs?: number;
  numberOfOutputs?: number;
  outputChannelCount?: number[];
  parameterData?: Record<string, number>;
  processorOptions?: any;
}

/**
 * The listener a `PannerNode` spatializes against.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener)
 */
interface AudioListener {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/positionX) */
  readonly positionX: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/positionY) */
  readonly positionY: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/positionZ) */
  readonly positionZ: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/forwardX) */
  readonly forwardX: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/forwardY) */
  readonly forwardY: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/forwardZ) */
  readonly forwardZ: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/upX) */
  readonly upX: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/upY) */
  readonly upY: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/upZ) */
  readonly upZ: AudioParam;

  /**
   * @throws {TypeError} when a coordinate is not a finite single-precision float.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/setPosition)
   */
  setPosition(x: number, y: number, z: number): void;

  /**
   * @throws {TypeError} when a coordinate is not a finite single-precision float.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioListener/setOrientation)
   */
  setOrientation(
    x: number,
    y: number,
    z: number,
    xUp: number,
    yUp: number,
    zUp: number,
  ): void;
}
declare var AudioListener: {
  prototype: AudioListener;
  new(): AudioListener;
};

/**
 * Delays the input by `delayTime` seconds.
 *
 * @throws {@link DOMException} `NotSupportedError` when `maxDelayTime` is not
 * greater than 0 and less than 180.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DelayNode)
 */
interface DelayNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DelayNode/delayTime) */
  readonly delayTime: AudioParam;
}
declare var DelayNode: {
  prototype: DelayNode;
  new(context: BaseAudioContext, options?: DelayOptions): DelayNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DelayNode/DelayNode) */
interface DelayOptions extends AudioNodeOptions {
  delayTime?: number;
  maxDelayTime?: number;
}

/**
 * An unrecognized `type` in the constructor dictionary throws `TypeError`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode)
 */
interface BiquadFilterNode extends AudioNode {
  /**
   * An unrecognized value leaves the previous type.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/type)
   */
  type: BiquadFilterType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/frequency) */
  readonly frequency: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/detune) */
  readonly detune: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/Q) */
  readonly Q: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/gain) */
  readonly gain: AudioParam;

  /**
   * @throws {@link DOMException} `InvalidAccessError` when the arrays have
   * different lengths.
   * @throws {@link TypeError} When an argument is not a `Float32Array`, or a
   * `Float32Array` is shared.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/getFrequencyResponse)
   */
  getFrequencyResponse(
    frequencyHz: Float32Array<ArrayBuffer>,
    magResponse: Float32Array<ArrayBuffer>,
    phaseResponse: Float32Array<ArrayBuffer>,
  ): void;
}
declare var BiquadFilterNode: {
  prototype: BiquadFilterNode;
  new(
    context: BaseAudioContext,
    options?: BiquadFilterOptions,
  ): BiquadFilterNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/BiquadFilterNode/BiquadFilterNode) */
interface BiquadFilterOptions extends AudioNodeOptions {
  type?: BiquadFilterType;
  frequency?: number;
  detune?: number;
  Q?: number;
  gain?: number;
}

/**
 * @throws {@link TypeError} When `feedforward` or `feedback` is missing.
 * @throws {@link DOMException} `NotSupportedError` when a coefficient list
 * length is outside 1 through 20.
 * @throws {@link DOMException} `InvalidStateError` when every feedforward
 * coefficient is 0 or the first feedback coefficient is 0.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/IIRFilterNode)
 */
interface IIRFilterNode extends AudioNode {
  /**
   * @throws {@link DOMException} `InvalidAccessError` when the arrays have
   * different lengths.
   * @throws {@link TypeError} When an argument is not a `Float32Array`, or a
   * `Float32Array` is shared.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/IIRFilterNode/getFrequencyResponse)
   */
  getFrequencyResponse(
    frequencyHz: Float32Array<ArrayBuffer>,
    magResponse: Float32Array<ArrayBuffer>,
    phaseResponse: Float32Array<ArrayBuffer>,
  ): void;
}
declare var IIRFilterNode: {
  prototype: IIRFilterNode;
  new(context: BaseAudioContext, options: IIRFilterOptions): IIRFilterNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/IIRFilterNode/IIRFilterNode) */
interface IIRFilterOptions extends AudioNodeOptions {
  feedforward: number[];
  feedback: number[];
}

/**
 * Oversampling interpolates from the previous sample, shapes each step, and
 * averages back down. It does not use a half-band filter. An unrecognized
 * `oversample` in the constructor dictionary throws `TypeError`.
 *
 * @throws {@link DOMException} `InvalidStateError` when `curve` has fewer
 * than two values.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WaveShaperNode)
 */
interface WaveShaperNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WaveShaperNode/curve) */
  curve: Float32Array<ArrayBuffer> | null;

  /**
   * An unrecognized value leaves the previous mode.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WaveShaperNode/oversample)
   */
  oversample: OverSampleType;
}
declare var WaveShaperNode: {
  prototype: WaveShaperNode;
  new(context: BaseAudioContext, options?: WaveShaperOptions): WaveShaperNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WaveShaperNode/WaveShaperNode) */
interface WaveShaperOptions extends AudioNodeOptions {
  curve?: number[] | Float32Array<ArrayBufferLike>;
  oversample?: OverSampleType;
}

/**
 * Equal-power stereo pan. The output is stereo.
 *
 * @throws {@link DOMException} `NotSupportedError` when `channelCount` is
 * above 2 or `channelCountMode` is `"max"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/StereoPannerNode)
 */
interface StereoPannerNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/StereoPannerNode/pan) */
  readonly pan: AudioParam;
}
declare var StereoPannerNode: {
  prototype: StereoPannerNode;
  new(
    context: BaseAudioContext,
    options?: StereoPannerOptions,
  ): StereoPannerNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/StereoPannerNode/StereoPannerNode) */
interface StereoPannerOptions extends AudioNodeOptions {
  pan?: number;
}

/**
 * `"equalpower"` uses equal-power gains. `"HRTF"` delays the far ear. The output
 * is stereo.
 *
 * @throws {@link DOMException} `NotSupportedError` when `channelCount` is
 * above 2 or `channelCountMode` is `"max"`.
 * @throws {@link TypeError} When `panningModel` or `distanceModel` is not a
 * supported value.
 * @throws {@link RangeError} When `refDistance` is negative, `maxDistance` is
 * not positive, or `rolloffFactor` is negative.
 * @throws {@link DOMException} `InvalidStateError` when `coneOuterGain` is
 * outside 0 through 1.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode)
 */
interface PannerNode extends AudioNode {
  /**
   * `"equalpower"` or `"HRTF"`.
   *
   * @throws {@link TypeError} When the value is not a supported model.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/panningModel)
   */
  panningModel: PanningModelType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/positionX) */
  readonly positionX: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/positionY) */
  readonly positionY: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/positionZ) */
  readonly positionZ: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/orientationX) */
  readonly orientationX: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/orientationY) */
  readonly orientationY: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/orientationZ) */
  readonly orientationZ: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/distanceModel) */
  distanceModel: DistanceModelType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/refDistance) */
  refDistance: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/maxDistance) */
  maxDistance: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/rolloffFactor) */
  rolloffFactor: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/coneInnerAngle) */
  coneInnerAngle: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/coneOuterAngle) */
  coneOuterAngle: number;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the value is outside
   * 0 through 1.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/coneOuterGain)
   */
  coneOuterGain: number;

  /**
   * @throws {TypeError} when a coordinate is not a finite single-precision float.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/setPosition)
   */
  setPosition(x: number, y: number, z: number): void;

  /**
   * @throws {TypeError} when a coordinate is not a finite single-precision float.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/setOrientation)
   */
  setOrientation(x: number, y: number, z: number): void;
}
declare var PannerNode: {
  prototype: PannerNode;
  new(context: BaseAudioContext, options?: PannerOptions): PannerNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/PannerNode/PannerNode) */
interface PannerOptions extends AudioNodeOptions {
  panningModel?: PanningModelType;
  distanceModel?: DistanceModelType;
  positionX?: number;
  positionY?: number;
  positionZ?: number;
  orientationX?: number;
  orientationY?: number;
  orientationZ?: number;
  refDistance?: number;
  maxDistance?: number;
  rolloffFactor?: number;
  coneInnerAngle?: number;
  coneOuterAngle?: number;
  coneOuterGain?: number;
}

/**
 * A buffer whose sample rate differs from the context is linearly resampled.
 * Changing `normalize` does not rescale until `buffer` is set again.
 *
 * @throws {@link DOMException} `NotSupportedError` when `channelCount` is
 * above 2, `channelCountMode` is `"max"`, or the impulse response has a
 * channel count other than 1, 2, or 4.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConvolverNode)
 */
interface ConvolverNode extends AudioNode {
  /**
   * A buffer whose sample rate differs from the context is linearly
   * resampled to the context rate.
   *
   * @throws {@link DOMException} `NotSupportedError` when the resampled
   * buffer would be longer than 20000000 frames, or the buffer does not have
   * 1, 2, or 4 channels.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConvolverNode/buffer)
   */
  buffer: AudioBuffer | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConvolverNode/normalize) */
  normalize: boolean;
}
declare var ConvolverNode: {
  prototype: ConvolverNode;
  new(context: BaseAudioContext, options?: ConvolverOptions): ConvolverNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ConvolverNode/ConvolverNode) */
interface ConvolverOptions extends AudioNodeOptions {
  buffer?: AudioBuffer | null;
  disableNormalization?: boolean;
}

/**
 * Compression has no look-ahead. `"automatic"` locks `makeupGain`. `reduction`
 * is the last sample of the quantum, in decibels.
 *
 * @throws {@link DOMException} `NotSupportedError` when `channelCount` is
 * above 2 or `channelCountMode` is `"max"`.
 * @throws {@link TypeError} When `makeupGain` is neither a number nor
 * `"automatic"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode)
 */
interface DynamicsCompressorNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/threshold) */
  readonly threshold: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/knee) */
  readonly knee: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/ratio) */
  readonly ratio: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/attack) */
  readonly attack: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/release) */
  readonly release: AudioParam;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the parameter is
   * automatic and a script modifies it.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/makeupGain)
   */
  readonly makeupGain: AudioParam;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/reduction) */
  readonly reduction: number;
}
declare var DynamicsCompressorNode: {
  prototype: DynamicsCompressorNode;
  new(
    context: BaseAudioContext,
    options?: DynamicsCompressorOptions,
  ): DynamicsCompressorNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DynamicsCompressorNode/DynamicsCompressorNode) */
interface DynamicsCompressorOptions extends AudioNodeOptions {
  threshold?: number;
  knee?: number;
  ratio?: number;
  attack?: number;
  release?: number;
  makeupGain?: number | "automatic";
}

/**
 * Pass-through analysis. Time-domain data is a speakers down-mix to mono. An
 * analyser that is not upstream of the destination is still rendered.
 *
 * @throws {@link DOMException} `IndexSizeError` when `fftSize` is not a power
 * of two from 32 through 32768, `minDecibels` is not below `maxDecibels`, or
 * `smoothingTimeConstant` is outside 0 through 1.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode)
 */
interface AnalyserNode extends AudioNode {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/fftSize) */
  fftSize: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/frequencyBinCount) */
  readonly frequencyBinCount: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/minDecibels) */
  minDecibels: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/maxDecibels) */
  maxDecibels: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/smoothingTimeConstant) */
  smoothingTimeConstant: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/getFloatTimeDomainData) */
  getFloatTimeDomainData(array: Float32Array<ArrayBuffer>): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/getByteTimeDomainData) */
  getByteTimeDomainData(array: Uint8Array<ArrayBuffer>): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/getFloatFrequencyData) */
  getFloatFrequencyData(array: Float32Array<ArrayBuffer>): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/getByteFrequencyData) */
  getByteFrequencyData(array: Uint8Array<ArrayBuffer>): void;
}
declare var AnalyserNode: {
  prototype: AnalyserNode;
  new(context: BaseAudioContext, options?: AnalyserOptions): AnalyserNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AnalyserNode/AnalyserNode) */
interface AnalyserOptions extends AudioNodeOptions {
  fftSize?: number;
  minDecibels?: number;
  maxDecibels?: number;
  smoothingTimeConstant?: number;
}

/**
 * One mono input per output channel. `channelCount` stays 1 and
 * `channelCountMode` stays `"explicit"`.
 *
 * @throws {@link DOMException} `IndexSizeError` when `numberOfInputs` is
 * outside 1 through 32.
 * @throws {@link DOMException} `InvalidStateError` when `channelCount` is not
 * 1 or `channelCountMode` is not `"explicit"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ChannelMergerNode)
 */
interface ChannelMergerNode extends AudioNode {}
declare var ChannelMergerNode: {
  prototype: ChannelMergerNode;
  new(
    context: BaseAudioContext,
    options?: ChannelMergerOptions,
  ): ChannelMergerNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ChannelMergerNode/ChannelMergerNode) */
interface ChannelMergerOptions extends AudioNodeOptions {
  numberOfInputs?: number;
}

/**
 * `channelCount` stays equal to `numberOfOutputs`, `channelCountMode` stays
 * `"explicit"`, and `channelInterpretation` stays `"discrete"`.
 *
 * @throws {@link DOMException} `IndexSizeError` when `numberOfOutputs` is
 * outside 1 through 32.
 * @throws {@link DOMException} `InvalidStateError` when `channelCount`,
 * `channelCountMode`, or `channelInterpretation` differs from those locked
 * values.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ChannelSplitterNode)
 */
interface ChannelSplitterNode extends AudioNode {}
declare var ChannelSplitterNode: {
  prototype: ChannelSplitterNode;
  new(
    context: BaseAudioContext,
    options?: ChannelSplitterOptions,
  ): ChannelSplitterNode;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ChannelSplitterNode/ChannelSplitterNode) */
interface ChannelSplitterOptions extends AudioNodeOptions {
  numberOfOutputs?: number;
}

/**
 * Color space of a {@link VideoFrame}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace)
 */
interface VideoColorSpace {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace/fullRange) */
  readonly fullRange: boolean | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace/matrix) */
  readonly matrix: VideoMatrixCoefficients | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace/primaries) */
  readonly primaries: VideoColorPrimaries | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace/transfer) */
  readonly transfer: VideoTransferCharacteristics | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace/toJSON) */
  toJSON(): VideoColorSpaceInit;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoColorSpace/VideoColorSpace) */
interface VideoColorSpaceInit {
  primaries?: VideoColorPrimaries | null;
  transfer?: VideoTransferCharacteristics | null;
  matrix?: VideoMatrixCoefficients | null;
  fullRange?: boolean | null;
}
declare var VideoColorSpace: {
  prototype: VideoColorSpace;
  new(init?: VideoColorSpaceInit): VideoColorSpace;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/VideoFrame) */
interface VideoFrameInit {
  duration?: number;
  timestamp?: number;
  alpha?: AlphaOption;
  visibleRect?: DOMRectInit;
  displayWidth?: number;
  displayHeight?: number;
  /**
   * Clockwise degrees. The exact value is reduced modulo 360, then rounded to the
   * nearest multiple of 90. A tie rounds toward positive infinity. A non-finite
   * value throws `TypeError`.
   */
  rotation?: number;
  /**
   * Mirrors the frame horizontally after `rotation`.
   */
  flip?: boolean;
}

/**
 * Byte layout of one plane.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/PlaneLayout)
 */
interface PlaneLayout {
  offset: number;
  stride: number;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/VideoFrame) */
interface VideoFrameBufferInit {
  format: VideoPixelFormat;
  codedWidth: number;
  codedHeight: number;
  timestamp: number;
  duration?: number;
  layout?: PlaneLayout[];
  visibleRect?: DOMRectInit;
  displayWidth?: number;
  displayHeight?: number;
  colorSpace?: VideoColorSpaceInit;
  /**
   * Clockwise degrees. The exact value is reduced modulo 360, then rounded to the
   * nearest multiple of 90. A tie rounds toward positive infinity. A non-finite
   * value throws `TypeError`.
   */
  rotation?: number;
  /**
   * Mirrors the frame horizontally after `rotation`.
   */
  flip?: boolean;
  /**
   * The constructor copies the pixels and then detaches each buffer. An
   * omitted list detaches nothing.
   */
  transfer?: ArrayBuffer[];
}

/**
 * The **`copyTo()`** method of the VideoFrame interface copies the contents of
 * the VideoFrame to an ArrayBuffer.
 *
 * `format` may be the source format or `RGBA`, `BGRA`, `RGBX`, or `BGRX`.
 * Another format rejects `NotSupportedError`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/copyTo)
 */
interface VideoFrameCopyToOptions {
  rect?: DOMRectInit;
  layout?: PlaneLayout[];
  format?: VideoPixelFormat;
  colorSpace?: PredefinedColorSpace;
}

/**
 * Members of a {@link VideoFrame} from the VideoFrame Metadata Registry. This
 * runtime records none, so {@link VideoFrame.metadata} returns an empty object.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/metadata)
 */
interface VideoFrameMetadata {}

/**
 * The **`VideoFrame`** interface of the Web Codecs API represents a frame of a
 * video.
 *
 * `new VideoFrame(image)` copies an `ImageBitmap`, an `OffscreenCanvas`, or
 * another `VideoFrame`. `rotation` snaps to a multiple of 90. `metadata()`
 * returns an empty object. Stored 10-bit and 12-bit formats are `I420P10`,
 * `I420P12`, `I422P10`, `I422P12`, `I444P10`, and `I444P12`.
 *
 * @throws {@link TypeError} when an argument is missing or invalid, including
 * a non-finite `rotation`.
 * @throws {@link DOMException} `NotSupportedError` for a pixel format this
 * runtime does not store. Stored 10-bit and 12-bit formats are `I420P10`,
 * `I420P12`, `I422P10`, `I422P12`, `I444P10`, and `I444P12`. Samples are
 * little-endian and the low bits are significant. `I422A`, `I444A`, and the
 * 10-bit and 12-bit alpha formats are not stored. `VideoPixelFormat` matches
 * TypeScript's DOM alias and does not list those stored names yet.
 * @throws {@link DOMException} `InvalidStateError` when the source image or
 * canvas is closed or has no pixels.
 * @throws {@link DOMException} `DataCloneError` when a closed frame is cloned, or
 * when `transfer` lists the same buffer twice, a buffer that is already
 * detached, or a buffer that cannot be detached. A thrown constructor detaches
 * nothing.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame)
 */
interface VideoFrame {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/format)
   */
  readonly format: VideoPixelFormat | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/colorSpace) */
  readonly colorSpace: VideoColorSpace;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/codedWidth) */
  readonly codedWidth: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/codedHeight) */
  readonly codedHeight: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/displayWidth) */
  readonly displayWidth: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/displayHeight) */
  readonly displayHeight: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/rotation) */
  readonly rotation: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/flip) */
  readonly flip: boolean;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/visibleRect)
   */
  readonly visibleRect: DOMRectReadOnly | null;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/codedRect)
   */
  readonly codedRect: DOMRectReadOnly | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/timestamp) */
  readonly timestamp: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/duration) */
  readonly duration: number | null;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the frame is closed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/allocationSize)
   */
  allocationSize(options?: VideoFrameCopyToOptions): number;

  /**
   * Returns a new empty object. No VideoFrame Metadata Registry member is
   * recorded, including after `close()`. Constructor `metadata` is not stored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/metadata)
   */
  metadata(): VideoFrameMetadata;

  /**
   * A missing destination rejects `TypeError`. A call on a value that is not this
   * frame rejects `TypeError`.
   *
   * @throws {@link DOMException} `NotSupportedError` when `options.format` is
   * not the source format and not an RGB format. The rejection is from this
   * promise.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/copyTo)
   */
  copyTo(
    destination: AllowSharedBufferSource,
    options?: VideoFrameCopyToOptions,
  ): Promise<PlaneLayout[]>;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the frame is closed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/clone)
   */
  clone(): VideoFrame;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoFrame/close) */
  close(): void;
}
declare var VideoFrame: {
  prototype: VideoFrame;
  new(image: CanvasImageSource, init?: VideoFrameInit): VideoFrame;
  new(data: AllowSharedBufferSource, init: VideoFrameBufferInit): VideoFrame;
};

/**
 * An encoded video chunk. `structuredClone` and `postMessage` copy `type`,
 * `timestamp`, `duration`, and the bytes. The chunk is not transferable.
 *
 * @throws {@link DOMException} `DataCloneError` when the chunk is listed for
 * transfer.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk)
 */
interface EncodedVideoChunk {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk/type) */
  readonly type: EncodedVideoChunkType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk/timestamp) */
  readonly timestamp: number;

  /**
   * Microseconds. An omitted value is null. A present value, including
   * `null`, is `[EnforceRange] unsigned long long`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk/duration)
   */
  readonly duration: number | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk/byteLength) */
  readonly byteLength: number;

  /**
   * Copies the encoded bytes into `destination`.
   *
   * @throws {@link TypeError} when `destination` is detached or shorter than
   * `byteLength`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk/copyTo)
   */
  copyTo(destination: AllowSharedBufferSource): void;
}
declare var EncodedVideoChunk: {
  prototype: EncodedVideoChunk;
  new(init: EncodedVideoChunkInit): EncodedVideoChunk;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedVideoChunk/EncodedVideoChunk) */
interface EncodedVideoChunkInit {
  type: EncodedVideoChunkType;
  timestamp: number;
  duration?: number;
  data: AllowSharedBufferSource;
  /**
   * When this list contains the `ArrayBuffer` that `data` views, the chunk
   * keeps that backing store. Otherwise the constructor copies the bytes. It
   * then detaches each buffer. An omitted list detaches nothing.
   */
  transfer?: ArrayBuffer[];
}

/**
 * The **`VideoDecoder`** interface of the WebCodecs API decodes chunks of video.
 * Available only in secure contexts.
 *
 * Decodes H.264 (`avc1`, `avc3`) on the platform hardware decoder, AV1
 * (`av01`, profiles 0–2 at 8, 10, and 12 bits) with that hardware decoder
 * for profile 0 at 8-bit or 10-bit 4:2:0, or rav1d, and VP9 (`vp09`,
 * profiles 0–3 at 8, 10, and 12 bits when the chroma subsampling matches
 * the profile) with that hardware decoder for profile 0 at 8-bit 4:2:0 or
 * profile 2 at 10-bit 4:2:0, or rusty_vp9. There is no software H.264
 * decoder. `vp8` and `VideoEncoder` are absent.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder)
 */
interface VideoDecoder extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/state) */
  readonly state: CodecState;

  /**
   * Number of chunks waiting to be decoded. A `dequeue` event is dispatched when
   * this decreases.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/decodeQueueSize)
   */
  readonly decodeQueueSize: number;

  /**
   * Handler for the `dequeue` event. The event is dispatched when
   * `decodeQueueSize` decreases. It does not bubble and is not cancelable.
   * `reset`, `close`, and `configure` that drop a non-empty queue dispatch one
   * event after the size becomes 0.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/ondequeue)
   */
  ondequeue: ((this: VideoDecoder, ev: Event) => any) | null;

  /**
   * The **`configure()`** method of the VideoDecoder interface enqueues a control
   * message to configure the video decoder for decoding chunks.
   *
   * An omitted H.264 `description` is Annex B and an omitted AV1 `description` is
   * a raw OBU sequence. An omitted VP9 `description` is a raw frame. A present
   * VP9 `description` is a `vpcC` and is not prepended to a chunk. Profile 0
   * at 8-bit 4:2:0 and profile 2 at 10-bit 4:2:0, with a coded size, use the
   * platform hardware decoder when that session opens. `prefer-software`,
   * 12-bit, and 4:2:2 or 4:4:4 use rusty_vp9. AV1 profile 0 at 8-bit or
   * 10-bit 4:2:0, with a coded size and a config OBU, uses the platform
   * hardware decoder when that session opens. `prefer-software` and every
   * other accepted AV1 configuration use rav1d. A 10-bit hardware picture
   * stays unorm8 sRGB. An unsupported codec closes the decoder and reports
   * `NotSupportedError` to `error`. `configure` does not throw for that case.
   *
   * @throws {@link TypeError} when `config` is missing a required member,
   * `codec` is empty, `description` is detached, a present dimension is 0,
   * or `rotation` is outside 0 through 65535 or is not 0, 90, 180, or 270.
   * @throws {@link DOMException} `InvalidStateError` when the decoder is closed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/configure)
   */
  configure(config: VideoDecoderConfig): void;

  /**
   * The **`decode()`** method of the VideoDecoder interface enqueues a control
   * message to decode a given chunk of video.
   *
   * Returns before the decoder runs. After `configure`, `reset`, or `flush`, a key
   * chunk is required. The check uses `chunk.type` and does not inspect the
   * bitstream.
   *
   * @throws {@link DOMException} `InvalidStateError` when the decoder is not
   * configured or is closed.
   * @throws {@link DOMException} `DataError` when a key chunk is required and
   * `chunk.type` is `"delta"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/decode)
   */
  decode(chunk: EncodedVideoChunk): void;

  /**
   * The **`flush()`** method of the VideoDecoder interface returns a Promise that
   * resolves once all pending messages in the queue have been completed.
   *
   * Sets the key-chunk requirement before the promise settles. A rejected sample
   * rejects `EncodingError`. When the decoder is not configured, the promise
   * rejects `InvalidStateError` and this method does not throw.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/flush)
   */
  flush(): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/reset) */
  reset(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/close) */
  close(): void;
}
declare var VideoDecoder: {
  prototype: VideoDecoder;
  new(init: VideoDecoderInit): VideoDecoder;
  /**
   * `supported` is true for a bare or known-profile `avc1` or `avc3`, for
   * `av01` at profile 0–2 and 8, 10, or 12 bits, and for `vp09` at profile 0–3
   * when the bit depth and chroma match that profile. It is false for every
   * other codec string, including `vp9` and `vp09.99.99.08`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/isConfigSupported)
   */
  isConfigSupported(config: VideoDecoderConfig): Promise<VideoDecoderSupport>;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/VideoDecoder) */
interface VideoDecoderInit {
  output: (frame: VideoFrame) => void;
  error: (error: DOMException) => void;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/VideoDecoder/configure) */
interface VideoDecoderConfig {
  codec: string;
  description?: AllowSharedBufferSource;
  codedWidth?: number;
  codedHeight?: number;
  hardwareAcceleration?: HardwareAcceleration;
  optimizeForLatency?: boolean;
  /**
   * Clockwise degrees: 0, 90, 180, or 270. The default is 0. Each decoded frame
   * uses this value, and 90 or 270 swaps `displayWidth` and `displayHeight`. Any
   * other number throws `TypeError`.
   */
  rotation?: number;
  /**
   * Mirrors each decoded frame horizontally after `rotation`. The default is
   * false.
   */
  flip?: boolean;
  /**
   * Copied by `isConfigSupported`. An omitted member is null.
   */
  colorSpace?: VideoColorSpaceInit;
  displayAspectWidth?: number;
  displayAspectHeight?: number;
}

/**
 * The **`AudioData`** interface of the WebCodecs API represents an audio sample.
 *
 * Stores `u8`, `s16`, `s32`, or `f32` samples, at most 32 channels and
 * 16,777,216 frames. When `transfer` contains the `ArrayBuffer` that `data`
 * views, the samples keep that backing store. Otherwise the constructor copies
 * them. `duration` is `numberOfFrames / sampleRate * 1_000_000`, truncated
 * toward 0.
 *
 * @throws {@link TypeError} when an argument is missing or invalid.
 * @throws {@link DOMException} `DataCloneError` when closed audio data is cloned, or
 * when `transfer` lists the same buffer twice, a buffer that is already
 * detached, or a buffer that cannot be detached. A thrown constructor detaches
 * nothing.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData)
 */
interface AudioData {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/format) */
  readonly format: AudioSampleFormat | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/sampleRate) */
  readonly sampleRate: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/numberOfFrames) */
  readonly numberOfFrames: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/numberOfChannels) */
  readonly numberOfChannels: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/timestamp) */
  readonly timestamp: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/duration) */
  readonly duration: number;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the audio data is closed.
   * @throws {@link TypeError} when `options` is missing or invalid.
   * @throws {@link RangeError} when `planeIndex`, `frameOffset`, or `frameCount` is out of range.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/allocationSize)
   */
  allocationSize(options: AudioDataCopyToOptions): number;

  /**
   * A same-format copy keeps the stored bytes. A different format converts through
   * the unit interval.
   *
   * @throws {@link DOMException} `InvalidStateError` when the audio data is closed.
   * @throws {@link TypeError} when `destination` or `options` is invalid.
   * @throws {@link RangeError} when `planeIndex`, `frameOffset`, or
   * `frameCount` is out of range, or when `destination` is shorter than the copy.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/copyTo)
   */
  copyTo(
    destination: AllowSharedBufferSource,
    options: AudioDataCopyToOptions,
  ): void;

  /**
   * @throws {@link DOMException} `InvalidStateError` when the audio data is closed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/clone)
   */
  clone(): AudioData;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/close) */
  close(): void;
}
declare var AudioData: {
  prototype: AudioData;
  new(init: AudioDataInit): AudioData;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/AudioData) */
interface AudioDataInit {
  format: AudioSampleFormat;
  sampleRate: number;
  numberOfFrames: number;
  numberOfChannels: number;
  timestamp: number;
  data: AllowSharedBufferSource;
  /**
   * When this list contains the `ArrayBuffer` that `data` views, the samples
   * keep that backing store. Otherwise the constructor copies them. It then
   * detaches each buffer. An omitted list detaches nothing.
   */
  transfer?: ArrayBuffer[];
}

/**
 * The **`copyTo()`** method of the AudioData interface copies a plane of an
 * AudioData object to a destination buffer.
 *
 * `planeIndex` is required. An interleaved destination accepts only `0`. A
 * planar destination selects one channel. `frameOffset` defaults to 0.
 * `frameCount` defaults to the frames that remain.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioData/copyTo)
 */
interface AudioDataCopyToOptions {
  planeIndex: number;
  frameOffset?: number;
  frameCount?: number;
  format?: AudioSampleFormat;
}

/**
 * An encoded audio chunk. `structuredClone` and `postMessage` copy `type`,
 * `timestamp`, `duration`, and the bytes. The chunk is not transferable.
 *
 * @throws {@link DOMException} `DataCloneError` when the chunk is listed for
 * transfer.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk)
 */
interface EncodedAudioChunk {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk/type) */
  readonly type: EncodedAudioChunkType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk/timestamp) */
  readonly timestamp: number;

  /**
   * Microseconds. An omitted value is null. A present value, including
   * `null`, is `[EnforceRange] unsigned long long`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk/duration)
   */
  readonly duration: number | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk/byteLength) */
  readonly byteLength: number;

  /**
   * Copies the encoded bytes into `destination`.
   *
   * @throws {@link TypeError} when `destination` is detached or shorter than
   * `byteLength`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk/copyTo)
   */
  copyTo(destination: AllowSharedBufferSource): void;
}
declare var EncodedAudioChunk: {
  prototype: EncodedAudioChunk;
  new(init: EncodedAudioChunkInit): EncodedAudioChunk;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EncodedAudioChunk/EncodedAudioChunk) */
interface EncodedAudioChunkInit {
  type: EncodedAudioChunkType;
  timestamp: number;
  duration?: number;
  data: AllowSharedBufferSource;
  /**
   * When this list contains the `ArrayBuffer` that `data` views, the chunk
   * keeps that backing store. Otherwise the constructor copies the bytes. It
   * then detaches each buffer. An omitted list detaches nothing.
   */
  transfer?: ArrayBuffer[];
}

/**
 * The **`AudioDecoder`** interface of the WebCodecs API decodes chunks of audio.
 * Available only in secure contexts.
 *
 * Decodes AAC (`mp4a.40.2`, `mp4a.40.5`, `mp4a.40.29`, `mp4a.67`, and a bare
 * `mp4a`), Opus (`opus`, one or two channels), and Vorbis (`vorbis`). Other
 * codecs, including `flac` and `mp3`, are not decoded. `AudioEncoder` is absent.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder)
 */
interface AudioDecoder extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/state) */
  readonly state: CodecState;

  /**
   * Number of chunks waiting to be decoded. A `dequeue` event is dispatched when
   * this decreases.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/decodeQueueSize)
   */
  readonly decodeQueueSize: number;

  /**
   * Handler for the `dequeue` event. The event is dispatched when
   * `decodeQueueSize` decreases. It does not bubble and is not cancelable.
   * `reset`, `close`, and `configure` that drop a non-empty queue dispatch one
   * event after the size becomes 0.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/ondequeue)
   */
  ondequeue: ((this: AudioDecoder, ev: Event) => any) | null;

  /**
   * The **`configure()`** method of the AudioDecoder interface enqueues a control
   * message to configure the audio decoder for decoding chunks.
   *
   * An omitted AAC `description` is ADTS. An omitted Opus `description` is a raw
   * packet. An unsupported codec closes the decoder and reports
   * `NotSupportedError` to `error` without throwing.
   *
   * @throws {@link TypeError} when `config` is missing a required member,
   * `codec` is empty, `description` is detached, or `sampleRate` or
   * `numberOfChannels` is not greater than 0.
   * @throws {@link DOMException} `InvalidStateError` when the decoder is closed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/configure)
   */
  configure(config: AudioDecoderConfig): void;

  /**
   * The **`decode()`** method of the AudioDecoder interface enqueues a control
   * message to decode a given chunk of audio.
   *
   * Returns before the decoder runs. This method does not throw `DataError`.
   *
   * @throws {@link DOMException} `InvalidStateError` when the decoder is not
   * configured or is closed.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/decode)
   */
  decode(chunk: EncodedAudioChunk): void;

  /**
   * The **`flush()`** method of the AudioDecoder interface returns a Promise that
   * resolves once all pending messages in the queue have been completed.
   *
   * Settles after the queued chunks are processed. When the decoder is not
   * configured, the promise rejects `InvalidStateError` and this method does not
   * throw.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/flush)
   */
  flush(): Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/reset) */
  reset(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/close) */
  close(): void;
}
declare var AudioDecoder: {
  prototype: AudioDecoder;
  new(init: AudioDecoderInit): AudioDecoder;
  /**
   * `supported` is true for an accepted AAC string, for `opus` (including more
   * than two channels), and for `vorbis` even when `description` is omitted.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/isConfigSupported)
   */
  isConfigSupported(config: AudioDecoderConfig): Promise<AudioDecoderSupport>;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/AudioDecoder) */
interface AudioDecoderInit {
  output: (data: AudioData) => void;
  error: (error: DOMException) => void;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/AudioDecoder/configure) */
interface AudioDecoderConfig {
  codec: string;
  sampleRate: number;
  numberOfChannels: number;
  description?: AllowSharedBufferSource;
}

/**
 * The **`ImageDecoder`** interface of the WebCodecs API provides a way to unpack
 * and decode encoded image data. Available only in secure contexts.
 *
 * Decodes PNG, JPEG, WebP, JPEG XL, GIF, BMP, and AVIF (profiles 0–2 at 8, 10,
 * or 12 bits). A major brand of `avis` with a still primary and an `av01`
 * sequence has two tracks. `preferAnimation` true selects the sequence. Frame
 * duration is the media sample delta over the media timescale. GIF delays
 * below 2 centiseconds become 100 ms. This decoder does not advance frames by
 * itself. An empty `data` buffer throws `TypeError` and detaches nothing.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder)
 */
interface ImageDecoder {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/type) */
  readonly type: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/complete) */
  readonly complete: boolean;

  /**
   * Rejects `NotSupportedError` for an unsupported type, and `EncodingError` when
   * the bytes cannot be decoded.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/completed)
   */
  readonly completed: Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/tracks) */
  readonly tracks: ImageTrackList;

  /**
   * @param options - `frameIndex` past the last frame rejects `RangeError`.
   * `completeFramesOnly` is accepted and does not change the decoded frames.
   * @throws {@link DOMException} `NotSupportedError` when the type is not
   * supported. The rejection is from this promise.
   * @throws {@link DOMException} `InvalidStateError` when no track is selected,
   * when the selected track changes, or when `close()` rejects a pending
   * decode.
   * @throws {@link DOMException} `AbortError` when `reset()` rejects a pending decode.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/decode)
   */
  decode(options?: ImageDecodeOptions): Promise<ImageDecodeResult>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/reset) */
  reset(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/close) */
  close(): void;
}
declare var ImageDecoder: {
  prototype: ImageDecoder;
  new(init: ImageDecoderInit): ImageDecoder;
  isTypeSupported(type: string): Promise<boolean>;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/ImageDecoder) */
interface ImageDecoderInit {
  type: string;
  data: ImageBufferSource;
  colorSpaceConversion?: ColorSpaceConversion;
  desiredWidth?: number;
  desiredHeight?: number;
  preferAnimation?: boolean;
  transfer?: ArrayBuffer[];
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/decode) */
interface ImageDecodeOptions {
  frameIndex?: number;
  completeFramesOnly?: boolean;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageDecoder/decode) */
interface ImageDecodeResult {
  image: VideoFrame;
  complete: boolean;
}

/**
 * Tracks of an {@link ImageDecoder}. `ready` rejects `NotSupportedError` for an
 * unsupported type. Index 0 is the track when the decoder is ready, including a
 * deselected track. `item` returns `null` past the end.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrackList)
 */
interface ImageTrackList {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrackList/ready) */
  readonly ready: Promise<void>;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrackList/length) */
  readonly length: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrackList/selectedIndex) */
  readonly selectedIndex: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrackList/selectedTrack) */
  readonly selectedTrack: ImageTrack | null;

  /** `null` when `index` is not 0 or the decoder is not ready. */
  item(index: number): ImageTrack | null;

  [index: number]: ImageTrack;
  [Symbol.iterator](): ArrayIterator<ImageTrack>;
}
declare var ImageTrackList: {
  prototype: ImageTrackList;
  new(): ImageTrackList;
};

/**
 * The **`ImageTrack`** interface of the WebCodecs API represents an individual
 * image track. Available only in secure contexts.
 *
 * One image track. A still image reports `animated` false, `frameCount` 1, and
 * `repetitionCount` 0. An animated PNG, WebP, or JPEG XL reports the frame count
 * and the extra plays after the first. Forever is `Infinity`. An AVIF file stays
 * a still image.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrack)
 */
interface ImageTrack {
  /**
   * True when the track is an animated PNG, WebP, or JPEG XL. An AVIF file stays
   * false.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrack/animated)
   */
  readonly animated: boolean;

  /**
   * The number of frames. A still image is 1.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrack/frameCount)
   */
  readonly frameCount: number;

  /**
   * Extra plays after the first. `0` plays once. `Infinity` loops forever.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrack/repetitionCount)
   */
  readonly repetitionCount: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ImageTrack/selected) */
  selected: boolean;
}
declare var ImageTrack: {
  prototype: ImageTrack;
  new(): ImageTrack;
};

/**
 * The **`EventSource`** interface is web content's interface to server-sent
 * events.
 *
 * The URL must be `http:` or `https:`. There is no cookie jar and no CORS check.
 * A denied net permission does not open a socket.
 *
 * @throws {@link DOMException} `SyntaxError` when the scheme is not `http` or `https`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource)
 */
interface EventSource extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/url) */
  readonly url: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/withCredentials) */
  readonly withCredentials: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/readyState) */
  readonly readyState: number;

  readonly CONNECTING: 0;
  readonly OPEN: 1;
  readonly CLOSED: 2;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/close) */
  close(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/open_event) */
  onopen: ((this: EventSource, ev: Event) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/message_event) */
  onmessage: ((this: EventSource, ev: MessageEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/error_event) */
  onerror: ((this: EventSource, ev: Event) => any) | null;
}
declare var EventSource: {
  prototype: EventSource;
  new(url: string | URL, eventSourceInitDict?: EventSourceInit): EventSource;
  readonly CONNECTING: 0;
  readonly OPEN: 1;
  readonly CLOSED: 2;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/EventSource/EventSource) */
interface EventSourceInit {
  withCredentials?: boolean;
}

/**
 * Address space required by a WebSocket connection. The connected address must
 * match exactly. `"private"` is not accepted.
 */
type TargetAddressSpace = "loopback" | "local" | "public";

interface WebSocketInit {
  protocols?: string | string[];
  targetAddressSpace?: TargetAddressSpace;
}

/**
 * The **`WebSocket`** object provides the API for creating and managing a
 * WebSocket connection to a server, as well as for sending and receiving data on
 * the connection.
 *
 * `extensions` stays `""`. There is no permessage-deflate. `protocols` may be a
 * string, a sequence, or a {@link WebSocketInit}. When every resolved address is
 * denied, the constructor still returns and the socket closes with code 1006.
 *
 * @throws {@link TypeError} When `targetAddressSpace` is not `loopback`,
 * `local`, or `public`, including the legacy alias `"private"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket)
 */
interface WebSocket extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/url) */
  readonly url: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/readyState) */
  readonly readyState: 0 | 2 | 1 | 3;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/bufferedAmount) */
  readonly bufferedAmount: number;

  /**
   * Always `""`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/extensions)
   */
  readonly extensions: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/protocol) */
  readonly protocol: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/binaryType) */
  binaryType: BinaryType;

  readonly CONNECTING: 0;
  readonly OPEN: 1;
  readonly CLOSING: 2;
  readonly CLOSED: 3;

  /**
   * @param code - 1000 or a code from 3000 through 4999.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/close)
   */
  close(code?: number, reason?: string): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/send)
   */
  send(data: string | BufferSource | Blob): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/open_event) */
  onopen: ((this: WebSocket, ev: Event) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/message_event) */
  onmessage: ((this: WebSocket, ev: MessageEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/error_event) */
  onerror: ((this: WebSocket, ev: Event) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocket/close_event) */
  onclose: ((this: WebSocket, ev: CloseEvent) => any) | null;
}
declare var WebSocket: {
  prototype: WebSocket;
  new(url: string | URL, protocols?: string | string[]): WebSocket;
  readonly CONNECTING: 0;
  readonly OPEN: 1;
  readonly CLOSING: 2;
  readonly CLOSED: 3;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/CloseEvent)
 */
interface CloseEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CloseEvent/wasClean) */
  readonly wasClean: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CloseEvent/code) */
  readonly code: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CloseEvent/reason) */
  readonly reason: string;
}
declare var CloseEvent: {
  prototype: CloseEvent;
  new(type: string, eventInitDict?: CloseEventInit): CloseEvent;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/CloseEvent/CloseEvent) */
interface CloseEventInit extends EventInit {
  wasClean?: boolean;
  code?: number;
  reason?: string;
}

interface WebSocketStreamOptions {
  protocols?: string[];
  signal?: AbortSignal;
}

/**
 * `signal` aborts only the handshake. Text messages are strings and binary
 * messages are `Uint8Array` values. `extensions` in the opened result stays
 * `""`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketStream)
 */
declare class WebSocketStream {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketStream/WebSocketStream)
   */
  constructor(url: string | URL, options?: WebSocketStreamOptions);

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketStream/url) */
  readonly url: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketStream/opened) */
  readonly opened: Promise<WebSocketConnection>;

  /**
   * Resolves `{ closeCode, reason }` after a clean close and rejects with
   * {@link WebSocketError} after an unclean close.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketStream/closed)
   */
  readonly closed: Promise<WebSocketCloseInfo>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketStream/close)
   */
  close(options?: WebSocketCloseInfo): void;
}

interface WebSocketConnection {
  readable: ReadableStream<string | Uint8Array<ArrayBuffer>>;
  writable: WritableStream<string | BufferSource>;
  protocol: string;
  extensions: string;
}

interface WebSocketCloseInfo {
  closeCode?: number;
  reason?: string;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketError) */
declare class WebSocketError extends DOMException {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketError/WebSocketError)
   */
  constructor(message?: string, options?: WebSocketCloseInfo);

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketError/closeCode) */
  readonly closeCode: number | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebSocketError/reason) */
  readonly reason: string;
}

type WebTransportCongestionControl = "default" | "throughput" | "low-latency";

/**
 * Datagram support reported by a {@link WebTransport} session. `"pending"` is
 * the value until `ready` resolves.
 */
type WebTransportReliabilityMode =
  | "pending"
  | "supports-unreliable"
  | "reliable-only";

/**
 * `serverCertificateHashes` replaces the webpki roots when the list is
 * non-empty. `protocols` and `headers` must be empty. `requireUnreliable`
 * rejects `ready` and `closed` when datagrams are unavailable.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/WebTransport)
 */
interface WebTransportOptions {
  allowPooling?: boolean;
  requireUnreliable?: boolean;
  congestionControl?: WebTransportCongestionControl;
  serverCertificateHashes?: WebTransportHash[];
  protocols?: string[];
  datagramsReadableType?: string;
  headers?: HeadersInit;
  anticipatedConcurrentIncomingUnidirectionalStreams?: number | null;
  anticipatedConcurrentIncomingBidirectionalStreams?: number | null;
}

/**
 * `algorithm` other than `"sha-256"` is ignored. A `"sha-256"` `value` is 32
 * bytes.
 */
interface WebTransportHash {
  algorithm: string;
  value: BufferSource;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportCloseInfo) */
interface WebTransportCloseInfo {
  closeCode?: number;
  reason?: string;
}

/**
 * `sendOrder` and `waitUntilAvailable` are ignored. A non-null `sendGroup`
 * throws `NotSupportedError`.
 */
interface WebTransportSendStreamOptions {
  sendGroup?: object | null;
  sendOrder?: number;
  waitUntilAvailable?: boolean;
}

/**
 * A bidirectional WebTransport stream. `readable` is a readable byte stream.
 * Chunks on both sides are `Uint8Array` values.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportBidirectionalStream)
 */
interface WebTransportBidirectionalStream {
  readonly readable: ReadableStream;
  readonly writable: WritableStream;
}

/**
 * A plain `{ readable, writable }`. Chunks are `Uint8Array` values. `"bytes"`
 * makes `readable` a readable byte stream with one datagram per read.
 */
interface WebTransportDatagrams {
  readable: ReadableStream<Uint8Array<ArrayBuffer>>;
  writable: WritableStream<Uint8Array<ArrayBuffer>>;
}

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportError/WebTransportError) */
interface WebTransportErrorOptions {
  source?: "stream" | "session";
  streamErrorCode?: number | null;
}

/**
 * The **`WebTransport`** interface of the WebTransport API provides
 * functionality to enable a user agent to connect to an HTTP/3 server, initiate
 * reliable and unreliable transport in either or both directions, and close the
 * connection once it is no longer needed. Available only in secure contexts.
 *
 * An HTTP/3 session. The URL must be `https` and must not contain a fragment.
 * This is not an `EventTarget`. `ready` rejects when every resolved address is
 * denied.
 *
 * @throws {@link DOMException} `SyntaxError` when the URL is invalid, the
 * scheme is not `https`, or the URL has a fragment.
 * @throws {@link TypeError} When `options` is not an object, `protocols` is
 * not an array, `headers` is not a `HeadersInit`, `congestionControl` is
 * not `"default"`, `"throughput"`, or `"low-latency"`,
 * `datagramsReadableType` is a string other than `"bytes"`, a certificate
 * hash is malformed, or an anticipated incoming-stream count is not an
 * unsigned short.
 * @throws {@link DOMException} `NotSupportedError` when `protocols` is
 * non-empty, `headers` is a `Headers` object or a non-empty sequence or
 * record, or `allowPooling` is true with a non-empty
 * `serverCertificateHashes` list.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport)
 */
declare class WebTransport {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/WebTransport)
   */
  constructor(url: string | URL, options?: WebTransportOptions);

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/url)
   */
  readonly url: string;

  /**
   * The **`ready`** read-only property of the WebTransport interface returns a
   * promise that resolves when the transport is ready to use.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/ready)
   */
  readonly ready: Promise<undefined>;

  /**
   * Resolves `{ closeCode, reason }` after a clean close and rejects with
   * {@link WebTransportError} after an unclean close.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/closed)
   */
  readonly closed: Promise<WebTransportCloseInfo>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/datagrams)
   */
  readonly datagrams: WebTransportDatagrams;

  /**
   * Each value's `readable` is a readable byte stream.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/incomingBidirectionalStreams)
   */
  readonly incomingBidirectionalStreams: ReadableStream<
    WebTransportBidirectionalStream
  >;

  /**
   * Each value is a readable byte stream.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/incomingUnidirectionalStreams)
   */
  readonly incomingUnidirectionalStreams: ReadableStream<
    ReadableStream<Uint8Array<ArrayBuffer>>
  >;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/congestionControl)
   */
  readonly congestionControl: WebTransportCongestionControl;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/reliability)
   */
  readonly reliability: WebTransportReliabilityMode;

  /**
   * @param closeInfo - `closeCode` is an unsigned long. `reason` is a
   * USVString of at most 1024 UTF-8 bytes.
   * @throws {@link DOMException} `SyntaxError` when `reason` is longer than
   * 1024 UTF-8 bytes.
   * @throws {@link TypeError} When `closeInfo` is not an object.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/close)
   */
  close(closeInfo?: WebTransportCloseInfo): void;

  /**
   * @throws {@link DOMException} `NotSupportedError` when `sendGroup` is
   * non-null.
   * @throws {@link TypeError} When `options` is not an object.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/createBidirectionalStream)
   */
  createBidirectionalStream(
    options?: WebTransportSendStreamOptions,
  ): Promise<WebTransportBidirectionalStream>;

  /**
   * @throws {@link DOMException} `NotSupportedError` when `sendGroup` is
   * non-null.
   * @throws {@link TypeError} When `options` is not an object.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransport/createUnidirectionalStream)
   */
  createUnidirectionalStream(
    options?: WebTransportSendStreamOptions,
  ): Promise<WritableStream<Uint8Array<ArrayBuffer>>>;
}

/**
 * A WebTransport stream or session failure. `name` is `"WebTransportError"` and
 * `code` is `0`. `source` defaults to `"stream"`. `streamErrorCode` defaults to
 * `null`.
 *
 * @throws {@link TypeError} When `options` is not an object or `source` is
 * not `"stream"` or `"session"`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportError)
 */
declare class WebTransportError extends DOMException {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportError/WebTransportError)
   */
  constructor(message?: string, options?: WebTransportErrorOptions);

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportError/source)
   */
  readonly source: "stream" | "session";

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WebTransportError/streamErrorCode)
   */
  readonly streamErrorCode: number | null;
}

/**
 * The **`Worker`** interface of the Web Workers API represents a background task
 * that can be created via script, which can send messages back to its creator.
 *
 * `{ type: "module" }` runs an ES module. A source-phase import of JavaScript or
 * TypeScript also starts a module worker. There is no `SharedWorker`. A
 * {@link Yuzuko.Window} cannot be transferred. A WebGPU device stays on the
 * thread that created it. `postMessage` of a `WebAssembly.Module` delivers
 * a new module compiled from the same bytes. Listing one in the transfer
 * list throws `DataCloneError`.
 *
 * @throws {@link TypeError} When the URL is omitted, when `type` is invalid,
 * or when `type` is `"classic"` with a source-phase import.
 * @throws {@link DOMException} `SyntaxError` when the URL does not parse.
 * @throws {@link DOMException} `DataCloneError` when `postMessage` carries a
 * value that cannot be cloned, including a {@link Yuzuko.Window}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker)
 */
interface Worker extends EventTarget {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker/postMessage)
   */
  postMessage(message: any, transfer: Transferable[]): void;
  postMessage(message: any, options?: StructuredSerializeOptions): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker/terminate) */
  terminate(): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker/message_event) */
  onmessage: ((this: Worker, ev: MessageEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker/messageerror_event) */
  onmessageerror: ((this: Worker, ev: MessageEvent) => any) | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker/error_event) */
  onerror: ((this: Worker, ev: ErrorEvent) => any) | null;
}
declare var Worker: {
  prototype: Worker;
  new(scriptURL: string | URL, options?: WorkerOptions): Worker;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Worker/Worker) */
interface WorkerOptions {
  type?: WorkerType;
  name?: string;
}

/**
 * The **`WorkerGlobalScope`** interface of the Web Workers API is an interface
 * representing the scope of any worker. Workers have no browsing context; this
 * scope contains the information usually conveyed by Window objects — in this
 * case event handlers, the console or the associated WorkerNavigator object.
 * Each WorkerGlobalScope has its own event loop.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerGlobalScope)
 */
declare class WorkerGlobalScope extends EventTarget {
  constructor();

  /**
   * The **`importScripts()`** method of the WorkerGlobalScope interface
   * synchronously imports one or more scripts into the scope of a classic worker
   * (a worker constructed from a classic script).
   *
   * A `file:` URL requires read access and an `http:` or `https:` URL requires net
   * access. A missing grant throws `NotCapable`. A script that does not parse
   * throws `SyntaxError` after earlier scripts in that call have run. A value
   * thrown while an imported script runs propagates from this call.
   *
   * @throws {@link errors.NotCapable} when a `file:` URL is
   * not granted, or when an `http:` or `https:` URL or a followed redirect
   * is not granted.
   * @throws {@link DOMException} `SyntaxError` when a URL does not parse.
   * `NetworkError` when a script cannot be loaded, or when an `http:` or
   * `https:` response is not a JavaScript MIME type.
   * @throws {@link SyntaxError} When an imported script does not parse.
   * @throws {@link TypeError} In a module worker.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerGlobalScope/importScripts)
   */
  importScripts(...urls: string[]): void;
}

/**
 * The **`DedicatedWorkerGlobalScope`** object (the Worker global scope) is
 * accessible through the self keyword. Some additional global functions,
 * namespaces objects, and constructors, not typically associated with the worker
 * global scope, but available on it, are listed in the JavaScript Reference. See
 * also: Functions available to workers.
 *
 * The worker does not have `requestIdleCallback`, `Yuzuko.Window`,
 * `Yuzuko.Menu`, `navigator.clipboard`, `navigator.getGamepads`, or the
 * window input constructors `UIEvent`, `FocusEvent`, `MouseEvent`,
 * `WheelEvent`, `DragEvent`, `KeyboardEvent`, `CompositionEvent`,
 * `InputEvent`, `PointerEvent`, `Touch`, `TouchList`, and `TouchEvent`.
 * It has `requestAnimationFrame`, `FileReaderSync`, and `self.fonts`.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope)
 */
declare class DedicatedWorkerGlobalScope extends WorkerGlobalScope {
  constructor();

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/postMessage)
   */
  postMessage(message: any, transfer: Transferable[]): void;
  postMessage(message: any, options?: StructuredSerializeOptions): void;

  /**
   * Finishes this script, then stops further tasks on this worker.
   * `Worker.terminate()` aborts the running script as well.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/close)
   */
  close(): void;

  /**
   * After the callback, each transferred window canvas is copied back. The period
   * is the slowest refresh rate among those windows, or 60 Hz when the worker
   * holds none. Every callback in one frame receives the same timestamp.
   *
   * @throws {@link TypeError} When `callback` is not a function.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/requestAnimationFrame)
   */
  requestAnimationFrame(callback: FrameRequestCallback): number;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/cancelAnimationFrame)
   */
  cancelAnimationFrame(handle: number): void;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/name) */
  readonly name: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerGlobalScope/location) */
  readonly location: WorkerLocation;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerGlobalScope/navigator) */
  readonly navigator: WorkerNavigator;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerGlobalScope/fonts) */
  readonly fonts: FontFaceSet;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/message_event) */
  onmessage:
    | ((this: DedicatedWorkerGlobalScope, ev: MessageEvent) => any)
    | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/DedicatedWorkerGlobalScope/messageerror_event) */
  onmessageerror:
    | ((this: DedicatedWorkerGlobalScope, ev: MessageEvent) => any)
    | null;
}

/**
 * `location` inside a dedicated worker.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation)
 */
declare class WorkerLocation {
  constructor();

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/href) */
  readonly href: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/origin) */
  readonly origin: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/protocol) */
  readonly protocol: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/host) */
  readonly host: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/hostname) */
  readonly hostname: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/port) */
  readonly port: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/pathname) */
  readonly pathname: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/search) */
  readonly search: string;
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerLocation/hash) */
  readonly hash: string;
}

/**
 * `navigator` inside a dedicated worker. `languagechange`, `online`, and
 * `offline` fire on this realm. A waiting event loop samples the host about
 * once a second, so those events do not depend on another task waking it.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator)
 */
declare class WorkerNavigator {
  constructor();

  /**
   * The process WebGPU entry.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Navigator/gpu)
   */
  readonly gpu: GPU;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/userAgent) */
  readonly userAgent: string;

  /**
   * Historical platform token: `"Win32"`, `"MacIntel"`, or `"Linux"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/platform)
   */
  readonly platform: string;

  /**
   * Number of logical processors available to this process. The value is an
   * integer and is at least 1. When the operating system does not report a count,
   * the value is 1.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/hardwareConcurrency)
   */
  readonly hardwareConcurrency: number;

  /**
   * The first preferred language tag. `languages` is a new frozen array of the
   * operating-system list on each read. An empty list is `en`. The list matches
   * the main realm. The list is not fixed at process start. `languagechange`
   * fires on this realm when the list changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/language)
   */
  readonly language: string;

  /**
   * A new frozen array of the preferred language tags on each read. The first
   * tag is `language`. An empty operating-system list is `en`. The list matches
   * the main realm. The list is not fixed at process start. `languagechange`
   * fires on this realm when the list changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/languages)
   */
  readonly languages: ReadonlyArray<string>;

  /**
   * The value is `"Mozilla"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/appCodeName)
   */
  readonly appCodeName: string;

  /**
   * The value is `"Netscape"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/appName)
   */
  readonly appName: string;

  /**
   * The value is `"5.0"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/appVersion)
   */
  readonly appVersion: string;

  /**
   * The value is `"Gecko"`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/product)
   */
  readonly product: string;

  /**
   * True when a non-loopback network interface is up, and false when the host
   * has none. A failure to read the interfaces leaves it true. The value
   * matches the main realm and is not fixed at process start. `online` or
   * `offline` fires on this realm when it changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/WorkerNavigator/onLine)
   */
  readonly onLine: boolean;
}

/**
 * A media query list for one {@link Yuzuko.Window}. `new MediaQueryList()`
 * throws. Obtain one from {@link Yuzuko.Window.matchMedia}. `change` fires when
 * the result changes.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryList)
 */
interface MediaQueryList extends EventTarget {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryList/matches) */
  readonly matches: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryList/media) */
  readonly media: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryList/change_event) */
  onchange: ((this: MediaQueryList, ev: MediaQueryListEvent) => any) | null;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryList/addListener)
   */
  addListener(
    callback: ((this: MediaQueryList, ev: MediaQueryListEvent) => void) | null,
  ): void;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryList/removeListener)
   */
  removeListener(
    callback: ((this: MediaQueryList, ev: MediaQueryListEvent) => void) | null,
  ): void;
}
declare var MediaQueryList: {
  prototype: MediaQueryList;
  new(): MediaQueryList;
};

/**
 * The **`MediaQueryListEvent`** object stores information on the changes that
 * have happened to a MediaQueryList object — instances are available as the
 * event object on a function referenced by a change event.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryListEvent)
 */
interface MediaQueryListEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryListEvent/matches) */
  readonly matches: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/MediaQueryListEvent/media) */
  readonly media: string;
}
declare var MediaQueryListEvent: {
  prototype: MediaQueryListEvent;
  new(
    type: string,
    eventInitDict?: MediaQueryListEventInit,
  ): MediaQueryListEvent;
};

/**
 * The **`ClipboardItem`** interface of the Clipboard API represents a single
 * item format, used when reading or writing clipboard data using
 * Clipboard.read() and Clipboard.write() respectively. Available only in secure
 * contexts.
 *
 * `ClipboardItem.supports` accepts `text/plain`, `text/html`, `image/png`,
 * `text/uri-list`, `image/svg+xml`, and a `web ` custom format.
 * `Clipboard.write` stores every representation `supports` accepts.
 * macOS publishes them in one pasteboard update. Windows and Linux publish
 * `text/html` with optional `text/plain` when there is no decodable
 * `image/png`, and otherwise `text/plain` and then `image/png`. Other
 * representations stay in the process cache on those systems.
 *
 * @throws {@link TypeError} When a key does not parse, the record is empty,
 * or the same MIME type and custom flag is repeated.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardItem)
 */
interface ClipboardItem {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardItem/presentationStyle) */
  readonly presentationStyle: PresentationStyle;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardItem/types) */
  readonly types: readonly string[];

  /**
   * @throws {@link DOMException} `NotFoundError` when the type is absent.
   * @throws {@link TypeError} When the type does not parse.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardItem/getType)
   */
  getType(type: string): Promise<Blob>;
}
declare var ClipboardItem: {
  prototype: ClipboardItem;
  new(
    items: Record<string, string | Blob | PromiseLike<string | Blob>>,
    options?: ClipboardItemOptions,
  ): ClipboardItem;
  supports(type: string): boolean;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardItem/ClipboardItem) */
interface ClipboardItemOptions {
  presentationStyle?: PresentationStyle;
}

/**
 * The **`Clipboard`** interface of the Clipboard API provides read and write
 * access to the contents of the system clipboard. This allows a web application
 * to implement cut, copy, and paste features. Available only in secure contexts.
 *
 * Reads and writes require a pointer or key press on the focused
 * {@link Yuzuko.Window} within five seconds. There is no permission prompt.
 * `image/png` is published as an image when the PNG decodes.
 *
 * @throws {@link TypeError} Illegal constructor. Use {@link Navigator.clipboard}.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Clipboard)
 */
interface Clipboard extends EventTarget {
  /**
   * @throws {@link DOMException} `NotAllowedError` without a recent pointer or
   * key press on the focused window, or when the window is not focused.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Clipboard/readText)
   */
  readText(): Promise<string>;

  /**
   * @throws {@link DOMException} `NotAllowedError` without a recent pointer or
   * key press on the focused window.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Clipboard/writeText)
   */
  writeText(data: string): Promise<void>;

  /**
   * @throws {@link DOMException} `NotAllowedError` without a recent pointer or
   * key press on the focused window.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Clipboard/read)
   */
  read(): Promise<ClipboardItem[]>;

  /**
   * @throws {@link DOMException} `NotAllowedError` without a recent pointer or
   * key press on the focused window.
   * @throws {@link DOMException} `NotSupportedError` when the item has no
   * representation {@link ClipboardItem.supports} accepts.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Clipboard/write)
   */
  write(data: ClipboardItem[]): Promise<void>;

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Clipboard/clipboardchange_event)
   */
  onclipboardchange:
    | ((this: Clipboard, ev: ClipboardChangeEvent) => any)
    | null;
}
declare var Clipboard: {
  prototype: Clipboard;
  new(): Clipboard;
};

/**
 * The **`DataTransfer`** object is used to hold any data transferred between
 * contexts, such as a drag and drop operation, or clipboard read/write. It may
 * hold one or more data items, each of one or more data types.
 *
 * A store for clipboard `copy`, `cut`, and `paste`, and for an operating-system
 * file drag. `setDragImage` is absent. A dedicated worker has no `DataTransfer`.
 * `new DataTransfer()` is read/write. `dropEffect` and `effectAllowed` start as
 * `"none"`. A paste and a `drop` are read-only. `dragenter`, `dragover`, and
 * `dragleave` are protected: `getData` returns `""`, `files` is empty, and
 * `getAsFile` returns null.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer)
 */
interface DataTransfer {
  /**
   * `"none"`, `"copy"`, `"link"`, or `"move"`. Other strings are ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/dropEffect)
   */
  dropEffect: "none" | "copy" | "link" | "move";

  /**
   * `"none"`, `"copy"`, `"copyLink"`, `"copyMove"`, `"link"`, `"linkMove"`,
   * `"move"`, `"all"`, or `"uninitialized"`. Other strings are ignored. A
   * read-only or protected store ignores every assignment.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/effectAllowed)
   */
  effectAllowed:
    | "none"
    | "copy"
    | "copyLink"
    | "copyMove"
    | "link"
    | "linkMove"
    | "move"
    | "all"
    | "uninitialized";

  /**
   * The **`files`** read-only property of the DataTransfer interface is a list of the files in the drag operation. If the operation includes no files, the list is empty.
   *
   * A new {@link FileList} on each read. The list is empty while the store is
   * protected (`dragenter`, `dragover`, and `dragleave`). A `File` from a
   * `drop` reads without a read permission check.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/files)
   */
  readonly files: FileList;

  /**
   * The **`items`** read-only property of the DataTransfer interface is a DataTransferItemList of the DataTransferItem objects in a drag operation. The list includes one item for each item in the operation, and if the operation had no items, the list is empty.
   *
   * The same list on every read. A protected item exposes `kind` and `type`
   * and does not expose the bytes. The list is iterable.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/items)
   */
  readonly items: DataTransferItemList;

  /**
   * A frozen array of the string formats, in list order, then `"Files"` when a
   * file item is present. `"Files"` is last. The same array is returned until
   * the list changes.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/types)
   */
  readonly types: readonly string[];

  /**
   * The stored string, or `""` when the format is absent. `"text"` reads
   * `text/plain`. `"url"` reads the first URL in `text/uri-list`. A protected
   * store returns `""`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/getData)
   */
  getData(format: string): string;

  /**
   * Stores `data` under `format`. `"text"` writes `text/plain` and `"url"` writes
   * `text/uri-list`. Replacing a format moves it to the end. A read-only or
   * protected store ignores the call. A file item with the same type stays.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/setData)
   */
  setData(format: string, data: string): void;

  /**
   * Removes every string entry when `format` is omitted. Otherwise removes that
   * format. File entries stay. A read-only or protected store ignores the call.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransfer/clearData)
   */
  clearData(format?: string): void;
}
declare var DataTransfer: {
  prototype: DataTransfer;
  new(): DataTransfer;
};

interface FunctionStringCallback {
  (data: string): void;
}

/**
 * The **`DataTransferItem`** object represents one drag data item. During a drag operation, each DragEvent has a dataTransfer property which contains a list of drag data items. Each item in the list is a DataTransferItem object.
 *
 * There is no constructor. `webkitGetAsEntry` is absent. A removed item has
 * `kind` `""` and `type` `""`.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItem)
 */
interface DataTransferItem {
  /**
   * The **`kind`** read-only property of the DataTransferItem interface returns the kind–a string or a file–of the object representing the drag data item.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItem/kind)
   */
  readonly kind: string;

  /**
   * The **`type`** read-only property of the DataTransferItem interface returns the type (format) of the object representing the drag data item. The type is a Unicode string generally given by a MIME type, although a MIME type is not required.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItem/type)
   */
  readonly type: string;

  /**
   * The **`getAsFile()`** method of the DataTransferItem interface returns the drag data item's File object if the item is a file. If the item is not a file, this method returns null.
   *
   * A protected item and a removed item return null.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItem/getAsFile)
   */
  getAsFile(): File | null;

  /**
   * The **`getAsString()`** method of the DataTransferItem interface invokes the given callback with the drag data item's string data as the argument if the item's kind is a Plain unicode string (i.e., kind is string).
   *
   * `null` and `undefined` do nothing. A value that is not a function throws
   * `TypeError`. A protected item, a file, and a removed item do not call the
   * callback. A string item queues a task with the string captured at the
   * call. A throw inside the callback is reported.
   *
   * @throws {@link TypeError} When the callback is not a function, `null`, or
   * `undefined`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItem/getAsString)
   */
  getAsString(callback: FunctionStringCallback | null): void;
}
declare var DataTransferItem: {
  prototype: DataTransferItem;
  new(): DataTransferItem;
};

/**
 * The **`DataTransferItemList`** object is a list of DataTransferItem objects representing items being dragged. During a drag operation, each DragEvent has a dataTransfer property and that property is a DataTransferItemList.
 *
 * There is no constructor. `[Symbol.iterator]` is the intrinsic
 * `Array.prototype.values`, installed while the realm is pristine. A later
 * replacement of `Array.prototype[Symbol.iterator]` or `Array.prototype.values`
 * is not used. An index cannot be assigned or deleted. `item` is not a method.
 * HTML does not define this iterator.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItemList)
 */
interface DataTransferItemList {
  /**
   * The **`length`** read-only property of the DataTransferItemList interface returns the number of items currently in the drag item list.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItemList/length)
   */
  readonly length: number;

  /**
   * The **`add()`** method of the DataTransferItemList interface creates a new DataTransferItem using the specified data and adds it to the drag data list. The item may be a File or a string of a given type. If the item is successfully added to the list, the newly-created DataTransferItem object is returned.
   *
   * A read-only or protected list returns null and does not throw. A `File`
   * may repeat a type. The mode is checked after a missing argument and after
   * `ToString`, and before an empty type or a duplicate type can throw.
   *
   * @throws {@link DOMException} `NotSupportedError` when the string type is
   * already present.
   * @throws {@link DOMException} `SyntaxError` when the type is empty.
   * @throws {@link TypeError} When `data` is missing, or a string is passed
   * without a type.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItemList/add)
   */
  add(data: string, type: string): DataTransferItem | null;
  add(data: File): DataTransferItem | null;

  /**
   * The **`clear()`** method of the DataTransferItemList interface removes all DataTransferItem objects from the drag data items list, leaving the list empty.
   *
   * A read-only or protected list does nothing.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItemList/clear)
   */
  clear(): void;

  /**
   * The **`remove()`** method of the DataTransferItemList interface removes the DataTransferItem at the specified index from the list. If the index is less than zero or greater than one less than the length of the list, the list will not be changed.
   *
   * An index past the end does nothing. A read-only or protected list does
   * nothing.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/DataTransferItemList/remove)
   */
  remove(index: number): void;

  [index: number]: DataTransferItem;
  [Symbol.iterator](): ArrayIterator<DataTransferItem>;
}
declare var DataTransferItemList: {
  prototype: DataTransferItemList;
  new(): DataTransferItemList;
};

/**
 * The **`ClipboardEvent`** interface of the Clipboard API represents events
 * providing information related to modification of the clipboard, that is cut,
 * copy, and paste events.
 *
 * Host `copy`, `cut`, and `paste` are sent for Ctrl or Cmd with C, X, and V on
 * the focused {@link Yuzuko.WindowSurface}. A constructed event does not write
 * the system clipboard.
 *
 * @throws {@link TypeError} When `clipboardData` is present and is not a
 * {@link DataTransfer} or null.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardEvent)
 */
interface ClipboardEvent extends Event {
  /**
   * The store for this event, or null when the constructor omitted it.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardEvent/clipboardData)
   */
  readonly clipboardData: DataTransfer | null;
}
declare var ClipboardEvent: {
  prototype: ClipboardEvent;
  new(type: string, eventInitDict?: ClipboardEventInit): ClipboardEvent;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardEvent/ClipboardEvent) */
interface ClipboardEventInit extends EventInit {
  /**
   * Stored on the event. Omitted, `undefined`, and `null` leave
   * {@link ClipboardEvent.clipboardData} null.
   */
  clipboardData?: DataTransfer | null;
}

/**
 * The host event is `clipboardchange` on {@link Clipboard}. `types` lists
 * `text/plain`, `text/html`, and `image/png` when those are present. A dedicated
 * worker does not have this event.
 *
 * @throws {@link TypeError} When `types` is present and is not an array, or
 * when `changeId` is present and does not convert with `ToBigInt`, or when
 * `changeId` does not fit in 128 bits.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardChangeEvent)
 */
interface ClipboardChangeEvent extends Event {
  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardChangeEvent/types)
   */
  readonly types: readonly string[];

  /**
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardChangeEvent/changeId)
   */
  readonly changeId: bigint;
}
declare var ClipboardChangeEvent: {
  prototype: ClipboardChangeEvent;
  new(
    type: string,
    eventInitDict?: ClipboardChangeEventInit,
  ): ClipboardChangeEvent;
};

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/ClipboardChangeEvent/ClipboardChangeEvent)
 */
interface ClipboardChangeEventInit extends EventInit {
  types?: string[];
  changeId?: bigint;
}

/**
 * A connected gamepad. `touches` stays empty, `pose` is null, and `hand` is
 * `""`. There is no secure-context gate.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad)
 */
interface Gamepad {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/id) */
  readonly id: string;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/index) */
  readonly index: number;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/connected) */
  readonly connected: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/timestamp) */
  readonly timestamp: DOMHighResTimeStamp;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/mapping) */
  readonly mapping: GamepadMappingType;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/axes) */
  readonly axes: readonly number[];

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/buttons) */
  readonly buttons: readonly GamepadButton[];

  /**
   * Always empty.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/touches)
   */
  readonly touches: readonly GamepadTouch[];

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/vibrationActuator) */
  readonly vibrationActuator: GamepadHapticActuator;

  /**
   * Always `""`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/hand)
   */
  readonly hand: GamepadHand;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/hapticActuators) */
  readonly hapticActuators: readonly GamepadHapticActuator[];

  /**
   * Always null. No pose is reported.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/pose)
   */
  readonly pose: GamepadPose | null;
}
declare var Gamepad: {
  prototype: Gamepad;
  new(): Gamepad;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/Gamepad/hand) */
type GamepadHand = "" | "left" | "right";

/**
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadButton)
 */
interface GamepadButton {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadButton/pressed) */
  readonly pressed: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadButton/touched) */
  readonly touched: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadButton/value) */
  readonly value: number;
}
declare var GamepadButton: {
  prototype: GamepadButton;
  new(): GamepadButton;
};

/**
 * Haptic actuator for one gamepad. `effects` contains `"dual-rumble"` when the
 * device can play that effect.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadHapticActuator)
 */
interface GamepadHapticActuator {
  /**
   * `"dual-rumble"` when the device can play it. Otherwise empty. The same frozen
   * array is returned for the life of the actuator.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadHapticActuator/effects)
   */
  readonly effects: readonly GamepadHapticEffectType[];

  /**
   * Plays `"dual-rumble"` when that type is listed in `effects`. `trigger-rumble`
   * rejects `NotSupportedError`. The sum of `duration` and `startDelay` is capped
   * at 5000 ms. The promise resolves `"complete"` or `"preempted"`.
   *
   * @throws {@link DOMException} `InvalidStateError` when the gamepad is disconnected.
   * @throws {@link DOMException} `NotSupportedError` when `type` is not in `effects`.
   * @throws {@link TypeError} When `type` is not a haptic effect type, or the
   * parameters are not a valid effect.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadHapticActuator/playEffect)
   */
  playEffect(
    type: GamepadHapticEffectType,
    params?: GamepadEffectParameters,
  ): Promise<GamepadHapticsResult>;

  /**
   * Resolves `"complete"` while the gamepad is connected. A playing effect
   * resolves `"preempted"`.
   *
   * @throws {@link DOMException} `InvalidStateError` when the gamepad is disconnected.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadHapticActuator/reset)
   */
  reset(): Promise<GamepadHapticsResult>;
}
declare var GamepadHapticActuator: {
  prototype: GamepadHapticActuator;
  new(): GamepadHapticActuator;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadHapticActuator/playEffect) */
interface GamepadEffectParameters {
  duration?: number;
  startDelay?: number;
  strongMagnitude?: number;
  weakMagnitude?: number;
  leftTrigger?: number;
  rightTrigger?: number;
}

/**
 * A pose that reports nothing. Every vector is null and both flags are false.
 *
 * @throws {@link TypeError} Illegal constructor.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose)
 */
declare class GamepadPose {
  constructor();

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/hasOrientation) */
  readonly hasOrientation: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/hasPosition) */
  readonly hasPosition: boolean;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/position) */
  readonly position: Float32Array<ArrayBuffer> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/linearVelocity) */
  readonly linearVelocity: Float32Array<ArrayBuffer> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/linearAcceleration) */
  readonly linearAcceleration: Float32Array<ArrayBuffer> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/orientation) */
  readonly orientation: Float32Array<ArrayBuffer> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/angularVelocity) */
  readonly angularVelocity: Float32Array<ArrayBuffer> | null;

  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadPose/angularAcceleration) */
  readonly angularAcceleration: Float32Array<ArrayBuffer> | null;
}

/**
 * Declared for {@link Gamepad.touches}, which stays empty.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadTouch)
 */
interface GamepadTouch {
  touchId: number;
  surfaceId: number;
  position: Float32Array<ArrayBuffer>;
  surfaceDimensions: DOMRectReadOnly | null;
}

/**
 * `gamepadconnected` and `gamepaddisconnected` on the main `globalThis`.
 *
 * [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadEvent)
 */
interface GamepadEvent extends Event {
  /** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadEvent/gamepad) */
  readonly gamepad: Gamepad;
}
declare var GamepadEvent: {
  prototype: GamepadEvent;
  new(type: string, eventInitDict?: GamepadEventInit): GamepadEvent;
};

/** [MDN Reference](https://developer.mozilla.org/docs/Web/API/GamepadEvent/GamepadEvent) */
interface GamepadEventInit extends EventInit {
  gamepad?: Gamepad | null;
}

interface ImportMeta {
  /**
   * Absolute `file:` URL of this module, including a `.ts` or `.mts` URL.
   * A fragment on the specifier stays on this URL.
   */
  url: string;

  /**
   * File-system path of `url`. A fragment is omitted.
   */
  filename: string;

  /**
   * Directory of `filename`, with no trailing separator except a root.
   */
  dirname: string;

  /**
   * Resolves `specifier` with the same loader as `import()`, relative to this module, and returns the absolute `file:` URL. A fragment on `specifier` stays on that URL.
   *
   * `parent`, when it is not `undefined`, is the parent module's `file:` URL. A `file:` specifier is normalized even when that file is absent. Any other specifier that does not resolve throws `TypeError`.
   *
   * @param specifier Converted with `ToString`.
   * @param parent Parent module `file:` URL. Omitted or `undefined` uses this module.
   * @throws {TypeError} The specifier does not resolve, or `parent` is not a `file:` URL.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Operators/import.meta/resolve)
   */
  resolve(specifier: string, parent?: string): string;
}

declare namespace WebAssembly {
  /** The **`WebAssembly.CompileError`** object indicates an error during WebAssembly decoding or validation. */
  interface CompileError extends Error {
  }

  var CompileError: {
    prototype: CompileError;
    new(message?: string): CompileError;
    (message?: string): CompileError;
  };

  /**
   * The **`WebAssembly.Exception`** object represents a runtime exception thrown in a Wasm module.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Exception)
   */
  interface Exception {
    /**
     * The **`stack`** read-only property of the WebAssembly.Exception object may contain a stack trace.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Exception/stack)
     */
    readonly stack: string | undefined;
    /**
     * The **`getArg()`** method of the Exception object can be used to get the value of a specified item in the exception's data arguments.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Exception/getArg)
     */
    getArg(exceptionTag: Tag, index: number): any;
    /**
     * The **`is()`** method of the Exception object can be used to test if the Exception matches a given tag.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Exception/is)
     */
    is(exceptionTag: Tag): boolean;
  }

  var Exception: {
    prototype: Exception;
    new(
      exceptionTag: Tag,
      payload: any[],
      options?: ExceptionOptions,
    ): Exception;
  };

  /**
   * A **`WebAssembly.Global`** object represents a global variable instance, accessible from both JavaScript and importable/exportable across one or more WebAssembly.Module instances. This allows dynamic linking of multiple modules.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Global)
   */
  interface Global<T extends ValueType = ValueType> {
    /**
     * The **`value`** property of the WebAssembly.Global object prototype returns the value contained inside the global variable.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Global/value)
     */
    value: ValueTypeMap[T];
    /** [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Global/valueOf) */
    valueOf(): ValueTypeMap[T];
  }

  var Global: {
    prototype: Global;
    new<T extends ValueType = ValueType>(
      descriptor: GlobalDescriptor<T>,
      v?: ValueTypeMap[T],
    ): Global<T>;
  };

  /**
   * A **`WebAssembly.Instance`** object is a stateful, executable instance of a WebAssembly.Module. Instance objects contain all the Exported WebAssembly functions that allow calling into WebAssembly code from JavaScript.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Instance)
   */
  interface Instance {
    /**
     * The **`exports`** read-only property of the WebAssembly.Instance object prototype returns an object containing as its members all the functions exported from the WebAssembly module instance, to allow them to be accessed and used by JavaScript.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Instance/exports)
     */
    readonly exports: Exports;
  }

  var Instance: {
    prototype: Instance;
    new(module: Module, importObject?: Imports): Instance;
  };

  /** The **`WebAssembly.LinkError`** object indicates an error during module instantiation (besides traps from the start function). */
  interface LinkError extends Error {
  }

  var LinkError: {
    prototype: LinkError;
    new(message?: string): LinkError;
    (message?: string): LinkError;
  };

  /**
   * The **`WebAssembly.Memory`** object is a resizable ArrayBuffer or SharedArrayBuffer that holds raw bytes of memory accessed by a WebAssembly.Instance.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Memory)
   */
  interface Memory<TArrayBuffer extends ArrayBufferLike = ArrayBufferLike> {
    /**
     * The read-only **`buffer`** prototype property of the WebAssembly.Memory object returns the buffer contained in the memory. Depending on whether or not the memory was constructed with shared: true, the buffer is either an ArrayBuffer or a SharedArrayBuffer.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Memory/buffer)
     */
    readonly buffer: TArrayBuffer;
    /**
     * The **`grow()`** prototype method of the WebAssembly.Memory object increases the size of the memory instance by a specified number of WebAssembly pages.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Memory/grow)
     */
    grow(delta: AddressValue): AddressValue;
    toFixedLengthBuffer(): TArrayBuffer;
    toResizableBuffer(): TArrayBuffer;
  }

  var Memory: {
    prototype: Memory;
    new(descriptor: MemoryDescriptor & { shared?: false }): Memory<ArrayBuffer>;
    new(descriptor: MemoryDescriptor): Memory<ArrayBufferLike>;
  };

  /**
   * A **`WebAssembly.Module`** object contains stateless WebAssembly code that has already been compiled by the browser — this can be efficiently shared with Workers, and instantiated multiple times.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Module)
   */
  interface Module {
  }

  var Module: {
    prototype: Module;
    new(
      bytes: AllowSharedBufferSource,
      options?: WebAssemblyCompileOptions,
    ): Module;
    /**
     * The WebAssembly.**`Module.customSections()`** static method returns a copy of the contents of all custom sections in the given module with the given string name.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Module/customSections_static)
     */
    customSections(moduleObject: Module, sectionName: string): ArrayBuffer[];
    /**
     * The WebAssembly.**`Module.exports()`** static method returns an array containing descriptions of all the declared exports of the given Module.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Module/exports_static)
     */
    exports(moduleObject: Module): ModuleExportDescriptor[];
    /**
     * The WebAssembly.**`Module.imports()`** static method returns an array containing descriptions of all the declared imports of the given Module.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Module/imports_static)
     */
    imports(moduleObject: Module): ModuleImportDescriptor[];
  };

  /** The **`WebAssembly.RuntimeError`** object is the error type that is thrown whenever WebAssembly specifies a trap. */
  interface RuntimeError extends Error {
  }

  var RuntimeError: {
    prototype: RuntimeError;
    new(message?: string): RuntimeError;
    (message?: string): RuntimeError;
  };

  /**
   * The **`WebAssembly.Table`** object is a JavaScript wrapper object — an array-like structure representing a WebAssembly table, which stores homogeneous references. A table created by JavaScript or in WebAssembly code will be accessible and mutable from both JavaScript and WebAssembly.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Table)
   */
  interface Table {
    /**
     * The read-only **`length`** prototype property of the WebAssembly.Table object returns the length of the table, i.e., the number of elements in the table.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Table/length)
     */
    readonly length: AddressValue;
    /**
     * The **`get()`** prototype method of the WebAssembly.Table() object retrieves the element stored at a given index.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Table/get)
     */
    get(index: AddressValue): any;
    /**
     * The **`grow()`** prototype method of the WebAssembly.Table object increases the size of the Table instance by a specified number of elements, filled with the provided value.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Table/grow)
     */
    grow(delta: AddressValue, value?: any): AddressValue;
    /**
     * The **`set()`** prototype method of the WebAssembly.Table object mutates a reference stored at a given index to a different value.
     *
     * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Table/set)
     */
    set(index: AddressValue, value?: any): void;
  }

  var Table: {
    prototype: Table;
    new(descriptor: TableDescriptor, value?: any): Table;
  };

  /**
   * The **`WebAssembly.Tag`** object represents a WebAssembly exception type that can be thrown in a Wasm module.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Tag)
   */
  interface Tag {
  }

  var Tag: {
    prototype: Tag;
    new(type: TagType): Tag;
  };

  interface ExceptionOptions {
    traceStack?: boolean;
  }

  interface GlobalDescriptor<T extends ValueType = ValueType> {
    mutable?: boolean;
    value: T;
  }

  interface MemoryDescriptor {
    address?: AddressType;
    initial: AddressValue;
    maximum?: AddressValue;
    shared?: boolean;
  }

  interface ModuleExportDescriptor {
    kind: ImportExportKind;
    name: string;
  }

  interface ModuleImportDescriptor {
    kind: ImportExportKind;
    module: string;
    name: string;
  }

  interface TableDescriptor {
    address?: AddressType;
    element: TableKind;
    initial: AddressValue;
    maximum?: AddressValue;
  }

  interface TagType {
    parameters: ValueType[];
  }

  interface ValueTypeMap {
    anyfunc: Function;
    externref: any;
    f32: number;
    f64: number;
    i32: number;
    i64: bigint;
    v128: never;
  }

  interface WebAssemblyCompileOptions {
    builtins?: string[];
    importedStringConstants?: string | null;
  }

  interface WebAssemblyInstantiatedSource {
    instance: Instance;
    module: Module;
  }

  type AddressType = "i32" | "i64";
  type ImportExportKind = "function" | "global" | "memory" | "table" | "tag";
  type TableKind = "anyfunc" | "externref";
  type AddressValue = number;
  type ExportValue = Function | Global | Memory | Table;
  type Exports = Record<string, ExportValue>;
  type ImportValue = ExportValue | Suspending | number;
  type Imports = Record<string, ModuleImports>;
  type ModuleImports = Record<string, ImportValue>;
  type ValueType = keyof ValueTypeMap;
  var JSTag: Tag;
  /**
   * The **`WebAssembly.Suspending`** object represents a suspending function — an asynchronous (`Promise`-based) JavaScript function that, when imported into a Wasm module and called from inside, will result in execution being suspended until the promise resolves.
   *
   * The argument is a JavaScript function. A WebAssembly exported function throws `TypeError`.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/Suspending)
   */
  interface Suspending {
  }

  var Suspending: {
    prototype: Suspending;
    new(fn: Function): Suspending;
  };

  /**
   * The **`WebAssembly.SuspendError`** object indicates an error during WebAssembly function suspension.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/SuspendError)
   */
  interface SuspendError extends Error {
  }

  var SuspendError: {
    prototype: SuspendError;
    new(message?: string): SuspendError;
    (message?: string): SuspendError;
  };

  /**
   * The **`WebAssembly.promising()`** static method wraps an exported Wasm function that relies on an asynchronous operation, turning the call into a `Promise`.
   *
   * The argument must be a WebAssembly exported function.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/promising_static)
   */
  function promising(fn: Function): (...args: any[]) => Promise<any>;

  /** [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/compile_static) */
  function compile(
    bytes: AllowSharedBufferSource,
    options?: WebAssemblyCompileOptions,
  ): Promise<Module>;
  /**
   * A compile-options argument is ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/compileStreaming_static)
   */
  function compileStreaming(
    source: Response | PromiseLike<Response>,
    options?: WebAssemblyCompileOptions,
  ): Promise<Module>;
  /** [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/instantiate_static) */
  function instantiate(
    bytes: AllowSharedBufferSource,
    importObject?: Imports,
    options?: WebAssemblyCompileOptions,
  ): Promise<WebAssemblyInstantiatedSource>;
  function instantiate(
    moduleObject: Module,
    importObject?: Imports,
  ): Promise<Instance>;
  /**
   * A compile-options argument is ignored.
   *
   * [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/instantiateStreaming_static)
   */
  function instantiateStreaming(
    source: Response | PromiseLike<Response>,
    importObject?: Imports,
    options?: WebAssemblyCompileOptions,
  ): Promise<WebAssemblyInstantiatedSource>;
  /** [MDN Reference](https://developer.mozilla.org/docs/WebAssembly/Reference/JavaScript_interface/validate_static) */
  function validate(
    bytes: AllowSharedBufferSource,
    options?: WebAssemblyCompileOptions,
  ): boolean;
  /**
   * Returns the instance behind a WebAssembly module namespace.
   *
   * @throws {@link TypeError} When `namespace` is not a WebAssembly module namespace.
   */
  function namespaceInstance(namespace: object): Instance;
}
