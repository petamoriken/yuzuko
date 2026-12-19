const view = new Yuzuko.Window({
  title: "webgl2",
  width: 64,
  height: 64,
});

function finish(reason: string): void {
  console.log(reason);
  view.close();
  console.log("window-closed");
}

function pixel(window: Yuzuko.Window): string | null {
  const bytes = Yuzuko.__test.swapchainPixel(window);
  if (!bytes || bytes.length < 4) {
    return null;
  }
  return `${bytes[0]},${bytes[1]},${bytes[2]},${bytes[3]}`;
}

const gl = view.surface.getContext("webgl2", {
  preserveDrawingBuffer: false,
});
const offscreen = new OffscreenCanvas(4, 4);
const offscreenGl = offscreen.getContext("webgl2");
if (!gl || !offscreenGl) {
  finish("draw-failed missing context");
} else {
  offscreenGl.clearColor(0, 0, 1, 1);
  offscreenGl.clear(offscreenGl.COLOR_BUFFER_BIT);
  let frame = 0;
  view.requestAnimationFrame(function tick() {
    frame += 1;
    if (frame === 1) {
      gl.clearColor(1, 0, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      view.requestAnimationFrame(tick);
      return;
    }
    const samples = new Uint8Array(4);
    const offscreenSamples = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, samples);
    offscreenGl.readPixels(
      0,
      0,
      1,
      1,
      offscreenGl.RGBA,
      offscreenGl.UNSIGNED_BYTE,
      offscreenSamples,
    );
    // Frame 2 draws nothing. Its present must keep the red frame on screen
    // instead of the cleared drawing buffer.
    const swap = pixel(view);
    if (
      frame >= 3
      && samples[0] === 0 && samples[1] === 0 && samples[2] === 0
      && samples[3] === 0 && swap === "255,0,0,255"
      && offscreenSamples[2] === 255
    ) {
      console.log(
        `buffer ${samples[0]},${samples[1]},${samples[2]},${samples[3]}`,
      );
      console.log(
        `offscreen ${offscreenSamples[0]},${offscreenSamples[1]},${
          offscreenSamples[2]
        },${offscreenSamples[3]}`,
      );
      console.log("swapchain 255,0,0,255");
      finish("presented");
      return;
    }
    if (frame < 60) {
      view.requestAnimationFrame(tick);
      return;
    }
    finish(
      `draw-failed buffer ${samples[0]},${samples[1]},${samples[2]},${
        samples[3]
      } swap ${swap} offscreen ${offscreenSamples[0]},${offscreenSamples[1]},${
        offscreenSamples[2]
      },${offscreenSamples[3]}`,
    );
  });
}
