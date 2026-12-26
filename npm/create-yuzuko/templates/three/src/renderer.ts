import { WebGLRenderer } from "three";
import { window } from "./window.ts";

export const renderer = new WebGLRenderer({
  canvas: window.surface,
  antialias: true,
});
renderer.setPixelRatio(window.devicePixelRatio);
// The surface has no style, so the third argument is false.
renderer.setSize(window.innerWidth, window.innerHeight, false);
