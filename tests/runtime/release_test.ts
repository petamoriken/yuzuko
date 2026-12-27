// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

// Reports whether all but one of `refs` are collected. One value may stay, held
// by a stale reference the collector found. A leak keeps every one of them.
async function freed(refs: WeakRef<object>[]): Promise<boolean> {
  for (let turn = 0; turn < 20; turn++) {
    // A `WeakRef` keeps its target until the current task ends.
    await new Promise<void>((resolve) => setTimeout(resolve, 10));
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

function worker(source: string): Worker {
  const url = URL.createObjectURL(
    new Blob([source], { type: "text/javascript" }),
  );
  return new Worker(url);
}

// At module level, so that no context of the test keeps the worker.
async function closedAfterMessage(): Promise<WeakRef<Worker>> {
  const closed = worker("postMessage(1); close();");
  const data = await new Promise<unknown>((resolve) => {
    closed.onmessage = (event) => resolve(event.data);
  });
  if (data !== 1) {
    throw new Error("the message was lost");
  }
  return new WeakRef(closed);
}

Yuzuko.test("a terminated worker can be collected", async () => {
  const refs = Array.from({ length: 4 }, () => {
    const terminated = worker("setInterval(() => {}, 1000);");
    terminated.onmessage = () => {};
    terminated.terminate();
    return new WeakRef(terminated);
  });
  if (!await freed(refs)) {
    throw new Error("the workers are still alive");
  }
});

Yuzuko.test("a closed worker delivers its messages first", async () => {
  const refs: WeakRef<Worker>[] = [];
  for (let i = 0; i < 4; i++) {
    refs.push(await closedAfterMessage());
  }
  for (let attempt = 0; attempt < 10; attempt++) {
    // A new worker releases the ones that ended.
    worker("").terminate();
    if (await freed(refs)) {
      return;
    }
  }
  throw new Error("the workers are still alive");
});

Yuzuko.test("an interval cleared by its callback stops", async () => {
  let calls = 0;
  const id = setInterval(() => {
    calls++;
    clearInterval(id);
  }, 1);
  await new Promise<void>((resolve) => setTimeout(resolve, 30));
  if (calls !== 1) {
    throw new Error(`calls: ${calls}`);
  }
});
