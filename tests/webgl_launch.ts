const canvas = new OffscreenCanvas(1, 1);
const gl = canvas.getContext("webgl");
if (!gl) {
  console.log("no-context");
  Yuzuko.exit(1);
}
gl.clearColor(1, 0, 0, 1);
gl.clear(gl.COLOR_BUFFER_BIT);
const pixels = new Uint8Array(4);
gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
console.log([...pixels].join(","));
