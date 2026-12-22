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

/// Returns to the event loop until `done` holds, at most 200 times.
async function returnToEventLoop(done: () => boolean): Promise<void> {
  for (let attempt = 0; attempt < 200 && !done(); attempt++) {
    await new Promise((resolve) => setTimeout(resolve, 1));
  }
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
  assert(!("blitFramebuffer" in gl), "no blit");
  assert(!("renderbufferStorageMultisample" in gl), "no multisample");
  assert(!("copyBufferSubData" in gl), "no copy");
  assert(!("drawRangeElements" in gl), "no range");
  assert(!("uniform1ui" in gl), "no uint");
  assert(!("getUniformIndices" in gl), "no indices");
  assert(!("vertexAttribIPointer" in gl), "no ipointer");
  const fresh = new OffscreenCanvas(1, 1);
  const gl2 = fresh.getContext("webgl2");
  assert(gl2 instanceof WebGL2RenderingContext, "webgl2");
  assert(!(gl2 instanceof WebGLRenderingContext), "separate");
  assert(fresh.getContext("webgl") === null, "webgl after webgl2");
  gl2.vertexAttribDivisor(0, 2);
  assert(gl2.getError() === gl2.NO_ERROR, "divisor");
  assert(
    gl2.getVertexAttrib(0, gl2.VERTEX_ATTRIB_ARRAY_DIVISOR) === 2,
    "divisor 2",
  );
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

Yuzuko.test("a struct uniform reads each element of an array field", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nstruct S { float a[2]; vec2 b[2]; bool c[2]; };\nuniform S u;\n"
      + "void main(){ gl_FragColor = vec4(u.a[1], u.b[1].y, u.c[1] ? 1.0 : 0.0, 1.0); }\n",
  );
  bindTriangle(gl, program);
  gl.uniform1fv(gl.getUniformLocation(program, "u.a"), [0, 1]);
  gl.uniform2fv(gl.getUniformLocation(program, "u.b"), [0, 0, 0, 1]);
  gl.uniform1iv(gl.getUniformLocation(program, "u.c"), [0, 1]);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 255, 255, 255], "elements");
  const c = gl.getActiveUniform(program, 2);
  assert(c?.name === "u.c[0]" && c.type === gl.BOOL && c.size === 2, "bool");
  const second = gl.getUniformLocation(program, "u.c[1]");
  assert(second, "location");
  assert(gl.getUniform(program, second) === true, "getUniform");
});

Yuzuko.test("a struct varying carries matrix and array fields", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const struct = "struct S { mat2 m; float a[2]; vec2 c; };\n";
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\n" + struct
      + "out S v;\nout float w;\n"
      + "void main(){ v = S(mat2(1.0), float[2](0.0, 1.0), vec2(0.0)); v.c.y = 1.0; w = 1.0;"
      + " gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\n" + struct
      + "in S v;\nin float w;\nout vec4 o;\n"
      + "void main(){ S s = v; o = vec4(s.m[1][1], v.a[1], v.c.y * w, 1.0); }\n",
  );
  bindTriangle(gl, program);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 255, 255, 255], "fields");
});

Yuzuko.test("a uniform block reads booleans, two-row matrices, and float arrays", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision highp float;\nstruct C { bool f; };\n"
      + "uniform Data { float a[2]; mat2 m; bool b; C c; } U;\nout vec4 o;\n"
      + "void main(){ o = vec4(U.a[1], U.m[1][0], U.b ? 1.0 : 0.0, U.c.f ? 1.0 : 0.375); }\n",
  );
  bindTriangle(gl, program);
  // a[0] at 0, a[1] at 16, m at 32 and 48, b at 64, c.f at 80.
  const data = new ArrayBuffer(96);
  const floats = new Float32Array(data);
  floats[4] = 0.25;
  floats[12] = 0.625;
  new Int32Array(data)[16] = 1;
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
  gl.bufferData(gl.UNIFORM_BUFFER, data, gl.STATIC_DRAW);
  gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, buffer);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [64, 159, 255, 96], "pixel");
  const indices = gl.getUniformIndices(program, ["Data.m", "Data.c.f"]);
  assert(indices instanceof Uint32Array, "indices");
  const types = gl.getActiveUniforms(program, [...indices], gl.UNIFORM_TYPE);
  equal([...types], [gl.FLOAT_MAT2, gl.BOOL], "types");
});

Yuzuko.test("a row-major uniform block member is read by rows", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision highp float;\nlayout(row_major) uniform;\n"
      + "uniform Data { mat2x3 m; layout(column_major) mat2 c; };\nout vec4 o;\n"
      + "void main(){ o = vec4(m[1], c[1][0]); }\n",
  );
  bindTriangle(gl, program);
  // m has three rows of two at 0, 16, and 32. c has columns at 48 and 64.
  const data = new Float32Array([
    0,
    0.25,
    0,
    0,
    0,
    0.625,
    0,
    0,
    0,
    0.75,
    0,
    0,
    0,
    0,
    0,
    0,
    0.375,
    0,
    0,
    0,
  ]);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
  gl.bufferData(gl.UNIFORM_BUFFER, data, gl.STATIC_DRAW);
  gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, buffer);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [64, 159, 191, 96], "pixel");
  const indices = gl.getUniformIndices(program, ["m", "c"]);
  assert(indices instanceof Uint32Array, "indices");
  const rows = gl.getActiveUniforms(
    program,
    [...indices],
    gl.UNIFORM_IS_ROW_MAJOR,
  );
  assert(rows[0] === true && rows[1] === false, `row-major ${rows}`);
  const offsets = gl.getActiveUniforms(
    program,
    [...indices],
    gl.UNIFORM_OFFSET,
  );
  equal([...offsets], [0, 48], "offsets");
  const rejected = gl.createProgram();
  assert(rejected, "program");
  for (
    const [type, source] of [
      [
        gl.VERTEX_SHADER,
        "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      ],
      [
        gl.FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nstruct S { mat2 m; };\n"
        + "layout(row_major) uniform Rows { S s; };\nout vec4 o;\n"
        + "void main(){ o = vec4(s.m[0], 0.0, 1.0); }\n",
      ],
    ] as const
  ) {
    const shader = gl.createShader(type);
    assert(shader, "shader");
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(rejected, shader);
  }
  gl.linkProgram(rejected);
  assert(
    gl.getProgramParameter(rejected, gl.LINK_STATUS) === false,
    "row-major struct",
  );
});

Yuzuko.test("a long operator chain inside a call draws", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  // Each operator is one more bracket in the generated Metal source.
  const sum = "u_x" + " + 0.001".repeat(400);
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    `precision highp float;\nuniform float u_x;\nvoid main(){ gl_FragColor = vec4(${sum}, 0.0, 0.0, 1.0); }\n`,
  );
  bindTriangle(gl, program);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  assert(gl.getError() === gl.NO_ERROR, "draw");
  const red = read(gl, 1, 1)[0];
  assert(red === 102 || red === 103, `red ${red}`);
});

Yuzuko.test("a uniform block lists each member with its std140 offset", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nstruct C { float r; vec3 g; };\n"
      + "uniform Data { float x; C c; C cs[2]; vec4 v[3]; mat3 n; } U;\nout vec4 o;\n"
      + "void main(){ o = vec4(U.x + U.c.r + U.cs[1].g.y + U.v[2].x + U.n[1][1]); }\n",
  );
  const names = [
    "Data.x",
    "Data.c.r",
    "Data.c.g",
    "Data.cs[1].g",
    "Data.v[0]",
    "Data.n",
  ];
  const indices = gl.getUniformIndices(program, names);
  assert(indices instanceof Uint32Array, "indices");
  const list = [...indices];
  assert(!list.includes(gl.INVALID_INDEX), `found ${list}`);
  const offsets = gl.getActiveUniforms(program, list, gl.UNIFORM_OFFSET);
  equal([...offsets], [0, 16, 32, 96, 112, 160], "offsets");
  const strides = gl.getActiveUniforms(program, list, gl.UNIFORM_ARRAY_STRIDE);
  equal([...strides], [0, 0, 0, 0, 16, 0], "array strides");
  const matrix = gl.getActiveUniforms(program, list, gl.UNIFORM_MATRIX_STRIDE);
  equal([...matrix], [0, 0, 0, 0, 0, 16], "matrix strides");
  const sizes = gl.getActiveUniforms(program, list, gl.UNIFORM_SIZE);
  equal([...sizes], [1, 1, 1, 1, 3, 1], "sizes");
  assert(
    gl.getActiveUniformBlockParameter(program, 0, gl.UNIFORM_BLOCK_DATA_SIZE)
      === 208,
    "data size",
  );
  assert(
    gl.getActiveUniformBlockParameter(
      program,
      0,
      gl.UNIFORM_BLOCK_ACTIVE_UNIFORMS,
    ) === 9,
    "member count",
  );
});

Yuzuko.test("a uniform block instance array is one block per element", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\n"
      + "uniform Data { vec4 color; } U[2];\nout vec4 o;\n"
      + "void main(){ o = U[0].color + U[1].color; }\n",
  );
  const first = gl.getUniformBlockIndex(program, "Data[0]");
  const second = gl.getUniformBlockIndex(program, "Data[1]");
  assert(first !== gl.INVALID_INDEX && second !== gl.INVALID_INDEX, "indices");
  assert(
    gl.getUniformBlockIndex(program, "Data") === gl.INVALID_INDEX,
    "the array name is not a block",
  );
  assert(
    gl.getActiveUniformBlockName(program, second) === "Data[1]",
    "block name",
  );
  const members = gl.getUniformIndices(program, ["Data.color"]);
  assert(members && members[0] !== gl.INVALID_INDEX, "member");
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
  const align = gl.getParameter(gl.UNIFORM_BUFFER_OFFSET_ALIGNMENT) as number;
  const data = new Float32Array((align + 16) / 4);
  data.set([1, 0, 0, 0], 0);
  data.set([0, 0, 1, 1], align / 4);
  gl.bufferData(gl.UNIFORM_BUFFER, data, gl.STATIC_DRAW);
  gl.uniformBlockBinding(program, first, 1);
  gl.uniformBlockBinding(program, second, 2);
  gl.bindBufferRange(gl.UNIFORM_BUFFER, 1, buffer, 0, 16);
  gl.bindBufferRange(gl.UNIFORM_BUFFER, 2, buffer, align, 16);
  bindTriangle(gl, program);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 255, 255], "both elements");
});

Yuzuko.test("buffer writes and disabled attributes reach the next draw", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nattribute vec4 a_color;\nvarying vec4 v_color;\n"
      + "void main(){ v_color = a_color; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nvarying vec4 v_color;\nvoid main(){ gl_FragColor = v_color; }\n",
  );
  bindTriangle(gl, program);
  const location = gl.getAttribLocation(program, "a_color");
  const colors = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, colors);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array(Array(3).fill([1, 0, 0, 1]).flat()),
    gl.DYNAMIC_DRAW,
  );
  gl.vertexAttribPointer(location, 4, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(location);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "buffer red");
  gl.bufferSubData(
    gl.ARRAY_BUFFER,
    0,
    new Float32Array(Array(3).fill([0, 1, 0, 1]).flat()),
  );
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "bufferSubData green");
  const other = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, other);
  gl.bufferData(
    gl.UNIFORM_BUFFER,
    new Float32Array(Array(3).fill([0, 0, 1, 1]).flat()),
    gl.STATIC_DRAW,
  );
  gl.bindBuffer(gl.ARRAY_BUFFER, colors);
  gl.copyBufferSubData(gl.UNIFORM_BUFFER, gl.ARRAY_BUFFER, 0, 0, 48);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "copyBufferSubData blue");
  gl.disableVertexAttribArray(location);
  gl.vertexAttrib4f(location, 1, 1, 0, 1);
  gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, 2);
  equal(read(gl, 1, 1), [255, 255, 0, 255], "disabled yellow");
  gl.vertexAttrib4f(location, 0, 1, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 255, 255], "disabled cyan");
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("draws before a read keep their own uniforms and indices", () => {
  const gl = new OffscreenCanvas(4, 1).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nattribute vec4 a_color;\nvarying vec4 v_color;\n"
      + "void main(){ v_color = a_color; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform vec4 u_tint;\nvarying vec4 v_color;\n"
      + "void main(){ gl_FragColor = v_color + u_tint; }\n",
  );
  const positions = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, positions);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([...TRIANGLE, ...TRIANGLE]),
    gl.STATIC_DRAW,
  );
  const position = gl.getAttribLocation(program, "a_pos");
  gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(position);
  const colors = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, colors);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([
      ...Array(3).fill([1, 0, 0, 1]).flat(),
      ...Array(3).fill([0, 1, 0, 1]).flat(),
    ]),
    gl.STATIC_DRAW,
  );
  const color = gl.getAttribLocation(program, "a_color");
  gl.vertexAttribPointer(color, 4, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(color);
  const tint = gl.getUniformLocation(program, "u_tint");
  const indices = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, bytes([0, 1, 2]), gl.DYNAMIC_DRAW);
  gl.enable(gl.SCISSOR_TEST);
  // No call between these draws reads the drawing buffer.
  const steps: [number, number[], number[]][] = [
    [0, [0, 0, 0, 0], [0, 1, 2]],
    [1, [0, 0, 1, 0], [0, 1, 2]],
    [2, [0, 0, 0, 0], [3, 4, 5]],
    [3, [0, 0, 1, 0], [3, 4, 5]],
  ];
  for (const [x, value, elements] of steps) {
    gl.scissor(x, 0, 1, 1);
    gl.uniform4fv(tint, value);
    gl.bufferSubData(gl.ELEMENT_ARRAY_BUFFER, 0, bytes(elements));
    gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
  }
  equal(
    read(gl, 4, 1),
    [255, 0, 0, 255, 255, 0, 255, 255, 0, 255, 0, 255, 0, 255, 255, 255],
    "each draw",
  );
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("a shadow sampler compares against the bound depth texture", () => {
  const gl = new OffscreenCanvas(2, 1).getContext("webgl2");
  assert(gl, "context");
  const vertex = "#version 300 es\nin vec2 a_pos;\n"
    + "void main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n";
  const flat = link(
    gl,
    vertex,
    "#version 300 es\nprecision mediump float;\n"
      + "uniform mediump sampler2DShadow u;\nout vec4 o;\n"
      + "void main(){ o = vec4(texture(u, vec3(gl_FragCoord.x / 2.0, 0.5, 0.5)), 0, 0, 1); }\n",
  );
  bindTriangle(gl, flat);
  const compare = (target: number, func: number): void => {
    gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(
      target,
      gl.TEXTURE_COMPARE_MODE,
      gl.COMPARE_REF_TO_TEXTURE,
    );
    gl.texParameteri(target, gl.TEXTURE_COMPARE_FUNC, func);
  };
  const lit = [0, 0, 0, 255, 255, 0, 0, 255];
  const shadowed = [255, 0, 0, 255, 0, 0, 0, 255];

  const uploaded = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, uploaded);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.DEPTH_COMPONENT32F,
    2,
    1,
    0,
    gl.DEPTH_COMPONENT,
    gl.FLOAT,
    new Float32Array([0.25, 0.75]),
  );
  compare(gl.TEXTURE_2D, gl.LEQUAL);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 2, 1), lit, "uploaded LEQUAL");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.GREATER);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 2, 1), shadowed, "uploaded GREATER");
  const sampler = gl.createSampler();
  gl.samplerParameteri(sampler, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.samplerParameteri(sampler, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.samplerParameteri(
    sampler,
    gl.TEXTURE_COMPARE_MODE,
    gl.COMPARE_REF_TO_TEXTURE,
  );
  gl.samplerParameteri(sampler, gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL);
  gl.bindSampler(0, sampler);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 2, 1), lit, "sampler object LEQUAL");
  gl.bindSampler(0, null);

  // A depth attachment written by clears is what the lookup reads.
  const drawn = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, drawn);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.DEPTH_COMPONENT32F,
    2,
    1,
    0,
    gl.DEPTH_COMPONENT,
    gl.FLOAT,
    null,
  );
  compare(gl.TEXTURE_2D, gl.LEQUAL);
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.DEPTH_ATTACHMENT,
    gl.TEXTURE_2D,
    drawn,
    0,
  );
  gl.clearDepth(0.25);
  gl.clear(gl.DEPTH_BUFFER_BIT);
  gl.enable(gl.SCISSOR_TEST);
  gl.scissor(1, 0, 1, 1);
  gl.clearDepth(0.75);
  gl.clear(gl.DEPTH_BUFFER_BIT);
  gl.disable(gl.SCISSOR_TEST);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 2, 1), lit, "drawn LEQUAL");

  const cube = link(
    gl,
    vertex,
    "#version 300 es\nprecision mediump float;\n"
      + "uniform mediump samplerCubeShadow u;\nout vec4 o;\n"
      + "void main(){ vec3 d = gl_FragCoord.x < 1.0 ? vec3(1, 0, 0) : vec3(0, 1, 0);\n"
      + "  o = vec4(texture(u, vec4(d, 0.5)), 0, 0, 1); }\n",
  );
  bindTriangle(gl, cube);
  const faces = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_CUBE_MAP, faces);
  for (let face = 0; face < 6; face += 1) {
    gl.texImage2D(
      gl.TEXTURE_CUBE_MAP_POSITIVE_X + face,
      0,
      gl.DEPTH_COMPONENT32F,
      1,
      1,
      0,
      gl.DEPTH_COMPONENT,
      gl.FLOAT,
      new Float32Array([face === 0 ? 0.25 : 0.75]),
    );
  }
  compare(gl.TEXTURE_CUBE_MAP, gl.LEQUAL);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 2, 1), lit, "cube LEQUAL");
  assert(gl.getError() === gl.NO_ERROR, "error");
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
  const position = gl.getAttribLocation(far, "a_pos");
  assert(position >= 0, "position");
  gl.enableVertexAttribArray(position + 1);
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
  assert(
    gl.getError() === gl.INVALID_OPERATION,
    "enabled attribute without a buffer",
  );
  gl.disableVertexAttribArray(position + 1);
  gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, -2000000000 * 4);
  assert(gl.getError() === gl.INVALID_VALUE, "negative attribute offset");
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.NO_ERROR, "draw after rejected offset");
  equal(read(gl, 1, 1), [0, 0, 255, 255], "offset rejected");
  gl.bufferData(
    gl.ELEMENT_ARRAY_BUFFER,
    new Uint16Array([0, 1, 2, 0, 1, 2]),
    gl.STATIC_DRAW,
  );
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_SHORT, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "unaligned element offset");
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_SHORT, 0);
  assert(gl.getError() === gl.NO_ERROR, "aligned element offset");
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

Yuzuko.test("depthRange moves the depth a later draw compares", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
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
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LESS);
  gl.uniform1f(depth, 0);
  // Clip z 0 is window depth 0.8 inside [0.6, 1], then 0.5 at the default.
  gl.depthRange(0.6, 1);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.uniform4f(color, 1, 0, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "far range");
  gl.depthRange(0, 1);
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "default closer than far range");
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.uniform4f(color, 1, 0, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.depthRange(0, 0.4);
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "near range");
});

Yuzuko.test("polygonOffset changes a depth compare when fill offset is on", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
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
  equal(read(gl, 1, 1), [255, 0, 0, 255], "base");
  // One minimum step at depth 0.5 is not enough to rely on across formats.
  // 2^23 units is about half the window depth on a 24-bit or float32 buffer.
  gl.polygonOffset(0, -(1 << 23));
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "offset stored while disabled");
  gl.enable(gl.POLYGON_OFFSET_FILL);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "offset enabled");
  gl.disable(gl.POLYGON_OFFSET_FILL);
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "offset disabled");
});

Yuzuko.test("polygonOffset fill still draws a line and a point", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_PointSize = 1.0; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform vec4 u_color;\nvoid main(){ gl_FragColor = u_color; }\n",
  );
  const color = gl.getUniformLocation(program, "u_color");
  assert(color, "color");
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([0, 0, -1, 0, 1, 0]),
    gl.STATIC_DRAW,
  );
  const location = gl.getAttribLocation(program, "a_pos");
  gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(location);
  gl.clearColor(0, 0, 0, 1);
  gl.polygonOffset(1, 1);
  gl.enable(gl.POLYGON_OFFSET_FILL);
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.POINTS, 0, 1);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "point");
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.LINES, 1, 2);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "line");
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.LINE_STRIP, 1, 2);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "line strip");
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.LINE_LOOP, 1, 2);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "line loop");
  assert(gl.getError() === gl.NO_ERROR, "error");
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

