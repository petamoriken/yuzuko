function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function bytes(values: number[]): Uint8Array {
  return new Uint8Array(values);
}

function read(
  gl: WebGLRenderingContext,
  width: number,
  height: number,
): number[] {
  const pixels = new Uint8Array(width * height * 4);
  gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  return [...pixels];
}

function equal(actual: number[], expected: number[], label: string): void {
  assert(actual.join() === expected.join(), `${label} ${actual.join()}`);
}

function link(
  gl: WebGLRenderingContext,
  vertex: string,
  fragment: string,
): WebGLProgram {
  const program = gl.createProgram();
  assert(program, "program");
  for (
    const [type, source] of [
      [gl.VERTEX_SHADER, vertex],
      [gl.FRAGMENT_SHADER, fragment],
    ] as const
  ) {
    const shader = gl.createShader(type);
    assert(shader, "shader");
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    assert(gl.getShaderParameter(shader, gl.COMPILE_STATUS) === true, source);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  assert(gl.getProgramParameter(program, gl.LINK_STATUS) === true, "link");
  gl.useProgram(program);
  return program;
}

const TRIANGLE = new Float32Array([-1, -1, 3, -1, -1, 3]);

function bindTriangle(gl: WebGLRenderingContext, program: WebGLProgram): void {
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, TRIANGLE, gl.STATIC_DRAW);
  const location = gl.getAttribLocation(program, "a_pos");
  gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(location);
}

Yuzuko.test("getContext returns one WebGL context", () => {
  const canvas = new OffscreenCanvas(4, 4);
  const gl = canvas.getContext("webgl");
  assert(gl instanceof WebGLRenderingContext, "webgl");
  assert(!(gl instanceof WebGL2RenderingContext), "not webgl2");
  assert(canvas.getContext("webgl") === gl, "same");
  assert(canvas.getContext("webgl2") === null, "other webgl");
  assert(canvas.getContext("2d") === null, "other 2d");
  let unknown = "";
  try {
    canvas.getContext("nope");
  } catch (error) {
    unknown = error instanceof TypeError ? error.name : "";
  }
  assert(unknown === "TypeError", unknown);
  assert(!("createVertexArray" in gl), "no vao");
  assert(!("texImage3D" in gl), "no texImage3D");
  assert(!("drawBuffers" in gl), "no drawBuffers");
  const fresh = new OffscreenCanvas(1, 1);
  const gl2 = fresh.getContext("webgl2");
  assert(gl2 instanceof WebGL2RenderingContext, "webgl2");
  assert(!(gl2 instanceof WebGLRenderingContext), "separate");
  assert(fresh.getContext("webgl") === null, "webgl after webgl2");
  let divisor = "";
  try {
    gl2.vertexAttribDivisor(0, 2);
  } catch (error) {
    divisor = error instanceof DOMException ? error.name : "";
  }
  assert(divisor === "NotSupportedError", divisor);
});

Yuzuko.test("clear and scissor read back exact bytes", () => {
  const gl = new OffscreenCanvas(4, 4).getContext("webgl");
  assert(gl, "context");
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  equal(
    read(gl, 4, 4),
    Array.from({ length: 16 }, () => [255, 0, 0, 255]).flat(),
    "clear",
  );
  gl.scissor(0, 0, 4, 2);
  gl.enable(gl.SCISSOR_TEST);
  gl.clearColor(0, 0, 1, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  const pixels = read(gl, 4, 4);
  equal(
    pixels.slice(0, 32),
    Array.from({ length: 8 }, () => [0, 0, 255, 255]).flat(),
    "bottom",
  );
  equal(
    pixels.slice(32),
    Array.from({ length: 8 }, () => [255, 0, 0, 255]).flat(),
    "top",
  );
});

Yuzuko.test("an ES 1.00 drawArrays triangle is exact red", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, program);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [255, 0, 0, 255]).flat(),
    "red",
  );
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("a uniform changes the next draw", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform vec4 u_color;\nvoid main(){ gl_FragColor = u_color; }\n",
  );
  bindTriangle(gl, program);
  const color = gl.getUniformLocation(program, "u_color");
  assert(color, "location");
  gl.uniform4f(color, 1, 0, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "red");
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "blue");
});

