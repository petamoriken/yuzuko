const canvas = new OffscreenCanvas(2, 2);
const gl = canvas.getContext("webgl");
if (!gl) {
  throw new Error("no webgl");
}
gl.clearColor(0, 1, 0, 1);
gl.clear(gl.COLOR_BUFFER_BIT);
const pixels = new Uint8Array(16);
gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
postMessage([...pixels]);