Yuzuko.test("a canvas uploads through texImage2D and texSubImage2D", async () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl");
  assert(gl, "context");
  const topFirst = [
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
  ];
  const painted = new OffscreenCanvas(2, 2);
  const ctx = painted.getContext("2d");
  assert(ctx, "2d");
  ctx.putImageData(new ImageData(new Uint8ClampedArray(topFirst), 2, 2), 0, 0);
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

  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, painted);
  assert(gl.getError() === gl.NO_ERROR, "short error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 2, 2), topFirst, "canvas top at the first row");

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
    painted,
  );
  assert(gl.getError() === gl.NO_ERROR, "long error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(
    read(gl, 2, 2),
    [0, 0, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255, 0, 255, 0, 255],
    "flipped canvas",
  );
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);

  const dot = new OffscreenCanvas(1, 1);
  const dotCtx = dot.getContext("2d");
  assert(dotCtx, "dot");
  dotCtx.putImageData(
    new ImageData(new Uint8ClampedArray([10, 20, 30, 255]), 1, 1),
    0,
    0,
  );
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, dot);
  assert(gl.getError() === gl.NO_ERROR, "sub error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [10, 20, 30, 255], "subimage canvas");

  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    1,
    1,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    painted,
  );
  assert(gl.getError() === gl.NO_ERROR, "subrect error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "subrect");

  const translucent = new OffscreenCanvas(1, 1);
  const translucentCtx = translucent.getContext("2d");
  assert(translucentCtx, "translucent");
  translucentCtx.putImageData(
    new ImageData(new Uint8ClampedArray([255, 0, 0, 128]), 1, 1),
    0,
    0,
  );
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    translucent,
  );
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
  assert(gl.getError() === gl.NO_ERROR, "premultiply error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [128, 0, 0, 128], "premultiplied");

  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    null as unknown as OffscreenCanvas,
  );
  assert(gl.getError() === gl.INVALID_VALUE, "null source");

  let rejected = "";
  try {
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      {} as OffscreenCanvas,
    );
  } catch (error) {
    rejected = error instanceof TypeError ? error.name : "";
  }
  assert(rejected === "TypeError", rejected);

  let readWidth = false;
  try {
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      {
        get width() {
          readWidth = true;
          throw new Error("width");
        },
        get height() {
          readWidth = true;
          throw new Error("height");
        },
      } as unknown as OffscreenCanvas,
    );
  } catch (error) {
    rejected = error instanceof TypeError ? error.name : "";
  }
  assert(rejected === "TypeError", rejected);
  assert(!readWidth, "width getter");

  const image = new ImageData(new Uint8ClampedArray([0, 255, 0, 255]), 1, 1);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
  assert(gl.getError() === gl.NO_ERROR, "image data error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "image data");

  const bitmap = await createImageBitmap(
    new ImageData(new Uint8ClampedArray([255, 255, 0, 255]), 1, 1),
  );
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
  assert(gl.getError() === gl.NO_ERROR, "bitmap error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [255, 255, 0, 255], "bitmap");
  bitmap.close();
  let detached = "";
  try {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
  } catch (error) {
    detached = error instanceof DOMException ? error.name : "";
  }
  assert(detached === "InvalidStateError", detached);

  const frame = new VideoFrame(new Uint8Array([255, 0, 255, 255]), {
    format: "RGBA",
    codedWidth: 1,
    codedHeight: 1,
    timestamp: 0,
  });
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, frame);
  assert(gl.getError() === gl.NO_ERROR, "frame error");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [255, 0, 255, 255], "frame");
  frame.close();
  let closed = "";
  try {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, frame);
  } catch (error) {
    closed = error instanceof DOMException ? error.name : "";
  }
  assert(closed === "InvalidStateError", closed);

  let bufferSource = "";
  try {
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      1,
      1,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      {} as Uint8Array,
    );
  } catch (error) {
    bufferSource = error instanceof TypeError ? error.name : "";
  }
  assert(bufferSource === "TypeError", bufferSource);

  const webglSource = new OffscreenCanvas(2, 2);
  const sourceGl = webglSource.getContext("webgl");
  assert(sourceGl, "source context");
  const sourceProgram = link(
    sourceGl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nvoid main(){ gl_FragColor = gl_FragCoord.y < 1.0 ? vec4(1.0, 0.0, 0.0, 1.0) : vec4(0.0, 1.0, 0.0, 1.0); }\n",
  );
  const sourceBuffer = sourceGl.createBuffer();
  sourceGl.bindBuffer(sourceGl.ARRAY_BUFFER, sourceBuffer);
  sourceGl.bufferData(
    sourceGl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 3, -1, -1, 3]),
    sourceGl.STATIC_DRAW,
  );
  const sourcePos = sourceGl.getAttribLocation(sourceProgram, "a_pos");
  sourceGl.vertexAttribPointer(sourcePos, 2, sourceGl.FLOAT, false, 0, 0);
  sourceGl.enableVertexAttribArray(sourcePos);
  sourceGl.drawArrays(sourceGl.TRIANGLES, 0, 3);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    webglSource,
  );
  assert(gl.getError() === gl.NO_ERROR, "webgl source");
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  equal(
    read(gl, 2, 2),
    [0, 255, 0, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255],
    "webgl canvas",
  );
  const copied = new OffscreenCanvas(2, 2);
  const copy = copied.getContext("2d");
  assert(copy, "copy");
  copy.drawImage(webglSource, 0, 0);
  equal(
    [...copy.getImageData(0, 0, 2, 2).data],
    [0, 255, 0, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255],
    "drawImage of a webgl canvas",
  );
  equal(
    read(sourceGl, 2, 2),
    [255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255],
    "drawImage leaves the drawing buffer",
  );

  const layered = new OffscreenCanvas(1, 1);
  const layer = layered.getContext("2d");
  assert(layer, "layer");
  layer.beginLayer();
  let open = "";
  try {
    gl.texSubImage2D(
      gl.TEXTURE_2D,
      0,
      0,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      layered,
    );
  } catch (error) {
    open = error instanceof DOMException ? error.name : "";
  }
  assert(open === "InvalidStateError", open);
});

Yuzuko.test("texSubImage2D updates an sRGB texture from a canvas", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec2(0.5)); }\n",
  );
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, TRIANGLE, gl.STATIC_DRAW);
  const location = gl.getAttribLocation(program, "a_pos");
  gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(location);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.SRGB8_ALPHA8, 1, 1);
  assert(gl.getError() === gl.NO_ERROR, "storage");
  const source = new OffscreenCanvas(1, 1);
  const paint = source.getContext("2d");
  assert(paint, "2d");
  paint.putImageData(
    new ImageData(new Uint8ClampedArray([188, 0, 0, 255]), 1, 1),
    0,
    0,
  );
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
  assert(gl.getError() === gl.NO_ERROR, "canvas subimage");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const pixel = read(gl, 1, 1);
  const [red = -1, green = -1, blue = -1, alpha = -1] = pixel;
  assert(red > 100 && red < 160 && red !== 188, `srgb ${pixel.join()}`);
  assert(green === 0 && blue === 0 && alpha === 255, pixel.join());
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
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.INVALID_OPERATION, "feedback loop");
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [0, 255, 0, 255]).flat(),
    "feedback unchanged",
  );
  gl.copyTexImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 0, 0, 1, 1, 0);
  assert(gl.getError() === gl.INVALID_OPERATION, "copy same level");
  gl.copyTexSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "copy sub same level");
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [0, 255, 0, 255]).flat(),
    "copy unchanged",
  );
  gl.texParameteri(
    gl.TEXTURE_2D,
    gl.TEXTURE_MIN_FILTER,
    gl.NEAREST_MIPMAP_NEAREST,
  );
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.NO_ERROR, "incomplete texture");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.copyTexImage2D(gl.TEXTURE_2D, 1, gl.RGBA, 0, 0, 1, 1, 0);
  assert(gl.getError() === gl.NO_ERROR, "copy other level");
  gl.copyTexSubImage2D(gl.TEXTURE_2D, 1, 0, 0, 0, 0, 1, 1);
  assert(gl.getError() === gl.NO_ERROR, "copy sub other level");
  const idle = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, idle);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    1,
    1,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array([255, 0, 0, 255]),
  );
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.activeTexture(gl.TEXTURE1);
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.activeTexture(gl.TEXTURE0);
  gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.NO_ERROR, "inactive unit");
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [255, 0, 0, 255]).flat(),
    "inactive wrote",
  );
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  const rgb = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, rgb);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGB,
    1,
    1,
    0,
    gl.RGB,
    gl.UNSIGNED_BYTE,
    null,
  );
  const rgbBuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, rgbBuffer);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    rgb,
    0,
  );
  gl.viewport(0, 0, 1, 1);
  gl.clearColor(0, 0, 0, 0);
  gl.clear(gl.COLOR_BUFFER_BIT);
  equal(read(gl, 1, 1), [0, 0, 0, 255], "rgb clear");
  const paint = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 0.0, 1.0, 0.0); }\n",
  );
  bindTriangle(gl, paint);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "rgb draw");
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
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.vertexAttribDivisor(off, 2);
  gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, 2);
  const doubled = read(gl, 2, 1);
  equal(doubled.slice(0, 4), [0, 0, 255, 255], "divisor2");
  equal(doubled.slice(4, 8), [0, 0, 0, 255], "divisor2 other");
  gl.vertexAttribDivisor(off, 0);
  gl.disableVertexAttribArray(off);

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
  gl.texImage3D(
    gl.TEXTURE_3D,
    0,
    gl.RGBA,
    1,
    1,
    1,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new ImageData(new Uint8ClampedArray([0, 255, 0, 255]), 1, 1),
  );
  assert(gl.getError() === gl.NO_ERROR, "image3d");
  gl.uniform1f(depth, 0.5);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "image3d slice");
  let short = "";
  try {
    const texImage3D = gl.texImage3D.bind(gl) as (...args: unknown[]) => void;
    texImage3D(
      gl.TEXTURE_3D,
      0,
      gl.RGBA,
      1,
      1,
      1,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
    );
  } catch (error) {
    short = error instanceof TypeError ? error.name : "";
  }
  assert(short === "TypeError", short);
});

Yuzuko.test("gl_VertexID is the element index", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nout float v_id;\nvoid main(){ v_id = float(gl_VertexID); gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nin float v_id;\nout vec4 o;\nvoid main(){ o = vec4(v_id / 5.0, 0.0, 0.0, 1.0); }\n",
  );
  assert(gl.getAttribLocation(program, "_yzk_vertex_id") === -1, "hidden");
  assert(gl.getProgramParameter(program, gl.ACTIVE_ATTRIBUTES) === 2, "count");
  const builtin = gl.getActiveAttrib(program, 1);
  assert(
    builtin !== null
      && builtin.name === "gl_VertexID"
      && builtin.size === 1
      && builtin.type === gl.INT,
    builtin === null ? "missing" : `${builtin.name} ${builtin.type}`,
  );
  assert(gl.getAttribLocation(program, "gl_VertexID") === -1, "location");
  const both = link(
    gl,
    "#version 300 es\nvoid main(){ gl_Position = vec4(float(gl_VertexID), float(gl_InstanceID), 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0); }\n",
  );
  assert(gl.getProgramParameter(both, gl.ACTIVE_ATTRIBUTES) === 2, "both");
  const names = [0, 1]
    .map((index) => gl.getActiveAttrib(both, index)?.name)
    .sort();
  assert(names.join() === "gl_InstanceID,gl_VertexID", names.join());
  assert(gl.getAttribLocation(both, "gl_InstanceID") === -1, "instance");
  assert(gl.getError() === gl.NO_ERROR, "attrib error");
  gl.useProgram(program);
  const positions = new Float32Array(12);
  positions[2] = 3;
  positions[3] = -1;
  positions[4] = -1;
  positions[5] = 3;
  positions[10] = -1;
  positions[11] = -1;
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, positions, gl.STATIC_DRAW);
  const elements = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, elements);
  gl.bufferData(
    gl.ELEMENT_ARRAY_BUFFER,
    new Uint8Array([5, 1, 2]),
    gl.STATIC_DRAW,
  );
  const location = gl.getAttribLocation(program, "a_pos");
  gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(location);
  gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_BYTE, 0);
  const element = read(gl, 1, 1);
  const elementRed = element[0];
  assert(
    elementRed !== undefined && elementRed > 140 && elementRed < 190,
    `element ${element.join()}`,
  );
  const ranged = new Float32Array(14);
  ranged[8] = -1;
  ranged[9] = -1;
  ranged[10] = 3;
  ranged[11] = -1;
  ranged[12] = -1;
  ranged[13] = 3;
  gl.bufferData(gl.ARRAY_BUFFER, ranged, gl.STATIC_DRAW);
  gl.drawArrays(gl.TRIANGLES, 4, 3);
  const arrays = read(gl, 1, 1);
  const arraysRed = arrays[0];
  assert(arraysRed !== undefined && arraysRed > 220, `arrays ${arrays.join()}`);
});

Yuzuko.test("multisampled renderbuffers resolve with blitFramebuffer", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl2");
  assert(gl, "context");
  assert(gl.getParameter(gl.MAX_SAMPLES) === 4, "max samples");
  const color = gl.createRenderbuffer();
  assert(color, "color");
  gl.bindRenderbuffer(gl.RENDERBUFFER, color);
  gl.renderbufferStorageMultisample(gl.TEXTURE_2D, 4, gl.RGBA8, 2, 2);
  assert(gl.getError() === gl.INVALID_ENUM, "target");
  gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 5, gl.RGBA8, 2, 2);
  assert(gl.getError() === gl.INVALID_VALUE, "samples");
  gl.bindRenderbuffer(gl.RENDERBUFFER, null);
  gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 4, gl.RGBA8, 2, 2);
  assert(gl.getError() === gl.INVALID_OPERATION, "unbound");
  gl.bindRenderbuffer(gl.RENDERBUFFER, color);
  gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 4, gl.DEPTH_STENCIL, 2, 2);
  assert(gl.getError() === gl.INVALID_OPERATION, "depth stencil");
  gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 4, gl.RGBA8, 2, 2);
  assert(gl.getError() === gl.NO_ERROR, "storage");
  assert(
    gl.getRenderbufferParameter(gl.RENDERBUFFER, gl.RENDERBUFFER_SAMPLES) === 4,
    "samples",
  );
  const depth = gl.createRenderbuffer();
  gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
  gl.renderbufferStorageMultisample(
    gl.RENDERBUFFER,
    4,
    gl.DEPTH_COMPONENT16,
    2,
    2,
  );
  const source = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, source);
  gl.framebufferRenderbuffer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.RENDERBUFFER,
    color,
  );
  gl.framebufferRenderbuffer(
    gl.FRAMEBUFFER,
    gl.DEPTH_ATTACHMENT,
    gl.RENDERBUFFER,
    depth,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "complete",
  );
  assert(gl.getParameter(gl.SAMPLE_BUFFERS) === 1, "sample buffers");
  assert(gl.getParameter(gl.SAMPLES) === 4, "samples param");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  const solid = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, solid);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 3, -1, -1, 3]),
    gl.STATIC_DRAW,
  );
  const position = gl.getAttribLocation(program, "a_pos");
  gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(position);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const ignored = new Uint8Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, ignored);
  assert(gl.getError() === gl.INVALID_OPERATION, "read msaa");
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 2, 2);
  const dest = gl.createFramebuffer();
  gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, dest);
  gl.framebufferTexture2D(
    gl.DRAW_FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    0,
  );
  gl.blitFramebuffer(0, 0, 2, 2, 0, 0, 2, 2, gl.COLOR_BUFFER_BIT, gl.NEAREST);
  const blitError = gl.getError();
  assert(blitError === gl.NO_ERROR, `blit ${blitError}`);
  gl.bindFramebuffer(gl.READ_FRAMEBUFFER, dest);
  equal(
    read(gl, 2, 2),
    Array.from({ length: 4 }, () => [255, 0, 0, 255]).flat(),
    "resolved",
  );
  gl.bindFramebuffer(gl.READ_FRAMEBUFFER, source);
  gl.blitFramebuffer(0, 0, 2, 2, 0, 0, 1, 1, gl.COLOR_BUFFER_BIT, gl.NEAREST);
  assert(gl.getError() === gl.INVALID_OPERATION, "scaled");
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

Yuzuko.test("a worker draws a long chain inside a constructor", async () => {
  const worker = new Worker(
    new URL("./workers/webgl_long_chain.ts", import.meta.url),
    { type: "module" },
  );
  const painted = await new Promise<number[]>((resolve, reject) => {
    worker.onmessage = (event: MessageEvent) => resolve(event.data as number[]);
    worker.onerror = (event: ErrorEvent) => {
      reject(new Error(event.message || "worker"));
    };
  });
  equal(painted, [102, 102, 102, 102], "sum");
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
  const always = [
    "ANGLE_instanced_arrays",
    "EXT_blend_minmax",
    "EXT_color_buffer_float",
    "EXT_color_buffer_half_float",
    "EXT_frag_depth",
    "EXT_sRGB",
    "EXT_shader_texture_lod",
    "KHR_parallel_shader_compile",
    "OES_element_index_uint",
    "OES_fbo_render_mipmap",
    "OES_standard_derivatives",
    "OES_texture_half_float",
    "OES_texture_half_float_linear",
    "OES_vertex_array_object",
    "WEBGL_color_buffer_float",
    "WEBGL_debug_renderer_info",
    "WEBGL_debug_shaders",
    "WEBGL_depth_texture",
    "WEBGL_draw_buffers",
    "WEBGL_lose_context",
    "WEBGL_multi_draw",
  ];
  const optional = [
    "EXT_float_blend",
    "EXT_texture_compression_bptc",
    "EXT_texture_compression_rgtc",
    "EXT_texture_filter_anisotropic",
    "OES_texture_float",
    "OES_texture_float_linear",
    "WEBGL_compressed_texture_astc",
    "WEBGL_compressed_texture_etc",
    "WEBGL_compressed_texture_etc1",
    "WEBGL_compressed_texture_s3tc",
    "WEBGL_compressed_texture_s3tc_srgb",
  ];
  for (const name of always) {
    assert(names.includes(name), name);
  }
  for (const name of names) {
    assert(always.includes(name) || optional.includes(name), name);
  }
  assert(names.join() === [...names].sort().join(), names.join());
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
  angle.vertexAttribDivisorANGLE(0, 2);
  assert(gl.getError() === gl.NO_ERROR, "divisor 2");
  assert(
    gl.getVertexAttrib(0, angle.VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE) === 2,
    "divisor stored",
  );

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
  assert(gl.isProgram(program) === false, "program invalidated");
  assert(gl.getUniformLocation(program, "u_color") === null, "old uniform");
  assert(gl.getError() === gl.INVALID_OPERATION, "old program");
  const deleted = gl.createProgram();
  assert(deleted, "deleted after restore");
  gl.deleteProgram(deleted);
  assert(gl.getUniformLocation(deleted, "u_color") === null, "deleted uniform");
  assert(gl.getError() === gl.INVALID_VALUE, "deleted after restore");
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
  for (
    const name of [
      "ANGLE_instanced_arrays",
      "EXT_blend_minmax",
      "EXT_color_buffer_half_float",
      "EXT_frag_depth",
      "EXT_shader_texture_lod",
      "EXT_sRGB",
      "OES_element_index_uint",
      "OES_fbo_render_mipmap",
      "OES_standard_derivatives",
      "OES_texture_float",
      "OES_texture_half_float",
      "OES_texture_half_float_linear",
      "OES_vertex_array_object",
      "WEBGL_color_buffer_float",
      "WEBGL_depth_texture",
      "WEBGL_draw_buffers",
    ]
  ) {
    assert(!listed.includes(name), name);
    assert(gl2.getExtension(name) === null, name);
  }
  assert(listed.includes("EXT_color_buffer_float"), "color float");
  assert(listed.includes("KHR_parallel_shader_compile"), "parallel");
  assert(listed.includes("WEBGL_debug_shaders"), "debug shaders");
  assert(listed.includes("WEBGL_multi_draw"), "multi draw");
  for (const name of listed) {
    assert(
      name === "EXT_color_buffer_float"
        || name === "EXT_float_blend"
        || name === "EXT_texture_compression_bptc"
        || name === "EXT_texture_compression_rgtc"
        || name === "EXT_texture_filter_anisotropic"
        || name === "KHR_parallel_shader_compile"
        || name === "OES_texture_float_linear"
        || name === "WEBGL_compressed_texture_astc"
        || name === "WEBGL_compressed_texture_etc"
        || name === "WEBGL_compressed_texture_etc1"
        || name === "WEBGL_compressed_texture_s3tc"
        || name === "WEBGL_compressed_texture_s3tc_srgb"
        || name === "WEBGL_debug_renderer_info"
        || name === "WEBGL_debug_shaders"
        || name === "WEBGL_lose_context"
        || name === "WEBGL_multi_draw",
      name,
    );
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

Yuzuko.test("half float and sRGB textures sample after the extension", () => {
  const early = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(early, "early");
  const blocked = early.createTexture();
  early.bindTexture(early.TEXTURE_2D, blocked);
  early.texImage2D(
    early.TEXTURE_2D,
    0,
    early.RGBA,
    1,
    1,
    0,
    early.RGBA,
    0x8d61,
    new Uint16Array([0x3c00, 0, 0, 0x3c00]),
  );
  assert(early.getError() === early.INVALID_OPERATION, "half before");

  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const half = gl.getExtension("OES_texture_half_float");
  assert(half, "half");
  assert(half.HALF_FLOAT_OES === 0x8d61, "half const");
  const srgb = gl.getExtension("EXT_sRGB");
  assert(srgb, "srgb");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2D(u_tex, vec2(0.5)); }\n",
  );
  bindTriangle(gl, program);
  const image = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, image);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    1,
    1,
    0,
    gl.RGBA,
    half.HALF_FLOAT_OES,
    new Uint16Array([0x3c00, 0, 0, 0x3c00]),
  );
  assert(gl.getError() === gl.NO_ERROR, "half upload");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "half");

  const encoded = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, encoded);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    srgb.SRGB_ALPHA_EXT,
    1,
    1,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    bytes([188, 0, 0, 255]),
  );
  assert(gl.getError() === gl.NO_ERROR, "srgb upload");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const pixel = read(gl, 1, 1);
  const [red = -1, green = -1, blue = -1, alpha = -1] = pixel;
  assert(red > 100 && red < 160 && red !== 188, `srgb ${pixel.join()}`);
  assert(green === 0 && blue === 0 && alpha === 255, pixel.join());

  const color = gl.getExtension("EXT_color_buffer_half_float");
  assert(color, "color half");
  const target = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, target);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    1,
    1,
    0,
    gl.RGBA,
    half.HALF_FLOAT_OES,
    new Uint16Array([0, 0, 0, 0x3c00]),
  );
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    target,
    0,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "fbo",
  );
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  assert(gl.getError() === gl.NO_ERROR, "clear");
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "fbo half");

  const gl2 = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl2, "webgl2");
  assert(gl2.getExtension("OES_texture_half_float") === null, "core name");
  const texture2 = gl2.createTexture();
  gl2.bindTexture(gl2.TEXTURE_2D, texture2);
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_MIN_FILTER, gl2.NEAREST);
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_MAG_FILTER, gl2.NEAREST);
  gl2.texImage2D(
    gl2.TEXTURE_2D,
    0,
    gl2.RGBA16F,
    1,
    1,
    0,
    gl2.RGBA,
    gl2.HALF_FLOAT,
    new Uint16Array([0x3c00, 0, 0, 0x3c00]),
  );
  assert(gl2.getError() === gl2.NO_ERROR, "webgl2 half");
});

