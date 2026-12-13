const view = new Yuzuko.Window({
  title: "webgl",
  width: 64,
  height: 64,
});

function finish(reason: string): void {
  console.log(reason);
  view.close();
  console.log("window-closed");
}

const gl = view.surface.getContext("webgl");
const offscreen = new OffscreenCanvas(4, 4);
const offscreenGl = offscreen.getContext("webgl");
if (!gl || !offscreenGl) {
  finish("draw-failed missing context");
} else {
  offscreenGl.clearColor(0, 0, 1, 1);
  offscreenGl.clear(offscreenGl.COLOR_BUFFER_BIT);
  let frame = 0;
  view.requestAnimationFrame(function tick() {
    frame += 1;
    const pixels = new Uint8Array(4);
    const offscreenPixels = new Uint8Array(4);
    if (frame === 1) {
      gl.clearColor(1, 0, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
      if (pixels[0] !== 255 || pixels[3] !== 255) {
        finish(`draw-failed first ${pixels.join(",")}`);
        return;
      }
      view.requestAnimationFrame(tick);
      return;
    }
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    // The first present can fail before the window has a drawable. A later
    // frame still shows the buffer and then clears it.
    if (
      pixels[0] !== 0 || pixels[1] !== 0 || pixels[2] !== 0 || pixels[3] !== 0
    ) {
      if (frame < 30) {
        view.requestAnimationFrame(tick);
        return;
      }
      finish(`draw-failed discarded ${pixels.join(",")}`);
      return;
    }
    offscreenGl.readPixels(
      0,
      0,
      1,
      1,
      offscreenGl.RGBA,
      offscreenGl.UNSIGNED_BYTE,
      offscreenPixels,
    );
    if (offscreenPixels[2] !== 255 || offscreenPixels[3] !== 255) {
      finish(`draw-failed offscreen ${offscreenPixels.join(",")}`);
      return;
    }
    finish("presented");
  });
}