Yuzuko.test("drawElements keeps clip Z of -1 and 1", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const near = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, -1.0, 1.0); }\n",
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, near);
  const indices = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, bytes([0, 1, 2]), gl.STATIC_DRAW);
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "near");
  const far = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 1.0, 1.0); }\n",
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 0.0, 1.0, 1.0); }\n",
  );
  bindTriangle(gl, far);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "far");
});

Yuzuko.test("depth, scissor, and cull change later pixels", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nuniform float u_z;\nvoid main(){ gl_Position = vec4(a_pos, u_z, 1.0); }\n",
    "precision mediump float;\nuniform vec4 u_color;\nvoid main(){ gl_FragColor = u_color; }\n",
  );
  bindTriangle(gl, program);
  const depth = gl.getUniformLocation(program, "u_z");
  const color = gl.getUniformLocation(program, "u_color");
  assert(depth && color, "uniforms");
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LESS);
  gl.uniform1f(depth, 0);
  gl.uniform4f(color, 1, 0, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.uniform1f(depth, 0.9);
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "depth");
  gl.uniform1f(depth, -0.5);
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "closer");

  gl.disable(gl.DEPTH_TEST);
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.scissor(0, 0, 1, 2);
  gl.enable(gl.SCISSOR_TEST);
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const pixels = read(gl, 2, 2);
  equal(pixels.slice(0, 4), [0, 0, 255, 255], "scissor left");
  equal(pixels.slice(4, 8), [255, 0, 0, 255], "scissor right");

  gl.disable(gl.SCISSOR_TEST);
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.enable(gl.CULL_FACE);
  gl.cullFace(gl.BACK);
  gl.frontFace(gl.CCW);
  gl.uniform4f(color, 1, 1, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 255, 255, 255], "front");
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.frontFace(gl.CW);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 0, 255], "culled");
});

Yuzuko.test("UNPACK_FLIP_Y_WEBGL reverses uploaded rows", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl");
  assert(gl, "context");
  const source = bytes([
    255,
    0,
    0,
    255,
    0,
    255,
    0,
    255,
    0,
    0,
    255,
    255,
    255,
    255,
    255,
    255,
  ]);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([
      -1,
      -1,
      0,
      0,
      1,
      -1,
      1,
      0,
      -1,
      1,
      0,
      1,
      1,
      1,
      1,
      1,
    ]),
    gl.STATIC_DRAW,
  );
  const indices = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
  gl.bufferData(
    gl.ELEMENT_ARRAY_BUFFER,
    bytes([0, 1, 2, 2, 1, 3]),
    gl.STATIC_DRAW,
  );
  const program = link(
    gl,
    "attribute vec2 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\nvoid main(){ v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
  );
  const pos = gl.getAttribLocation(program, "a_pos");
  const uv = gl.getAttribLocation(program, "a_uv");
  gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 16, 0);
  gl.vertexAttribPointer(uv, 2, gl.FLOAT, false, 16, 8);
  gl.enableVertexAttribArray(pos);
  gl.enableVertexAttribArray(uv);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    2,
    2,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    source,
  );
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 2, 2), [...source], "oriented");
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 1);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    2,
    2,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    source,
  );
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(
    read(gl, 2, 2),
    [0, 0, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255, 0, 255, 0, 255],
    "flipped",
  );
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
  gl.texSubImage2D(
    gl.TEXTURE_2D,
    0,
    0,
    0,
    1,
    1,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    bytes([0, 255, 0, 255]),
  );
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "subimage");
});

