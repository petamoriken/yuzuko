function assert(value: unknown, message = "assertion failed"): asserts value {
  if (!value) {
    throw new Error(message);
  }
}

function equals(actual: unknown, expected: unknown) {
  const a = JSON.stringify(actual);
  const b = JSON.stringify(expected);
  assert(a === b, `${a} !== ${b}`);
}

const quiet = { port: 0, hostname: "127.0.0.1", onListen() {} };

function url(server: Yuzuko.HttpServer, path = "/") {
  return `http://127.0.0.1:${server.addr.port}${path}`;
}

Yuzuko.test("serve answers a request with what the handler returns", async () => {
  let peer = "";
  const server = Yuzuko.serve(quiet, async (request, info) => {
    peer = info.remoteAddr.hostname;
    const { pathname, search } = new URL(request.url);
    return new Response(
      JSON.stringify([
        request.method,
        pathname + search,
        request.headers.get("x-name"),
        request.clone().headers.get("cookie"),
        await request.text(),
      ]),
      { status: 201, headers: [["set-cookie", "a=1"], ["set-cookie", "b=2"]] },
    );
  });
  const response = await fetch(url(server, "/path?q=1"), {
    method: "POST",
    headers: { "x-name": "value" },
    body: "sent",
  });
  equals(response.status, 201);
  equals(response.headers.getSetCookie(), ["a=1", "b=2"]);
  equals(await response.json(), ["POST", "/path?q=1", "value", null, "sent"]);
  equals(peer, "127.0.0.1");
  await server.shutdown();
});

Yuzuko.test("serve streams bodies in both directions", async () => {
  const server = Yuzuko.serve(quiet, (request) => new Response(request.body));
  const large = new Uint8Array(3 * 1024 * 1024).fill(7);
  const response = await fetch(url(server), { method: "POST", body: large });
  const echoed = new Uint8Array(await response.arrayBuffer());
  equals(echoed.length, large.length);
  assert(echoed.every((byte) => byte === 7));
  await server.shutdown();
});

Yuzuko.test("serve cancels a streamed response when the client leaves", async () => {
  const cancelled = Promise.withResolvers<void>();
  const server = Yuzuko.serve(quiet, () =>
    new Response(
      new ReadableStream({
        start(controller) {
          controller.enqueue(new TextEncoder().encode("first"));
        },
        cancel() {
          cancelled.resolve();
        },
      }),
    ));
  const conn = await Yuzuko.connect({ port: server.addr.port });
  await conn.write(
    new TextEncoder().encode("GET / HTTP/1.1\r\nhost: a\r\n\r\n"),
  );
  await conn.read(new Uint8Array(1024));
  conn.close();
  await cancelled.promise;
  await server.shutdown();
});

Yuzuko.test("serve answers several requests on one connection", async () => {
  let count = 0;
  const server = Yuzuko.serve(quiet, () => new Response(`n${++count};`));
  const conn = await Yuzuko.connect({ port: server.addr.port });
  const decoder = new TextDecoder();
  const buffer = new Uint8Array(1024);
  for (const expected of ["n1;", "n2;"]) {
    await conn.write(
      new TextEncoder().encode("GET / HTTP/1.1\r\nhost: a\r\n\r\n"),
    );
    let text = "";
    while (!text.includes(expected)) {
      const read = await conn.read(buffer);
      assert(read !== null, "closed");
      text += decoder.decode(buffer.subarray(0, read));
    }
  }
  conn.close();
  await server.shutdown();
});

Yuzuko.test("serve passes a failure to onError", async () => {
  const seen: string[] = [];
  const server = Yuzuko.serve({
    ...quiet,
    onError(error) {
      seen.push((error as Error).name);
      return new Response("handled", { status: 503 });
    },
    handler(request) {
      if (request.url.endsWith("/throw")) {
        throw new RangeError("thrown");
      }
      return "not a response" as unknown as Response;
    },
  });
  for (const path of ["/throw", "/value"]) {
    const response = await fetch(url(server, path));
    equals([response.status, await response.text()], [503, "handled"]);
  }
  equals(seen, ["RangeError", "TypeError"]);
  await server.shutdown();
});

Yuzuko.test("serve stops on its signal after the requests in flight", async () => {
  const controller = new AbortController();
  const entered = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  let completed = false;
  const server = Yuzuko.serve(
    { ...quiet, signal: controller.signal },
    async (_request, info) => {
      info.completed.then(() => completed = true);
      entered.resolve();
      await release.promise;
      return new Response("late");
    },
  );
  const pending = fetch(url(server)).then((response) => response.text());
  await entered.promise;
  controller.abort();
  release.resolve();
  equals(await pending, "late");
  await server.finished;
  assert(completed);
  await fetch(url(server)).then(
    () => assert(false, "still listening"),
    () => {},
  );
});

