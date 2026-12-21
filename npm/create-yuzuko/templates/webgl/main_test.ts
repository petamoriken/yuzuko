import { window } from "./src/window.ts";
import { prepare, paint } from "./src/triangle.ts";

// Importing window.ts opens the window. Close it so the test run can finish.
window.close();

function pixel(
  gl: WebGLRenderingContext,
  x: number,
  y: number,
): [number, number, number, number] {
  const bytes = new Uint8Array(4);
  gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
  return [bytes[0] ?? 0, bytes[1] ?? 0, bytes[2] ?? 0, bytes[3] ?? 0];
}

Yuzuko.test("paint", () => {
  const canvas = new OffscreenCanvas(16, 16);
  const gl = canvas.getContext("webgl");
  if (gl === null) {
    throw new Error("The webgl context is unavailable.");
  }
  const triangle = prepare(gl);
  paint(gl, triangle);
  const [red, green, blue, alpha] = pixel(gl, 0, 0);
  if (red !== 0 || green !== 0 || blue !== 0 || alpha !== 255) {
    throw new Error("background");
  }
  const [centerRed, centerGreen, centerBlue, centerAlpha] = pixel(gl, 8, 8);
  if (
    centerRed !== 255 || centerGreen !== 255 || centerBlue !== 255
    || centerAlpha !== 255
  ) {
    throw new Error("triangle");
  }
});
