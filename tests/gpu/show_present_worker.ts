const view = new Yuzuko.Window({
  title: "worker",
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

const offscreen = new OffscreenCanvas(8, 8);
const offscreenContext = offscreen.getContext("2d");
const transferred = view.surface.transferControlToOffscreen();
if (!offscreenContext) {
  finish("draw-failed missing context");
} else {
  offscreenContext.fillStyle = "#ff0000";
  offscreenContext.fillRect(0, 0, offscreen.width, offscreen.height);
  const worker = new Worker(
    new URL("../workers/present_surface.js", import.meta.url).href,
  );
  const timer = setTimeout(() => {
    worker.terminate();
    finish("draw-failed timeout");
  }, 5000);
  const stop = (reason: string) => {
    clearTimeout(timer);
    worker.terminate();
    finish(reason);
  };
  worker.onerror = () => {
    stop("draw-failed worker");
  };
  worker.onmessage = () => {
    let frame = 0;
    view.requestAnimationFrame(function tick() {
      frame += 1;
      const swap = pixel(view);
      const stored = offscreenContext.getImageData(0, 0, 1, 1).data;
      if (swap === "0,0,255,255" && stored[0] === 255 && stored[2] === 0) {
        console.log("swapchain 0,0,255,255");
        console.log(
          `offscreen ${stored[0]},${stored[1]},${stored[2]},${stored[3]}`,
        );
        stop("presented");
        return;
      }
      if (frame < 60) {
        view.requestAnimationFrame(tick);
        return;
      }
      stop(
        `draw-failed ${swap} offscreen ${stored[0]},${stored[1]},${stored[2]},${
          stored[3]
        }`,
      );
    });
  };
  worker.postMessage(transferred, [transferred]);
}
