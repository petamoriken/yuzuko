import { WebGLRenderer } from "three";
import { window } from "./src/window.ts";
import { prepare } from "./src/scene.ts";

// Importing window.ts opens the window. Close it so the test run can finish.
window.close();

function pixel(
  gl: WebGLRenderingContext | WebGL2RenderingContext,
  x: number,
  y: number,
): [number, number, number, number] {
  const bytes = new Uint8Array(4);
  gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
  return [bytes[0] ?? 0, bytes[1] ?? 0, bytes[2] ?? 0, bytes[3] ?? 0];
}

Yuzuko.test("render", () => {
  const renderer = new WebGLRenderer({ canvas: new OffscreenCanvas(16, 16) });
  const { scene, camera } = prepare(1);
  renderer.render(scene, camera);
  const gl = renderer.getContext();
  const [red, green, blue, alpha] = pixel(gl, 0, 0);
  if (red !== 20 || green !== 24 || blue !== 32 || alpha !== 255) {
    throw new Error("background");
  }
  const [centerRed] = pixel(gl, 8, 8);
  if (centerRed <= 100) {
    throw new Error("cube");
  }
});
