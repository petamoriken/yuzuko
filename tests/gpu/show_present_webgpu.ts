const left = new Yuzuko.Window({
  title: "gpu-left",
  width: 64,
  height: 64,
});
const right = new Yuzuko.Window({
  title: "gpu-right",
  width: 64,
  height: 64,
});

function finish(reason: string): void {
  console.log(reason);
  left.close();
  right.close();
  console.log("window-closed");
}

function pixel(window: Yuzuko.Window): string | null {
  const bytes = Yuzuko.__test.swapchainPixel(window);
  if (!bytes || bytes.length < 4) {
    return null;
  }
  return `${bytes[0]},${bytes[1]},${bytes[2]},${bytes[3]}`;
}

const adapter = await navigator.gpu.requestAdapter();
if (!adapter) {
  finish("draw-failed no adapter");
} else {
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const leftContext = left.surface.getContext("webgpu");
  const rightContext = right.surface.getContext("webgpu");
  if (!leftContext || !rightContext) {
    finish("draw-failed missing context");
  } else {
    leftContext.configure({ device, format, alphaMode: "opaque" });
    rightContext.configure({ device, format, alphaMode: "opaque" });
    const paint = (
      context: GPUCanvasContext,
      color: GPUColorDict,
    ) => {
      const encoder = device.createCommandEncoder();
      const pass = encoder.beginRenderPass({
        colorAttachments: [{
          view: context.getCurrentTexture().createView(),
          clearValue: color,
          loadOp: "clear",
          storeOp: "store",
        }],
      });
      pass.end();
      device.queue.submit([encoder.finish()]);
    };
    let step = 0;
    const turn = () => {
      step += 1;
      paint(leftContext, { r: 1, g: 0, b: 0, a: 1 });
      paint(rightContext, { r: 0, g: 1, b: 0, a: 1 });
      const leftPixel = pixel(left);
      const rightPixel = pixel(right);
      if (
        step >= 2 && leftPixel === "255,0,0,255" && rightPixel === "0,255,0,255"
      ) {
        console.log("swapchain-left 255,0,0,255");
        console.log("swapchain-right 0,255,0,255");
        finish("presented");
        return;
      }
      if (step < 60) {
        left.requestAnimationFrame(turn);
        right.requestAnimationFrame(() => {});
        return;
      }
      finish(`draw-failed ${leftPixel} ${rightPixel}`);
    };
    left.requestAnimationFrame(turn);
  }
}
