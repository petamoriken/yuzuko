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
