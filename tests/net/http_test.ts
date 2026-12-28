function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

// The server sends one chunk and then nothing, so only the client can end this.
async function closesAfter(
  end: (
    reader: ReadableStreamDefaultReader<Uint8Array>,
    controller: AbortController,
  ) => Promise<void>,
): Promise<void> {
  const listener = Yuzuko.listen({ hostname: "127.0.0.1", port: 0 });
  const served = (async () => {
    const connection = await listener.accept();
    const buffer = new Uint8Array(4096);
    await connection.read(buffer);
    await connection.write(
      new TextEncoder().encode(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n",
      ),
    );
    const next = await connection.read(buffer);
    connection.close();
    return next;
  })();
  const controller = new AbortController();
  const response = await fetch(`http://127.0.0.1:${listener.addr.port}/`, {
    signal: controller.signal,
  });
  const reader = response.body!.getReader();
  await reader.read();
  await end(reader, controller);
  assert(await served === null, "the connection stayed open");
  listener.close();
}

Yuzuko.test("canceling a response body closes the connection", async () => {
  await closesAfter((reader) => reader.cancel());
});

Yuzuko.test("aborting a fetch closes the connection", async () => {
  await closesAfter(async (reader, controller) => {
    const pending = reader.read();
    controller.abort();
    await pending.catch(() => {});
  });
});

Yuzuko.test("fetch uses an idle HTTP/1.1 connection again", async () => {
  const server = Yuzuko.serve(
    { hostname: "127.0.0.1", port: 0, onListen() {} },
    (request, info) => {
      const port = String(info.remoteAddr.port);
      const path = new URL(request.url).pathname;
      if (path === "/chunked") {
        return new Response(
          new ReadableStream({
            start(controller) {
              controller.enqueue(new TextEncoder().encode(port));
              controller.close();
            },
          }),
        );
      }
      if (path === "/close") {
        return new Response(port, { headers: { connection: "close" } });
      }
      return new Response(port);
    },
  );
  const origin = `http://127.0.0.1:${server.addr.port}`;
  const from = async (path: string, init?: RequestInit) => {
    return await (await fetch(origin + path, init)).text();
  };
  const same = (a: string, b: string, message: string) => {
    if (a !== b) throw new Error(`${message}: ${a} ${b}`);
  };
  const differ = (a: string, b: string, message: string) => {
    if (a === b) throw new Error(`${message}: ${a}`);
  };
  try {
    const first = await from("/");
    same(first, await from("/"), "a sized body");
    same(first, await from("/chunked"), "before a chunked body");
    same(first, await from("/"), "after a chunked body");
    // A request that must not be repeated dials for itself.
    differ(first, await from("/", { method: "POST", body: "x" }), "POST");

    const closing = await from("/close");
    differ(closing, await from("/"), "after Connection: close");

    // A connection is checked when it is dialed, so revoking drops it.
    const before = await from("/");
    await Yuzuko.permissions.revoke({ name: "net", host: "example.com" });
    differ(before, await from("/"), "after a revoke");
  } finally {
    await server.shutdown();
  }
});
