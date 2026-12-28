function equals(actual: unknown, expected: unknown) {
  const a = JSON.stringify(actual);
  const b = JSON.stringify(expected);
  if (a !== b) throw new Error(`${a} !== ${b}`);
}

Yuzuko.test("setImmediate runs after microtasks, in order", async () => {
  const order: string[] = [];
  await new Promise<void>((resolve) => {
    setImmediate((a: string, b: string) => order.push(a + b), "im", "mediate");
    setImmediate(() => {
      order.push("second");
      resolve();
    });
    queueMicrotask(() => order.push("microtask"));
    order.push("sync");
  });
  equals(order, ["sync", "microtask", "immediate", "second"]);
});

Yuzuko.test("clearImmediate cancels the callback", async () => {
  let ran = false;
  const id = setImmediate(() => ran = true);
  equals(typeof id, "number");
  clearImmediate(id);
  await new Promise<void>((resolve) => setImmediate(resolve));
  equals(ran, false);
});

Yuzuko.test("setImmediate requires a function", () => {
  let name = "";
  try {
    setImmediate("code" as never);
  } catch (error) {
    name = (error as Error).name;
  }
  equals(name, "TypeError");
});
