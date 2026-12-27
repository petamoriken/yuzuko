// Terminates dedicated workers at different points of their startup. Each one
// is waited for without yielding, so that the delay is the delay.
const url = new URL("../workers/echo.js", import.meta.url);

for (let i = 0; i < 200; i++) {
  const worker = new Worker(url, { type: "module" });
  const until = performance.now() + (i % 100) / 10;
  while (performance.now() < until);
  worker.terminate();
}
console.log("done");
