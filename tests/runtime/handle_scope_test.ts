// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

// Runs `schedule` a few times and reports whether what its callbacks captured
// is collected once later tasks run. One value may stay, held by a stale
// reference the collector found. A leak keeps every one of them.
async function released(
  schedule: (run: () => void) => void,
): Promise<boolean> {
  const refs: WeakRef<object>[] = [];
  for (let i = 0; i < 4; i++) {
    refs.push(await captured(schedule));
  }
  for (let turn = 0; turn < 20; turn++) {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    if (alive(refs) <= 1) {
      return true;
    }
  }
  return false;
}

function captured(
  schedule: (run: () => void) => void,
): Promise<WeakRef<object>> {
  return new Promise((resolve) => {
    const held = {};
    schedule(() => resolve(new WeakRef(held)));
  });
}

// Outside `released`, so that no suspended local holds a dereferenced value.
function alive(refs: WeakRef<object>[]): number {
  return refs.filter((ref) => ref.deref() !== undefined).length;
}

const schedulers: Record<string, (run: () => void) => void> = {
  setTimeout: (run) => void setTimeout(run, 0),
  requestIdleCallback: (run) => void requestIdleCallback(run),
  "a message handler"(run) {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      run();
    };
    port2.postMessage(0);
  },
};

for (const [name, schedule] of Object.entries(schedulers)) {
  Yuzuko.test(`${name} releases what its callback captured`, async () => {
    if (!await released(schedule)) {
      throw new Error("still alive");
    }
  });
}
