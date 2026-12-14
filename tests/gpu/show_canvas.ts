const view = new Yuzuko.Window({
  title: "canvas",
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

const canvas = view.surface;
const context = canvas.getContext("2d");
const offscreen = new OffscreenCanvas(8, 8);
const offscreenContext = offscreen.getContext("2d");
if (!context || !offscreenContext) {
  finish("draw-failed missing context");
} else {
  offscreenContext.fillStyle = "#00ff00";
  offscreenContext.fillRect(0, 0, offscreen.width, offscreen.height);
  let painted = false;
  let frame = 0;
  view.requestAnimationFrame(function tick() {
    frame += 1;
    if (!painted && canvas.width > 0 && canvas.height > 0) {
      context.fillStyle = "#ff0000";
      context.fillRect(0, 0, canvas.width, canvas.height);
      painted = true;
      view.requestAnimationFrame(tick);
      return;
    }
    const swap = pixel(view);
    const stored = offscreenContext.getImageData(0, 0, 1, 1).data;
    if (swap === "255,0,0,255" && stored[1] === 255 && stored[0] === 0) {
      console.log(`renderer ${Yuzuko.canvasRenderer}`);
      console.log("swapchain 255,0,0,255");
      console.log(
        `offscreen ${stored[0]},${stored[1]},${stored[2]},${stored[3]}`,
      );
      finish("presented");
      return;
    }
    if (frame < 60) {
      view.requestAnimationFrame(tick);
      return;
    }
    finish(
      `draw-failed ${swap} offscreen ${stored[0]},${stored[1]},${stored[2]},${
        stored[3]
      }`,
    );
  });
}
