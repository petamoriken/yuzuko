// A fragment shader with a 100-term sum inside a constructor. The backend
// writer recurses once per term while the pipeline is created.
const canvas = new OffscreenCanvas(1, 1);
const gl = canvas.getContext("webgl");
if (!gl) {
  throw new Error("no webgl");
}
const chain = Array.from({ length: 100 }, () => "u").join(" + ");
function shader(type: number, source: string): WebGLShader {
  const object = gl!.createShader(type)!;
  gl!.shaderSource(object, source);
  gl!.compileShader(object);
  return object;
}
const program = gl.createProgram()!;
gl.attachShader(
  program,
  shader(
    gl.VERTEX_SHADER,
    "attribute vec4 p;\nvoid main() { gl_Position = p; }\n",
  ),
);
gl.attachShader(
  program,
  shader(
    gl.FRAGMENT_SHADER,
    `precision mediump float;\nuniform float u;\nvoid main() { gl_FragColor = vec4(${chain}); }\n`,
  ),
);
gl.bindAttribLocation(program, 0, "p");
gl.linkProgram(program);
gl.useProgram(program);
gl.uniform1f(gl.getUniformLocation(program, "u"), 0.004);
const buffer = gl.createBuffer();
gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
gl.bufferData(
  gl.ARRAY_BUFFER,
  new Float32Array([-1, -1, 3, -1, -1, 3]),
  gl.STATIC_DRAW,
);
gl.enableVertexAttribArray(0);
gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
gl.drawArrays(gl.TRIANGLES, 0, 3);
const pixel = new Uint8Array(4);
gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
postMessage([...pixel]);