async function readUntil(conn: Yuzuko.TcpConn, wanted: string) {
  const decoder = new TextDecoder("latin1");
  const buffer = new Uint8Array(4096);
  let text = "";
  while (!text.includes(wanted)) {
    const read = await conn.read(buffer);
    assert(read !== null, `closed after ${JSON.stringify(text)}`);
    text += decoder.decode(buffer.subarray(0, read));
  }
  return text;
}

Yuzuko.test("serve speaks cleartext HTTP/2 to a client that starts it", async () => {
  const server = Yuzuko.serve(
    quiet,
    (request) => new Response(`h2 ${new URL(request.url).host}`),
  );
  const conn = await Yuzuko.connect({ port: server.addr.port });
  const preface = new TextEncoder().encode("PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
  // An empty SETTINGS frame, then GET http://a/ on stream 1.
  const frames = [
    [0, 0, 0, 4, 0, 0, 0, 0, 0],
    [0, 0, 6, 1, 5, 0, 0, 0, 1, 0x82, 0x86, 0x84, 0x41, 1, 0x61],
  ].flat();
  await conn.write(new Uint8Array([...preface, ...frames]));
  await readUntil(conn, "h2 a");
  conn.close();
  await server.shutdown();
});

Yuzuko.test("serve sends no body for HEAD or 204", async () => {
  const server = Yuzuko.serve(quiet, (request) =>
    request.method === "HEAD"
      ? new Response("12345")
      : new Response(null, { status: 204, statusText: "Nothing Here" }));
  const head = await fetch(url(server), { method: "HEAD" });
  equals([head.headers.get("content-length"), await head.text()], ["5", ""]);
  const none = await fetch(url(server));
  equals([none.status, await none.text()], [204, ""]);
  await server.shutdown();
});

Yuzuko.test("serve answers before it reads the request body", async () => {
  const server = Yuzuko.serve(quiet, () => new Response("early"));
  const conn = await Yuzuko.connect({ port: server.addr.port });
  await conn.write(
    new TextEncoder().encode(
      "POST / HTTP/1.1\r\nhost: a\r\ncontent-length: 100000\r\n\r\npart",
    ),
  );
  await readUntil(conn, "early");
  await server.shutdown();
  conn.close();
});

Yuzuko.test("serve checks its arguments", () => {
  for (
    const call of [
      () => Yuzuko.serve({} as never),
      () =>
        Yuzuko.serve({ ...quiet, cert: "x" } as never, () => new Response()),
      () => Yuzuko.serve({ ...quiet, port: 70000 }, () => new Response()),
    ]
  ) {
    let name = "";
    try {
      call();
    } catch (error) {
      name = (error as Error).name;
    }
    equals(name, "TypeError");
  }
});

Yuzuko.test("serve runs in a dedicated worker", async () => {
  const worker = new Worker(
    new URL("../workers/serve.js", import.meta.url),
    { type: "module" },
  );
  const message = () =>
    new Promise((resolve) => worker.onmessage = (event) => resolve(event.data));
  const port = await message();
  const response = await fetch(`http://127.0.0.1:${port}/`);
  equals(await response.text(), "in worker");
  const stopped = message();
  worker.postMessage("stop");
  equals(await stopped, "stopped");
});

Yuzuko.test("serve keeps answering after unref and ref", async () => {
  const server = Yuzuko.serve(quiet, () => new Response("back"));
  server.unref();
  server.ref();
  equals(await (await fetch(url(server))).text(), "back");
  await server.shutdown();
  await server.shutdown();
});

Yuzuko.test("upgradeWebSocket talks to a WebSocket", async () => {
  const closed = Promise.withResolvers<[number, string]>();
  const server = Yuzuko.serve(quiet, (request) => {
    const { socket, response } = Yuzuko.upgradeWebSocket(request, {
      protocol: "echo",
    });
    socket.binaryType = "arraybuffer";
    socket.onopen = () => socket.send("ready");
    socket.onmessage = (event) => socket.send(event.data);
    socket.onclose = (event) => closed.resolve([event.code, event.reason]);
    return response;
  });
  const client = new WebSocket(`ws://127.0.0.1:${server.addr.port}/`, "echo");
  client.binaryType = "arraybuffer";
  const message = () =>
    new Promise<MessageEvent>((resolve) => client.onmessage = resolve);
  equals((await message()).data, "ready");
  equals(client.protocol, "echo");
  client.send("text ✓");
  equals((await message()).data, "text ✓");
  const large = new Uint8Array(200_000).fill(3);
  client.send(large);
  const echoed = new Uint8Array((await message()).data);
  equals(echoed.length, large.length);
  assert(echoed.every((byte) => byte === 3));
  client.close(4000, "bye");
  equals(await closed.promise, [4000, "bye"]);
  await server.shutdown();
});

Yuzuko.test("an open WebSocket outlives the server's shutdown", async () => {
  const sockets: WebSocket[] = [];
  const server = Yuzuko.serve(quiet, (request) => {
    const { socket, response } = Yuzuko.upgradeWebSocket(request);
    socket.onmessage = (event) => socket.send(`still ${event.data}`);
    sockets.push(socket);
    return response;
  });
  const client = new WebSocket(`ws://127.0.0.1:${server.addr.port}/`);
  await new Promise((resolve) => client.onopen = resolve);
  await server.shutdown();
  client.send("here");
  const event = await new Promise<MessageEvent>((resolve) =>
    client.onmessage = resolve
  );
  equals(event.data, "still here");
  const gone = new Promise((resolve) => client.onclose = resolve);
  sockets[0]!.close();
  await gone;
});

Yuzuko.test("upgradeWebSocket refuses what is not a handshake", async () => {
  const names: string[] = [];
  const attempt = (call: () => unknown) => {
    try {
      call();
      names.push("none");
    } catch (error) {
      names.push((error as Error).name);
    }
  };
  const server = Yuzuko.serve(quiet, (request) => {
    attempt(() => Yuzuko.upgradeWebSocket(request));
    return new Response();
  });
  await fetch(url(server));
  attempt(() => Yuzuko.upgradeWebSocket(new Request("http://a/")));
  equals(names, ["TypeError", "TypeError"]);
  await server.shutdown();
});

Yuzuko.test("serve aborts request.signal when the client leaves", async () => {
  const entered = Promise.withResolvers<void>();
  const aborted = Promise.withResolvers<string>();
  let completed = false;
  const server = Yuzuko.serve(quiet, async (request, info) => {
    info.completed.then(() => completed = true);
    request.signal.onabort = () => aborted.resolve(request.signal.reason.name);
    entered.resolve();
    await aborted.promise;
    return new Response("nobody reads this");
  });
  const conn = await Yuzuko.connect({ port: server.addr.port });
  await conn.write(
    new TextEncoder().encode("GET / HTTP/1.1\r\nhost: a\r\n\r\n"),
  );
  await entered.promise;
  conn.close();
  equals(await aborted.promise, "AbortError");
  await server.shutdown();
  assert(completed);
});

Yuzuko.test("serve leaves request.signal alone when the response is sent", async () => {
  const seen: AbortSignal[] = [];
  const finished: Promise<void>[] = [];
  const server = Yuzuko.serve(quiet, (request, info) => {
    seen.push(request.signal);
    finished.push(info.completed);
    const path = new URL(request.url).pathname;
    if (path === "/stream") {
      return new Response(new Blob(["streamed"]).stream());
    }
    if (path === "/length") {
      return new Response(new Blob(["12345"]).stream(), {
        headers: { "content-length": "5" },
      });
    }
    return new Response(path === "/empty" ? null : "full");
  });
  for (const path of ["/", "/empty", "/stream", "/length"]) {
    await (await fetch(url(server, path))).text();
  }
  await (await fetch(url(server), { method: "HEAD" })).text();
  await server.shutdown();
  await Promise.all(finished);
  equals(seen.map((signal) => signal.aborted), [
    false,
    false,
    false,
    false,
    false,
  ]);
});

Yuzuko.test("upgradeWebSocket pings a quiet client and then drops it", async () => {
  const closed = Promise.withResolvers<number>();
  const server = Yuzuko.serve(quiet, (request) => {
    const { socket, response } = Yuzuko.upgradeWebSocket(request, {
      idleTimeout: 0.2,
    });
    socket.onclose = (event) => closed.resolve(event.code);
    return response;
  });
  const conn = await Yuzuko.connect({ port: server.addr.port });
  await conn.write(
    new TextEncoder().encode(
      "GET / HTTP/1.1\r\nhost: a\r\nupgrade: websocket\r\n"
        + "connection: upgrade\r\nsec-websocket-version: 13\r\n"
        + "sec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
    ),
  );
  // An unmasked, empty ping. The decoder is windows-1252, where 0x89 is "‰".
  await readUntil(conn, "‰\x00");
  equals(await closed.promise, 1006);
  conn.close();
  await server.shutdown();
});

Yuzuko.test("serve rejects a certificate or key that is not PEM", () => {
  const cert = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----";
  for (const tls of [{ cert, key: "x" }, { cert: "x", key: 1 as never }]) {
    let name = "";
    try {
      Yuzuko.serve({ ...quiet, ...tls }, () => new Response());
    } catch (error) {
      name = (error as Error).name;
    }
    equals(name, "TypeError");
  }
});

Yuzuko.test("serve needs cert and key for http3", () => {
  let message = "";
  try {
    Yuzuko.serve({ ...quiet, http3: true }, () => new Response());
  } catch (error) {
    message = `${(error as Error).name}: ${(error as Error).message}`;
  }
  equals(message, "TypeError: http3 needs cert and key.");
});

Yuzuko.test("a fetched response can be passed on after decoding", async () => {
  const text = "hello hello ".repeat(100);
  const gzipped = new Uint8Array(
    await new Response(
      new Blob([text]).stream().pipeThrough(new CompressionStream("gzip")),
    ).arrayBuffer(),
  );
  const origin = Yuzuko.serve(
    quiet,
    () => new Response(gzipped, { headers: { "content-encoding": "gzip" } }),
  );
  const proxy = Yuzuko.serve(quiet, () => fetch(url(origin)));
  try {
    const direct = await fetch(url(origin));
    equals(direct.headers.get("content-encoding"), "gzip");
    equals(direct.headers.get("content-length"), `${gzipped.length}`);
    equals(await direct.text(), text);
    const passed = await fetch(url(proxy));
    equals(passed.headers.get("content-encoding"), null);
    equals(await passed.text(), text);
  } finally {
    await proxy.shutdown();
    await origin.shutdown();
  }
});

Yuzuko.test("fetch sends the default headers, with or without options", async () => {
  const server = Yuzuko.serve(
    quiet,
    (request) => Response.json(Object.fromEntries(request.headers)),
  );
  try {
    for (const init of [undefined, {}]) {
      const sent = await (await fetch(url(server), init)).json();
      equals(sent.accept, "*/*");
      equals(sent["accept-language"], "*");
      equals(sent["accept-encoding"], "gzip, deflate, br, zstd");
      equals(sent["user-agent"], navigator.userAgent);
    }
    const chosen = await (await fetch(url(server), {
      headers: { "user-agent": "mine", range: "bytes=0-" },
    })).json();
    equals(chosen["user-agent"], "mine");
    equals(chosen["accept-encoding"], "identity");
  } finally {
    await server.shutdown();
  }
});

Yuzuko.test("a Request reports the members Deno reports", () => {
  const plain = new Request("http://a.test/");
  equals(
    [
      plain.mode,
      plain.credentials,
      plain.referrer,
      plain.referrerPolicy,
      plain.integrity,
      plain.keepalive,
      plain.cache,
    ],
    ["cors", "same-origin", "about:client", "", "", false, "default"],
  );
  const set = new Request("http://a.test/", {
    mode: "no-cors",
    credentials: "omit",
    referrer: "http://b.test/",
    referrerPolicy: "origin",
    keepalive: true,
    cache: "reload",
  });
  const copy = new Request(set).clone();
  equals(
    [
      copy.mode,
      copy.credentials,
      copy.referrer,
      copy.referrerPolicy,
      copy.keepalive,
      copy.cache,
    ],
    ["no-cors", "omit", "http://b.test/", "origin", true, "reload"],
  );
  let name = "";
  try {
    new Request("http://a.test/", { mode: "navigate" });
  } catch (error) {
    name = (error as Error).name;
  }
  equals(name, "TypeError");
});

Yuzuko.test("fetch checks the integrity of a response", async () => {
  const server = Yuzuko.serve(
    { port: 0, hostname: "127.0.0.1", onListen() {} },
    () => new Response("body"),
  );
  const { port } = server.addr as { port: number };
  const url = `http://127.0.0.1:${port}/`;
  const digest = async (algorithm: string) => {
    const bytes = new TextEncoder().encode("body");
    const hash = await crypto.subtle.digest(algorithm, bytes);
    return btoa(String.fromCharCode(...new Uint8Array(hash)));
  };
  const sha256 = `sha256-${await digest("SHA-256")}`;
  const sha512 = `sha512-${await digest("SHA-512")}`;
  const outcome = async (input: string | Request, integrity?: string) => {
    try {
      const response = await fetch(
        input,
        integrity ? { integrity } : undefined,
      );
      return await response.text();
    } catch (error) {
      return (error as Error).name;
    }
  };
  for (const target of [url, "data:,body"]) {
    equals(
      [
        await outcome(target, sha256),
        await outcome(target, sha512),
        await outcome(target, "sha256-AAAA"),
        // The strongest algorithm decides.
        await outcome(target, `${sha256} sha512-AAAA`),
        // Nothing this runtime knows asks for nothing.
        await outcome(target, "md5-AAAA"),
      ],
      ["body", "body", "TypeError", "TypeError", "body"],
    );
  }
  const request = new Request(url, { integrity: "sha256-AAAA" });
  equals(
    [request.integrity, await outcome(request)],
    ["sha256-AAAA", "TypeError"],
  );
  await server.shutdown();
});
