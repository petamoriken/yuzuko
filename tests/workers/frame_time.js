// Two callbacks queued for one frame receive that frame's timestamp.
self.onmessage = () => {
  let first = -1;
  requestAnimationFrame((time) => {
    first = time;
    const until = performance.now() + 2;
    while (performance.now() < until) {
      // Let the clock move before the second callback runs.
    }
  });
  requestAnimationFrame((time) => {
    self.postMessage({ first, second: time, now: performance.now() });
  });
};
