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

Yuzuko.test("getExtension enables a cap and queries report stored state", () => {
  const gl = new OffscreenCanvas(4, 2).getContext("webgl");
  assert(gl, "context");
  const names = gl.getSupportedExtensions();
  assert(names, "names");
  assert(
    names.join()
      === [
        "ANGLE_instanced_arrays",
        "EXT_blend_minmax",
        "EXT_frag_depth",
        "EXT_shader_texture_lod",
        "OES_element_index_uint",
        "OES_fbo_render_mipmap",
        "OES_standard_derivatives",
        "OES_vertex_array_object",
        "WEBGL_debug_renderer_info",
        "WEBGL_draw_buffers",
        "WEBGL_lose_context",
      ].join(),
    names.join(),
  );
  assert(gl.getExtension("no_such_extension") === null, "unknown");
  assert(gl.getExtension("ext_blend_minmax") === null, "case");

  gl.blendEquation(0x8007);
  assert(gl.getError() === gl.INVALID_ENUM, "minmax off");
  const blend = gl.getExtension("EXT_blend_minmax");
  assert(blend, "blend");
  assert(gl.getExtension("EXT_blend_minmax") === blend, "same blend");
  gl.blendEquation(blend.MIN_EXT);
  assert(gl.getError() === gl.NO_ERROR, "minmax on");
  assert(gl.getParameter(gl.BLEND_EQUATION) === blend.MIN_EXT, "equation");

  const indexes = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(indexes, "indexes");
  indexes.drawElements(indexes.TRIANGLES, 1, indexes.UNSIGNED_INT, 0);
  assert(indexes.getError() === indexes.INVALID_ENUM, "uint off");
  assert(indexes.getExtension("OES_element_index_uint"), "uint ext");
  indexes.drawElements(indexes.TRIANGLES, 1, indexes.UNSIGNED_INT, 0);
  assert(indexes.getError() === indexes.INVALID_OPERATION, "uint on");

  const plain = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(plain, "plain");
  plain.getParameter(0x9245);
  assert(plain.getError() === plain.INVALID_ENUM, "unmasked before");
  const info = gl.getExtension("WEBGL_debug_renderer_info");
  assert(info, "info");
  const vendor = gl.getParameter(info.UNMASKED_VENDOR_WEBGL);
  assert(typeof vendor === "string" && vendor.length > 0, String(vendor));
  assert(gl.getParameter(gl.VENDOR) === "Yuzuko", "masked vendor");

  const arrays = gl.getExtension("OES_vertex_array_object");
  assert(arrays, "vao");
  assert(!("createVertexArray" in gl), "no webgl2 vao");
  const array = arrays.createVertexArrayOES();
  assert(array, "vao object");
  // A generated name is not a vertex array until it is bound.
  assert(!arrays.isVertexArrayOES(array), "unbound name");
  arrays.bindVertexArrayOES(array);
  assert(arrays.isVertexArrayOES(array), "is vao");
  assert(gl.getParameter(arrays.VERTEX_ARRAY_BINDING_OES) === array, "bound");

  const angle = gl.getExtension("ANGLE_instanced_arrays");
  assert(angle, "angle");
  angle.vertexAttribDivisorANGLE(0, 1);
  assert(
    gl.getVertexAttrib(0, angle.VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE) === 1,
    "divisor",
  );
  let divisor = "";
  try {
    angle.vertexAttribDivisorANGLE(0, 2);
  } catch (error) {
    divisor = error instanceof DOMException ? error.name : "";
  }
  assert(divisor === "NotSupportedError", divisor);

  const shader = gl.createShader(gl.VERTEX_SHADER);
  assert(shader, "shader");
  const source = "attribute vec4 a; void main(){ gl_Position = a; }";
  gl.shaderSource(shader, source);
  assert(gl.getShaderSource(shader) === source, "source");

  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(4), gl.DYNAMIC_DRAW);
  assert(gl.getBufferParameter(gl.ARRAY_BUFFER, gl.BUFFER_SIZE) === 16, "size");
  assert(
    gl.getBufferParameter(gl.ARRAY_BUFFER, gl.BUFFER_USAGE) === gl.DYNAMIC_DRAW,
    "usage",
  );

  gl.vertexAttrib3f(1, 0.25, 0.5, 0.75);
  const current = gl.getVertexAttrib(
    1,
    gl.CURRENT_VERTEX_ATTRIB,
  ) as Float32Array;
  assert(
    current[0] === 0.25
      && current[1] === 0.5
      && current[2] === 0.75
      && current[3] === 1,
    [...current].join(),
  );

  gl.depthRange(0.25, 0.75);
  const range = gl.getParameter(gl.DEPTH_RANGE) as Float32Array;
  assert(range[0] === 0.25 && range[1] === 0.75, [...range].join());
  gl.hint(gl.GENERATE_MIPMAP_HINT, gl.NICEST);
  assert(gl.getParameter(gl.GENERATE_MIPMAP_HINT) === gl.NICEST, "hint");
  gl.polygonOffset(1, 2);
  assert(gl.getParameter(gl.POLYGON_OFFSET_FACTOR) === 1, "factor");
  assert(gl.getParameter(gl.POLYGON_OFFSET_UNITS) === 2, "units");
  gl.sampleCoverage(0.5, true);
  assert(gl.getParameter(gl.SAMPLE_COVERAGE_VALUE) === 0.5, "coverage");
  assert(gl.getParameter(gl.SAMPLE_COVERAGE_INVERT) === true, "invert");

  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(
    gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER) === gl.NEAREST,
    "mag",
  );

  const format = gl.getShaderPrecisionFormat(gl.VERTEX_SHADER, gl.HIGH_FLOAT);
  assert(format, "precision");
  assert(
    format.rangeMin === 127
      && format.rangeMax === 127
      && format.precision === 23,
    "high float",
  );
  assert(
    gl.getFramebufferAttachmentParameter(
      gl.FRAMEBUFFER,
      gl.BACK,
      gl.FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,
    ) === 0x8218,
    "default fb",
  );
  const renderbuffer = gl.createRenderbuffer();
  gl.bindRenderbuffer(gl.RENDERBUFFER, renderbuffer);
  gl.renderbufferStorage(gl.RENDERBUFFER, gl.RGBA4, 4, 2);
  assert(
    gl.getRenderbufferParameter(gl.RENDERBUFFER, gl.RENDERBUFFER_WIDTH) === 4,
    "rb width",
  );
  assert(
    gl.getRenderbufferParameter(gl.RENDERBUFFER, gl.RENDERBUFFER_RED_SIZE)
      === 8,
    "rb red",
  );

  const program = link(
    gl,
    "attribute vec2 a_pos; void main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }",
    "precision mediump float; uniform vec4 u_color; void main(){ gl_FragColor = u_color; }",
  );
  assert(
    gl.getProgramParameter(program, gl.VALIDATE_STATUS) === false,
    "not validated",
  );
  gl.validateProgram(program);
  assert(
    gl.getProgramParameter(program, gl.VALIDATE_STATUS) === true,
    "validated",
  );
  const color = gl.getUniformLocation(program, "u_color");
  assert(color, "u_color");
  gl.uniform4f(color, 0.25, 0.5, 0.75, 1);
  const value = gl.getUniform(program, color) as Float32Array;
  assert(
    value.length === 4
      && value[0] === 0.25
      && value[1] === 0.5
      && value[2] === 0.75
      && value[3] === 1,
    [...value].join(),
  );
  const other = gl.createProgram();
  assert(other, "other");
  gl.getError();
  gl.getUniform(other, color);
  assert(gl.getError() === gl.INVALID_OPERATION, "other program");

  const lose = gl.getExtension("WEBGL_lose_context");
  assert(lose, "lose");
  assert(gl.canvas instanceof OffscreenCanvas, "offscreen");
  let sawLost = false;
  gl.canvas.addEventListener("webglcontextlost", (event) => {
    sawLost = gl.isContextLost();
    event.preventDefault();
  });
  lose.loseContext();
  assert(sawLost, "lost during the event");
  assert(gl.isContextLost(), "stays lost");
  assert(gl.drawingBufferWidth === 0, "width");
  assert(gl.getContextAttributes() === null, "attributes");
  assert(gl.getSupportedExtensions() === null, "extensions while lost");
  assert(gl.getExtension("EXT_blend_minmax") === null, "extension while lost");
  assert(gl.getError() === gl.CONTEXT_LOST_WEBGL, "context lost");
  assert(gl.getError() === gl.NO_ERROR, "lost once");
  let sawRestored = false;
  gl.canvas.addEventListener("webglcontextrestored", () => {
    sawRestored = true;
  });
  lose.restoreContext();
  assert(sawRestored, "restored");
  assert(!gl.isContextLost(), "live again");
  assert(gl.getExtension("EXT_blend_minmax") === blend, "extension kept");
  gl.blendEquation(blend.MIN_EXT);
  assert(gl.getError() === gl.NO_ERROR, "cap restored");
});

