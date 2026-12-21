// src/window.ts creates the window. Saving this file keeps it.
import { window } from "./src/window.ts";
import { prepare, paint } from "./src/triangle.ts";

const context = window.surface.getContext("webgpu");
if (context === null) {
  throw new Error("The webgpu context is unavailable.");
}

const adapter = await navigator.gpu.requestAdapter();
if (adapter === null) {
  throw new Error("A WebGPU adapter is unavailable.");
}
const device = await adapter.requestDevice();
const format = navigator.gpu.getPreferredCanvasFormat();
context.configure({ device, format, alphaMode: "opaque" });
const pipeline = prepare(device, format);

window.requestAnimationFrame(() => {
  paint(context, device, pipeline);
});