function nearest(gl: WebGLRenderingContext): void {
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
}

Yuzuko.test("compressed and depth textures sample after the extension", () => {
  const blocked = new OffscreenCanvas(4, 4).getContext("webgl");
  assert(blocked, "blocked");
  const blockedTexture = blocked.createTexture();
  blocked.bindTexture(blocked.TEXTURE_2D, blockedTexture);
  blocked.compressedTexImage2D(
    blocked.TEXTURE_2D,
    0,
    0x83f0,
    4,
    4,
    0,
    new Uint8Array(8),
  );
  assert(blocked.getError() === blocked.INVALID_ENUM, "dxt before");
  blocked.texImage2D(
    blocked.TEXTURE_2D,
    0,
    blocked.DEPTH_COMPONENT,
    1,
    1,
    0,
    blocked.DEPTH_COMPONENT,
    blocked.UNSIGNED_SHORT,
    new Uint16Array([0xffff]),
  );
  assert(blocked.getError() === blocked.INVALID_ENUM, "depth before");

  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2D(u_tex, vec2(0.5)); }\n",
  );
  bindTriangle(gl, program);

  const s3tc = gl.getExtension("WEBGL_compressed_texture_s3tc");
  if (s3tc) {
    assert(s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT === 0x83f0, "dxt1");
    const image = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, image);
    gl.compressedTexImage2D(
      gl.TEXTURE_2D,
      0,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      0,
      new Uint8Array(4),
    );
    assert(gl.getError() === gl.INVALID_VALUE, "short block");
    // RGB565 red 0xF800, little-endian, then black, then index 0.
    gl.compressedTexImage2D(
      gl.TEXTURE_2D,
      0,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      0,
      bytes([0x00, 0xf8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]),
    );
    assert(gl.getError() === gl.NO_ERROR, "dxt upload");
    nearest(gl);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    const pixel = read(gl, 1, 1);
    const [red = 0, green = 1, blue = 1, alpha = 0] = pixel;
    assert(
      red >= 250 && green === 0 && blue === 0 && alpha === 255,
      `dxt ${pixel.join()}`,
    );
    gl.generateMipmap(gl.TEXTURE_2D);
    assert(gl.getError() === gl.INVALID_OPERATION, "compressed mips");
  }

  const depth = gl.getExtension("WEBGL_depth_texture");
  assert(depth, "depth ext");
  assert(depth.UNSIGNED_INT_24_8_WEBGL === 0x84fa, "24_8");
  const depthImage = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, depthImage);
  nearest(gl);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.DEPTH_COMPONENT,
    1,
    1,
    0,
    gl.DEPTH_COMPONENT,
    gl.UNSIGNED_SHORT,
    new Uint16Array([0xffff]),
  );
  assert(gl.getError() === gl.NO_ERROR, "depth upload");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 255, 255, 255], "depth one");

  const color = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, color);
  nearest(gl);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    1,
    1,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    bytes([0, 0, 0, 255]),
  );
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    color,
    0,
  );
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.DEPTH_ATTACHMENT,
    gl.TEXTURE_2D,
    depthImage,
    0,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "depth fbo",
  );
  gl.clearDepth(0);
  gl.clear(gl.DEPTH_BUFFER_BIT);
  assert(gl.getError() === gl.NO_ERROR, "clear depth");
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.bindTexture(gl.TEXTURE_2D, depthImage);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const cleared = read(gl, 1, 1);
  const [red = 255, green = 255, blue = 255, alpha = 0] = cleared;
  assert(
    red <= 2 && green <= 2 && blue <= 2 && alpha === 255,
    `cleared depth ${cleared.join()}`,
  );
  gl.generateMipmap(gl.TEXTURE_2D);
  assert(gl.getError() === gl.INVALID_OPERATION, "depth mips");
  gl.texParameteri(gl.TEXTURE_2D, 0x884c, 0x884e);
  assert(gl.getError() === gl.INVALID_ENUM, "webgl1 compare");

  const gl2 = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl2, "webgl2");
  assert(gl2.getExtension("WEBGL_depth_texture") === null, "core depth");
  const texture2 = gl2.createTexture();
  gl2.bindTexture(gl2.TEXTURE_2D, texture2);
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_MIN_FILTER, gl2.NEAREST);
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_MAG_FILTER, gl2.NEAREST);
  gl2.texImage2D(
    gl2.TEXTURE_2D,
    0,
    gl2.DEPTH_COMPONENT16,
    1,
    1,
    0,
    gl2.DEPTH_COMPONENT,
    gl2.UNSIGNED_SHORT,
    new Uint16Array([0xffff]),
  );
  assert(gl2.getError() === gl2.NO_ERROR, "webgl2 depth");
  const textureInt = gl2.createTexture();
  gl2.bindTexture(gl2.TEXTURE_2D, textureInt);
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_MIN_FILTER, gl2.NEAREST);
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_MAG_FILTER, gl2.NEAREST);
  gl2.texImage2D(
    gl2.TEXTURE_2D,
    0,
    gl2.DEPTH_COMPONENT16,
    1,
    1,
    0,
    gl2.DEPTH_COMPONENT,
    gl2.UNSIGNED_INT,
    new Uint32Array([0xffffffff]),
  );
  assert(gl2.getError() === gl2.NO_ERROR, "webgl2 depth int");
  assert(
    gl2.getTexParameter(gl2.TEXTURE_2D, gl2.TEXTURE_COMPARE_MODE) === gl2.NONE,
    "compare default",
  );
  assert(
    gl2.getTexParameter(gl2.TEXTURE_2D, gl2.TEXTURE_COMPARE_FUNC)
      === gl2.LEQUAL,
    "compare func default",
  );
  gl2.texParameteri(
    gl2.TEXTURE_2D,
    gl2.TEXTURE_COMPARE_MODE,
    gl2.COMPARE_REF_TO_TEXTURE,
  );
  assert(gl2.getError() === gl2.NO_ERROR, "compare mode");
  assert(
    gl2.getTexParameter(gl2.TEXTURE_2D, gl2.TEXTURE_COMPARE_MODE)
      === gl2.COMPARE_REF_TO_TEXTURE,
    "compare stored",
  );
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_COMPARE_FUNC, gl2.GREATER);
  assert(gl2.getError() === gl2.NO_ERROR, "compare func");
  assert(
    gl2.getTexParameter(gl2.TEXTURE_2D, gl2.TEXTURE_COMPARE_FUNC)
      === gl2.GREATER,
    "compare func stored",
  );
  gl2.texParameteri(gl2.TEXTURE_2D, gl2.TEXTURE_COMPARE_MODE, 1);
  assert(gl2.getError() === gl2.INVALID_ENUM, "compare bad");
});

Yuzuko.test("compile and link finish without a blocking call", async () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "webgl2");
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  assert(parallel, "parallel");
  const shader = (type: number, source: string) => {
    const created = gl.createShader(type);
    assert(created, "shader");
    gl.shaderSource(created, source);
    gl.compileShader(created);
    return created;
  };
  // Long enough that the compiler is still busy when the calls return.
  const long = "  sum += 0.001;\n".repeat(2000);
  const vertex = shader(
    gl.VERTEX_SHADER,
    "#version 300 es\nvoid main(){ gl_Position = vec4(0.0, 0.0, 0.0, 1.0); gl_PointSize = 1.0; }\n",
  );
  const fragment = shader(
    gl.FRAGMENT_SHADER,
    `#version 300 es
precision mediump float;
uniform float u_value;
out vec4 o;
void main(){
  float sum = u_value;
${long}  o = vec4(0.0, sum > 1.0 ? 1.0 : 0.0, 0.0, 1.0);
}
`,
  );
  const program = gl.createProgram();
  assert(program, "program");
  gl.attachShader(program, vertex);
  gl.attachShader(program, fragment);
  gl.linkProgram(program);
  // The link keeps the shaders as they were.
  gl.shaderSource(fragment, "broken");
  gl.compileShader(fragment);
  const linked = () =>
    gl.getProgramParameter(program, parallel.COMPLETION_STATUS_KHR) === true;
  // The later compile is its own job, so it may finish after the link.
  const compiled = () =>
    gl.getShaderParameter(fragment, parallel.COMPLETION_STATUS_KHR) === true;
  assert(!linked(), "linking");
  for (
    let attempt = 0;
    attempt < 6000 && !(linked() && compiled());
    attempt++
  ) {
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  assert(linked(), "linked");
  assert(compiled(), "compiled");
  assert(gl.getProgramParameter(program, gl.LINK_STATUS) === true, "status");
  assert(gl.getShaderParameter(fragment, gl.COMPILE_STATUS) === false, "new");
  gl.useProgram(program);
  gl.uniform1f(gl.getUniformLocation(program, "u_value"), 0);
  gl.drawArrays(gl.POINTS, 0, 1);
  const pixel = new Uint8Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
  equal([...pixel], [0, 255, 0, 255], "drawn");

  // Linking the program in use replaces its executable before the call
  // returns.
  const location = gl.getUniformLocation(program, "u_value");
  gl.linkProgram(program);
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "failed relink");
  gl.uniform1f(location, 0);
  assert(gl.getError() === gl.INVALID_OPERATION, "stale location");
  assert(gl.getProgramParameter(program, gl.LINK_STATUS) === false, "relink");
  assert(gl.getProgramInfoLog(program) !== "", "log");
  assert(gl.getError() === gl.NO_ERROR, "no other error");
});

Yuzuko.test("debug shaders, multi-draw, and completion status", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const shader = gl.createShader(gl.FRAGMENT_SHADER);
  assert(shader, "shader");
  gl.getShaderParameter(shader, 0x91b1);
  assert(gl.getError() === gl.INVALID_ENUM, "completion before");
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  assert(parallel, "parallel");
  assert(parallel.COMPLETION_STATUS_KHR === 0x91b1, "completion const");
  assert(
    gl.getShaderParameter(shader, parallel.COMPLETION_STATUS_KHR) === true,
    "nothing to compile",
  );
  const empty = gl.createProgram();
  assert(empty, "empty");
  assert(
    gl.getProgramParameter(empty, parallel.COMPLETION_STATUS_KHR) === true,
    "program complete",
  );

  const debug = gl.getExtension("WEBGL_debug_shaders");
  assert(debug, "debug");
  assert(debug.getTranslatedShaderSource(shader) === "", "uncompiled");
  gl.shaderSource(
    shader,
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  gl.compileShader(shader);
  assert(gl.getShaderParameter(shader, gl.COMPILE_STATUS) === true, "compiled");
  const translated = debug.getTranslatedShaderSource(shader);
  assert(translated.includes("#version 450"), translated);
  gl.shaderSource(
    shader,
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
  );
  assert(
    debug.getTranslatedShaderSource(shader) === translated,
    "uncompiled source",
  );
  assert(
    gl.getShaderParameter(shader, gl.COMPILE_STATUS) === true,
    "compile stays",
  );
  const vertex = gl.createShader(gl.VERTEX_SHADER);
  const kept = gl.createProgram();
  assert(vertex && kept, "kept program");
  gl.shaderSource(
    vertex,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
  );
  gl.compileShader(vertex);
  gl.attachShader(kept, vertex);
  gl.attachShader(kept, shader);
  gl.linkProgram(kept);
  assert(gl.getProgramParameter(kept, gl.LINK_STATUS) === true, "kept link");
  gl.useProgram(kept);
  bindTriangle(gl, kept);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "compiled source");
  gl.detachShader(kept, shader);
  let nullShader = false;
  try {
    // @ts-expect-error A translated-shader query rejects null.
    debug.getTranslatedShaderSource(null);
  } catch (error) {
    nullShader = error instanceof TypeError;
  }
  assert(nullShader, "null shader");
  gl.deleteShader(shader);
  const missing = debug.getTranslatedShaderSource(shader) as unknown;
  assert(missing === null, "deleted shader");
  assert(gl.getError() === gl.INVALID_VALUE, "deleted error");

  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, program);
  const multi = gl.getExtension("WEBGL_multi_draw");
  assert(multi, "multi");
  multi.multiDrawArraysWEBGL(gl.TRIANGLES, [0], 0, [3], 0, 0);
  assert(gl.getError() === gl.NO_ERROR, "drawcount zero");
  multi.multiDrawArraysWEBGL(gl.TRIANGLES, [0], 0, [3], 0, 2);
  assert(gl.getError() === gl.INVALID_OPERATION, "short list");
  const reject = multi.multiDrawArraysWEBGL.bind(multi) as (
    ...args: unknown[]
  ) => void;
  reject(gl.TRIANGLES, null, 0, [3], 0, 1);
  assert(gl.getError() === gl.INVALID_VALUE, "null list");
  multi.multiDrawArraysInstancedWEBGL(
    gl.TRIANGLES,
    [0],
    0,
    [3],
    0,
    [1],
    0,
    1,
  );
  assert(gl.getError() === gl.INVALID_OPERATION, "instanced off");
  multi.multiDrawArraysWEBGL(
    gl.TRIANGLES,
    new Int32Array([0]),
    0,
    new Int32Array([3]),
    0,
    1,
  );
  equal(read(gl, 1, 1), [255, 0, 0, 255], "multi red");
  assert(gl.getExtension("ANGLE_instanced_arrays"), "angle");
  multi.multiDrawArraysInstancedWEBGL(
    gl.TRIANGLES,
    [0],
    0,
    [3],
    0,
    [1],
    0,
    1,
  );
  assert(gl.getError() === gl.NO_ERROR, "instanced on");
  equal(read(gl, 1, 1), [255, 0, 0, 255], "instanced red");

  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, 0x84fe, 4);
  assert(gl.getError() === gl.INVALID_ENUM, "aniso before");
  gl.getParameter(0x84ff);
  assert(gl.getError() === gl.INVALID_ENUM, "max aniso before");
  const aniso = gl.getExtension("EXT_texture_filter_anisotropic");
  if (aniso) {
    assert(aniso.MAX_TEXTURE_MAX_ANISOTROPY_EXT === 0x84ff, "max name");
    assert(
      gl.getParameter(aniso.MAX_TEXTURE_MAX_ANISOTROPY_EXT) === 16,
      "max aniso",
    );
    gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 0.5);
    assert(gl.getError() === gl.INVALID_VALUE, "aniso small");
    gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 1.5);
    assert(
      gl.getTexParameter(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT)
        === 1.5,
      "aniso stored",
    );
    gl.texParameteri(
      gl.TEXTURE_2D,
      gl.TEXTURE_MIN_FILTER,
      gl.LINEAR_MIPMAP_LINEAR,
    );
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      1,
      1,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      bytes([255, 0, 0, 255]),
    );
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    assert(gl.getError() === gl.NO_ERROR, "aniso draw");
  }

  const unlinked = gl.createProgram();
  assert(unlinked, "unlinked program");
  gl.useProgram(unlinked);
  assert(gl.getError() === gl.INVALID_OPERATION, "unlinked use");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  assert(gl.getError() === gl.NO_ERROR, "unlinked use keeps the program");
  const holder = gl.createProgram();
  const attached = gl.createShader(gl.FRAGMENT_SHADER);
  assert(holder && attached, "attached shader");
  gl.shaderSource(
    attached,
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
  );
  gl.compileShader(attached);
  gl.attachShader(holder, attached);
  gl.deleteShader(attached);
  gl.compileShader(attached);
  assert(
    gl.getShaderParameter(attached, gl.COMPILE_STATUS) === true,
    "deleted attached shader",
  );
  assert(gl.getError() === gl.NO_ERROR, "deleted attached shader error");
  gl.deleteProgram(holder);
  gl.compileShader(attached);
  assert(gl.getError() === gl.INVALID_VALUE, "shader deleted with program");
  gl.deleteProgram(program);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  assert(gl.getError() === gl.NO_ERROR, "deleted current program");
  gl.useProgram(null);
  gl.linkProgram(program);
  assert(gl.getError() === gl.INVALID_VALUE, "program deleted when unused");
});

Yuzuko.test("texture units reach TEXTURE31", () => {
  const canvas = new OffscreenCanvas(1, 1);
  const gl = canvas.getContext("webgl");
  assert(gl, "context");
  assert(gl.TEXTURE0 === 0x84c0, "TEXTURE0");
  assert(gl.TEXTURE31 === 0x84df, "TEXTURE31");
  assert(gl.TEXTURE0 + 31 === gl.TEXTURE31, "span");
  const fragment = gl.getParameter(gl.MAX_TEXTURE_IMAGE_UNITS);
  const vertex = gl.getParameter(gl.MAX_VERTEX_TEXTURE_IMAGE_UNITS);
  const combined = gl.getParameter(gl.MAX_COMBINED_TEXTURE_IMAGE_UNITS);
  assert(fragment === vertex, `${fragment} ${vertex}`);
  assert(
    combined === Math.min(32, fragment + vertex),
    `combined ${combined}`,
  );
  assert(fragment >= 16 && combined === 32, `${fragment} ${combined}`);
  assert(gl.getError() === gl.NO_ERROR, "limits");
  gl.activeTexture(gl.TEXTURE0 + combined);
  assert(gl.getError() === gl.INVALID_ENUM, "past the last unit");
  gl.activeTexture(gl.TEXTURE0 - 1);
  assert(gl.getError() === gl.INVALID_ENUM, "before TEXTURE0");
  gl.activeTexture(gl.TEXTURE31);
  assert(gl.getError() === gl.NO_ERROR, "TEXTURE31");
  assert(gl.getParameter(gl.ACTIVE_TEXTURE) === gl.TEXTURE31, "active");

  const upload = (rgba: number[]): void => {
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    nearest(gl);
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      1,
      1,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      bytes(rgba),
    );
  };
  gl.activeTexture(gl.TEXTURE0);
  upload([255, 0, 0, 255]);
  gl.activeTexture(gl.TEXTURE31);
  upload([0, 255, 0, 255]);
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_a;\nuniform sampler2D u_b;\nvoid main(){\n  gl_FragColor = vec4(texture2D(u_a, vec2(0.5)).r, texture2D(u_b, vec2(0.5)).g, 0.0, 1.0);\n}\n",
  );
  bindTriangle(gl, program);
  const unitA = gl.getUniformLocation(program, "u_a");
  const unitB = gl.getUniformLocation(program, "u_b");
  assert(unitA && unitB, "locations");
  gl.uniform1i(unitB, combined);
  assert(gl.getError() === gl.INVALID_VALUE, "unit past combined");
  gl.uniform1i(unitB, -1);
  assert(gl.getError() === gl.INVALID_VALUE, "negative unit");
  gl.uniform1i(unitA, 0);
  gl.uniform1i(unitB, combined - 1);
  assert(gl.getUniform(program, unitB) === combined - 1, "stored unit");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  assert(gl.getError() === gl.NO_ERROR, "draw");
  const pixel = read(gl, 1, 1);
  const [red = 0, green = 0, blue = 1, alpha = 0] = pixel;
  assert(
    red === 255 && green === 255 && blue === 0 && alpha === 255,
    pixel.join(),
  );

  const tooMany = gl.createProgram();
  assert(tooMany, "program");
  const vertexShader = gl.createShader(gl.VERTEX_SHADER);
  assert(vertexShader, "vertex");
  gl.shaderSource(
    vertexShader,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
  );
  gl.compileShader(vertexShader);
  gl.attachShader(tooMany, vertexShader);
  let declarations = "precision mediump float;\n";
  let body = "void main(){ vec4 c = vec4(0.0);\n";
  for (let index = 0; index < fragment + 1; index += 1) {
    declarations += `uniform sampler2D u_${index};\n`;
    body += `c += texture2D(u_${index}, vec2(0.5));\n`;
  }
  body += "gl_FragColor = c; }\n";
  const overflow = gl.createShader(gl.FRAGMENT_SHADER);
  assert(overflow, "overflow");
  gl.shaderSource(overflow, declarations + body);
  gl.compileShader(overflow);
  assert(
    gl.getShaderParameter(overflow, gl.COMPILE_STATUS) === true,
    "overflow compiles",
  );
  gl.attachShader(tooMany, overflow);
  gl.linkProgram(tooMany);
  assert(
    gl.getProgramParameter(tooMany, gl.LINK_STATUS) === false,
    "one past the stage limit",
  );
  assert(gl.getError() === gl.NO_ERROR, "link error stays in the status");
});