function compiles(
  gl: WebGLRenderingContext | WebGL2RenderingContext,
  type: number,
  source: string,
): boolean {
  const shader = gl.createShader(type);
  assert(shader, "shader");
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  return gl.getShaderParameter(shader, gl.COMPILE_STATUS) === true;
}

Yuzuko.test("shader and mip extensions stay off until enabled", () => {
  const gl = new OffscreenCanvas(4, 4).getContext("webgl");
  assert(gl, "context");
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    4,
    4,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array(64),
  );
  gl.texImage2D(
    gl.TEXTURE_2D,
    1,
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
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    1,
  );
  assert(gl.getError() === gl.INVALID_VALUE, "mip off");
  const mip = gl.getExtension("OES_fbo_render_mipmap");
  assert(mip, "mip");
  assert(gl.getExtension("OES_fbo_render_mipmap") === mip, "same mip");
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    1,
  );
  assert(gl.getError() === gl.NO_ERROR, "mip on");
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "complete",
  );
  gl.viewport(0, 0, 2, 2);
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [255, 0, 0, 255]).flat(),
    "mip pixels",
  );
  assert(gl.getError() === gl.NO_ERROR, "mip clear");

  const derivative =
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(dFdx(1.0), 0.0, 0.0, 1.0); }\n";
  const pending = gl.createShader(gl.FRAGMENT_SHADER);
  assert(pending, "pending");
  gl.shaderSource(pending, derivative);
  gl.compileShader(pending);
  assert(
    gl.getShaderParameter(pending, gl.COMPILE_STATUS) === false,
    "derivative off",
  );
  gl.hint(0x8b8b, gl.NICEST);
  assert(gl.getError() === gl.INVALID_ENUM, "hint off");
  gl.getParameter(0x8b8b);
  assert(gl.getError() === gl.INVALID_ENUM, "parameter off");
  const derivatives = gl.getExtension("OES_standard_derivatives");
  assert(derivatives, "derivatives");
  assert(
    gl.getExtension("OES_standard_derivatives") === derivatives,
    "same derivatives",
  );
  assert(derivatives.FRAGMENT_SHADER_DERIVATIVE_HINT_OES === 0x8b8b, "const");
  assert(
    gl.getShaderParameter(pending, gl.COMPILE_STATUS) === false,
    "stays failed",
  );
  gl.compileShader(pending);
  assert(
    gl.getShaderParameter(pending, gl.COMPILE_STATUS) === false,
    "directive required",
  );
  gl.shaderSource(
    pending,
    "#extension GL_OES_standard_derivatives : enable\n" + derivative,
  );
  gl.compileShader(pending);
  assert(
    gl.getShaderParameter(pending, gl.COMPILE_STATUS) === true,
    gl.getShaderInfoLog(pending),
  );
  gl.hint(derivatives.FRAGMENT_SHADER_DERIVATIVE_HINT_OES, gl.NICEST);
  assert(gl.getError() === gl.NO_ERROR, "hint on");
  assert(
    gl.getParameter(derivatives.FRAGMENT_SHADER_DERIVATIVE_HINT_OES)
      === gl.NICEST,
    "hint stored",
  );

  const lod = gl.getExtension("EXT_shader_texture_lod");
  assert(lod, "lod");
  assert(
    compiles(
      gl,
      gl.VERTEX_SHADER,
      "attribute vec4 a_pos;\nuniform sampler2D u_tex;\nvoid main(){ gl_Position = texture2DLod(u_tex, a_pos.xy, 0.0); }\n",
    ),
    "vertex lod",
  );
  assert(
    !compiles(
      gl,
      gl.FRAGMENT_SHADER,
      "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLod(u_tex, vec2(0.0), 0.0); }\n",
    ),
    "fragment lod",
  );
  assert(
    !compiles(
      gl,
      gl.FRAGMENT_SHADER,
      "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLodEXT(u_tex, vec2(0.0), 0.0); }\n",
    ),
    "ext lod without a directive",
  );
  assert(
    compiles(
      gl,
      gl.FRAGMENT_SHADER,
      "#extension GL_EXT_shader_texture_lod : enable\nprecision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLodEXT(u_tex, vec2(0.0), 0.0); }\n",
    ),
    "ext lod",
  );

  assert(
    !compiles(
      gl,
      gl.FRAGMENT_SHADER,
      "#extension GL_EXT_frag_depth : enable\nprecision mediump float;\nvoid main(){ gl_FragDepthEXT = 0.2; }\n",
    ),
    "frag depth before enable",
  );
  const depth = gl.getExtension("EXT_frag_depth");
  assert(depth, "depth");
  assert(
    compiles(
      gl,
      gl.FRAGMENT_SHADER,
      "#extension GL_EXT_frag_depth : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); gl_FragDepthEXT = 0.2; }\n",
    ),
    "frag depth",
  );
  assert(
    !compiles(
      gl,
      gl.FRAGMENT_SHADER,
      "precision mediump float;\nvoid main(){ gl_FragDepth = 0.2; }\n",
    ),
    "unsuffixed frag depth",
  );

  const gl2 = new OffscreenCanvas(2, 2).getContext("webgl2");
  assert(gl2, "webgl2");
  const listed = gl2.getSupportedExtensions();
  assert(listed, "webgl2 names");
  assert(
    listed.join() === "WEBGL_debug_renderer_info,WEBGL_lose_context",
    listed.join(),
  );
  for (
    const name of [
      "ANGLE_instanced_arrays",
      "EXT_blend_minmax",
      "EXT_frag_depth",
      "EXT_shader_texture_lod",
      "OES_element_index_uint",
      "OES_fbo_render_mipmap",
      "OES_standard_derivatives",
      "OES_vertex_array_object",
      "WEBGL_draw_buffers",
    ]
  ) {
    assert(gl2.getExtension(name) === null, name);
  }
  assert(gl2.getExtension("WEBGL_lose_context"), "webgl2 lose");
  assert(gl2.getExtension("WEBGL_debug_renderer_info"), "webgl2 renderer");
  const vao = gl2.createVertexArray();
  gl2.bindVertexArray(vao);
  assert(gl2.isVertexArray(vao), "webgl2 vao");
  gl2.blendEquation(gl2.MIN);
  assert(gl2.getError() === gl2.NO_ERROR, "webgl2 min");
  gl2.drawElements(gl2.TRIANGLES, 1, gl2.UNSIGNED_INT, 0);
  assert(gl2.getError() === gl2.INVALID_OPERATION, "webgl2 uint");
  const texture2 = gl2.createTexture();
  gl2.bindTexture(gl2.TEXTURE_2D, texture2);
  gl2.texImage2D(
    gl2.TEXTURE_2D,
    0,
    gl2.RGBA,
    4,
    4,
    0,
    gl2.RGBA,
    gl2.UNSIGNED_BYTE,
    new Uint8Array(64),
  );
  gl2.texImage2D(
    gl2.TEXTURE_2D,
    1,
    gl2.RGBA,
    2,
    2,
    0,
    gl2.RGBA,
    gl2.UNSIGNED_BYTE,
    new Uint8Array(16),
  );
  const framebuffer2 = gl2.createFramebuffer();
  gl2.bindFramebuffer(gl2.FRAMEBUFFER, framebuffer2);
  gl2.framebufferTexture2D(
    gl2.FRAMEBUFFER,
    gl2.COLOR_ATTACHMENT0,
    gl2.TEXTURE_2D,
    texture2,
    1,
  );
  assert(gl2.getError() === gl2.NO_ERROR, "webgl2 level");
  assert(gl2.FRAGMENT_SHADER_DERIVATIVE_HINT === 0x8b8b, "webgl2 hint name");
  gl2.hint(gl2.FRAGMENT_SHADER_DERIVATIVE_HINT, gl2.FASTEST);
  assert(gl2.getError() === gl2.NO_ERROR, "webgl2 hint");
  assert(
    gl2.getParameter(gl2.FRAGMENT_SHADER_DERIVATIVE_HINT) === gl2.FASTEST,
    "webgl2 stored",
  );
  assert(
    compiles(
      gl2,
      gl2.FRAGMENT_SHADER,
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(dFdx(1.0), 0.0, 0.0, 1.0); gl_FragDepth = 0.25; }\n",
    ),
    "webgl2 core",
  );
});
