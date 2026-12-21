import vertexSource from "./triangle.vert.glsl" with { type: "text" };
import fragmentSource from "./triangle.frag.glsl" with { type: "text" };

export interface TriangleProgram {
  program: WebGLProgram;
  buffer: WebGLBuffer;
  location: number;
}

function compileShader(
  gl: WebGLRenderingContext,
  type: number,
  source: string,
): WebGLShader {
  const shader = gl.createShader(type);
  if (shader === null) {
    throw new Error("The WebGL shader could not be created.");
  }
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (gl.getShaderParameter(shader, gl.COMPILE_STATUS) !== true) {
    const log = gl.getShaderInfoLog(shader) ?? "";
    gl.deleteShader(shader);
    throw new Error(log === "" ? "The WebGL shader did not compile." : log);
  }
  return shader;
}

export function prepare(gl: WebGLRenderingContext): TriangleProgram {
  const program = gl.createProgram();
  if (program === null) {
    throw new Error("The WebGL program could not be created.");
  }
  const vertex = compileShader(gl, gl.VERTEX_SHADER, vertexSource);
  const fragment = compileShader(gl, gl.FRAGMENT_SHADER, fragmentSource);
  gl.attachShader(program, vertex);
  gl.attachShader(program, fragment);
  gl.linkProgram(program);
  if (gl.getProgramParameter(program, gl.LINK_STATUS) !== true) {
    const log = gl.getProgramInfoLog(program) ?? "";
    throw new Error(log === "" ? "The WebGL program did not link." : log);
  }
  const buffer = gl.createBuffer();
  if (buffer === null) {
    throw new Error("The WebGL buffer could not be created.");
  }
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([
      0,
      0.5,
      -0.5,
      -0.5,
      0.5,
      -0.5,
    ]),
    gl.STATIC_DRAW,
  );
  const location = gl.getAttribLocation(program, "a_position");
  if (location < 0) {
    throw new Error("The WebGL program has no a_position attribute.");
  }
  return { program, buffer, location };
}

export function paint(
  gl: WebGLRenderingContext,
  triangle: TriangleProgram,
): void {
  gl.viewport(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight);
  gl.clearColor(0, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.useProgram(triangle.program);
  gl.bindBuffer(gl.ARRAY_BUFFER, triangle.buffer);
  gl.enableVertexAttribArray(triangle.location);
  gl.vertexAttribPointer(triangle.location, 2, gl.FLOAT, false, 0, 0);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
}
