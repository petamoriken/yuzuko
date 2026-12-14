self.onmessage = (event) => {
  const canvas = event.data;
  if (!(canvas instanceof OffscreenCanvas)) {
    self.postMessage({ kind: "not-canvas" });
    return;
  }
  const context = canvas.getContext("2d");
  if (!context) {
    self.postMessage({ kind: "no-context" });
    return;
  }
  requestAnimationFrame(() => {
    context.fillStyle = "#0000ff";
    context.fillRect(0, 0, canvas.width, canvas.height);
    self.postMessage({ kind: "frame" });
  });
};
