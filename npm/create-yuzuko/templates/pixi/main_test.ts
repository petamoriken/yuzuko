import { window } from "./src/window.ts";
import { WebGLRenderer } from "./src/pixi.js";
import { prepare } from "./src/stage.ts";

// Importing window.ts opens the window. Close it so the test run can finish.
window.close();

Yuzuko.test("render", async () => {
  const width = 720;
  const height = 420;
  const renderer = new WebGLRenderer();
  await renderer.init({
    canvas: new OffscreenCanvas(width, height),
    width,
    height,
  });
  renderer.render(prepare(width, height));

  const { gl } = renderer;
  const pixels = new Uint8Array(width * height * 4);
  gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  const [red, green, blue, alpha] = pixels;
  if (red !== 20 || green !== 24 || blue !== 32 || alpha !== 255) {
    throw new Error("background");
  }
  // The text is the only light color on the stage.
  if (!pixels.some((value, index) => index % 4 === 0 && value > 200)) {
    throw new Error("text");
  }
});
