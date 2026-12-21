import { window } from "./src/window.ts";
import { paint } from "./main.ts";

// Importing main.ts opens the window. Close it so the test run can finish.
window.close();

Yuzuko.test("paint", () => {
  const canvas = new OffscreenCanvas(720, 420);
  const ctx = canvas.getContext("2d");
  if (ctx === null) {
    throw new Error("The 2d context is unavailable.");
  }
  paint(ctx, canvas.width, canvas.height);
  const pixel = ctx.getImageData(0, 0, 1, 1).data;
  const [red, green, blue, alpha] = pixel;
  if (red !== 20 || green !== 24 || blue !== 32 || alpha !== 255) {
    throw new Error("background");
  }
});
