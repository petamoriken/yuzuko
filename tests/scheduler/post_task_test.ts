declare const gc: () => void;

function equal(actual: unknown, expected: unknown): void {
  const [left, right] = [JSON.stringify(actual), JSON.stringify(expected)];
  if (left !== right) throw new Error(`${left} is not ${right}`);
}

Yuzuko.test("priorities against timers", async () => {
  const order: string[] = [];
  const timer = new Promise<void>((resolve) =>
    setTimeout(() => {
      order.push("timer");
      resolve();
    })
  );
  const post = (priority: TaskPriority) =>
    scheduler.postTask(() => order.push(priority), { priority });
  await Promise.all([
    timer,
    post("background"),
    post("user-visible"),
    post("user-blocking"),
  ]);
  equal(order, ["user-blocking", "timer", "user-visible", "background"]);
});

Yuzuko.test("a task that keeps yielding does not stop timers", async () => {
  const priorities: TaskPriority[] = [
    "user-blocking",
    "user-visible",
    "background",
  ];
  for (const priority of priorities) {
    await scheduler.postTask(async () => {
      let fired = false;
      setTimeout(() => fired = true, 1);
      while (!fired) await scheduler.yield();
    }, { priority });
  }
});

Yuzuko.test("tasks that keep posting do not stop timers", async () => {
  let fired = false;
  setTimeout(() => fired = true, 1);
  while (!fired) await scheduler.postTask(() => {});
});

Yuzuko.test("a timer does not inherit the task that set it", async () => {
  const order: string[] = [];
  await scheduler.postTask(async () => {
    await new Promise<void>((resolve) =>
      setTimeout(async () => {
        const task = scheduler.postTask(() => order.push("task"));
        await scheduler.yield();
        order.push("continuation");
        await task;
        resolve();
      })
    );
  }, { priority: "background" });
  equal(order, ["continuation", "task"]);
});

Yuzuko.test("a delayed task runs after its delay", async () => {
  const started = performance.now();
  await scheduler.postTask(() => {}, { delay: 20 });
  if (performance.now() - started < 19) throw new Error("too early");
});

Yuzuko.test("a worker has a scheduler", async () => {
  const worker = new Worker(new URL("./worker.js", import.meta.url).href, {
    type: "module",
  });
  const order = await new Promise((resolve) =>
    worker.onmessage = (event) => resolve(event.data)
  );
  worker.terminate();
  equal(order, ["user-blocking", "user-visible", "background"]);
});

Yuzuko.test("an observed TaskSignal.any signal survives a gc", () => {
  const controller = new TaskController();
  const seen: string[] = [];
  (() => {
    const follower = TaskSignal.any([], {
      priority: controller.signal as TaskSignal,
    });
    follower.onprioritychange = () => seen.push(follower.priority);
  })();
  gc();
  controller.setPriority("background");
  equal(seen, ["background"]);
});