Yuzuko.test("a rejected shader stores a log", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const shader = gl.createShader(gl.VERTEX_SHADER);
  assert(shader, "shader");
  gl.shaderSource(shader, "this is not a shader");
  gl.compileShader(shader);
  assert(gl.getShaderParameter(shader, gl.COMPILE_STATUS) === false, "status");
  assert(gl.getShaderInfoLog(shader).length > 0, "log");
});

Yuzuko.test("a framebuffer attachment reads back", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl");
  assert(gl, "context");
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    2,
    2,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array(16),
  );
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER)
      === gl.FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT,
    "missing",
  );
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    0,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "complete",
  );
  gl.viewport(0, 0, 2, 2);
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 0, 0, 1, -1, 1, 0, -1, 1, 0, 1, 1, 1, 1, 1]),
    gl.STATIC_DRAW,
  );
  const indices = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
  gl.bufferData(
    gl.ELEMENT_ARRAY_BUFFER,
    bytes([0, 1, 2, 2, 1, 3]),
    gl.STATIC_DRAW,
  );
  const program = link(
    gl,
    "attribute vec2 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\nvoid main(){ v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
  );
  const pos = gl.getAttribLocation(program, "a_pos");
  const uv = gl.getAttribLocation(program, "a_uv");
  gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 16, 0);
  gl.vertexAttribPointer(uv, 2, gl.FLOAT, false, 16, 8);
  gl.enableVertexAttribArray(pos);
  gl.enableVertexAttribArray(uv);
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [0, 255, 0, 255]).flat(),
    "fbo",
  );
});

Yuzuko.test("WebGL2 instances, uniform blocks, and texImage3D", () => {
  const gl = new OffscreenCanvas(2, 1).getContext("webgl2");
  assert(gl, "context");
  const positions = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, positions);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 0.2, -1, -1, 1]),
    gl.STATIC_DRAW,
  );
  const offsets = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, offsets);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 1]), gl.STATIC_DRAW);
  const vao = gl.createVertexArray();
  assert(vao, "vao");
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, positions);
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nin float a_off;\nout float v_off;\nvoid main(){ v_off = a_off; gl_Position = vec4(a_pos + vec2(a_off, 0.0), 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nin float v_off;\nout vec4 o;\nvoid main(){ o = vec4(v_off, 0.0, 1.0 - v_off, 1.0); }\n",
  );
  const pos = gl.getAttribLocation(program, "a_pos");
  const off = gl.getAttribLocation(program, "a_off");
  gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(pos);
  gl.bindBuffer(gl.ARRAY_BUFFER, offsets);
  gl.vertexAttribPointer(off, 1, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(off);
  gl.vertexAttribDivisor(off, 1);
  gl.bindVertexArray(null);
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, 2);
  equal(read(gl, 2, 1), [0, 0, 0, 255, 0, 0, 0, 255], "unbound");
  gl.bindVertexArray(vao);
  gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, 2);
  const instanced = read(gl, 2, 1);
  equal(instanced.slice(0, 4), [0, 0, 255, 255], "instance0");
  equal(instanced.slice(4, 8), [255, 0, 0, 255], "instance1");

  const block = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nlayout(std140) uniform Block { vec4 u_color; };\nout vec4 o;\nvoid main(){ o = u_color; }\n",
  );
  gl.bindBuffer(gl.ARRAY_BUFFER, positions);
  const blockPos = gl.getAttribLocation(block, "a_pos");
  gl.vertexAttribPointer(blockPos, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(blockPos);
  const data = new ArrayBuffer(512);
  new Float32Array(data, 0, 4).set([1, 0, 0, 1]);
  new Float32Array(data, 256, 4).set([0, 0, 1, 1]);
  const uniform = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, uniform);
  gl.bufferData(gl.UNIFORM_BUFFER, data, gl.STATIC_DRAW);
  const index = gl.getUniformBlockIndex(block, "Block");
  gl.uniformBlockBinding(block, index, 0);
  gl.bindBufferRange(gl.UNIFORM_BUFFER, 0, uniform, 256, 256);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "uniform block");

  const solid = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, solid);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 3, -1, -1, 3]),
    gl.STATIC_DRAW,
  );
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_3D, texture);
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texImage3D(
    gl.TEXTURE_3D,
    0,
    gl.RGBA,
    1,
    1,
    2,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    bytes([255, 0, 0, 255, 0, 0, 255, 255]),
  );
  const sampled = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform mediump sampler3D u_tex;\nuniform float u_z;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec3(0.5, 0.5, u_z)); }\n",
  );
  const samplePos = gl.getAttribLocation(sampled, "a_pos");
  gl.bindBuffer(gl.ARRAY_BUFFER, solid);
  gl.vertexAttribPointer(samplePos, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(samplePos);
  const depth = gl.getUniformLocation(sampled, "u_z");
  assert(depth, "u_z");
  gl.uniform1f(depth, 0.25);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "slice0");
  gl.uniform1f(depth, 0.75);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "slice1");
});

