// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

// Runs `schedule` in a task and reports whether what its callback captured is
// collected once later tasks run.
async function released(
  schedule: (run: () => void) => void,
): Promise<boolean> {
  const ref = await new Promise<WeakRef<object>>((resolve) => {
    const held = {};
    schedule(() => resolve(new WeakRef(held)));
  });
  for (let turn = 0; turn < 20; turn++) {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    if (ref.deref() === undefined) {
      return true;
    }
  }
  return false;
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
