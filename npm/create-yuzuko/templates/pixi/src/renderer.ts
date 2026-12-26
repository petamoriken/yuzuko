import { WebGLRenderer } from "./pixi.js";
import { window } from "./window.ts";

export const renderer = new WebGLRenderer();
await renderer.init({
  canvas: window.surface,
  width: window.innerWidth,
  height: window.innerHeight,
  resolution: window.devicePixelRatio,
  antialias: true,
});
