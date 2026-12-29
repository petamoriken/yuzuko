const order = [];
await Promise.all([
  scheduler.postTask(() => order.push("background"), {
    priority: "background",
  }),
  scheduler.postTask(() => order.push("user-visible")),
  scheduler.postTask(() => order.push("user-blocking"), {
    priority: "user-blocking",
  }),
]);
postMessage(order);
