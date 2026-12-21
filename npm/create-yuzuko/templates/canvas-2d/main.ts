// src/window.ts creates the window. Saving this file keeps it.
import { window } from "./src/window.ts";

const context = window.surface.getContext("2d");
if (context === null) {
  throw new Error("The 2d context is unavailable.");
}
const ratio = window.devicePixelRatio;
context.setTransform(ratio, 0, 0, ratio, 0, 0);

export function paint(
  ctx: OffscreenCanvasRenderingContext2D,
  width: number,
  height: number,
): void {
  ctx.fillStyle = "#141820";
  ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = "#f4f0e6";
  ctx.font = "64px sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("Hello, Yuzuko!", width / 2, height / 2);
}

window.requestAnimationFrame(() => {
  paint(context, window.innerWidth, window.innerHeight);
});
