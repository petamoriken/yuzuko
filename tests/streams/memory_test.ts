// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

async function collected(ref: WeakRef<object>): Promise<boolean> {
  for (let turn = 0; turn < 20; turn++) {
    // A `WeakRef` keeps its target until the current task ends.
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    if (ref.deref() === undefined) {
      return true;
    }
  }
  return false;
}

async function serve(
  body: Uint8Array<ArrayBuffer>,
  run: (url: string) => Promise<void>,
): Promise<void> {
  const server = Yuzuko.listenHttp({ hostname: "127.0.0.1", port: 0 });
  const answered = server.accept().then((request) => request.respond(body));
  try {
    await run(`http://127.0.0.1:${server.addr.port}/`);
  } finally {
    // An aborted response may fail to send.
    answered.catch(() => {});
    server.close();
  }
}

Yuzuko.test("a finished fetch releases its abort signal", async () => {
  await serve(new Uint8Array(16), async (url) => {
    const signal = await (async () => {
      const controller = new AbortController();
      const response = await fetch(url, { signal: controller.signal });
      await response.arrayBuffer();
      return new WeakRef(controller.signal);
    })();
    if (!await collected(signal)) {
      throw new Error("the signal is still alive");
    }
  });
});

Yuzuko.test("aborting a paused response body finishes the request", async () => {
  // The server's largest body, which is also what the pump queues before it
  // waits for a read.
  await serve(new Uint8Array(1024 * 1024), async (url) => {
    const controller = new AbortController();
    await fetch(url, { signal: controller.signal });
    // Lets the pump fill the queue and pause.
    await new Promise<void>((resolve) => setTimeout(resolve, 200));
    controller.abort();
    for (let turn = 0; turn < 50; turn++) {
      if (performance.getEntriesByName(url).length === 1) {
        return;
      }
      await new Promise<void>((resolve) => setTimeout(resolve, 10));
    }
    throw new Error("no resource entry");
  });
});
