// Input that nests or chains deeply, or asks for too much, fails as an
// exception or succeeds. It must not abort the process.

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

Yuzuko.test("nested SVG groups decode or are refused", async () => {
  const svg = (depth: number) =>
    new Blob([
      `<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">`
      + "<g>".repeat(depth) + "</g>".repeat(depth) + "</svg>",
    ], { type: "image/svg+xml" });
  (await createImageBitmap(svg(1000))).close();
  // CSS math has its own walk over the tree, which once grew with the cube of
  // the depth and took seconds here.
  const math = (depth: number) =>
    new Blob([
      `<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">`
      + "<g>".repeat(depth) + `<rect width="calc(1px)" height="4"/>`
      + "</g>".repeat(depth) + "</svg>",
    ], { type: "image/svg+xml" });
  const start = performance.now();
  (await createImageBitmap(math(1000))).close();
  assert(performance.now() - start < 5000, "the CSS math walk is slow");
  let refused = "";
  await createImageBitmap(math(100_000)).catch((error) => refused = error.name);
  assert(refused !== "", "a very deep document with CSS math was accepted");
  let name = "";
  await createImageBitmap(svg(100_000)).catch((error) => name = error.name);
  assert(name !== "", "a very deep document was accepted");
});

Yuzuko.test("a long WGSL expression is refused", async () => {
  const adapter = await navigator.gpu.requestAdapter();
  const device = await adapter!.requestDevice();
  let name = "";
  try {
    device.createShaderModule({
      code: `fn f() -> f32 { var a = 1.0; return a${"+a".repeat(5000)}; }`,
    });
  } catch (error) {
    name = (error as Error).name;
  }
  assert(name === "NotSupportedError", name);
  for (
    const body of [
      `let x = ${"- ".repeat(30_000)}1.0;`,
      `let x = ${"!".repeat(30_000)}true;`,
      `if false {} ${"else if false {} ".repeat(30_000)}`,
    ]
  ) {
    let refused = "";
    try {
      device.createShaderModule({ code: `fn f() { ${body} }` });
    } catch (error) {
      refused = (error as Error).name;
    }
    assert(refused === "NotSupportedError", refused);
  }
  // Within the limit, the module and its pipeline do not overflow a stack.
  const module = device.createShaderModule({
    code: "@compute @workgroup_size(1) fn main() { var a = 1.0; var b = a"
      + `${"+a".repeat(1000)}; }`,
  });
  await device.createComputePipelineAsync({
    layout: "auto",
    compute: { module },
  }).catch(() => {});
  device.destroy();
});

Yuzuko.test("long GLSL chains are refused", () => {
  const gl = new OffscreenCanvas(4, 4).getContext("webgl2")!;
  for (
    const body of [
      `void main() { ${"if (true); else ".repeat(3000)}; }`,
      `void main() { vec4 v = vec4(1); o = v${".xyzw".repeat(3000)}; }`,
      // Refused before the rewrites, which would take a minute here.
      `void main() { float a = 1.0; o = vec4(a${"+a".repeat(20_000)}); }`,
    ]
  ) {
    const shader = gl.createShader(gl.FRAGMENT_SHADER)!;
    gl.shaderSource(
      shader,
      `#version 300 es\nprecision highp float; out vec4 o; ${body}`,
    );
    gl.compileShader(shader);
    assert(!gl.getShaderParameter(shader, gl.COMPILE_STATUS), "compiled");
  }
});

Yuzuko.test("deep input in a worker does not overflow its stack", async () => {
  const url = new URL("workers/deep_input.js", import.meta.url);
  const worker = new Worker(url, { type: "module" });
  const done = await new Promise<string>((resolve, reject) => {
    worker.onmessage = (event) => resolve(event.data);
    worker.onerror = (event) => {
      event.preventDefault();
      reject(new Error(event.message));
    };
  });
  worker.terminate();
  assert(done === "done", done);
});

Yuzuko.test("a long audio graph renders", async () => {
  const context = new OfflineAudioContext(1, 128, 48000);
  const source = context.createConstantSource();
  source.start();
  let node: AudioNode = source;
  for (let i = 0; i < 5000; i++) {
    node = node.connect(context.createGain());
  }
  node.connect(context.destination);
  const rendered = await context.startRendering();
  assert(rendered.getChannelData(0)[0] === 1, "the signal was lost");
});

Yuzuko.test("a suspend time past the end is refused", async () => {
  const context = new OfflineAudioContext(1, 128, 48000);
  let name = "";
  await context.suspend(1e300).catch((error) => name = error.name);
  assert(name === "InvalidStateError", name);
});

Yuzuko.test("a font without its head table does not load", async () => {
  const url = new URL("fonts/YuzukoTest.ttf", import.meta.url);
  const bytes = await (await fetch(url)).bytes();
  const view = new DataView(bytes.buffer);
  for (let i = 0; i < view.getUint16(4); i++) {
    const offset = 12 + 16 * i;
    const tag = String.fromCharCode(...bytes.slice(offset, offset + 4));
    if (tag === "head") {
      bytes[offset] = 122;
    }
  }
  let name = "";
  await new FontFace("broken", bytes).load().catch((e) => name = e.name);
  assert(name !== "", "the font loaded");
});

// The rejections of `completed` and `tracks.ready` are the decoder's own.
Yuzuko.test("an ImageDecoder failure can be caught", async () => {
  const url = new URL("fixtures/images/corners.png", import.meta.url);
  const decoder = new ImageDecoder({
    data: await (await fetch(url)).bytes(),
    type: "image/png",
    desiredWidth: 100_000,
    desiredHeight: 100_000,
  });
  let name = "";
  await decoder.decode().catch((error) => name = error.name);
  assert(name === "EncodingError", name);
  await new Promise((resolve) => setTimeout(resolve, 50));
});