Yuzuko.test("a window surface and a worker canvas return WebGL", async () => {
  const window = new Yuzuko.Window({ width: 8, height: 8, title: "webgl" });
  const surface = window.surface.getContext("webgl");
  assert(surface instanceof WebGLRenderingContext, "surface");
  assert(surface.canvas === window.surface, "surface canvas");
  surface.clearColor(1, 0, 0, 1);
  surface.clear(surface.COLOR_BUFFER_BIT);
  equal(read(surface, 1, 1), [255, 0, 0, 255], "surface pixels");
  window.close();

  const worker = new Worker(
    new URL("./workers/webgl_clear.ts", import.meta.url),
    { type: "module" },
  );
  const painted = await new Promise<number[]>((resolve, reject) => {
    worker.onmessage = (event: MessageEvent) => resolve(event.data as number[]);
    worker.onerror = (event: ErrorEvent) => {
      reject(new Error(event.message || "worker"));
    };
  });
  equal(
    painted,
    Array.from({ length: 4 }, () => [0, 255, 0, 255]).flat(),
    "worker",
  );
  worker.terminate();
});

Yuzuko.test(
  "getContext converts options before the mode and the detached check",
  () => {
    const canvas = new OffscreenCanvas(2, 2);
    let nested = 0;
    const outer = canvas.getContext("2d", {
      get willReadFrequently() {
        nested += 1;
        canvas.getContext("webgl");
        return true;
      },
    });
    assert(nested === 1, "nested getter");
    assert(outer === null, "2d does not replace webgl");
    const kept = canvas.getContext("webgl");
    assert(kept instanceof WebGLRenderingContext, "webgl kept");
    assert(canvas.getContext("2d") === null, "2d stays null");

    let again = 0;
    const second = canvas.getContext("2d", {
      get alpha() {
        again += 1;
        return false;
      },
    });
    assert(again === 1, "options while webgl exists");
    assert(second === null, "still null");

    const fresh = new OffscreenCanvas(2, 2);
    let transferred = "";
    try {
      fresh.getContext("webgl", {
        get alpha() {
          structuredClone(fresh, { transfer: [fresh] });
          return false;
        },
      });
    } catch (error) {
      transferred = error instanceof DOMException ? error.name : "";
    }
    assert(transferred === "InvalidStateError", transferred);
    let after = "";
    try {
      fresh.getContext("2d");
    } catch (error) {
      after = error instanceof DOMException ? error.name : "";
    }
    assert(after === "InvalidStateError", after);

    const detached = new OffscreenCanvas(1, 1);
    structuredClone(detached, { transfer: [detached] });
    let early = "";
    try {
      detached.getContext("webgl", {
        get alpha() {
          throw new TypeError("getter");
        },
      });
    } catch (error) {
      early = error instanceof TypeError ? "TypeError" : "";
    }
    assert(early === "TypeError", early);
  },
);
