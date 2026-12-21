import { window } from "./src/window.ts";
import { prepare, paint } from "./src/triangle.ts";

// Importing window.ts opens the window. Close it so the test run can finish.
window.close();

function color(pixel: Uint8Array, format: GPUTextureFormat) {
  const red = pixel[0] ?? 0;
  const green = pixel[1] ?? 0;
  const blue = pixel[2] ?? 0;
  const alpha = pixel[3] ?? 0;
  if (format === "bgra8unorm" || format === "bgra8unorm-srgb") {
    return { red: blue, green, blue: red, alpha };
  }
  return { red, green, blue, alpha };
}

async function readPixel(
  device: GPUDevice,
  texture: GPUTexture,
  x: number,
  y: number,
): Promise<Uint8Array> {
  const bytesPerRow = 256;
  const buffer = device.createBuffer({
    size: bytesPerRow * texture.height,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });
  const encoder = device.createCommandEncoder();
  encoder.copyTextureToBuffer(
    { texture },
    { buffer, bytesPerRow },
    [texture.width, texture.height],
  );
  device.queue.submit([encoder.finish()]);
  await buffer.mapAsync(GPUMapMode.READ);
  const bytes = new Uint8Array(buffer.getMappedRange());
  const offset = y * bytesPerRow + x * 4;
  const pixel = bytes.slice(offset, offset + 4);
  buffer.unmap();
  return pixel;
}

Yuzuko.test("paint", async () => {
  const adapter = await navigator.gpu.requestAdapter();
  if (adapter === null) {
    return;
  }
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const canvas = new OffscreenCanvas(16, 16);
  const ctx = canvas.getContext("webgpu");
  if (ctx === null) {
    throw new Error("The webgpu context is unavailable.");
  }
  ctx.configure({ device, format, alphaMode: "opaque" });
  const pipeline = prepare(device, format);
  paint(ctx, device, pipeline);
  const texture = ctx.getCurrentTexture();
  const corner = color(await readPixel(device, texture, 0, 0), format);
  const center = color(await readPixel(device, texture, 8, 8), format);
  if (
    corner.red !== 0 || corner.green !== 0 || corner.blue !== 0
    || corner.alpha !== 255
  ) {
    throw new Error("background");
  }
  if (
    center.red !== 255 || center.green !== 255 || center.blue !== 255
    || center.alpha !== 255
  ) {
    throw new Error("triangle");
  }
  device.destroy();
});
