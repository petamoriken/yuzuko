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

// Reports whether all but one of `refs` are collected. One value may stay, held
// by a stale reference the collector found. A leak keeps every one of them.
async function freed(refs: WeakRef<object>[]): Promise<boolean> {
  for (let turn = 0; turn < 20; turn++) {
    // A `WeakRef` keeps its target until the current task ends.
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    if (alive(refs) <= 1) {
      return true;
    }
  }
  return false;
}

// Outside `freed`, so that no suspended local holds a dereferenced value.
function alive(refs: WeakRef<object>[]): number {
  return refs.filter((ref) => ref.deref() !== undefined).length;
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
  const refs = Array.from({ length: 4 }, () => {
    const target = new EventTarget();
    target.addEventListener("x", () => {}, { signal: controller.signal });
    return new WeakRef(target);
  });
  assert(await freed(refs), "the targets are still alive");
  controller.abort();
});

Yuzuko.test("a signal does not keep a removed listener", async () => {
  const controller = new AbortController();
  const target = new EventTarget();
  const removed = Array.from({ length: 4 }, () => {
    const listener = () => {};
    target.addEventListener("x", listener, { signal: controller.signal });
    target.removeEventListener("x", listener);
    return new WeakRef(listener);
  });
  const fired = Array.from({ length: 4 }, () => {
    const listener = () => {};
    target.addEventListener("y", listener, {
      signal: controller.signal,
      once: true,
    });
    target.dispatchEvent(new Event("y"));
    return new WeakRef(listener);
  });
  assert(await freed(removed), "removed listeners are still alive");
  assert(await freed(fired), "fired listeners are still alive");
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
  // Nothing answers the request until the test is over.
  const release = Promise.withResolvers<Response>();
  const accepted = Promise.withResolvers<void>();
  const server = Yuzuko.serve(
    { hostname: "127.0.0.1", port: 0, onListen() {} },
    () => {
      accepted.resolve();
      return release.promise;
    },
  );
  try {
    const controller = new AbortController();
    const response = fetch(`http://127.0.0.1:${server.addr.port}/`, {
      signal: controller.signal,
    });
    await accepted.promise;
    await collect();
    controller.abort();
    const name = await response.then(() => "", (error) => error.name);
    assert(name === "AbortError", `name: ${name}`);
  } finally {
    release.resolve(new Response());
    await server.shutdown();
  }
});

// Far enough away that a test which waited for it would not finish.
const LATER = 600_000;

Yuzuko.test("an unobserved timeout signal can be collected", async () => {
  const refs = Array.from({ length: 4 }, () => {
    const signal = AbortSignal.timeout(LATER);
    signal.throwIfAborted();
    return new WeakRef(signal);
  });
  assert(await freed(refs), "the signals are still alive");
});

Yuzuko.test("a timeout signal is freed once its listener goes", async () => {
  const refs = Array.from({ length: 4 }, () => {
    const signal = AbortSignal.timeout(LATER);
    const listener = () => {};
    signal.addEventListener("abort", listener);
    signal.removeEventListener("abort", listener);
    const any = AbortSignal.any([AbortSignal.timeout(LATER)]);
    any.onabort = () => {};
    any.onabort = null;
    return new WeakRef(any);
  });
  assert(await freed(refs), "the signals are still alive");
});

Yuzuko.test("a dropped timeout signal with a listener aborts", async () => {
  await new Promise<void>((resolve) => {
    AbortSignal.timeout(20).onabort = () => resolve();
    gc();
  });
  await new Promise<void>((resolve) => {
    AbortSignal.any([AbortSignal.timeout(20)]).onabort = () => resolve();
    gc();
  });
});

Yuzuko.test("a signal made from a timeout signal still aborts", async () => {
  const signal = AbortSignal.any([AbortSignal.timeout(20)]);
  await collect();
  await new Promise<void>((resolve) => setTimeout(resolve, 60));
  assert(signal.aborted, "not aborted");
});

Yuzuko.test("a timeout signal aborts a pending fetch", async () => {
  // Nothing answers the request until the test is over.
  const release = Promise.withResolvers<Response>();
  const server = Yuzuko.serve(
    { hostname: "127.0.0.1", port: 0, onListen() {} },
    () => release.promise,
  );
  try {
    const error = await fetch(`http://127.0.0.1:${server.addr.port}/`, {
      signal: AbortSignal.timeout(50),
    }).catch((error: Error) => error.name);
    assert(error === "TimeoutError", `${error}`);
  } finally {
    release.resolve(new Response());
    await server.shutdown();
  }
});
