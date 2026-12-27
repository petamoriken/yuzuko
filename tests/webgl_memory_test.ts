// Run with `--expose-gc`.
declare const gc: () => void;

type Tagged = { tag?: number };

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

async function turn(): Promise<void> {
  // A `WeakRef` keeps its target until the current task ends.
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  gc();
}

// Creates enough objects that the context sweeps its wrappers.
async function sweep(gl: WebGL2RenderingContext): Promise<void> {
  for (let round = 0; round < 3; round++) {
    await turn();
    for (let i = 0; i < 300; i++) {
      gl.deleteBuffer(gl.createBuffer());
      gl.createTexture();
    }
    await turn();
  }
}

// Outside the tests, so that no suspended local holds a dereferenced value.
function alive(refs: WeakRef<object>[]): number {
  return refs.filter((ref) => ref.deref() !== undefined).length;
}

function context(): WebGL2RenderingContext {
  const gl = new OffscreenCanvas(4, 4).getContext("webgl2");
  assert(gl, "webgl2");
  return gl;
}

// A program that fills the viewport with the color of its second attribute.
function setUp(gl: WebGL2RenderingContext): void {
  const program = gl.createProgram()!;
  const sources = [
    [
      gl.VERTEX_SHADER,
      `#version 300 es
      layout(location = 0) in vec2 position;
      layout(location = 1) in vec4 color;
      out vec4 shade;
      void main() { shade = color; gl_Position = vec4(position, 0, 1); }`,
    ],
    [
      gl.FRAGMENT_SHADER,
      `#version 300 es
      precision mediump float;
      in vec4 shade;
      out vec4 result;
      void main() { result = shade; }`,
    ],
  ] as const;
  for (const [type, source] of sources) {
    const shader = gl.createShader(type)!;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  gl.useProgram(program);
  const array = gl.createVertexArray();
  gl.bindVertexArray(array);
  const data = [[-1, -1, 3, -1, -1, 3], [0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1]];
  data.forEach((values, location) => {
    const buffer = gl.createBuffer();
    (buffer as Tagged).tag = location;
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(values), gl.STATIC_DRAW);
    gl.vertexAttribPointer(location, location ? 4 : 2, gl.FLOAT, false, 0, 0);
    gl.enableVertexAttribArray(location);
  });
  gl.bindBuffer(gl.ARRAY_BUFFER, null);
}

Yuzuko.test("objects the context refers to outlive their names", async () => {
  const gl = context();
  setUp(gl);
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  (() => {
    const texture = gl.createTexture();
    (texture as Tagged).tag = 7;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 4, 4);
    gl.framebufferTexture2D(
      gl.FRAMEBUFFER,
      gl.COLOR_ATTACHMENT0,
      gl.TEXTURE_2D,
      texture,
      0,
    );
    gl.bindTexture(gl.TEXTURE_2D, null);
  })();
  await sweep(gl);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const pixel = new Uint8Array(4);
  gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
  assert(pixel.join() === "0,255,0,255", `pixel: ${pixel}`);
  assert(gl.getError() === gl.NO_ERROR, "error");
  const attached = gl.getFramebufferAttachmentParameter(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,
  );
  assert(attached.tag === 7, "texture");
  for (const location of [0, 1]) {
    const buffer = gl.getVertexAttrib(
      location,
      gl.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING,
    );
    assert(buffer.tag === location, "buffer");
  }
  const program = gl.getParameter(gl.CURRENT_PROGRAM);
  assert(gl.getAttachedShaders(program)!.length === 2, "shaders");
});

Yuzuko.test("an object nothing refers to is freed", async () => {
  const gl = context();
  const refs = Array.from({ length: 4 }, () => {
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.bindTexture(gl.TEXTURE_2D, null);
    return new WeakRef<object>(texture!);
  });
  for (let round = 0; round < 3 && alive(refs) > 1; round++) {
    await sweep(gl);
  }
  assert(alive(refs) <= 1, "still alive");
  assert(gl.getError() === gl.NO_ERROR, "error");
});