Yuzuko.test("copyTexImage2D copies framebuffer texels", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  assert(typeof gl.copyTexImage2D === "function", "copyTexImage2D");
  assert(!("copyTexSubImage3D" in gl), "no copy3d");
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  nearest(gl);
  gl.copyTexImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 0, 0, 1, 1, 0);
  assert(gl.getError() === gl.NO_ERROR, "copy");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2D(u_tex, vec2(0.5)); }\n",
  );
  bindTriangle(gl, program);
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "sampled red");

  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.copyTexSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 0, 0, 1, 1);
  assert(gl.getError() === gl.NO_ERROR, "sub");
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "sampled green");

  gl.copyTexImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 0, 0, 1, 1, 1);
  assert(gl.getError() === gl.INVALID_VALUE, "border");
  gl.copyTexImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 0, 0, 2, 1, 0);
  assert(gl.getError() === gl.INVALID_OPERATION, "outside");
  gl.copyTexImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT, 0, 0, 1, 1, 0);
  assert(gl.getError() !== gl.NO_ERROR, "depth");

  const gl2 = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl2, "webgl2");
  assert(typeof gl2.copyTexSubImage3D === "function", "copy3d");
  gl2.clearColor(1, 0, 0, 1);
  gl2.clear(gl2.COLOR_BUFFER_BIT);
  const volume = gl2.createTexture();
  gl2.bindTexture(gl2.TEXTURE_3D, volume);
  gl2.texParameteri(gl2.TEXTURE_3D, gl2.TEXTURE_MIN_FILTER, gl2.NEAREST);
  gl2.texParameteri(gl2.TEXTURE_3D, gl2.TEXTURE_MAG_FILTER, gl2.NEAREST);
  gl2.texImage3D(
    gl2.TEXTURE_3D,
    0,
    gl2.RGBA,
    1,
    1,
    2,
    0,
    gl2.RGBA,
    gl2.UNSIGNED_BYTE,
    bytes([0, 0, 0, 255, 0, 0, 0, 255]),
  );
  gl2.copyTexSubImage3D(gl2.TEXTURE_3D, 0, 0, 0, 0, 0, 0, 1, 1);
  assert(gl2.getError() === gl2.NO_ERROR, "slice copy");
  gl2.clearColor(0, 1, 0, 1);
  gl2.clear(gl2.COLOR_BUFFER_BIT);
  gl2.copyTexSubImage3D(gl2.TEXTURE_3D, 0, 0, 0, 1, 0, 0, 1, 1);
  assert(gl2.getError() === gl2.NO_ERROR, "slice copy 1");
  const sampled = link(
    gl2,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform mediump sampler3D u_tex;\nuniform float u_z;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec3(0.5, 0.5, u_z)); }\n",
  );
  bindTriangle(gl2, sampled);
  const depth = gl2.getUniformLocation(sampled, "u_z");
  assert(depth, "u_z");
  gl2.uniform1f(depth, 0.25);
  gl2.drawArrays(gl2.TRIANGLES, 0, 3);
  equal(read(gl2, 1, 1), [255, 0, 0, 255], "slice0");
  gl2.uniform1f(depth, 0.75);
  gl2.drawArrays(gl2.TRIANGLES, 0, 3);
  equal(read(gl2, 1, 1), [0, 255, 0, 255], "slice1");
});

Yuzuko.test("stencil test keeps and replaces fragments", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl", { stencil: true });
  assert(gl, "context");
  assert(gl.getParameter(gl.STENCIL_BITS) === 8, "stencil bits");
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform vec4 u_color;\nvoid main(){ gl_FragColor = u_color; }\n",
  );
  bindTriangle(gl, program);
  const color = gl.getUniformLocation(program, "u_color");
  assert(color, "u_color");
  gl.enable(gl.STENCIL_TEST);
  gl.clearColor(1, 0, 0, 1);
  gl.clearStencil(0);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
  gl.stencilFunc(gl.EQUAL, 1, 0xff);
  gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "equal rejects");

  gl.stencilFunc(gl.ALWAYS, 1, 0xff);
  gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "replace");

  gl.stencilFunc(gl.EQUAL, 1, 0xff);
  gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
  gl.uniform4f(color, 0, 0, 1, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "equal passes");

  gl.clearStencil(0);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
  gl.stencilMask(0);
  gl.stencilFunc(gl.ALWAYS, 1, 0xff);
  gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "masked draw");
  gl.stencilMask(0xff);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.stencilFunc(gl.EQUAL, 1, 0xff);
  gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "mask blocked the write");

  gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
  gl.frontFace(gl.CW);
  gl.stencilFunc(gl.ALWAYS, 0, 0xff);
  gl.stencilFuncSeparate(gl.BACK, gl.EQUAL, 1, 0xff);
  gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
  gl.uniform4f(color, 0, 1, 0, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "back face rejects");

  gl.stencilFuncSeparate(gl.FRONT, gl.NEVER, 3, 0x0f);
  gl.stencilOpSeparate(gl.FRONT, gl.ZERO, gl.INVERT, gl.INCR_WRAP);
  gl.stencilMaskSeparate(gl.FRONT, 0x11);
  gl.stencilFuncSeparate(gl.BACK, gl.EQUAL, 4, 0x22);
  gl.stencilOpSeparate(gl.BACK, gl.KEEP, gl.DECR_WRAP, gl.REPLACE);
  gl.stencilMaskSeparate(gl.BACK, 0x33);
  assert(gl.getParameter(gl.STENCIL_FUNC) === gl.NEVER, "front func");
  assert(gl.getParameter(gl.STENCIL_REF) === 3, "front ref");
  assert(gl.getParameter(gl.STENCIL_VALUE_MASK) === 0x0f, "front read");
  assert(gl.getParameter(gl.STENCIL_WRITEMASK) === 0x11, "front write");
  assert(gl.getParameter(gl.STENCIL_FAIL) === gl.ZERO, "front fail");
  assert(
    gl.getParameter(gl.STENCIL_PASS_DEPTH_FAIL) === gl.INVERT,
    "front zfail",
  );
  assert(
    gl.getParameter(gl.STENCIL_PASS_DEPTH_PASS) === gl.INCR_WRAP,
    "front zpass",
  );
  assert(gl.getParameter(gl.STENCIL_BACK_FUNC) === gl.EQUAL, "back func");
  assert(gl.getParameter(gl.STENCIL_BACK_REF) === 4, "back ref");
  assert(gl.getParameter(gl.STENCIL_BACK_VALUE_MASK) === 0x22, "back read");
  assert(gl.getParameter(gl.STENCIL_BACK_WRITEMASK) === 0x33, "back write");
  assert(gl.getParameter(gl.STENCIL_BACK_FAIL) === gl.KEEP, "back fail");
  assert(
    gl.getParameter(gl.STENCIL_BACK_PASS_DEPTH_FAIL) === gl.DECR_WRAP,
    "back zfail",
  );
  assert(
    gl.getParameter(gl.STENCIL_BACK_PASS_DEPTH_PASS) === gl.REPLACE,
    "back zpass",
  );
  gl.stencilFunc(0x9999, 9, 0xff);
  assert(gl.getError() === gl.INVALID_ENUM, "bad func");
  assert(gl.getParameter(gl.STENCIL_REF) === 3, "ref unchanged");
});

Yuzuko.test("color spaces convert unsigned-byte uploads", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  assert(gl.drawingBufferColorSpace === "srgb", "drawing default");
  assert(gl.unpackColorSpace === "srgb", "unpack default");
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  nearest(gl);
  const pixel = bytes([128, 64, 32, 255]);
  const upload = (): void => {
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      1,
      1,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      pixel,
    );
  };
  upload();
  const program = link(
    gl,
    "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2D(u_tex, vec2(0.5)); }\n",
  );
  bindTriangle(gl, program);
  const draw = (): number[] => {
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return read(gl, 1, 1);
  };
  equal(draw(), [128, 64, 32, 255], "identity");

  gl.unpackColorSpace = "display-p3";
  upload();
  const converted = draw();
  const [red = 0, green = 0, blue = 0, alpha = 0] = converted;
  assert(
    red >= 136
      && red <= 140
      && green >= 57
      && green <= 61
      && blue >= 19
      && blue <= 23
      && alpha === 255,
    converted.join(),
  );

  gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
  upload();
  equal(draw(), [128, 64, 32, 255], "none");

  gl.pixelStorei(
    gl.UNPACK_COLORSPACE_CONVERSION_WEBGL,
    gl.BROWSER_DEFAULT_WEBGL,
  );
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawingBufferColorSpace = "display-p3";
  equal(read(gl, 1, 1), [0, 0, 0, 0], "cleared");
  assert(gl.drawingBufferColorSpace === "display-p3", "drawing p3");
  upload();
  equal(draw(), [128, 64, 32, 255], "same space");

  gl.unpackColorSpace = "srgb";
  upload();
  const back = draw();
  const [backRed = 0, backGreen = 0, backBlue = 0, backAlpha = 0] = back;
  assert(
    backRed >= 118
      && backRed <= 122
      && backGreen >= 65
      && backGreen <= 69
      && backBlue >= 37
      && backBlue <= 41
      && backAlpha === 255,
    back.join(),
  );
  let name = "";
  try {
    gl.unpackColorSpace = "rec2020" as PredefinedColorSpace;
  } catch (error) {
    name = error instanceof TypeError ? error.name : "";
  }
  assert(name === "TypeError", name);
  assert(gl.unpackColorSpace === "srgb", "unchanged");
});

Yuzuko.test("drawing buffer tone mapping stores the mode", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const first = gl.drawingBufferToneMapping();
  const second = gl.drawingBufferToneMapping();
  assert(first.mode === "standard", first.mode);
  assert(second.mode === "standard", "second");
  assert(first !== second, "fresh");
  assert(
    gl.drawingBufferToneMapping(undefined).mode === "standard",
    "undefined",
  );
  assert(
    gl.drawingBufferToneMapping({ mode: "extended" }).mode === "extended",
    "set",
  );
  assert(gl.drawingBufferToneMapping().mode === "extended", "stored");
  assert(gl.drawingBufferToneMapping({}).mode === "standard", "empty");
  let name = "";
  try {
    gl.drawingBufferToneMapping({ mode: "invalid" as "standard" });
  } catch (error) {
    name = error instanceof TypeError ? error.name : "";
  }
  assert(name === "TypeError", name);
  assert(gl.drawingBufferToneMapping().mode === "standard", "kept");
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("integer attribute setters keep the array type", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.vertexAttribPointer(0, 4, gl.UNSIGNED_BYTE, false, 0, 0);
  gl.vertexAttribI4i(0, 1, 2, 3, 4);
  gl.vertexAttribI4iv(0, [1, 2, 3, 4]);
  gl.vertexAttribI4ui(0, 1, 2, 3, 4);
  gl.vertexAttribI4uiv(0, [1, 2, 3, 4]);
  assert(
    gl.getVertexAttrib(0, gl.VERTEX_ATTRIB_ARRAY_TYPE) === gl.UNSIGNED_BYTE,
    "type",
  );
  assert(gl.getError() === gl.NO_ERROR, "error");
  const webgl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(webgl, "webgl");
  assert(
    !("vertexAttribI4i" in webgl),
    "webgl1",
  );
});

Yuzuko.test("webgl interface objects match the IDL shape", () => {
  const depth = Object.getOwnPropertyDescriptor(
    WebGLRenderingContext.prototype,
    "DEPTH_BUFFER_BIT",
  );
  assert(depth?.writable === false, "const writable");
  assert(depth?.enumerable === true, "const enumerable");
  assert(depth?.configurable === false, "const configurable");
  assert(depth?.value === 0x00000100, "const value");
  assert(WebGLRenderingContext.prototype.RGBA8 === 0x8058, "rgba8 constant");
  assert(
    WebGL2RenderingContext.prototype.UNPACK_ROW_LENGTH === 0x0cf2,
    "row length",
  );
  assert(
    WebGL2RenderingContext.prototype.TIMEOUT_IGNORED === -1,
    "timeout ignored",
  );
  assert(
    WebGL2RenderingContext.prototype.COLOR_ATTACHMENT15 === 0x8cef,
    "attachment",
  );
  assert(
    WebGL2RenderingContext.prototype.DRAW_BUFFER15 === 0x8834,
    "draw buffer",
  );
  assert(
    WebGL2RenderingContext.prototype.TRANSFORM_FEEDBACK === 0x8e22,
    "feedback",
  );
  assert(
    WebGL2RenderingContext.prototype.MAX_CLIENT_WAIT_TIMEOUT_WEBGL === 0x9247,
    "client wait",
  );
  assert(WebGL2RenderingContext.prototype.FLOAT_MAT4x3 === 0x8b6a, "mat4x3");
  const index = Object.getOwnPropertyDescriptor(
    WebGL2RenderingContext,
    "INVALID_INDEX",
  );
  assert(index?.value === 0xffffffff, "invalid index");
  assert(index?.configurable === false, "invalid index configurable");

  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  assert(gl.drawingBufferFormat === 0x8058, "rgba8");
  const opaque = new OffscreenCanvas(1, 1).getContext("webgl", {
    alpha: false,
  });
  assert(opaque, "opaque");
  assert(opaque.drawingBufferFormat === 0x8051, "rgb8");

  const buffer = gl.createBuffer();
  assert(buffer instanceof WebGLObject, "buffer object");
  assert(buffer instanceof WebGLBuffer, "buffer");
  assert(buffer.label === "", "label");
  buffer.label = "positions";
  assert(buffer.label === "positions", buffer.label);
  buffer.label = "\uD800";
  assert(buffer.label === "\uFFFD", "surrogate");
  const texture = gl.createTexture();
  assert(texture instanceof WebGLObject, "texture object");
  assert(
    !(gl.getParameter(gl.ACTIVE_TEXTURE) instanceof WebGLObject),
    "number",
  );

  gl.getError();
  gl.drawingBufferStorage(0x8058, 1, 1);
  assert(gl.getError() === gl.NO_ERROR, "storage");
  assert(gl.drawingBufferStorage.length === 3, "storage length");

  const event = new WebGLContextEvent("webglcontextlost");
  assert(event instanceof Event, "event");
  assert(event.statusMessage === "", "status");
  assert(event.isTrusted === false, "untrusted");
  const named = new WebGLContextEvent("webglcontextlost", {
    statusMessage: "gone",
    cancelable: true,
  });
  assert(named.statusMessage === "gone", named.statusMessage);
  assert(named.cancelable === true, "cancelable");
  let init = "";
  try {
    new WebGLContextEvent(
      "webglcontextlost",
      1 as unknown as WebGLContextEventInit,
    );
  } catch (error) {
    init = error instanceof TypeError ? error.name : "";
  }
  assert(init === "TypeError", init);

  assert(Object.getPrototypeOf(WebGLQuery) === WebGLObject, "query parent");
  assert(
    Object.getPrototypeOf(WebGLQuery.prototype) === WebGLObject.prototype,
    "query prototype",
  );
  let illegal = "";
  try {
    new WebGLQuery();
  } catch (error) {
    illegal = error instanceof TypeError ? error.name : "";
  }
  assert(illegal === "TypeError", illegal);
  assert(typeof WebGLSampler === "function", "sampler");
  assert(typeof WebGLSync === "function", "sync");
  assert(typeof WebGLTransformFeedback === "function", "feedback");

  const canvas = new OffscreenCanvas(1, 1);
  const lostGl = canvas.getContext("webgl");
  assert(lostGl, "lost context");
  const lostEvents: WebGLContextEvent[] = [];
  canvas.addEventListener("webglcontextlost", (seen) => {
    seen.preventDefault();
    if (seen instanceof WebGLContextEvent) {
      lostEvents.push(seen);
    }
  });
  const lose = lostGl.getExtension("WEBGL_lose_context");
  assert(lose, "lose");
  lose.loseContext();
  const lost = lostEvents[0];
  assert(lost, "lost event");
  assert(lost.statusMessage === "", "lost status");
  assert(lost.isTrusted === true, "trusted");
  assert(lost.cancelable === true, "lost cancelable");

  const gl2 = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl2, "webgl2");
  assert(gl2.copyBufferSubData.length === 5, "copy length");
  assert(gl2.getBufferSubData.length === 3, "get length");
  assert(gl2.framebufferTextureLayer.length === 5, "layer length");
  assert(gl2.invalidateFramebuffer.length === 2, "invalidate length");
  assert(gl2.invalidateSubFramebuffer.length === 6, "sub length");
  assert(gl2.getInternalformatParameter.length === 3, "internal length");
  assert(!("copyBufferSubData" in gl), "webgl1 copy");
  assert(gl2.drawRangeElements.length === 6, "range length");
  assert(gl2.uniform1ui.length === 2, "uint length");
  assert(gl2.uniform4ui.length === 5, "uint4 length");
  assert(gl2.uniform1uiv.length === 2, "uiv length");
  assert(gl2.uniformMatrix2x3fv.length === 3, "matrix length");
  assert(gl2.getIndexedParameter.length === 2, "indexed length");
  assert(gl2.getUniformIndices.length === 2, "indices length");
  assert(gl2.getActiveUniformBlockName.length === 2, "block name length");
  assert(gl2.getActiveUniformBlockParameter.length === 3, "block length");
  assert(gl2.getActiveUniforms.length === 3, "uniforms length");
  assert(gl2.vertexAttribIPointer.length === 5, "ipointer length");
  assert("clearBufferfv" in gl2, "clearBuffer");
  assert(gl2.clearBufferfv.length === 3, "clear length");
  assert("fenceSync" in gl2, "sync");
  assert(gl2.fenceSync.length === 2, "fence length");
  assert("getFragDataLocation" in gl2, "frag data");
  assert(gl2.createQuery.length === 0, "query length");
  assert(gl2.beginQuery.length === 2, "begin query");
  assert(gl2.getQueryParameter.length === 2, "query parameter");
  assert(gl2.beginTransformFeedback.length === 1, "transform length");
  assert(gl2.transformFeedbackVaryings.length === 3, "varyings length");
  assert(gl2.compressedTexImage3D.length === 8, "compressed 3d length");
  assert(gl2.compressedTexSubImage3D.length === 10, "compressed sub length");
  assert(!("createQuery" in gl), "webgl1 query");
  assert(!("beginTransformFeedback" in gl), "webgl1 transform");
  assert(!("compressedTexImage3D" in gl), "webgl1 compressed 3d");
});

Yuzuko.test("WebGL 2 buffer uploads honor srcOffset and length", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  const data = new Float32Array([1, 2, 3, 4, 5, 6]);
  gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW, 2, 3);
  const out = new Float32Array(3);
  gl.getBufferSubData(gl.ARRAY_BUFFER, 0, out);
  equal([...out], [3, 4, 5], "bufferData range");
  gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW, 4);
  const tail = new Float32Array(2);
  gl.getBufferSubData(gl.ARRAY_BUFFER, 0, tail);
  equal([...tail], [5, 6], "bufferData to the end");
  gl.bufferSubData(gl.ARRAY_BUFFER, 4, data, 0, 1);
  gl.getBufferSubData(gl.ARRAY_BUFFER, 0, tail);
  equal([...tail], [5, 1], "bufferSubData range");
  const raw = new Uint8Array([9, 8, 7, 6]).buffer;
  gl.bufferData(gl.ARRAY_BUFFER, raw, gl.STATIC_DRAW, 1, 1);
  const whole = new Uint8Array(4);
  gl.getBufferSubData(gl.ARRAY_BUFFER, 0, whole);
  equal([...whole], [9, 8, 7, 6], "array buffer keeps every byte");
  gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW, 6, 1);
  assert(gl.getError() === gl.INVALID_VALUE, "offset past the end");
  gl.bufferSubData(gl.ARRAY_BUFFER, 0, data, 4, 3);
  assert(gl.getError() === gl.INVALID_VALUE, "length past the end");
  const webgl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(webgl, "webgl");
  const wide = webgl.createBuffer();
  webgl.bindBuffer(webgl.ARRAY_BUFFER, wide);
  webgl.bufferData(webgl.ARRAY_BUFFER, data, webgl.STATIC_DRAW, 100);
  assert(webgl.getError() === webgl.NO_ERROR, "webgl1 ignores srcOffset");
});

Yuzuko.test("drawingBufferStorage resizes and buffer copies stay on three targets", () => {
  const canvas = new OffscreenCanvas(2, 2);
  const gl = canvas.getContext("webgl2");
  assert(gl, "context");
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawingBufferStorage(gl.RGBA8, 4, 3);
  assert(canvas.width === 4 && canvas.height === 3, "canvas size");
  assert(gl.drawingBufferWidth === 4, "buffer width");
  assert(gl.drawingBufferHeight === 3, "buffer height");
  equal(read(gl, 1, 1), [0, 0, 0, 0], "cleared");
  gl.drawingBufferStorage(gl.RGBA16F, 2, 2);
  assert(gl.getError() === gl.INVALID_ENUM, "rgba16f");
  assert(gl.drawingBufferWidth === 4, "size kept");
  const opaque = new OffscreenCanvas(2, 2).getContext("webgl2", {
    alpha: false,
  });
  assert(opaque, "opaque");
  opaque.drawingBufferStorage(opaque.RGBA8, 3, 2);
  assert(opaque.getError() === opaque.INVALID_OPERATION, "no alpha");
  assert(opaque.drawingBufferWidth === 2, "opaque size");

  const source = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, source);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    bytes([1, 2, 3, 4, 5, 6, 7, 8]),
    gl.STATIC_DRAW,
  );
  const uniform = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, uniform);
  gl.bufferData(gl.UNIFORM_BUFFER, 8, gl.STATIC_DRAW);
  gl.copyBufferSubData(gl.ARRAY_BUFFER, gl.UNIFORM_BUFFER, 1, 2, 3);
  const copied = new Uint8Array(8);
  gl.getBufferSubData(gl.UNIFORM_BUFFER, 0, copied);
  equal([...copied], [0, 0, 2, 3, 4, 0, 0, 0], "copied");
  const elements = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, elements);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint8Array(4), gl.STATIC_DRAW);
  gl.copyBufferSubData(gl.ARRAY_BUFFER, gl.ELEMENT_ARRAY_BUFFER, 0, 0, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "element isolation");
  const indices = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, bytes([9, 8, 7, 6]), gl.STATIC_DRAW);
  gl.bindBuffer(gl.COPY_WRITE_BUFFER, elements);
  gl.copyBufferSubData(gl.ELEMENT_ARRAY_BUFFER, gl.COPY_WRITE_BUFFER, 0, 0, 4);
  assert(gl.getError() === gl.NO_ERROR, "element copy write");
  gl.bindBuffer(gl.COPY_READ_BUFFER, indices);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, elements);
  gl.copyBufferSubData(gl.COPY_READ_BUFFER, gl.ELEMENT_ARRAY_BUFFER, 0, 0, 4);
  assert(gl.getError() === gl.NO_ERROR, "element copy read");
  const copiedIndices = new Uint8Array(4);
  gl.getBufferSubData(gl.ELEMENT_ARRAY_BUFFER, 0, copiedIndices);
  equal([...copiedIndices], [9, 8, 7, 6], "copied indices");
  assert(
    gl.getParameter(gl.COPY_WRITE_BUFFER_BINDING) === elements,
    "copy write binding",
  );
  gl.copyBufferSubData(0x1234, gl.ARRAY_BUFFER, 0, 0, 0);
  assert(gl.getError() === gl.INVALID_ENUM, "unknown copy target");

  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.invalidateFramebuffer(gl.FRAMEBUFFER, [gl.COLOR]);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "invalidate");
  assert(gl.getError() === gl.NO_ERROR, "invalidate error");
  gl.invalidateSubFramebuffer(gl.FRAMEBUFFER, [1], 0, 0, 1, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "bad attachment");
  equal(read(gl, 1, 1), [0, 255, 0, 255], "unchanged");

  const samples = gl.getInternalformatParameter(
    gl.RENDERBUFFER,
    gl.RGBA8,
    gl.SAMPLES,
  );
  assert(samples instanceof Int32Array, "samples");
  assert(samples.includes(1), [...samples].join());
  assert(gl.getError() === gl.NO_ERROR, "samples error");
  assert(
    gl.getInternalformatParameter(gl.RENDERBUFFER, gl.RGBA8, gl.RED) === null,
    "bad pname",
  );
  assert(gl.getError() === gl.INVALID_ENUM, "pname error");
  const depth = gl.getInternalformatParameter(
    gl.RENDERBUFFER,
    gl.DEPTH_STENCIL,
    gl.SAMPLES,
  );
  assert(depth instanceof Int32Array && depth.length === 0, "depth stencil");
  assert(gl.getError() === gl.NO_ERROR, "depth error");
});

