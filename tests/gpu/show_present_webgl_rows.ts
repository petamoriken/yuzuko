// The WebGL top half is red and the bottom half is blue. `swapchainPixel` reads
// row height / 2, the first row of the window's bottom half.
const view = new Yuzuko.Window({
  title: "webgl rows",
  width: 64,
  height: 64,
});

function finish(reason: string): void {
  console.log(reason);
  view.close();
  console.log("window-closed");
}

const gl = view.surface.getContext("webgl");
if (!gl) {
  finish("draw-failed missing context");
} else {
  const { width, height } = view.surface;
  let frame = 0;
  view.requestAnimationFrame(function tick() {
    frame += 1;
    if (frame === 1) {
      gl.clearColor(0, 0, 1, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, height / 2, width, height / 2);
      gl.clearColor(1, 0, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
    }
    const bytes = Yuzuko.__test.swapchainPixel(view);
    // A present from before the draw is black. Wait for red or blue.
    if (bytes && (bytes[0] !== 0 || bytes[2] !== 0)) {
      console.log(`swapchain ${bytes[0]},${bytes[1]},${bytes[2]},${bytes[3]}`);
      finish("presented");
      return;
    }
    if (frame < 60) {
      view.requestAnimationFrame(tick);
      return;
    }
    finish(`draw-failed swapchain ${bytes}`);
  });
}
