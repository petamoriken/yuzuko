const window = new Yuzuko.Window({
  title: "WebGL",
  width: 640,
  height: 640,
});

const gl = window.surface.getContext("webgl", { depth: true })!;

const vertexSource = `
precision mediump float;
attribute vec3 a_position;
attribute vec3 a_normal;
attribute vec3 a_color;
uniform mat4 u_mvp;
uniform mat4 u_model;
varying vec3 v_normal;
varying vec3 v_color;
void main() {
  v_normal = (u_model * vec4(a_normal, 0.0)).xyz;
  v_color = a_color;
  gl_Position = u_mvp * vec4(a_position, 1.0);
}
`;

const fragmentSource = `
precision mediump float;
varying vec3 v_normal;
varying vec3 v_color;
void main() {
  vec3 normal = normalize(v_normal);
  vec3 light = normalize(vec3(0.3, 0.85, 0.55));
  float lambert = max(dot(normal, light), 0.0);
  vec3 halfVector = normalize(light + vec3(0.0, 0.0, 1.0));
  float specular = pow(max(dot(normal, halfVector), 0.0), 24.0);
  vec3 color = v_color * (0.34 + 0.66 * lambert) + vec3(specular * 0.18);
  gl_FragColor = vec4(color, 1.0);
}
`;

type Vec3 = [number, number, number];
type Face = {
  normal: Vec3;
  color: Vec3;
  corners: [Vec3, Vec3, Vec3, Vec3];
};

const FACES: Face[] = [
  {
    normal: [0, 0, 1],
    color: [0.878, 0.478, 0.373],
    corners: [
      [-1, -1, 1],
      [1, -1, 1],
      [1, 1, 1],
      [-1, 1, 1],
    ],
  },
  {
    normal: [0, 0, -1],
    color: [0.239, 0.29, 0.361],
    corners: [
      [1, -1, -1],
      [-1, -1, -1],
      [-1, 1, -1],
      [1, 1, -1],
    ],
  },
  {
    normal: [0, 1, 0],
    color: [0.949, 0.8, 0.561],
    corners: [
      [-1, 1, -1],
      [-1, 1, 1],
      [1, 1, 1],
      [1, 1, -1],
    ],
  },
  {
    normal: [0, -1, 0],
    color: [0.494, 0.714, 0.851],
    corners: [
      [-1, -1, 1],
      [-1, -1, -1],
      [1, -1, -1],
      [1, -1, 1],
    ],
  },
  {
    normal: [1, 0, 0],
    color: [0.506, 0.698, 0.604],
    corners: [
      [1, -1, 1],
      [1, -1, -1],
      [1, 1, -1],
      [1, 1, 1],
    ],
  },
  {
    normal: [-1, 0, 0],
    color: [0.957, 0.941, 0.902],
    corners: [
      [-1, -1, -1],
      [-1, -1, 1],
      [-1, 1, 1],
      [-1, 1, -1],
    ],
  },
];

function cubeVertices(): Float32Array {
  const data: number[] = [];
  for (const face of FACES) {
    const [a, b, c, d] = face.corners;
    for (const corner of [a, b, c, a, c, d]) {
      data.push(
        corner[0],
        corner[1],
        corner[2],
        face.normal[0],
        face.normal[1],
        face.normal[2],
        face.color[0],
        face.color[1],
        face.color[2],
      );
    }
  }
  return new Float32Array(data);
}

function shader(type: number, source: string): WebGLShader {
  const compiled = gl.createShader(type);
  if (compiled === null) {
    throw new Error("WebGL shader");
  }
  gl.shaderSource(compiled, source);
  gl.compileShader(compiled);
  if (gl.getShaderParameter(compiled, gl.COMPILE_STATUS) !== true) {
    throw new Error(gl.getShaderInfoLog(compiled) || "WebGL shader");
  }
  return compiled;
}

function program(vertex: string, fragment: string): WebGLProgram {
  const linked = gl.createProgram();
  if (linked === null) {
    throw new Error("WebGL program");
  }
  gl.attachShader(linked, shader(gl.VERTEX_SHADER, vertex));
  gl.attachShader(linked, shader(gl.FRAGMENT_SHADER, fragment));
  gl.linkProgram(linked);
  if (gl.getProgramParameter(linked, gl.LINK_STATUS) !== true) {
    throw new Error(gl.getProgramInfoLog(linked) || "WebGL program");
  }
  return linked;
}