Yuzuko.test("a 2D-array texture layer attaches and the other layer stays", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texImage3D(
    gl.TEXTURE_2D_ARRAY,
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
  const volume = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_3D, volume);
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
  // A 3D texture attaches one slice.
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    volume,
    0,
    1,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "3d complete",
  );
  gl.clearColor(1, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  equal(read(gl, 1, 1), [255, 255, 0, 255], "3d slice 1");
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    volume,
    0,
    0,
  );
  equal(read(gl, 1, 1), [255, 0, 0, 255], "3d slice 0");
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    volume,
    0,
    2,
  );
  assert(gl.getError() === gl.INVALID_VALUE, "3d slice past depth");
  // RGB10_A2 reads as unsigned bytes.
  const packed = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, packed);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGB10_A2, 1, 1);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    packed,
    0,
  );
  gl.clearColor(0.75, 0.5, 0.25, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  equal(read(gl, 1, 1), [191, 128, 64, 255], "RGB10_A2");
  assert(gl.getError() === gl.NO_ERROR, "RGB10_A2 error");
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    texture,
    0,
    1,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "complete",
  );
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "layer1");
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    texture,
    0,
    0,
  );
  equal(read(gl, 1, 1), [255, 0, 0, 255], "layer0");
  assert(gl.getError() === gl.NO_ERROR, "layer error");
});

Yuzuko.test("WebGL2 unsigned uniforms, range draws, and block queries", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nin uint a_id;\nout float v_id;\nvoid main(){ v_id = float(a_id) / 7.0; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nin float v_id;\nuniform uint u_value;\nout vec4 o;\nvoid main(){ o = vec4(v_id, float(u_value) / 7.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, program);
  const ids = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, ids);
  gl.bufferData(gl.ARRAY_BUFFER, bytes([7, 7, 7]), gl.STATIC_DRAW);
  const id = gl.getAttribLocation(program, "a_id");
  gl.vertexAttribIPointer(id, 1, gl.UNSIGNED_BYTE, 0, 0);
  gl.enableVertexAttribArray(id);
  assert(
    gl.getVertexAttrib(id, gl.VERTEX_ATTRIB_ARRAY_INTEGER) === true,
    "integer",
  );
  gl.vertexAttribIPointer(id, 1, gl.FLOAT, 0, 0);
  assert(gl.getError() === gl.INVALID_ENUM, "float attrib");
  const value = gl.getUniformLocation(program, "u_value");
  assert(value, "u_value");
  gl.uniform1ui(value, 7);
  assert(gl.getUniform(program, value) === 7, "uniform");
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 255, 0, 255], "uint draw");

  const ranged = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, ranged);
  const elements = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, elements);
  gl.bufferData(
    gl.ELEMENT_ARRAY_BUFFER,
    bytes([0, 1, 2]),
    gl.STATIC_DRAW,
  );
  gl.drawRangeElements(gl.TRIANGLES, 2, 0, 3, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.INVALID_VALUE, "range");
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawRangeElements(gl.TRIANGLES, 0, 2, 3, gl.UNSIGNED_BYTE, 0);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "range draw");

  const matrix = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform mat2x3 u_m;\nout vec4 o;\nvoid main(){ o = vec4(u_m[0][0], u_m[1][2], 0.0, 1.0); }\n",
  );
  bindTriangle(gl, matrix);
  const mat = gl.getUniformLocation(matrix, "u_m");
  assert(mat, "u_m");
  gl.uniformMatrix2x3fv(mat, false, [0.5, 0, 0, 0, 0, 1]);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const painted = read(gl, 1, 1);
  assert(painted[0] === 127 || painted[0] === 128, `red ${painted[0]}`);
  assert(painted[1] === 255, `green ${painted[1]}`);

  const block = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nlayout(std140) uniform Block { vec4 u_color; };\nout vec4 o;\nvoid main(){ o = u_color; }\n",
  );
  assert(gl.getActiveUniformBlockName(block, 0) === "Block", "block name");
  assert(gl.getActiveUniformBlockName(block, 1) === null, "missing block");
  assert(gl.getError() === gl.INVALID_VALUE, "block index");
  assert(gl.getUniformLocation(block, "u_color") === null, "member location");
  const found = gl.getUniformIndices(block, ["u_color", "missing"]);
  assert(found instanceof Uint32Array, "indices");
  assert(found[1] === gl.INVALID_INDEX, "missing name");
  const member = found[0];
  assert(member !== undefined && member !== gl.INVALID_INDEX, "member");
  assert(
    gl.getActiveUniformBlockParameter(block, 0, gl.UNIFORM_BLOCK_BINDING)
      === 0,
    "binding",
  );
  assert(
    gl.getActiveUniformBlockParameter(
      block,
      0,
      gl.UNIFORM_BLOCK_ACTIVE_UNIFORMS,
    ) === 1,
    "active",
  );
  assert(
    gl.getActiveUniformBlockParameter(block, 0, 0x8a41) === null,
    "name length",
  );
  assert(gl.getError() === gl.INVALID_ENUM, "name length error");
  const active = gl.getActiveUniformBlockParameter(
    block,
    0,
    gl.UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES,
  );
  assert(active instanceof Uint32Array && active[0] === member, "indices");
  assert(
    gl.getActiveUniformBlockParameter(block, 0, gl.UNIFORM_BLOCK_DATA_SIZE)
      === 16,
    "data size",
  );
  assert(
    gl.getActiveUniformBlockParameter(
      block,
      0,
      gl.UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER,
    ) === true,
    "fragment reference",
  );
  const types = gl.getActiveUniforms(block, [member], gl.UNIFORM_TYPE);
  assert(types instanceof Uint32Array && types[0] === gl.FLOAT_VEC4, "type");
  const sizes = gl.getActiveUniforms(block, [member], gl.UNIFORM_SIZE);
  assert(sizes instanceof Uint32Array && sizes[0] === 1, "size");
  assert(gl.getActiveUniforms(block, [member], 0x8a39) === null, "length");
  assert(gl.getError() === gl.INVALID_ENUM, "length error");
  const blockIndex = gl.getActiveUniforms(
    block,
    [member],
    gl.UNIFORM_BLOCK_INDEX,
  );
  assert(blockIndex instanceof Int32Array && blockIndex[0] === 0, "block");
  const row = gl.getActiveUniforms(block, [member], gl.UNIFORM_IS_ROW_MAJOR);
  assert(Array.isArray(row) && row[0] === false, "row");
  const offsets = gl.getActiveUniforms(block, [member], gl.UNIFORM_OFFSET);
  assert(offsets instanceof Int32Array && offsets[0] === 0, "offset");
  const data = new ArrayBuffer(512);
  new Float32Array(data, 256, 4).set([0, 0, 1, 1]);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
  gl.bufferData(gl.UNIFORM_BUFFER, data, gl.STATIC_DRAW);
  const index = gl.getUniformBlockIndex(block, "Block");
  gl.uniformBlockBinding(block, index, 0);
  gl.bindBufferRange(gl.UNIFORM_BUFFER, 0, buffer, 256, 256);
  assert(
    gl.getIndexedParameter(gl.UNIFORM_BUFFER_BINDING, 0) === buffer,
    "bound",
  );
  assert(gl.getIndexedParameter(gl.UNIFORM_BUFFER_START, 0) === 256, "start");
  assert(gl.getIndexedParameter(gl.UNIFORM_BUFFER_SIZE, 0) === 256, "size");
  const base = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, base);
  gl.bufferData(gl.UNIFORM_BUFFER, new Uint8Array(16), gl.STATIC_DRAW);
  gl.bindBufferBase(gl.UNIFORM_BUFFER, 1, base);
  assert(gl.getIndexedParameter(gl.UNIFORM_BUFFER_SIZE, 1) === 16, "base size");
  assert(
    gl.getIndexedParameter(gl.UNIFORM_BUFFER_BINDING, 24) === null,
    "slot",
  );
  assert(gl.getError() === gl.INVALID_VALUE, "slot error");
  bindTriangle(gl, block);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 255, 255], "block draw");
});

Yuzuko.test("samplers, syncs, clearBuffer, and fragment outputs", async () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl2", {
    depth: true,
    stencil: true,
  });
  assert(gl, "context");
  const sampled = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec2(0.5)); }\n",
  );
  bindTriangle(gl, sampled);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  const red = new Uint8Array(16);
  for (let texel = 0; texel < 4; texel += 1) {
    red[texel * 4] = 255;
    red[texel * 4 + 3] = 255;
  }
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA,
    2,
    2,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    red,
  );
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 0, 255], "incomplete");
  const sampler = gl.createSampler();
  assert(sampler && gl.isSampler(sampler), "unbound sampler");
  gl.samplerParameteri(sampler, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  assert(gl.getError() === gl.NO_ERROR, "unbound sampler parameter");
  assert(
    gl.getSamplerParameter(sampler, gl.TEXTURE_MIN_FILTER) === gl.NEAREST,
    "unbound min filter",
  );
  assert(gl.isSampler(sampler), "after parameter");
  gl.bindSampler(0, sampler);
  assert(gl.isSampler(sampler), "sampler");
  gl.samplerParameteri(sampler, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.samplerParameteri(sampler, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(
    gl.getSamplerParameter(sampler, gl.TEXTURE_MIN_FILTER) === gl.NEAREST,
    "min filter",
  );
  assert(gl.getParameter(gl.SAMPLER_BINDING) === sampler, "binding");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "sampled");
  gl.deleteSampler(sampler);
  assert(!gl.isSampler(sampler), "deleted sampler");
  assert(gl.getError() === gl.NO_ERROR, "sampler error");

  const samplerTypes: Array<[string, number, string]> = [
    ["sampler2DShadow", gl.SAMPLER_2D_SHADOW, "texture(u, vec3(0,1,0))"],
    ["samplerCubeShadow", gl.SAMPLER_CUBE_SHADOW, "texture(u, vec4(0,1,0,0))"],
    [
      "sampler2DArrayShadow",
      gl.SAMPLER_2D_ARRAY_SHADOW,
      "texture(u, vec4(0,1,0,0))",
    ],
    ["isampler2D", gl.INT_SAMPLER_2D, "texture(u, vec2(0,0)).x"],
    ["isamplerCube", gl.INT_SAMPLER_CUBE, "texture(u, vec3(0,1,0)).x"],
    ["isampler3D", gl.INT_SAMPLER_3D, "texture(u, vec3(0,1,0)).x"],
    ["isampler2DArray", gl.INT_SAMPLER_2D_ARRAY, "texture(u, vec3(0,1,0)).x"],
    ["usampler2D", gl.UNSIGNED_INT_SAMPLER_2D, "texture(u, vec2(0,0)).x"],
    ["usamplerCube", gl.UNSIGNED_INT_SAMPLER_CUBE, "texture(u, vec3(0,1,0)).x"],
    ["usampler3D", gl.UNSIGNED_INT_SAMPLER_3D, "texture(u, vec3(0,1,0)).x"],
    [
      "usampler2DArray",
      gl.UNSIGNED_INT_SAMPLER_2D_ARRAY,
      "texture(u, vec3(0,1,0)).x",
    ],
  ];
  for (const [type, glType, access] of samplerTypes) {
    const program = link(
      gl,
      "#version 300 es\nvoid main(){ gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n",
      `#version 300 es\nprecision mediump float;\nuniform mediump ${type} u;\nout vec4 o;\nvoid main(){ o = vec4(0,${access},0,1); }\n`,
    );
    const count = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) as number;
    let found = false;
    for (let index = 0; index < count; index += 1) {
      const info = gl.getActiveUniform(program, index);
      if (info?.name === "u") {
        found = true;
        assert(info.type === glType, `${type} type ${info.type}`);
        assert(info.size === 1, `${type} size`);
      }
    }
    assert(found, type);
    const location = gl.getUniformLocation(program, "u");
    assert(location, `${type} location`);
    gl.uniform1i(location, 4);
    assert(gl.getUniform(program, location) === 4, `${type} unit`);
  }
  assert(gl.getError() === gl.NO_ERROR, "sampler types");
  const shadowDraw = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform mediump sampler2DShadow u;\nout vec4 o;\nvoid main(){ o = vec4(0, texture(u, vec3(0,1,0.75)), 0, 1); }\n",
  );
  bindTriangle(gl, shadowDraw);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "shadow placeholder");
  const integerDraw = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nuniform mediump isampler2D u;\nout vec4 o;\nvoid main(){ o = vec4(0, texture(u, vec2(0,0)).x, 0, 1); }\n",
  );
  bindTriangle(gl, integerDraw);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 0, 0, 255], "integer placeholder");
  assert(gl.getError() === gl.NO_ERROR, "sampler draw");

  const depthProgram = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 1.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, depthProgram);
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LEQUAL);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "depth pass");
  gl.clearBufferfv(gl.DEPTH, 0, [0]);
  gl.clearBufferfv(gl.COLOR, 0, [0, 1, 0, 1]);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "depth blocked");
  gl.clearBufferfi(gl.DEPTH_STENCIL, 0, 1, 0);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  equal(read(gl, 1, 1), [255, 0, 0, 255], "depth restored");
  gl.clearBufferfv(gl.COLOR, 1, [0, 0, 0, 1]);
  assert(gl.getError() === gl.NO_ERROR, "none buffer");
  equal(read(gl, 1, 1), [255, 0, 0, 255], "kept");
  gl.clearBufferfv(gl.COLOR, -1, [0, 0, 0, 1]);
  assert(gl.getError() === gl.INVALID_VALUE, "drawbuffer");
  gl.clearBufferiv(gl.COLOR, 0, [0, 0, 0, 0]);
  assert(gl.getError() === gl.INVALID_OPERATION, "integer color");
  assert(gl.getFragDataLocation(depthProgram, "o") === 0, "frag");
  assert(gl.getFragDataLocation(depthProgram, "o[0]") === 0, "frag zero");
  assert(
    gl.getFragDataLocation(depthProgram, "missing") === -1,
    "missing frag",
  );
  assert(gl.getError() === gl.NO_ERROR, "missing name");
  assert(
    gl.getFragDataLocation(depthProgram, "gl_FragColor") === -1,
    "gl name",
  );
  assert(gl.getError() === gl.NO_ERROR, "gl name");
  const placed = link(
    gl,
    "#version 300 es\nvoid main(){ gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nlayout(location = 2) out vec4 fragColor0;\nlayout(location = 0) out vec4 fragColor1;\nvoid main(){ fragColor0 = vec4(0.0); fragColor1 = vec4(0.0); }\n",
  );
  assert(gl.getFragDataLocation(placed, "fragColor0") === 2, "placed 2");
  assert(gl.getFragDataLocation(placed, "fragColor1") === 0, "placed 0");
  const arrayOut = link(
    gl,
    "#version 300 es\nvoid main(){ gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nout vec4 fragColor[2];\nvoid main(){ fragColor[0] = vec4(0.0); fragColor[1] = vec4(0.0); }\n",
  );
  assert(gl.getFragDataLocation(arrayOut, "fragColor") === 0, "array");
  assert(gl.getFragDataLocation(arrayOut, "fragColor[0]") === 0, "array zero");
  assert(gl.getFragDataLocation(arrayOut, "fragColor[1]") === 1, "array one");
  assert(gl.getFragDataLocation(arrayOut, "fragColor[2]") === -1, "array past");
  assert(gl.getError() === gl.NO_ERROR, "array error");

  const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  assert(sync && gl.isSync(sync), "sync");
  assert(gl.clientWaitSync(sync, 0, 0) === gl.TIMEOUT_EXPIRED, "unsignaled");
  assert(
    gl.getSyncParameter(sync, gl.SYNC_STATUS) === gl.UNSIGNALED,
    "status before",
  );
  await returnToEventLoop(() =>
    gl.getSyncParameter(sync, gl.SYNC_STATUS) === gl.SIGNALED
  );
  assert(gl.clientWaitSync(sync, 0, 0) === gl.ALREADY_SIGNALED, "signaled");
  assert(gl.getParameter(gl.MAX_CLIENT_WAIT_TIMEOUT_WEBGL) === 0, "max wait");
  assert(gl.clientWaitSync(sync, 0, 1) === gl.WAIT_FAILED, "long wait");
  assert(gl.getError() === gl.INVALID_OPERATION, "long wait error");
  gl.waitSync(sync, 0, gl.TIMEOUT_IGNORED);
  assert(gl.getSyncParameter(sync, gl.SYNC_STATUS) === gl.SIGNALED, "status");
  assert(gl.fenceSync(gl.SYNC_FENCE, 0) === null, "condition");
  assert(gl.getError() === gl.INVALID_ENUM, "condition error");
  gl.deleteSync(sync);
  assert(!gl.isSync(sync), "deleted sync");

  const gl1 = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl1, "webgl1");
  gl1.getParameter(0x84fd);
  assert(gl1.getError() === gl1.INVALID_ENUM, "webgl1 lod bias");
  assert(!("clearBufferfv" in gl1), "webgl1 clear");
  assert(!("fenceSync" in gl1), "webgl1 sync");
});

