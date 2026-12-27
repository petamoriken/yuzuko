// Terminates workers that move chunks without ever yielding to their event
// loop.
const urls = ["endless_pipe", "endless_for_await"].map((name) =>
  new URL(`../workers/${name}.js`, import.meta.url)
);

for (let i = 0; i < 80; i++) {
  const worker = new Worker(urls[i % 2], { type: "module" });
  await new Promise((resolve) => setTimeout(resolve, 40 + i % 17));
  worker.terminate();
}
console.log("done");
