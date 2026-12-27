// Terminates workers that pipe without ever yielding to their event loop.
const url = new URL("../workers/endless_pipe.js", import.meta.url);

for (let i = 0; i < 40; i++) {
  const worker = new Worker(url, { type: "module" });
  await new Promise((resolve) => setTimeout(resolve, 40 + i % 17));
  worker.terminate();
}
console.log("done");