Yuzuko.test("transform feedback captures arrays, matrices, and struct fields", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = gl.createProgram();
  assert(program, "program");
  for (
    const [type, source] of [
      [
        gl.VERTEX_SHADER,
        "#version 300 es\nstruct S { float f; float a[2]; };\nout float b[2]; out mat2 m; out S s;\n"
        + "void main(){ b[0] = 1.0; b[1] = 2.0; m = mat2(3.0, 4.0, 5.0, 6.0); s.f = 7.0; s.a[0] = 8.0; s.a[1] = 9.0;\n"
        + "gl_Position = vec4(0.0, 0.0, 0.0, 1.0); gl_PointSize = 1.0; }\n",
      ],
      [
        gl.FRAGMENT_SHADER,
        "#version 300 es\nprecision mediump float;\nstruct S { float f; float a[2]; };\n"
        + "in float b[2]; in mat2 m; in S s;\nout vec4 o;\nvoid main(){ o = vec4(b[0] + m[0][0] + s.f); }\n",
      ],
    ] as const
  ) {
    const shader = gl.createShader(type);
    assert(shader, "shader");
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  const names = ["b", "m", "s.f", "s.a[1]", "b[0]"];
  gl.transformFeedbackVaryings(program, names, gl.INTERLEAVED_ATTRIBS);
  gl.linkProgram(program);
  assert(
    gl.getProgramParameter(program, gl.LINK_STATUS) === true,
    gl.getProgramInfoLog(program),
  );
  const sizes = names.map((_, index) => {
    const varying = gl.getTransformFeedbackVarying(program, index);
    return varying?.size ?? 0;
  });
  equal(sizes, [2, 1, 1, 1, 1], "sizes");
  gl.useProgram(program);
  const captured = gl.createBuffer();
  gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER, captured);
  gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER, 36, gl.DYNAMIC_READ);
  gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, captured);
  gl.enable(gl.RASTERIZER_DISCARD);
  gl.beginTransformFeedback(gl.POINTS);
  gl.drawArrays(gl.POINTS, 0, 1);
  gl.endTransformFeedback();
  gl.disable(gl.RASTERIZER_DISCARD);
  const values = new Float32Array(9);
  gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER, 0, values);
  equal([...values], [1, 2, 3, 4, 5, 6, 7, 9, 1], "captured");
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("queries, transform feedback, and compressed 3D", async () => {
  const gl = new OffscreenCanvas(4, 4).getContext("webgl2");
  assert(gl, "context");
  assert(
    gl.getParameter(gl.MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS) === 64,
    "interleaved",
  );
  assert(
    gl.getParameter(gl.MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS) === 4,
    "separate attribs",
  );
  assert(
    gl.getParameter(gl.MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS) === 16,
    "separate components",
  );
  assert(gl.getParameter(gl.MAX_TEXTURE_LOD_BIAS) === 16, "lod bias");
  assert(gl.getError() === gl.NO_ERROR, "lod bias error");
  assert(
    gl.getParameter(gl.TRANSFORM_FEEDBACK_BINDING) === null,
    "default binding",
  );
  gl.deleteTransformFeedback(null);
  assert(gl.getError() === gl.NO_ERROR, "delete null");
  const feedback = gl.createTransformFeedback();
  assert(feedback && !gl.isTransformFeedback(feedback), "unbound feedback");
  gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, feedback);
  assert(gl.isTransformFeedback(feedback), "bound feedback");
  assert(
    gl.getParameter(gl.TRANSFORM_FEEDBACK_BINDING) === feedback,
    "bound query",
  );
  gl.deleteTransformFeedback(feedback);
  assert(gl.getError() === gl.NO_ERROR, "delete bound");
  assert(!gl.isTransformFeedback(feedback), "deleted feedback");
  assert(
    gl.getParameter(gl.TRANSFORM_FEEDBACK_BINDING) === null,
    "binding cleared",
  );
  gl.bindTransformFeedback(gl.TRANSFORM_FEEDBACK, feedback);
  assert(gl.getError() === gl.INVALID_OPERATION, "bind deleted");
  assert(
    gl.getParameter(gl.TRANSFORM_FEEDBACK_BINDING) === null,
    "binding stays clear",
  );

  const covered = link(
    gl,
    "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0, 0.0, 0.0, 1.0); }\n",
  );
  bindTriangle(gl, covered);
  gl.disable(gl.DEPTH_TEST);
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  const passed = gl.createQuery();
  const conservative = gl.createQuery();
  assert(passed && !gl.isQuery(passed), "unbound query");
  assert(conservative && !gl.isQuery(conservative), "unbound conservative");
  gl.beginQuery(gl.ANY_SAMPLES_PASSED, passed);
  assert(gl.isQuery(passed), "query");
  gl.beginQuery(gl.ANY_SAMPLES_PASSED_CONSERVATIVE, conservative);
  assert(
    gl.getQuery(gl.ANY_SAMPLES_PASSED, gl.CURRENT_QUERY) === passed,
    "current",
  );
  assert(
    gl.getQueryParameter(passed, gl.QUERY_RESULT_AVAILABLE) === false,
    "not yet",
  );
  assert(
    gl.getQueryParameter(passed, gl.QUERY_RESULT) === null,
    "active result",
  );
  assert(gl.getError() === gl.INVALID_OPERATION, "active error");
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.endQuery(gl.ANY_SAMPLES_PASSED);
  gl.endQuery(gl.ANY_SAMPLES_PASSED_CONSERVATIVE);
  assert(
    gl.getQuery(gl.ANY_SAMPLES_PASSED, gl.CURRENT_QUERY) === null,
    "ended",
  );
  // A result is available once control returns to the event loop.
  assert(
    gl.getQueryParameter(passed, gl.QUERY_RESULT_AVAILABLE) === false,
    "held",
  );
  await returnToEventLoop(() =>
    gl.getQueryParameter(passed, gl.QUERY_RESULT_AVAILABLE) === true
  );
  assert(
    gl.getQueryParameter(passed, gl.QUERY_RESULT_AVAILABLE) === true,
    "available",
  );
  assert(gl.getQueryParameter(passed, gl.QUERY_RESULT) === 1, "samples");
  assert(
    gl.getQueryParameter(conservative, gl.QUERY_RESULT) === 1,
    "conservative",
  );
  // A query keeps the samples of every draw, and a second begin drops them.
  const reused = gl.createQuery();
  assert(reused, "reused query");
  gl.enable(gl.SCISSOR_TEST);
  gl.beginQuery(gl.ANY_SAMPLES_PASSED, reused);
  for (let draw = 0; draw < 200; draw++) {
    // Only the first draw covers any sample.
    gl.scissor(0, 0, draw === 0 ? 4 : 0, 4);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  gl.endQuery(gl.ANY_SAMPLES_PASSED);
  await returnToEventLoop(() =>
    gl.getQueryParameter(reused, gl.QUERY_RESULT_AVAILABLE) === true
  );
  assert(gl.getQueryParameter(reused, gl.QUERY_RESULT) === 1, "many draws");
  gl.beginQuery(gl.ANY_SAMPLES_PASSED, reused);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.endQuery(gl.ANY_SAMPLES_PASSED);
  await returnToEventLoop(() =>
    gl.getQueryParameter(reused, gl.QUERY_RESULT_AVAILABLE) === true
  );
  assert(gl.getQueryParameter(reused, gl.QUERY_RESULT) === 0, "begun again");
  gl.disable(gl.SCISSOR_TEST);
  const empty = gl.createQuery();
  assert(empty, "empty query");
  gl.beginQuery(gl.ANY_SAMPLES_PASSED, empty);
  gl.endQuery(gl.ANY_SAMPLES_PASSED);
  assert(gl.getQueryParameter(empty, gl.QUERY_RESULT) === 0, "no samples");
  gl.deleteQuery(passed);
  assert(!gl.isQuery(passed), "deleted query");

  const program = gl.createProgram();
  assert(program, "program");
  const vertexSource =
    "#version 300 es\nin float a_value;\nout float v_value;\nvoid main(){ v_value = a_value; gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n";
  const fragmentSource =
    "#version 300 es\nprecision mediump float;\nin float v_value;\nout vec4 o;\nvoid main(){ o = vec4(v_value, 0.0, 0.0, 1.0); }\n";
  for (
    const [type, source] of [
      [gl.VERTEX_SHADER, vertexSource],
      [gl.FRAGMENT_SHADER, fragmentSource],
    ] as const
  ) {
    const shader = gl.createShader(type);
    assert(shader, "shader");
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    assert(gl.getShaderParameter(shader, gl.COMPILE_STATUS) === true, source);
    gl.attachShader(program, shader);
  }
  gl.transformFeedbackVaryings(program, ["v_value"], gl.INTERLEAVED_ATTRIBS);
  gl.linkProgram(program);
  assert(
    gl.getProgramParameter(program, gl.LINK_STATUS) === true,
    gl.getProgramInfoLog(program),
  );
  assert(
    gl.getProgramParameter(program, gl.TRANSFORM_FEEDBACK_VARYINGS) === 1,
    "varying count",
  );
  assert(
    gl.getProgramParameter(program, gl.TRANSFORM_FEEDBACK_BUFFER_MODE)
      === gl.INTERLEAVED_ATTRIBS,
    "buffer mode",
  );
  const varying = gl.getTransformFeedbackVarying(program, 0);
  assert(varying?.name === "v_value" && varying.size === 1, "varying");
  gl.useProgram(program);
  const values = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, values);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0.25, 0.5]), gl.STATIC_DRAW);
  const location = gl.getAttribLocation(program, "a_value");
  assert(location >= 0, "a_value");
  gl.vertexAttribPointer(location, 1, gl.FLOAT, false, 0, 0);
  gl.enableVertexAttribArray(location);
  const captured = gl.createBuffer();
  gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER, captured);
  gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER, 16, gl.DYNAMIC_READ);
  gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, captured);
  assert(
    gl.getIndexedParameter(gl.TRANSFORM_FEEDBACK_BUFFER_BINDING, 0)
      === captured,
    "feedback buffer",
  );
  assert(
    gl.getIndexedParameter(gl.TRANSFORM_FEEDBACK_BUFFER_SIZE, 0) === 16,
    "feedback size",
  );
  const written = gl.createQuery();
  assert(written, "written");
  gl.enable(gl.RASTERIZER_DISCARD);
  assert(gl.isEnabled(gl.RASTERIZER_DISCARD) === true, "discard");
  assert(gl.getParameter(gl.RASTERIZER_DISCARD) === true, "discard parameter");
  gl.beginQuery(gl.TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN, written);
  assert(gl.getError() === gl.NO_ERROR, "begin primitives");
  gl.beginTransformFeedback(gl.POINTS);
  assert(gl.getParameter(gl.TRANSFORM_FEEDBACK_ACTIVE) === true, "active");
  assert(gl.getError() === gl.NO_ERROR, "begin feedback");
  gl.drawArrays(gl.POINTS, 0, 2);
  const drawError = gl.getError();
  gl.endTransformFeedback();
  gl.endQuery(gl.TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN);
  gl.disable(gl.RASTERIZER_DISCARD);
  const count = gl.getQueryParameter(written, gl.QUERY_RESULT);
  assert(
    drawError === gl.NO_ERROR && count === 2,
    `primitives ${count} draw ${drawError.toString(16)}`,
  );
  const out = new Float32Array(2);
  gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER, 0, out);
  assert(out[0] === 0.25 && out[1] === 0.5, `captured ${out[0]},${out[1]}`);

  gl.beginTransformFeedback(gl.POINTS);
  gl.pauseTransformFeedback();
  assert(gl.getParameter(gl.TRANSFORM_FEEDBACK_PAUSED) === true, "paused");
  gl.drawArrays(gl.POINTS, 0, 2);
  assert(gl.getError() === gl.NO_ERROR, "paused draw");
  gl.resumeTransformFeedback();
  assert(gl.getParameter(gl.TRANSFORM_FEEDBACK_PAUSED) === false, "resumed");
  gl.endTransformFeedback();

  gl.beginTransformFeedback(gl.LINES);
  gl.drawArrays(gl.POINTS, 0, 2);
  assert(gl.getError() === gl.INVALID_OPERATION, "mode");
  gl.endTransformFeedback();
  assert(gl.getError() === gl.NO_ERROR, "ended");
  gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 2, captured);
  gl.beginTransformFeedback(gl.POINTS);
  assert(gl.getError() === gl.INVALID_OPERATION, "unused feedback binding");
  gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 2, null);

  const fresh = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(fresh, "fresh");
  const freshTexture = fresh.createTexture();
  fresh.bindTexture(fresh.TEXTURE_2D_ARRAY, freshTexture);
  fresh.compressedTexImage3D(
    fresh.TEXTURE_2D_ARRAY,
    0,
    0x83f0,
    4,
    4,
    1,
    0,
    new Uint8Array(4),
  );
  assert(fresh.getError() === fresh.INVALID_ENUM, "before extension");

  const s3tc = gl.getExtension("WEBGL_compressed_texture_s3tc");
  if (s3tc) {
    const block = bytes([0x00, 0xf8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    const arrayProgram = link(
      gl,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nuniform mediump sampler2DArray u_tex;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec3(0.5, 0.5, 0.0)); }\n",
    );
    bindTriangle(gl, arrayProgram);
    const array = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, array);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.compressedTexImage3D(
      gl.TEXTURE_2D_ARRAY,
      0,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      1,
      0,
      new Uint8Array(4),
    );
    assert(gl.getError() === gl.INVALID_VALUE, "short array");
    gl.compressedTexImage3D(
      gl.TEXTURE_2D_ARRAY,
      0,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      1,
      0,
      block,
    );
    assert(gl.getError() === gl.NO_ERROR, "array upload");
    gl.clearColor(0, 1, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    const arrayPixel = read(gl, 1, 1);
    const [arrayRed = 0, arrayGreen = 1, arrayBlue = 1, arrayAlpha = 0] =
      arrayPixel;
    assert(
      arrayRed >= 250
        && arrayGreen === 0
        && arrayBlue === 0
        && arrayAlpha === 255,
      `array ${arrayPixel.join()}`,
    );
    gl.compressedTexSubImage3D(
      gl.TEXTURE_2D_ARRAY,
      0,
      0,
      0,
      0,
      4,
      4,
      1,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      block,
    );
    assert(gl.getError() === gl.NO_ERROR, "array sub");

    const stored = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, stored);
    gl.texStorage3D(
      gl.TEXTURE_2D_ARRAY,
      1,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      1,
    );
    assert(gl.getError() === gl.NO_ERROR, "array storage");
    gl.compressedTexImage3D(
      gl.TEXTURE_2D_ARRAY,
      0,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      1,
      0,
      block,
    );
    assert(gl.getError() === gl.INVALID_OPERATION, "immutable image");
    gl.compressedTexSubImage3D(
      gl.TEXTURE_2D_ARRAY,
      0,
      0,
      0,
      0,
      4,
      4,
      1,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      block,
    );
    assert(gl.getError() === gl.NO_ERROR, "immutable sub");

    const volumeProgram = link(
      gl,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nuniform mediump sampler3D u_tex;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec3(0.5, 0.5, 0.5)); }\n",
    );
    bindTriangle(gl, volumeProgram);
    const volume = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, volume);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.compressedTexImage3D(
      gl.TEXTURE_3D,
      0,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      1,
      0,
      block,
    );
    const volumeError = gl.getError();
    if (volumeError === gl.NO_ERROR) {
      gl.clearColor(0, 1, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      const volumePixel = read(gl, 1, 1);
      const [volumeRed = 0, volumeGreen = 1, volumeBlue = 1] = volumePixel;
      assert(
        volumeRed >= 250 && volumeGreen === 0 && volumeBlue === 0,
        `volume ${volumePixel.join()}`,
      );
    } else {
      assert(volumeError === gl.INVALID_OPERATION, "sliced 3d");
    }
    const storedVolume = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, storedVolume);
    gl.texStorage3D(
      gl.TEXTURE_3D,
      1,
      s3tc.COMPRESSED_RGB_S3TC_DXT1_EXT,
      4,
      4,
      1,
    );
    const storedError = gl.getError();
    assert(
      storedError === gl.NO_ERROR || storedError === gl.INVALID_OPERATION,
      "storage 3d",
    );
  }
});

Yuzuko.test("a generated name is not an object until it is bound", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl");
  assert(gl, "context");
  const framebuffer = gl.createFramebuffer();
  assert(framebuffer && !gl.isFramebuffer(framebuffer), "unbound framebuffer");
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  assert(gl.isFramebuffer(framebuffer), "framebuffer");
  const renderbuffer = gl.createRenderbuffer();
  assert(!gl.isRenderbuffer(renderbuffer), "unbound renderbuffer");
  gl.framebufferRenderbuffer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.RENDERBUFFER,
    renderbuffer,
  );
  assert(gl.getError() === gl.INVALID_OPERATION, "unbound renderbuffer attach");
  assert(!gl.isRenderbuffer(renderbuffer), "renderbuffer stays unbound");
  gl.bindRenderbuffer(gl.RENDERBUFFER, renderbuffer);
  assert(gl.isRenderbuffer(renderbuffer), "renderbuffer");
  const texture = gl.createTexture();
  assert(texture && !gl.isTexture(texture), "unbound texture");
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    0,
  );
  assert(gl.getError() === gl.INVALID_OPERATION, "unbound texture attach");
  assert(!gl.isTexture(texture), "texture stays unbound");
  gl.bindTexture(gl.TEXTURE_2D, texture);
  assert(gl.isTexture(texture), "texture");
  gl.texParameteri(0x806f, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(gl.getError() === gl.INVALID_ENUM, "webgl1 texture 3d");
  gl.texParameteri(0x8c1a, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(gl.getError() === gl.INVALID_ENUM, "webgl1 texture 2d array");

  const buffer = gl.createBuffer();
  assert(buffer && !gl.isBuffer(buffer), "unbound buffer");
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, null, gl.STATIC_DRAW);
  assert(gl.getError() === gl.INVALID_VALUE, "null data");
  // @ts-expect-error bufferData does not accept undefined.
  gl.bufferData(gl.ARRAY_BUFFER, undefined, gl.STATIC_DRAW);
  assert(gl.getError() === gl.INVALID_VALUE, "undefined data");
  // @ts-expect-error A string is coerced to a buffer size.
  gl.bufferData(gl.ARRAY_BUFFER, "4", gl.STATIC_DRAW);
  assert(gl.getError() === gl.NO_ERROR, "string size");
  assert(
    gl.getBufferParameter(gl.ARRAY_BUFFER, gl.BUFFER_SIZE) === 4,
    "four bytes",
  );
  let rejected = false;
  try {
    // @ts-expect-error bufferSubData rejects null.
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, null);
  } catch (error) {
    rejected = error instanceof TypeError;
  }
  assert(rejected, "null subdata");

  const program = gl.createProgram();
  assert(program, "program");
  const vertex = gl.createShader(gl.VERTEX_SHADER);
  const fragment = gl.createShader(gl.FRAGMENT_SHADER);
  assert(vertex && fragment, "shaders");
  gl.shaderSource(
    vertex,
    "attribute mat2 matrix;\nattribute vec2 vector;\nvoid main(){ gl_Position = vec4(vector * matrix, 0.0, 0.0); }\n",
  );
  gl.shaderSource(
    fragment,
    "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
  );
  gl.compileShader(vertex);
  gl.compileShader(fragment);
  gl.attachShader(program, vertex);
  gl.attachShader(program, fragment);
  gl.bindAttribLocation(program, 0, "matrix");
  gl.bindAttribLocation(program, 1, "vector");
  gl.linkProgram(program);
  assert(gl.getProgramParameter(program, gl.LINK_STATUS) === false, "overlap");
  const room = gl.createProgram();
  assert(room, "room");
  gl.attachShader(room, vertex);
  gl.attachShader(room, fragment);
  gl.bindAttribLocation(room, 0, "matrix");
  gl.bindAttribLocation(room, 2, "vector");
  gl.linkProgram(room);
  assert(
    gl.getProgramParameter(room, gl.LINK_STATUS) === true,
    "room for matrix",
  );

  const gl2 = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl2, "webgl2");
  const sampler = gl2.createSampler();
  // A sampler is an object from creation, unlike a query.
  assert(sampler && gl2.isSampler(sampler), "unbound sampler");
  gl2.bindSampler(0, sampler);
  assert(gl2.isSampler(sampler), "sampler");
  const query = gl2.createQuery();
  assert(query && !gl2.isQuery(query), "unbound query");
  gl2.beginQuery(gl2.ANY_SAMPLES_PASSED, query);
  assert(gl2.isQuery(query), "query");
  gl2.endQuery(gl2.ANY_SAMPLES_PASSED);
  const feedback = gl2.createTransformFeedback();
  assert(feedback && !gl2.isTransformFeedback(feedback), "unbound feedback");
  gl2.bindTransformFeedback(gl2.TRANSFORM_FEEDBACK, feedback);
  assert(gl2.isTransformFeedback(feedback), "feedback");

  let nullUniform = false;
  try {
    // @ts-expect-error getUniform rejects a null program.
    gl.getUniform(null, null);
  } catch (error) {
    nullUniform = error instanceof TypeError;
  }
  assert(nullUniform, "null getUniform");
  let nullLocation = false;
  try {
    // @ts-expect-error getUniform rejects a null location.
    gl.getUniform(program, null);
  } catch (error) {
    nullLocation = error instanceof TypeError;
  }
  assert(nullLocation, "null uniform location");
  const name256 = "a".repeat(256);
  const name257 = "a".repeat(257);
  gl.bindAttribLocation(program, 0, name256);
  assert(gl.getError() === gl.NO_ERROR, "attrib 256");
  gl.bindAttribLocation(program, 0, name257);
  assert(gl.getError() === gl.INVALID_VALUE, "attrib 257");
  assert(gl.getAttribLocation(program, name257) === -1, "get attrib 257");
  assert(gl.getError() === gl.INVALID_VALUE, "get attrib error");
  assert(gl.getAttribLocation(room, name256) === -1, "missing 256");
  assert(gl.getError() === gl.NO_ERROR, "missing 256 error");
  assert(gl.getAttribLocation(room, "à") === -1, "bad char");
  assert(gl.getError() === gl.INVALID_VALUE, "bad char error");
  const unlinked = gl.createProgram();
  assert(unlinked, "unlinked");
  assert(gl.getAttribLocation(unlinked, "vector") === -1, "unlinked location");
  assert(gl.getError() === gl.INVALID_OPERATION, "unlinked error");
  gl.deleteProgram(room);
  assert(gl.getAttribLocation(room, "vector") === -1, "deleted location");
  assert(gl.getError() === gl.INVALID_VALUE, "deleted program");
  assert(gl.getActiveAttrib(room, 0) === null, "deleted active attrib");
  assert(gl.getError() === gl.INVALID_VALUE, "deleted active attrib error");
  assert(gl.getActiveUniform(room, 0) === null, "deleted active uniform");
  assert(gl.getError() === gl.INVALID_VALUE, "deleted active uniform error");
  const longVertex = gl.createShader(gl.VERTEX_SHADER);
  assert(longVertex, "long vertex");
  gl.shaderSource(
    longVertex,
    `attribute float ${name257};\nvoid main(){ gl_Position = vec4(1.0); }\n`,
  );
  gl.compileShader(longVertex);
  assert(
    gl.getShaderParameter(longVertex, gl.COMPILE_STATUS) === false,
    "ident 257",
  );
  const defined = gl.createShader(gl.VERTEX_SHADER);
  assert(defined, "define shader");
  gl.shaderSource(
    defined,
    `#define BAD ${"b".repeat(257)}\nvoid main(){ gl_Position = vec4(1.0); }\n`,
  );
  gl.compileShader(defined);
  assert(
    gl.getShaderParameter(defined, gl.COMPILE_STATUS) === false,
    "define 257",
  );
  const longWebgl2 = gl2.createShader(gl2.VERTEX_SHADER);
  assert(longWebgl2, "webgl2 shader");
  gl2.shaderSource(
    longWebgl2,
    `#version 300 es\nin float ${name257};\nvoid main(){ gl_Position = vec4(1.0); }\n`,
  );
  gl2.compileShader(longWebgl2);
  assert(
    gl2.getShaderParameter(longWebgl2, gl2.COMPILE_STATUS) === true,
    "webgl2 ident 257",
  );
  gl2.shaderSource(
    longWebgl2,
    `#version 300 es\nin float ${
      "a".repeat(1025)
    };\nvoid main(){ gl_Position = vec4(1.0); }\n`,
  );
  gl2.compileShader(longWebgl2);
  assert(
    gl2.getShaderParameter(longWebgl2, gl2.COMPILE_STATUS) === false,
    "webgl2 ident 1025",
  );
  const placed = gl2.createProgram();
  assert(placed, "placed");
  gl2.bindAttribLocation(placed, 0, "a".repeat(1024));
  assert(gl2.getError() === gl2.NO_ERROR, "attrib 1024");
  gl2.bindAttribLocation(placed, 0, "a".repeat(1025));
  assert(gl2.getError() === gl2.INVALID_VALUE, "attrib 1025");
});

