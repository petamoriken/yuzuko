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

async function collect(): Promise<void> {
  await collected(new WeakRef({}));
}

function assert(condition: boolean, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

Yuzuko.test("a signal does not keep the target of a listener", async () => {
  const controller = new AbortController();
  const target = (() => {
    const target = new EventTarget();
    target.addEventListener("x", () => {}, { signal: controller.signal });
    return new WeakRef(target);
  })();
  assert(await collected(target), "the target is still alive");
  controller.abort();
});

Yuzuko.test("a signal does not keep a removed listener", async () => {
  const controller = new AbortController();
  const target = new EventTarget();
  const refs = (() => {
    const removed = () => {};
    target.addEventListener("x", removed, { signal: controller.signal });
    target.removeEventListener("x", removed);
    const fired = () => {};
    target.addEventListener("y", fired, {
      signal: controller.signal,
      once: true,
    });
    target.dispatchEvent(new Event("y"));
    return [new WeakRef(removed), new WeakRef(fired)];
  })();
  for (const ref of refs) {
    assert(await collected(ref), "the listener is still alive");
  }
  controller.abort();
});

Yuzuko.test("abort removes the listeners before its event", async () => {
  const controller = new AbortController();
  const target = new EventTarget();
  const calls: string[] = [];
  controller.signal.addEventListener("abort", () => {
    target.dispatchEvent(new Event("x"));
    globalThis.dispatchEvent(new Event("abort-test"));
    calls.push("abort");
  });
  // Added after the listener above, and still removed before it runs.
  target.addEventListener("x", () => calls.push("x"), {
    signal: controller.signal,
  });
  globalThis.addEventListener("abort-test", () => calls.push("global"), {
    signal: controller.signal,
  });
  await collect();
  controller.abort();
  assert(calls.join() === "abort", `calls: ${calls}`);
});

Yuzuko.test("abort does not remove a listener added again", () => {
  const controller = new AbortController();
  const target = new EventTarget();
  let calls = 0;
  const listener = () => calls++;
  target.addEventListener("x", listener, { signal: controller.signal });
  target.removeEventListener("x", listener);
  target.addEventListener("x", listener);
  // A duplicate does not take the signal either.
  target.addEventListener("x", listener, { signal: controller.signal });
  controller.abort();
  target.dispatchEvent(new Event("x"));
  assert(calls === 1, `calls: ${calls}`);
});

Yuzuko.test("a composite signal with only a listener still aborts", async () => {
  const controller = new AbortController();
  const target = new EventTarget();
  let calls = 0;
  target.addEventListener("x", () => calls++, {
    signal: AbortSignal.any([controller.signal]),
  });
  await collect();
  controller.abort();
  target.dispatchEvent(new Event("x"));
  assert(calls === 0, `calls: ${calls}`);
});

Yuzuko.test("abort removes what is left after many listeners", async () => {
  const controller = new AbortController();
  const target = new EventTarget();
  let calls = 0;
  for (let i = 0; i < 1000; i++) {
    const listener = () => calls++;
    target.addEventListener("x", listener, { signal: controller.signal });
    if (i % 100 !== 0) {
      target.removeEventListener("x", listener);
    }
  }
  await collect();
  controller.abort();
  target.dispatchEvent(new Event("x"));
  assert(calls === 0, `calls: ${calls}`);
});

Yuzuko.test("abort reaches a pending fetch after a collection", async () => {
  const server = Yuzuko.listenHttp({ hostname: "127.0.0.1", port: 0 });
  const accepted = server.accept();
  try {
    const controller = new AbortController();
    const response = fetch(`http://127.0.0.1:${server.addr.port}/`, {
      signal: controller.signal,
    });
    await accepted;
    await collect();
    controller.abort();
    const name = await response.then(() => "", (error) => error.name);
    assert(name === "AbortError", `name: ${name}`);
  } finally {
    server.close();
  }
});
