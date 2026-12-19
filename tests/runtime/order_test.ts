Yuzuko.test("microtask runs before a timer", async () => {
  const order: string[] = [];
  queueMicrotask(() => {
    order.push("micro");
  });
  await new Promise<void>((resolve) => {
    setTimeout(() => {
      order.push("timer");
      resolve();
    }, 0);
  });
  if (order.join(",") !== "micro,timer") {
    throw new Error(order.join(","));
  }
});

Yuzuko.test("a nested timer is clamped after five levels", async () => {
  // Each timer is scheduled from the previous timer's callback. From the
  // sixth level on, a delay below 4 ms becomes 4 ms.
  const start = performance.now();
  await new Promise<void>((resolve) => {
    let level = 0;
    const next = () => {
      level += 1;
      if (level === 15) {
        resolve();
      } else {
        setTimeout(next, 0);
      }
    };
    setTimeout(next, 0);
  });
  const elapsed = performance.now() - start;
  if (elapsed < 30) {
    throw new Error(`15 nested timers took ${elapsed} ms`);
  }
});
