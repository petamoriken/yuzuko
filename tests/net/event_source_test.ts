function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

const quiet = { hostname: "127.0.0.1", port: 0, onListen() {} };
const stream = { "content-type": "text/event-stream" };

Yuzuko.test("EventSource reconnects after the retry delay", async () => {
  const bodies = ["retry: 20\nid: 1\ndata: one\n\n", "data: two\n\n"];
  const server = Yuzuko.serve(
    quiet,
    () => new Response(bodies.shift() ?? "", { headers: stream }),
  );
  const source = new EventSource(`http://127.0.0.1:${server.addr.port}/`);
  try {
    const received: string[] = [];
    let errors = 0;
    source.onerror = () => {
      errors += 1;
    };
    await new Promise<void>((resolve) => {
      source.onmessage = (event) => {
        received.push(event.data);
        if (received.length === 2) {
          resolve();
        }
      };
    });
    assert(received.join() === "one,two", received.join());
    assert(errors >= 1, `errors ${errors}`);
  } finally {
    source.close();
    await server.shutdown();
  }
});

Yuzuko.test("EventSource decodes invalid UTF-8 with replacement characters", async () => {
  const body = Uint8Array.from([
    ...new TextEncoder().encode("data: a"),
    0xff,
    ...new TextEncoder().encode("b\n\n"),
  ]);
  const server = Yuzuko.serve(
    quiet,
    () => new Response(body, { headers: stream }),
  );
  const source = new EventSource(`http://127.0.0.1:${server.addr.port}/`);
  try {
    const data = await new Promise<string>((resolve) => {
      source.onmessage = (event) => resolve(event.data);
    });
    assert(data === "a\uFFFDb", JSON.stringify(data));
  } finally {
    source.close();
    await server.shutdown();
  }
});