Yuzuko.test("a draw checks each sampler type against its texture", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const vertex =
    "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }";
  const programs = Object.fromEntries(
    [
      ["float", "sampler2D", "vec2(0)"],
      ["int", "isampler2D", "vec2(0)"],
      ["uint", "usampler2D", "vec2(0)"],
      ["shadow", "sampler2DShadow", "vec3(0)"],
    ].map(([name, type, uv]) => [
      name,
      link(
        gl,
        vertex,
        `#version 300 es\nprecision mediump float;\nuniform mediump ${type} t;\nout vec4 o;\nvoid main() { o = vec4(texture(t, ${uv})); }`,
      ),
    ]),
  );
  const draw = (name: string) => {
    gl.useProgram(programs[name]);
    gl.drawArrays(gl.POINTS, 0, 1);
    return gl.getError();
  };
  const texture = (internal: number) => {
    const made = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, made);
    gl.texStorage2D(gl.TEXTURE_2D, 1, internal, 1, 1);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    assert(gl.getError() === gl.NO_ERROR, `texture ${internal}`);
  };
  texture(gl.RGBA8);
  assert(draw("float") === gl.NO_ERROR, "RGBA8 float");
  assert(draw("int") === gl.INVALID_OPERATION, "RGBA8 int");
  assert(draw("uint") === gl.INVALID_OPERATION, "RGBA8 uint");
  assert(draw("shadow") === gl.INVALID_OPERATION, "RGBA8 shadow");
  texture(gl.R8UI);
  assert(draw("uint") === gl.NO_ERROR, "R8UI uint");
  assert(draw("int") === gl.INVALID_OPERATION, "R8UI int");
  assert(draw("float") === gl.INVALID_OPERATION, "R8UI float");
  texture(gl.RGBA32I);
  assert(draw("int") === gl.NO_ERROR, "RGBA32I int");
  assert(draw("uint") === gl.INVALID_OPERATION, "RGBA32I uint");
  texture(gl.DEPTH_COMPONENT16);
  assert(draw("float") === gl.NO_ERROR, "depth float");
  assert(
    draw("shadow") === gl.INVALID_OPERATION,
    "depth shadow without compare",
  );
  gl.texParameteri(
    gl.TEXTURE_2D,
    gl.TEXTURE_COMPARE_MODE,
    gl.COMPARE_REF_TO_TEXTURE,
  );
  assert(draw("shadow") === gl.NO_ERROR, "depth shadow");
  assert(draw("float") === gl.INVALID_OPERATION, "depth float with compare");
  // A sampler object's compare mode replaces the texture's.
  const sampler = gl.createSampler();
  gl.samplerParameteri(sampler, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.samplerParameteri(sampler, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.bindSampler(0, sampler);
  assert(draw("float") === gl.NO_ERROR, "sampler object compare none");
  assert(draw("shadow") === gl.INVALID_OPERATION, "sampler object shadow");
  gl.bindSampler(0, null);
  // An incomplete texture is not checked. A 2x2 image with a mipmap
  // filter and one level is incomplete.
  const incomplete = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, incomplete);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA8,
    2,
    2,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    null,
  );
  assert(draw("int") === gl.NO_ERROR, "incomplete");
});

Yuzuko.test("an integer sampler reads the bound integer texture", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const vertex =
    "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }";
  const read = (type: string, uv: string) => {
    gl.useProgram(
      link(
        gl,
        vertex,
        `#version 300 es\nprecision mediump float;\nuniform highp ${type} t;\nout vec4 o;\nvoid main() { o = vec4(texture(t, ${uv})) / 255.0; }`,
      ),
    );
    gl.drawArrays(gl.POINTS, 0, 1);
    const pixel = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    assert(gl.getError() === gl.NO_ERROR, `${type} error`);
    return Array.from(pixel).join(",");
  };
  const nearest = (target: number) => {
    gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  };
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA8UI,
    2,
    1,
    0,
    gl.RGBA_INTEGER,
    gl.UNSIGNED_BYTE,
    new Uint8Array([10, 20, 30, 40, 50, 60, 70, 80]),
  );
  nearest(gl.TEXTURE_2D);
  // The coordinate is normalized, as for a float sampler.
  assert(read("usampler2D", "vec2(0.75, 0.5)") === "50,60,70,80", "RGBA8UI");
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.R32I,
    1,
    1,
    0,
    gl.RED_INTEGER,
    gl.INT,
    new Int32Array([99]),
  );
  // Missing channels are 0 and the missing alpha is 1.
  assert(read("isampler2D", "vec2(0.5)") === "99,0,0,1", "R32I");
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, gl.createTexture());
  gl.texImage3D(
    gl.TEXTURE_2D_ARRAY,
    0,
    gl.RG16UI,
    1,
    1,
    2,
    0,
    gl.RG_INTEGER,
    gl.UNSIGNED_SHORT,
    new Uint16Array([1, 2, 3, 4]),
  );
  nearest(gl.TEXTURE_2D_ARRAY);
  assert(
    read("usampler2DArray", "vec3(0.5, 0.5, 1.0)") === "3,4,0,1",
    "RG16UI layer",
  );
});

Yuzuko.test("an integer color buffer renders, clears, and reads back", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl2");
  assert(gl, "context");
  const vertex =
    "#version 300 es\nin vec4 pos;\nvoid main() { gl_Position = pos; }";
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 3, -1, -1, 3]),
    gl.STATIC_DRAW,
  );
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  const attach = (internal: number) => {
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texStorage2D(gl.TEXTURE_2D, 1, internal, 2, 2);
    gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
    gl.framebufferTexture2D(
      gl.FRAMEBUFFER,
      gl.COLOR_ATTACHMENT0,
      gl.TEXTURE_2D,
      texture,
      0,
    );
    assert(
      gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
      `complete ${internal}`,
    );
  };
  const draw = (type: string, value: string) => {
    const program = link(
      gl,
      vertex,
      `#version 300 es\nout highp ${type} o;\nvoid main() { o = ${value}; }`,
    );
    gl.bindAttribLocation(program, 0, "pos");
    gl.linkProgram(program);
    gl.useProgram(program);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  attach(gl.RGBA32I);
  assert(
    gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_FORMAT) === gl.RGBA_INTEGER
      && gl.getParameter(gl.IMPLEMENTATION_COLOR_READ_TYPE) === gl.INT,
    "read format",
  );
  draw("ivec4", "ivec4(-7, 8, 9, -10)");
  const signed = new Int32Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.INT, signed);
  assert(signed.join(",") === "-7,8,9,-10", `draw ${signed.join(",")}`);
  gl.clearBufferiv(gl.COLOR, 0, new Int32Array([-1, 2, -3, 4]));
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.INT, signed);
  assert(signed.join(",") === "-1,2,-3,4", `clearBufferiv ${signed.join(",")}`);
  gl.clearBufferuiv(gl.COLOR, 0, new Uint32Array([1, 2, 3, 4]));
  assert(gl.getError() === gl.INVALID_OPERATION, "clearBufferuiv signed");
  gl.clear(gl.COLOR_BUFFER_BIT);
  assert(gl.getError() === gl.INVALID_OPERATION, "clear integer");
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
  assert(gl.getError() === gl.INVALID_OPERATION, "unsigned byte read");
  // A missing channel reads as 0 and a missing alpha as 1.
  attach(gl.R16UI);
  draw("uvec4", "uvec4(300, 5, 6, 7)");
  const unsigned = new Uint32Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.UNSIGNED_INT, unsigned);
  assert(unsigned.join(",") === "300,0,0,1", `R16UI ${unsigned.join(",")}`);
  const renderbuffer = gl.createRenderbuffer();
  gl.bindRenderbuffer(gl.RENDERBUFFER, renderbuffer);
  gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 4, gl.RG8UI, 2, 2);
  assert(gl.getError() === gl.INVALID_OPERATION, "multisampled integer");
  gl.renderbufferStorage(gl.RENDERBUFFER, gl.RG8UI, 2, 2);
  gl.framebufferRenderbuffer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.RENDERBUFFER,
    renderbuffer,
  );
  gl.clearBufferuiv(gl.COLOR, 0, new Uint32Array([250, 3, 9, 9]));
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.UNSIGNED_INT, unsigned);
  assert(unsigned.join(",") === "250,3,0,1", `RG8UI ${unsigned.join(",")}`);
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("WebGL 2 defines depth cube, 2D-array, and DEPTH32F_STENCIL8 images", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.bindTexture(gl.TEXTURE_CUBE_MAP, gl.createTexture());
  for (let face = 0; face < 6; face++) {
    gl.texImage2D(
      gl.TEXTURE_CUBE_MAP_POSITIVE_X + face,
      0,
      gl.DEPTH_COMPONENT16,
      1,
      1,
      0,
      gl.DEPTH_COMPONENT,
      gl.UNSIGNED_SHORT,
      new Uint16Array([0xffff]),
    );
  }
  assert(gl.getError() === gl.NO_ERROR, "depth cube");
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  link(
    gl,
    "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
    "#version 300 es\nprecision mediump float;\nuniform mediump samplerCube t;\nout vec4 o;\nvoid main() { o = texture(t, vec3(1, 0, 0)); }",
  );
  gl.drawArrays(gl.POINTS, 0, 1);
  // A depth image samples as (d, d, d, 1).
  equal(read(gl, 1, 1), [255, 255, 255, 255], "depth cube sample");
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, gl.createTexture());
  gl.texImage3D(
    gl.TEXTURE_2D_ARRAY,
    0,
    gl.DEPTH_COMPONENT32F,
    1,
    1,
    2,
    0,
    gl.DEPTH_COMPONENT,
    gl.FLOAT,
    null,
  );
  assert(gl.getError() === gl.NO_ERROR, "depth 2D array");
  gl.bindTexture(gl.TEXTURE_3D, gl.createTexture());
  gl.texImage3D(
    gl.TEXTURE_3D,
    0,
    gl.DEPTH_COMPONENT32F,
    1,
    1,
    1,
    0,
    gl.DEPTH_COMPONENT,
    gl.FLOAT,
    null,
  );
  assert(gl.getError() === gl.INVALID_OPERATION, "depth 3D");
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  const define = (pixels: Float32Array | null) =>
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.DEPTH32F_STENCIL8,
      1,
      1,
      0,
      gl.DEPTH_STENCIL,
      gl.FLOAT_32_UNSIGNED_INT_24_8_REV,
      pixels,
    );
  define(null);
  assert(gl.getError() === gl.NO_ERROR, "DEPTH32F_STENCIL8");
  // No view type matches FLOAT_32_UNSIGNED_INT_24_8_REV.
  define(new Float32Array(2));
  assert(gl.getError() === gl.INVALID_OPERATION, "DEPTH32F_STENCIL8 pixels");
});

Yuzuko.test("texture pixels must use the view type that type names", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  const upload = (type: number, pixels: ArrayBufferView) => {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, type, pixels);
    return gl.getError();
  };
  assert(
    upload(gl.UNSIGNED_BYTE, new Uint8ClampedArray(4)) === gl.NO_ERROR,
    "Uint8ClampedArray",
  );
  assert(
    upload(gl.UNSIGNED_BYTE, new Float32Array(4)) === gl.INVALID_OPERATION,
    "Float32Array",
  );
  assert(
    upload(gl.UNSIGNED_BYTE, new DataView(new ArrayBuffer(4)))
      === gl.INVALID_OPERATION,
    "DataView",
  );
  assert(
    upload(gl.UNSIGNED_SHORT_4_4_4_4, new Uint8Array(2))
      === gl.INVALID_OPERATION,
    "Uint8Array",
  );
  // An unknown type is still INVALID_ENUM.
  assert(
    upload(0x1234, new Float32Array(4)) === gl.INVALID_ENUM,
    "unknown type",
  );
  gl.texSubImage2D(
    gl.TEXTURE_2D,
    0,
    0,
    0,
    1,
    1,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint16Array(2),
  );
  assert(gl.getError() === gl.INVALID_OPERATION, "texSubImage2D");
  // texStorage2D replaces mutable images.
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT16, 1, 1);
  assert(gl.getError() === gl.NO_ERROR, "texStorage2D over texImage2D");
  // DEPTH_COMPONENT16 also takes UNSIGNED_INT.
  gl.texSubImage2D(
    gl.TEXTURE_2D,
    0,
    0,
    0,
    1,
    1,
    gl.DEPTH_COMPONENT,
    gl.UNSIGNED_INT,
    new Uint32Array(1),
  );
  assert(gl.getError() === gl.NO_ERROR, "UNSIGNED_INT into DEPTH_COMPONENT16");
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 1, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "texStorage2D twice");
});

Yuzuko.test("texture base and max levels choose the sampled levels", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const vertex =
    "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }";
  const sample = (type: string, scale: string) => {
    gl.useProgram(
      link(
        gl,
        vertex,
        `#version 300 es\nprecision mediump float;\nuniform highp ${type} t;\nout vec4 o;\nvoid main() { o = vec4(texture(t, vec2(0.5))) * ${scale}; }`,
      ),
    );
    gl.drawArrays(gl.POINTS, 0, 1);
    const pixel = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    assert(gl.getError() === gl.NO_ERROR, `${type} error`);
    return Array.from(pixel).join(",");
  };
  const fill = (level: number, size: number, rgba: number[]) => {
    gl.texImage2D(
      gl.TEXTURE_2D,
      level,
      gl.RGBA8,
      size,
      size,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      new Uint8Array(size * size * 4).map((_, index) => rgba[index % 4] ?? 0),
    );
  };
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  // Level 0 stays undefined.
  fill(1, 2, [255, 0, 0, 255]);
  fill(2, 1, [0, 255, 0, 255]);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  assert(sample("sampler2D", "1.0") === "0,0,0,255", "missing level 0");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 1);
  assert(sample("sampler2D", "1.0") === "255,0,0,255", "base level 1");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 2);
  assert(sample("sampler2D", "1.0") === "0,255,0,255", "base level 2");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 1);
  gl.texParameteri(
    gl.TEXTURE_2D,
    gl.TEXTURE_MIN_FILTER,
    gl.NEAREST_MIPMAP_NEAREST,
  );
  // Levels 1 and 2 are a complete chain.
  assert(sample("sampler2D", "1.0") === "255,0,0,255", "mipmapped");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, 0);
  assert(sample("sampler2D", "1.0") === "0,0,0,255", "base above max");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, -1);
  assert(gl.getError() === gl.INVALID_VALUE, "negative level");
  gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MIN_LOD, 1.5);
  assert(gl.getError() === gl.NO_ERROR, "texParameterf MIN_LOD");
  assert(
    gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL) === 1,
    "BASE",
  );
  assert(gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL) === 0, "MAX");
  assert(gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_MIN_LOD) === 1.5, "MIN");
  assert(
    gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_MAX_LOD) === 1000,
    "MAX_LOD",
  );
  assert(
    gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_IMMUTABLE_FORMAT) === false,
    "mutable",
  );
  // A mutable level attaches only from the base level through q.
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, 1000);
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    2,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "level 2",
  );
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 0);
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER)
      === gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
    "level outside the chain",
  );
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  // texImage may change the format of a texture with several levels.
  gl.texImage2D(
    gl.TEXTURE_2D,
    1,
    gl.RGBA8UI,
    1,
    1,
    0,
    gl.RGBA_INTEGER,
    gl.UNSIGNED_BYTE,
    new Uint8Array([7, 8, 9, 255]),
  );
  assert(gl.getError() === gl.NO_ERROR, "format change");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 1);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  assert(sample("usampler2D", "1.0 / 255.0") === "7,8,9,255", "integer base");
  // generateMipmap starts at the base level, and an empty one fails.
  const empty = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, empty);
  gl.texImage2D(
    gl.TEXTURE_2D,
    0,
    gl.RGBA8,
    0,
    0,
    0,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    null,
  );
  gl.generateMipmap(gl.TEXTURE_2D);
  assert(gl.getError() === gl.INVALID_OPERATION, "empty base");
  gl.texStorage2D(gl.TEXTURE_2D, 3, gl.RGBA8, 4, 4);
  assert(
    gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_IMMUTABLE_FORMAT) === true,
    "immutable",
  );
  assert(
    gl.getTexParameter(gl.TEXTURE_2D, gl.TEXTURE_IMMUTABLE_LEVELS) === 3,
    "immutable levels",
  );
  // An immutable texture clamps a large base level to its last level.
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 99);
  gl.generateMipmap(gl.TEXTURE_2D);
  assert(gl.getError() === gl.NO_ERROR, "clamped base");
  const legacy = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(legacy, "webgl");
  legacy.bindTexture(legacy.TEXTURE_2D, legacy.createTexture());
  legacy.texParameteri(legacy.TEXTURE_2D, 0x813c, 1);
  assert(legacy.getError() === legacy.INVALID_ENUM, "WebGL 1 BASE_LEVEL");
});

Yuzuko.test("an integer cube reads the face and level a direction picks", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.bindTexture(gl.TEXTURE_CUBE_MAP, gl.createTexture());
  gl.texStorage2D(gl.TEXTURE_CUBE_MAP, 2, gl.RGBA8UI, 2, 2);
  for (let face = 0; face < 6; face += 1) {
    for (let level = 0; level < 2; level += 1) {
      const size = 2 >> level;
      const value = level * 10 + face + 1;
      gl.texSubImage2D(
        gl.TEXTURE_CUBE_MAP_POSITIVE_X + face,
        level,
        0,
        0,
        size,
        size,
        gl.RGBA_INTEGER,
        gl.UNSIGNED_BYTE,
        new Uint8Array(size * size * 4).fill(value),
      );
    }
  }
  gl.texParameteri(
    gl.TEXTURE_CUBE_MAP,
    gl.TEXTURE_MIN_FILTER,
    gl.NEAREST_MIPMAP_NEAREST,
  );
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(gl.getError() === gl.NO_ERROR, "setup");
  const vertex =
    "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }";
  const sample = (direction: string, lod: string) => {
    gl.useProgram(
      link(
        gl,
        vertex,
        `#version 300 es\nprecision mediump float;\nuniform highp usamplerCube t;\nout vec4 o;\nvoid main() { o = vec4(textureLod(t, ${direction}, ${lod})) / 255.0 + vec4(textureSize(t, 0).x == 2 ? 0.0 : 1.0); }`,
      ),
    );
    gl.drawArrays(gl.POINTS, 0, 1);
    const pixel = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    assert(gl.getError() === gl.NO_ERROR, `${direction} error`);
    return pixel[0];
  };
  const faces = [
    "vec3(1, 0.1, 0.2)",
    "vec3(-1, 0.1, 0.2)",
    "vec3(0.1, 1, 0.2)",
    "vec3(0.1, -1, 0.2)",
    "vec3(0.1, 0.2, 1)",
    "vec3(0.1, 0.2, -1)",
  ];
  faces.forEach((direction, face) => {
    assert(sample(direction, "0.0") === face + 1, `face ${face}`);
    assert(sample(direction, "1.0") === face + 11, `face ${face} level 1`);
  });
  // A min filter without mipmaps reads only the base level.
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  assert(sample(faces[0] ?? "", "1.0") === 1, "NEAREST");
});

Yuzuko.test("a depth 2D-array layer is a depth attachment", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const color = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, color);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 1, 1);
  const depth = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, depth);
  gl.texImage3D(
    gl.TEXTURE_2D_ARRAY,
    0,
    gl.DEPTH_COMPONENT32F,
    1,
    1,
    2,
    0,
    gl.DEPTH_COMPONENT,
    gl.FLOAT,
    null,
  );
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    color,
    0,
  );
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.DEPTH_ATTACHMENT,
    depth,
    0,
    1,
  );
  assert(gl.getError() === gl.NO_ERROR, "attach");
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "complete",
  );
  gl.clearDepth(0.5);
  gl.clear(gl.DEPTH_BUFFER_BIT);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  // Only layer 1 holds the cleared depth.
  const sample = (layer: number) => {
    gl.useProgram(
      link(
        gl,
        "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
        `#version 300 es\nprecision mediump float;\nuniform mediump sampler2DArray t;\nout vec4 o;\nvoid main() { o = texture(t, vec3(0.5, 0.5, ${layer}.0)); }`,
      ),
    );
    gl.drawArrays(gl.POINTS, 0, 1);
    return read(gl, 1, 1)[0] ?? -1;
  };
  assert(Math.abs(sample(1) - 128) <= 1, "layer 1");
  assert(sample(0) === 0, "layer 0");
  // Depth and stencil attachments of different images are unsupported.
  const stencil = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, stencil);
  gl.texImage3D(
    gl.TEXTURE_2D_ARRAY,
    0,
    gl.DEPTH24_STENCIL8,
    1,
    1,
    2,
    0,
    gl.DEPTH_STENCIL,
    gl.UNSIGNED_INT_24_8,
    null,
  );
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.DEPTH_ATTACHMENT,
    stencil,
    0,
    0,
  );
  gl.framebufferTextureLayer(
    gl.FRAMEBUFFER,
    gl.STENCIL_ATTACHMENT,
    stencil,
    0,
    1,
  );
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_UNSUPPORTED,
    "different layers",
  );
  assert(
    gl.getFramebufferAttachmentParameter(
      gl.FRAMEBUFFER,
      gl.DEPTH_STENCIL_ATTACHMENT,
      gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,
    ) === stencil,
    "same object",
  );
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("an integer sampler wraps and clamps its level of detail", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texStorage2D(gl.TEXTURE_2D, 2, gl.R8UI, 4, 1);
  // Level 0 holds 1, 2, 3, 4 across; level 1 holds 50, 60.
  gl.texSubImage2D(
    gl.TEXTURE_2D,
    0,
    0,
    0,
    4,
    1,
    gl.RED_INTEGER,
    gl.UNSIGNED_BYTE,
    new Uint8Array([1, 2, 3, 4]),
  );
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.texSubImage2D(
    gl.TEXTURE_2D,
    1,
    0,
    0,
    2,
    1,
    gl.RED_INTEGER,
    gl.UNSIGNED_BYTE,
    new Uint8Array([50, 60]),
  );
  gl.texParameteri(
    gl.TEXTURE_2D,
    gl.TEXTURE_MIN_FILTER,
    gl.NEAREST_MIPMAP_NEAREST,
  );
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(gl.getError() === gl.NO_ERROR, "setup");
  const vertex =
    "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }";
  const sample = (u: string, lod: string) => {
    gl.useProgram(
      link(
        gl,
        vertex,
        `#version 300 es\nprecision mediump float;\nuniform highp usampler2D t;\nout vec4 o;\nvoid main() { o = vec4(textureLod(t, vec2(${u}, 0.5), ${lod})) / 255.0; }`,
      ),
    );
    gl.drawArrays(gl.POINTS, 0, 1);
    return read(gl, 1, 1)[0];
  };
  // REPEAT is the default: 1.375 reads texel 1.
  assert(sample("1.375", "0.0") === 2, "repeat");
  assert(sample("-0.125", "0.0") === 4, "repeat negative");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.MIRRORED_REPEAT);
  assert(sample("1.125", "0.0") === 4, "mirrored");
  assert(sample("-0.125", "0.0") === 1, "mirrored negative");
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  assert(sample("1.375", "0.0") === 4, "clamp");
  // TEXTURE_MIN_LOD raises the level, and TEXTURE_MAX_LOD lowers it.
  gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MIN_LOD, 1.0);
  assert(sample("0.25", "0.0") === 50, "min lod");
  gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MIN_LOD, -1000);
  gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MAX_LOD, 0.0);
  assert(sample("0.25", "1.0") === 2, "max lod");
  // A bound sampler object replaces the texture's state.
  const sampler = gl.createSampler();
  gl.samplerParameteri(
    sampler,
    gl.TEXTURE_MIN_FILTER,
    gl.NEAREST_MIPMAP_NEAREST,
  );
  gl.samplerParameteri(sampler, gl.TEXTURE_WRAP_S, gl.REPEAT);
  gl.bindSampler(0, sampler);
  // Its default LINEAR magnification leaves an integer texture incomplete.
  assert(sample("1.375", "1.0") === 0, "linear sampler object");
  gl.samplerParameteri(sampler, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  assert(sample("1.375", "1.0") === 50, "sampler object");
  assert(gl.getError() === gl.NO_ERROR, "error");
});

