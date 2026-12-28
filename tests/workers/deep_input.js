// Deep input that a worker's thread takes as the main thread does.
const source = "#version 300 es\nprecision highp float; out vec4 o;\n"
  + "void main() { float a = 1.0; o = vec4("
  + "(".repeat(255) + "a" + "+a)".repeat(255) + "); }";
const gl = new OffscreenCanvas(4, 4).getContext("webgl2");
const shader = gl.createShader(gl.FRAGMENT_SHADER);
gl.shaderSource(shader, source);
gl.compileShader(shader);

const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">`
  + "<g>".repeat(1000) + "</g>".repeat(1000) + "</svg>";
await createImageBitmap(new Blob([svg], { type: "image/svg+xml" }));

const adapter = await navigator.gpu.requestAdapter();
const device = await adapter.requestDevice();
device.createShaderModule({
  code: "@compute @workgroup_size(1) fn main() { var a = 1.0; var b = a"
    + "+a".repeat(1000) + "; }",
});
device.destroy();

postMessage("done");
