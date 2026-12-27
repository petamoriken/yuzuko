function collect(): void {
  Yuzuko.__test.collectGarbage();
  Yuzuko.__test.collectGarbage();
  Yuzuko.__test.collectGarbage();
}

Yuzuko.test("a dropped MessageChannel releases its ports", () => {
  const before = Yuzuko.__test.messagePortCount();
  for (let i = 0; i < 8; i++) {
    new MessageChannel();
  }
  const created = Yuzuko.__test.messagePortCount();
  if (created < before + 16) {
    throw new Error("created " + created + " from " + before);
  }
  collect();
  const after = Yuzuko.__test.messagePortCount();
  if (after > before) {
    throw new Error("left " + after + " from " + before);
  }
});

Yuzuko.test(
  "a port with onmessage stays after its channel is dropped",
  async () => {
    const got = await new Promise<string>((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error("timed out"));
      }, 1000);
      let sender: MessagePort;
      {
        const channel = new MessageChannel();
        sender = channel.port2;
        channel.port1.onmessage = (event) => {
          clearTimeout(timer);
          if (event.currentTarget instanceof MessagePort) {
            event.currentTarget.onmessage = null;
          }
          resolve(String(event.data));
        };
      }
      collect();
      sender.postMessage("later");
    });
    if (got !== "later") {
      throw new Error(got);
    }
  },
);

Yuzuko.test(
  "a started port delivers a queued message after collection",
  async () => {
    const got = await new Promise<string>((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error("timed out"));
      }, 1000);
      {
        const channel = new MessageChannel();
        channel.port1.start();
        const onMessage = (event: MessageEvent) => {
          clearTimeout(timer);
          const target = event.currentTarget;
          if (target instanceof MessagePort) {
            target.removeEventListener("message", onMessage);
          }
          resolve(String(event.data));
        };
        channel.port1.addEventListener("message", onMessage);
        channel.port2.postMessage("queued");
      }
      collect();
    });
    if (got !== "queued") {
      throw new Error(got);
    }
  },
);

Yuzuko.test("a listening pair that nothing reaches is released", () => {
  const before = Yuzuko.__test.messagePortCount();
  for (let i = 0; i < 8; i++) {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => port2.postMessage(1);
    port2.onmessage = () => port1.postMessage(1);
  }
  collect();
  const after = Yuzuko.__test.messagePortCount();
  // One pair may stay, held by a stale reference the collector found.
  if (after > before + 2) {
    throw new Error("left " + after + " from " + before);
  }
});

Yuzuko.test("closing a port releases its listening peer", () => {
  const before = Yuzuko.__test.messagePortCount();
  const held: MessagePort[] = [];
  for (let i = 0; i < 8; i++) {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {};
    port2.close();
    held.push(port2);
  }
  collect();
  const after = Yuzuko.__test.messagePortCount();
  // One port may stay, held by a stale reference the collector found.
  if (after > before + held.length + 1) {
    throw new Error("left " + after + " from " + before);
  }
});