const DEGREES = 180 / Math.PI;

function perspective(aspect: number): DOMMatrix {
  const near = 0.1;
  const far = 20;
  const f = 1 / Math.tan(Math.PI / 8);
  const matrix = new DOMMatrix();
  matrix.m11 = f / aspect;
  matrix.m22 = f;
  matrix.m33 = (far + near) / (near - far);
  matrix.m34 = -1;
  matrix.m43 = (2 * far * near) / (near - far);
  matrix.m44 = 0;
  return matrix;
}

const linked = program(vertexSource, fragmentSource);
const mvpLocation = gl.getUniformLocation(linked, "u_mvp");
const modelLocation = gl.getUniformLocation(linked, "u_model");
if (mvpLocation === null || modelLocation === null) {
  throw new Error("WebGL uniform");
}

const buffer = gl.createBuffer();
if (buffer === null) {
  throw new Error("WebGL buffer");
}
gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
gl.bufferData(gl.ARRAY_BUFFER, cubeVertices(), gl.STATIC_DRAW);

const STRIDE = 9 * 4;

function attribute(name: string, size: number, offset: number): void {
  const index = gl.getAttribLocation(linked, name);
  if (index < 0) {
    throw new Error(`WebGL attribute ${name}`);
  }
  gl.enableVertexAttribArray(index);
  gl.vertexAttribPointer(index, size, gl.FLOAT, false, STRIDE, offset);
}

attribute("a_position", 3, 0);
attribute("a_normal", 3, 3 * 4);
attribute("a_color", 3, 6 * 4);

gl.enable(gl.DEPTH_TEST);
gl.clearColor(20 / 255, 24 / 255, 32 / 255, 1);

let yaw = 0.7;
let pitch = 0.55;
let dragging = false;
let pointerX = 0;
let pointerY = 0;
let last = 0;

window.addEventListener("pointerdown", (event) => {
  if (event.button !== 0) {
    return;
  }
  dragging = true;
  pointerX = event.offsetX;
  pointerY = event.offsetY;
});

window.addEventListener("pointermove", (event) => {
  if (!dragging || (event.buttons & 1) === 0) {
    dragging = false;
    return;
  }
  yaw += (event.offsetX - pointerX) * 0.01;
  pitch -= (event.offsetY - pointerY) * 0.01;
  pitch = Math.max(-1.2, Math.min(1.2, pitch));
  pointerX = event.offsetX;
  pointerY = event.offsetY;
});

window.addEventListener("pointerup", (event) => {
  if (event.button === 0) {
    dragging = false;
  }
});

window.addEventListener("pointercancel", () => {
  dragging = false;
});

window.addEventListener("keydown", (event) => {
  if (event.code === "Escape") {
    window.close();
  }
});

window.requestAnimationFrame(function frame(now: number) {
  window.requestAnimationFrame(frame);

  const dt = last === 0 ? 0 : Math.min(0.05, (now - last) / 1000);
  last = now;
  if (!dragging) {
    yaw += dt * 0.6;
  }

  const width = gl.drawingBufferWidth;
  const height = gl.drawingBufferHeight;
  gl.viewport(0, 0, width, height);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

  // Yaw first, then pitch, so the top stays toward the camera.
  const model = new DOMMatrix()
    .rotateAxisAngle(1, 0, 0, pitch * DEGREES)
    .rotateAxisAngle(0, 1, 0, yaw * DEGREES);
  const view = new DOMMatrix().translate(0, 0, -5);
  const mvp = perspective(width / Math.max(height, 1))
    .multiply(view)
    .multiply(model);
  gl.useProgram(linked);
  gl.uniformMatrix4fv(mvpLocation, false, mvp.toFloat32Array());
  gl.uniformMatrix4fv(modelLocation, false, model.toFloat32Array());
  gl.drawArrays(gl.TRIANGLES, 0, 36);
});
