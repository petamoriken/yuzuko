const url = new URL("../workers/terminate_hooks.js", import.meta.url);

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

for (
  const name of [
    "headers",
    "reportError",
    "console",
    "consoleError",
    "reportErrorStack",
    "rejection",
    "structuredClone",
    "digest",
  ]
) {
  Yuzuko.test(`terminate() inside ${name} stops the worker`, async () => {
    const flags = new Int32Array(new SharedArrayBuffer(8));
    const worker = new Worker(url, { type: "module" });
    worker.postMessage({ flags, name });
    while (Atomics.load(flags, 0) === 0) {
      await sleep(1);
    }
    worker.terminate();
    await sleep(100);
    const count = Atomics.load(flags, 1);
    await sleep(50);
    const calls = Atomics.load(flags, 0);
    if (calls !== 1) {
      throw new Error(`the hook ran ${calls} times`);
    }
    if (Atomics.load(flags, 1) !== count) {
      throw new Error("the worker is still running");
    }
  });
}

Yuzuko.test("a throw after a top-level await reaches the owner", async () => {
  const worker = new Worker(
    new URL("../workers/late_throw.js", import.meta.url),
    { type: "module" },
  );
  const message = await new Promise<string>((resolve) => {
    worker.onerror = (event) => {
      event.preventDefault();
      resolve(event.message);
    };
  });
  worker.terminate();
  if (!message.includes("late")) {
    throw new Error(message);
  }
});