Yuzuko.test("WebGL 2 reports attachment formats and draw framebuffer bits", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const query = (attachment: number, pname: number) =>
    gl.getFramebufferAttachmentParameter(gl.FRAMEBUFFER, attachment, pname);
  // The default framebuffer names BACK, DEPTH, and STENCIL only.
  query(gl.COLOR_ATTACHMENT0, gl.FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE);
  assert(gl.getError() === gl.INVALID_ENUM, "default color attachment");
  assert(query(gl.BACK, gl.FRAMEBUFFER_ATTACHMENT_RED_SIZE) === 8, "back red");
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  query(gl.COLOR_ATTACHMENT0, gl.FRAMEBUFFER_ATTACHMENT_RED_SIZE);
  assert(gl.getError() === gl.INVALID_OPERATION, "no image");
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.SRGB8_ALPHA8, 1, 1);
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    0,
  );
  const depth = gl.createRenderbuffer();
  gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
  gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT16, 1, 1);
  gl.framebufferRenderbuffer(
    gl.FRAMEBUFFER,
    gl.DEPTH_ATTACHMENT,
    gl.RENDERBUFFER,
    depth,
  );
  assert(
    query(gl.COLOR_ATTACHMENT0, gl.FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING)
      === gl.SRGB,
    "encoding",
  );
  assert(
    query(gl.COLOR_ATTACHMENT0, gl.FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE)
      === gl.UNSIGNED_NORMALIZED,
    "component type",
  );
  assert(
    query(gl.DEPTH_ATTACHMENT, gl.FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE) === 16,
    "depth size",
  );
  assert(gl.getParameter(gl.ALPHA_BITS) === 8, "alpha bits");
  assert(gl.getParameter(gl.DEPTH_BITS) === 16, "depth bits");
  assert(gl.getParameter(gl.STENCIL_BITS) === 0, "stencil bits");
  // A level past log2(MAX_TEXTURE_SIZE) is out of range.
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    13,
  );
  assert(gl.getError() === gl.INVALID_VALUE, "level range");
});

Yuzuko.test("WebGL 1 depth, stencil, and depth-stencil are three points", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const renderbuffer = (format: number) => {
    const made = gl.createRenderbuffer();
    gl.bindRenderbuffer(gl.RENDERBUFFER, made);
    gl.renderbufferStorage(gl.RENDERBUFFER, format, 1, 1);
    return made;
  };
  const color = renderbuffer(gl.RGBA4);
  const depth = renderbuffer(gl.DEPTH_COMPONENT16);
  const packed = renderbuffer(gl.DEPTH_STENCIL);
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  gl.framebufferRenderbuffer(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.RENDERBUFFER,
    color,
  );
  const attach = (point: number, buffer: WebGLRenderbuffer | null) =>
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, point, gl.RENDERBUFFER, buffer);
  const status = () => gl.checkFramebufferStatus(gl.FRAMEBUFFER);
  attach(gl.DEPTH_ATTACHMENT, packed);
  assert(status() === gl.FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "packed at depth");
  attach(gl.DEPTH_ATTACHMENT, depth);
  // A new depth buffer holds 1.0, so a draw at depth 0.5 passes LESS.
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.enable(gl.DEPTH_TEST);
  link(
    gl,
    "attribute vec4 p; void main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
    "precision mediump float; void main() { gl_FragColor = vec4(0, 1, 0, 1); }",
  );
  gl.drawArrays(gl.POINTS, 0, 1);
  equal(read(gl, 1, 1), [0, 255, 0, 255], "new depth buffer");
  attach(gl.DEPTH_STENCIL_ATTACHMENT, packed);
  assert(status() === gl.FRAMEBUFFER_UNSUPPORTED, "two points");
  attach(gl.DEPTH_STENCIL_ATTACHMENT, null);
  assert(status() === gl.FRAMEBUFFER_COMPLETE, "depth restored");
  // An empty read still checks the framebuffer.
  attach(gl.STENCIL_ATTACHMENT, depth);
  gl.readPixels(0, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
  assert(gl.getError() === gl.INVALID_FRAMEBUFFER_OPERATION, "empty read");
});

Yuzuko.test("RASTERIZER_DISCARD draws without the fragment outputs", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const framebuffer = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
  for (const index of [0, 1]) {
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 1, 1);
    gl.framebufferTexture2D(
      gl.FRAMEBUFFER,
      gl.COLOR_ATTACHMENT0 + index,
      gl.TEXTURE_2D,
      texture,
      0,
    );
  }
  gl.drawBuffers([gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1]);
  gl.useProgram(
    link(
      gl,
      "void main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
      "precision mediump float; void main() { gl_FragColor = vec4(1); }",
    ),
  );
  // gl_FragColor writes draw buffer 0 only.
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "missing output");
  gl.enable(gl.RASTERIZER_DISCARD);
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.NO_ERROR, "discard");
});

Yuzuko.test("WebGL 2 draws to color attachments of different formats", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  const formats = [gl.RGBA8, gl.RGBA32I];
  formats.forEach((format, index) => {
    const renderbuffer = gl.createRenderbuffer();
    gl.bindRenderbuffer(gl.RENDERBUFFER, renderbuffer);
    gl.renderbufferStorage(gl.RENDERBUFFER, format, 1, 1);
    gl.framebufferRenderbuffer(
      gl.FRAMEBUFFER,
      gl.COLOR_ATTACHMENT0 + index,
      gl.RENDERBUFFER,
      renderbuffer,
    );
  });
  gl.drawBuffers([gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1]);
  assert(
    gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE,
    "complete",
  );
  // `clear` with an integer draw buffer is an error; clearBuffer is not.
  gl.clear(gl.COLOR_BUFFER_BIT);
  assert(gl.getError() === gl.INVALID_OPERATION, "clear");
  gl.useProgram(
    link(
      gl,
      "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
      "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 c;\nlayout(location = 1) out ivec4 i;\nvoid main() { c = vec4(0, 1, 0, 1); i = ivec4(-7, 8, 9, 10); }",
    ),
  );
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.NO_ERROR, "draw");
  equal(read(gl, 1, 1), [0, 255, 0, 255], "normalized buffer");
  gl.readBuffer(gl.COLOR_ATTACHMENT1);
  const integer = new Int32Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.INT, integer);
  equal([...integer], [-7, 8, 9, 10], "integer buffer");
});

Yuzuko.test("a draw needs a large enough buffer for each uniform block", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  gl.useProgram(
    link(
      gl,
      "#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
      "#version 300 es\nprecision mediump float;\nuniform Block { vec4 a; vec4 b; };\nout vec4 o;\nvoid main() { o = a + b; }",
    ),
  );
  const draw = () => {
    gl.drawArrays(gl.POINTS, 0, 1);
    return gl.getError();
  };
  assert(draw() === gl.INVALID_OPERATION, "no buffer");
  const buffer = gl.createBuffer();
  gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, buffer);
  assert(draw() === gl.INVALID_OPERATION, "no data store");
  gl.bufferData(gl.UNIFORM_BUFFER, 16, gl.DYNAMIC_DRAW);
  assert(draw() === gl.INVALID_OPERATION, "too small");
  gl.bufferData(gl.UNIFORM_BUFFER, 32, gl.DYNAMIC_DRAW);
  assert(draw() === gl.NO_ERROR, "large enough");
  gl.bindBufferRange(gl.UNIFORM_BUFFER, 0, buffer, 0, 31);
  assert(draw() === gl.INVALID_OPERATION, "range too small");
});

Yuzuko.test("generic integer attributes keep their type and bits", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  const program = link(
    gl,
    "#version 300 es\nin ivec4 p;\nflat out ivec4 v;\nvoid main() { v = p; gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }",
    "#version 300 es\nprecision highp float;\nflat in ivec4 v;\nout ivec4 o;\nvoid main() { o = v; }",
  );
  gl.useProgram(program);
  const location = gl.getAttribLocation(program, "p");
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA32I, 1, 1);
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    0,
  );
  // A float generic value does not match an ivec4 input.
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "float value");
  // 2^24 + 1 does not survive a float.
  gl.vertexAttribI4i(location, 16777217, -3, 0, 7);
  const current = gl.getVertexAttrib(location, gl.CURRENT_VERTEX_ATTRIB);
  assert(current instanceof Int32Array, "Int32Array");
  equal([...current], [16777217, -3, 0, 7], "current");
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.NO_ERROR, "draw");
  const pixel = new Int32Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.INT, pixel);
  equal([...pixel], [16777217, -3, 0, 7], "drawn");
  gl.vertexAttribI4uiv(location, new Uint32Array([1, 2, 3, 4]));
  assert(
    gl.getVertexAttrib(location, gl.CURRENT_VERTEX_ATTRIB)
      instanceof Uint32Array,
    "Uint32Array",
  );
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.INVALID_OPERATION, "unsigned value");
});

Yuzuko.test("WebGL 2 reports the ES 3.0 uniform block limits", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  assert(gl.getParameter(gl.MAX_UNIFORM_BUFFER_BINDINGS) === 24, "bindings");
  assert(gl.getParameter(gl.MAX_VERTEX_UNIFORM_BLOCKS) >= 12, "vertex");
  assert(gl.getParameter(gl.MAX_FRAGMENT_UNIFORM_BLOCKS) >= 12, "fragment");
  assert(gl.getParameter(gl.MAX_COMBINED_UNIFORM_BLOCKS) >= 24, "combined");
  assert(gl.getParameter(gl.MAX_ELEMENTS_INDICES) > 0, "indices");
  assert(gl.getParameter(gl.MAX_SERVER_WAIT_TIMEOUT) === 0, "server wait");
  assert(gl.getError() === gl.NO_ERROR, "queries");
  const blocks = Array.from(
    { length: 12 },
    (_, index) => `uniform B${index} { vec4 v${index}; };`,
  ).join("\n");
  const sum = Array.from({ length: 12 }, (_, index) => `v${index}`).join(" + ");
  const program = link(
    gl,
    `#version 300 es\nvoid main() { gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }`,
    `#version 300 es\nprecision highp float;\n${blocks}\nout vec4 o;\nvoid main() { o = ${sum}; }`,
  );
  assert(
    gl.getProgramParameter(program, gl.ACTIVE_UNIFORM_BLOCKS) === 12,
    "12",
  );
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
  gl.bufferData(
    gl.UNIFORM_BUFFER,
    new Float32Array(Array.from({ length: 12 * 64 }, () => 1 / 64)),
    gl.STATIC_DRAW,
  );
  const alignment = gl.getParameter(gl.UNIFORM_BUFFER_OFFSET_ALIGNMENT);
  for (let index = 0; index < 12; index++) {
    gl.uniformBlockBinding(program, index, index + 12);
    gl.bindBufferRange(gl.UNIFORM_BUFFER, index + 12, buffer, 0, 16);
  }
  assert(alignment > 0, "alignment");
  gl.useProgram(program);
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.NO_ERROR, "draw");
  const pixel = new Uint8Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
  const red = pixel[0] ?? 0;
  assert(red >= 46 && red <= 50, `sum ${red}`);
  gl.uniformBlockBinding(program, 0, 24);
  assert(gl.getError() === gl.INVALID_VALUE, "binding 24");
  gl.bindBufferBase(gl.UNIFORM_BUFFER, 24, buffer);
  assert(gl.getError() === gl.INVALID_VALUE, "base 24");
});

Yuzuko.test("varyings past the device's locations are packed", () => {
  for (const [version, count] of [["webgl", 32], ["webgl2", 60]] as const) {
    const canvas = new OffscreenCanvas(1, 1);
    const gl = version === "webgl"
      ? canvas.getContext("webgl")
      : canvas.getContext("webgl2");
    assert(gl, version);
    const declarations = Array.from(
      { length: count },
      (_, index) => `varying float v${index};`,
    ).join("\n");
    const writes = Array.from(
      { length: count },
      (_, index) => `v${index} = ${index}.0;`,
    ).join(" ");
    const sum = Array.from({ length: count }, (_, index) => `v${index}`)
      .join(" + ");
    const program = link(
      gl,
      `${declarations}\nvoid main() { ${writes} gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }`,
      `precision highp float;\n${declarations}\nvoid main() { gl_FragColor = vec4((${sum}) / 2000.0); }`,
    );
    gl.useProgram(program);
    gl.drawArrays(gl.POINTS, 0, 1);
    assert(gl.getError() === gl.NO_ERROR, `${version} draw`);
    const pixel = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    const expected = Math.round((count * (count - 1)) / 2 / 2000 * 255);
    const red = pixel[0] ?? 0;
    assert(Math.abs(red - expected) <= 1, `${version} ${red} ${expected}`);
  }
  const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
  assert(gl, "context");
  assert(gl.getParameter(gl.MAX_VARYING_VECTORS) === 15, "vectors");
  assert(gl.getParameter(gl.MAX_VARYING_COMPONENTS) === 60, "components");
  const integers = Array.from(
    { length: 20 },
    (_, index) => `flat out int i${index};`,
  ).join("\n");
  const floats = Array.from(
    { length: 20 },
    (_, index) => `out float f${index};`,
  ).join("\n");
  const program = link(
    gl,
    `#version 300 es\n${integers}\n${floats}\nout mat2 m;\nvoid main() { ${
      Array.from({ length: 20 }, (_, i) => `i${i} = ${i}; f${i} = 0.5;`)
        .join(" ")
    } m = mat2(1.0, 2.0, 3.0, 4.0); gl_Position = vec4(0, 0, 0, 1); gl_PointSize = 1.0; }`,
    `#version 300 es\nprecision highp float;\n${
      integers.replaceAll("out", "in")
    }\n${
      floats.replaceAll("out", "in")
    }\nin mat2 m;\nout ivec4 o;\nvoid main() { o = ivec4(i19 + i7, int(f3 * 4.0), int(m[1][0]), int(m[0][1])); }`,
  );
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA32I, 1, 1);
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  gl.framebufferTexture2D(
    gl.FRAMEBUFFER,
    gl.COLOR_ATTACHMENT0,
    gl.TEXTURE_2D,
    texture,
    0,
  );
  gl.useProgram(program);
  gl.drawArrays(gl.POINTS, 0, 1);
  assert(gl.getError() === gl.NO_ERROR, "mixed draw");
  const pixel = new Int32Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA_INTEGER, gl.INT, pixel);
  equal([...pixel], [26, 2, 3, 2], "mixed");
});

Yuzuko.test({
  name: "an ES 3.00 shader reads the gl_Max* built-in constants",
  fn: () => {
    const gl = new OffscreenCanvas(1, 1).getContext("webgl2");
    assert(gl, "context");
    const limit = (name: number): number => gl.getParameter(name) as number;
    const constants: [string, number][] = [
      ["gl_MaxVertexAttribs", limit(gl.MAX_VERTEX_ATTRIBS)],
      ["gl_MaxVertexUniformVectors", limit(gl.MAX_VERTEX_UNIFORM_VECTORS)],
      ["gl_MaxVertexOutputVectors", limit(gl.MAX_VERTEX_OUTPUT_COMPONENTS) / 4],
      [
        "gl_MaxFragmentInputVectors",
        limit(gl.MAX_FRAGMENT_INPUT_COMPONENTS) / 4,
      ],
      [
        "gl_MaxVertexTextureImageUnits",
        limit(gl.MAX_VERTEX_TEXTURE_IMAGE_UNITS),
      ],
      [
        "gl_MaxCombinedTextureImageUnits",
        limit(gl.MAX_COMBINED_TEXTURE_IMAGE_UNITS),
      ],
      ["gl_MaxTextureImageUnits", limit(gl.MAX_TEXTURE_IMAGE_UNITS)],
      ["gl_MaxFragmentUniformVectors", limit(gl.MAX_FRAGMENT_UNIFORM_VECTORS)],
      ["gl_MaxDrawBuffers", limit(gl.MAX_DRAW_BUFFERS)],
    ];
    const failures: string[] = [];
    for (const [name, expected] of constants) {
      const shader = gl.createShader(gl.FRAGMENT_SHADER);
      assert(shader, "shader");
      gl.shaderSource(
        shader,
        `#version 300 es
precision mediump float;
out vec4 color;
void main() {
  color = ${name} == ${expected} ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
}
`,
      );
      gl.compileShader(shader);
      if (gl.getShaderParameter(shader, gl.COMPILE_STATUS) !== true) {
        failures.push(`${name}: ${gl.getShaderInfoLog(shader)?.trim()}`);
      }
    }
    assert(failures.length === 0, `\n${failures.join("\n")}`);
  },
});

Yuzuko.test("readPixels follows the pack store parameters", () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl2");
  assert(gl, "webgl2");
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.pixelStorei(gl.PACK_ROW_LENGTH, 3);
  gl.pixelStorei(gl.PACK_SKIP_PIXELS, 1);
  gl.pixelStorei(gl.PACK_SKIP_ROWS, 1);
  equal(
    [
      gl.getParameter(gl.PACK_ROW_LENGTH),
      gl.getParameter(gl.PACK_SKIP_PIXELS),
      gl.getParameter(gl.PACK_SKIP_ROWS),
    ],
    [3, 1, 1],
    "parameters",
  );
  // One skipped row of 12 bytes and one pixel, then two rows of 8.
  const green = [0, 255, 0, 255];
  const zero = [0, 0, 0, 0];
  const rows = [
    ...zero,
    ...zero,
    ...zero,
    ...zero,
    ...green,
    ...green,
    ...zero,
    ...green,
    ...green,
  ];
  const view = new Uint8Array(40);
  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, view, 4);
  assert(gl.getError() === gl.NO_ERROR, "view");
  equal([...view], [...zero, ...rows], "view bytes");

  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, view, 8);
  assert(gl.getError() === gl.INVALID_OPERATION, "too small past dstOffset");
  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, view, 41);
  assert(gl.getError() === gl.INVALID_VALUE, "dstOffset past the view");

  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.PIXEL_PACK_BUFFER, buffer);
  gl.bufferData(gl.PIXEL_PACK_BUFFER, 36, gl.STREAM_READ);
  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.NO_ERROR, "buffer");
  const out = new Uint8Array(36);
  gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, out);
  equal([...out], rows, "buffer bytes");

  gl.pixelStorei(gl.PACK_SKIP_PIXELS, 2);
  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.INVALID_OPERATION, "past the row length");
});

Yuzuko.test("readPixels fills a pixel pack buffer after a fence", async () => {
  const gl = new OffscreenCanvas(2, 2).getContext("webgl2");
  assert(gl, "webgl2");
  gl.clearColor(0, 1, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.PIXEL_PACK_BUFFER, buffer);
  assert(
    gl.getParameter(gl.PIXEL_PACK_BUFFER_BINDING) === buffer,
    "binding",
  );
  gl.bufferData(gl.PIXEL_PACK_BUFFER, 20, gl.STREAM_READ);

  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(16));
  assert(gl.getError() === gl.INVALID_OPERATION, "a view with a pack buffer");
  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, 8);
  assert(gl.getError() === gl.INVALID_OPERATION, "past the end");

  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, 4);
  assert(gl.getError() === gl.NO_ERROR, "read");
  // A later clear does not change the pixels already read.
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  assert(sync, "sync");
  await returnToEventLoop(() =>
    gl.getSyncParameter(sync, gl.SYNC_STATUS) === gl.SIGNALED
  );
  assert(gl.clientWaitSync(sync, 0, 0) === gl.ALREADY_SIGNALED, "signaled");
  const out = new Uint8Array(20);
  gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, out);
  const green = [0, 255, 0, 255];
  equal([...out], [0, 0, 0, 0, ...green, ...green, ...green, ...green], "pbo");

  gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
  gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, 0);
  assert(gl.getError() === gl.INVALID_OPERATION, "an offset without a buffer");
  gl.deleteSync(sync);
});

Yuzuko.test("completion status is true on a lost context", () => {
  const gl = new OffscreenCanvas(1, 1).getContext("webgl");
  assert(gl, "context");
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  assert(parallel, "parallel");
  const lose = gl.getExtension("WEBGL_lose_context");
  assert(lose, "lose");
  const shader = gl.createShader(gl.FRAGMENT_SHADER);
  const program = gl.createProgram();
  assert(shader && program, "objects");
  gl.canvas.addEventListener("webglcontextlost", (event) => {
    event.preventDefault();
  });
  lose.loseContext();
  assert(
    gl.getShaderParameter(shader, parallel.COMPLETION_STATUS_KHR) === true,
    "shader",
  );
  assert(
    gl.getProgramParameter(program, parallel.COMPLETION_STATUS_KHR) === true,
    "program",
  );
  assert(gl.getShaderParameter(shader, gl.COMPILE_STATUS) === null, "other");
});
