// A dropped file keeps its bytes on disk. Reading them leaves the event loop
// running: a timer set before the call fires before the promise settles.

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

// Large enough that reading it outlasts a turn of the event loop.
const SIZE = 8 * 1024 * 1024;

function pattern(length: number): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(length);
  for (let index = 0; index < length; index++) {
    bytes[index] = 97 + index % 26;
  }
  return bytes;
}

async function timerFirst<T>(work: () => Promise<T>): Promise<T> {
  let fired = false;
  setTimeout(() => fired = true, 0);
  const value = await work();
  assert(fired, "the call blocked the event loop");
  return value;
}

/** Drops a new file of `SIZE` bytes onto a window and returns its `File`. */
async function withDroppedFile(
  run: (file: File, path: string) => Promise<void>,
): Promise<void> {
  const root = Yuzuko.makeTempDirSync({ prefix: "yuzuko-body-" });
  const path = `${root}${Yuzuko.build.os === "windows" ? "\\" : "/"}a.txt`;
  Yuzuko.writeFileSync(path, pattern(SIZE));
  const window = new Yuzuko.Window({ width: 80, height: 60, title: "body" });
  try {
    let file: File | undefined;
    window.addEventListener("drop", (event) => {
      event.preventDefault();
      file = event.dataTransfer?.files[0];
    });
    Yuzuko.__test.inject(window, [{ kind: "filedrop", paths: [path] }]);
    assert(file !== undefined, "no dropped file");
    await run(file, path);
  } finally {
    window.close();
    Yuzuko.removeSync(root, { recursive: true });
  }
}

function same(bytes: Uint8Array, start = 0): boolean {
  return bytes.every((value, index) => value === 97 + (start + index) % 26);
}

Yuzuko.test("a dropped file is read off the thread", async () => {
  await withDroppedFile(async (file) => {
    const buffer = await timerFirst(() => file.arrayBuffer());
    assert(
      buffer.byteLength === SIZE && same(new Uint8Array(buffer)),
      "buffer",
    );
    const bytes = await timerFirst(() => file.slice(3, 9).bytes());
    assert(bytes.length === 6 && same(bytes, 3), "bytes");
    const text = await timerFirst(() => file.text());
    assert(text.length === SIZE && text.startsWith("abc"), "text");
  });
});

Yuzuko.test("a dropped file streams in chunks", async () => {
  await withDroppedFile(async (file) => {
    const sizes: number[] = [];
    let total = 0;
    await timerFirst(async () => {
      for await (const chunk of file.stream()) {
        assert(same(chunk, total), "chunk");
        total += chunk.length;
        sizes.push(chunk.length);
      }
    });
    assert(total === SIZE, `${total}`);
    assert(sizes.length > 1 && Math.max(...sizes) <= 65536, `${sizes.length}`);

    const [left, right] = file.stream().tee();
    const read = await Promise.all([
      new Response(left).bytes(),
      new Response(right).bytes(),
    ]);
    assert(read.every((bytes) => bytes.length === SIZE && same(bytes)), "tee");

    const reader = file.stream().getReader({ mode: "byob" });
    const view = await reader.read(new Uint8Array(10));
    assert(view.value !== undefined && same(view.value), "byob");
    await reader.cancel();

    let decoded = "";
    await timerFirst(async () => {
      for await (const part of file.textStream()) {
        decoded += part;
      }
    });
    assert(decoded.length === SIZE, `${decoded.length}`);
  });
});

Yuzuko.test("FileReader reads a dropped file off the thread", async () => {
  await withDroppedFile(async (file) => {
    const reader = new FileReader();
    const events: string[] = [];
    for (const name of ["loadstart", "progress", "load", "loadend"]) {
      reader.addEventListener(name, () => events.push(name));
    }
    await timerFirst(() =>
      new Promise<void>((resolve) => {
        reader.onloadend = () => resolve();
        reader.readAsText(file);
        assert(reader.readyState === FileReader.LOADING, "state");
      })
    );
    assert((reader.result as string).length === SIZE, "result");
    assert(events.join() === "loadstart,progress,load,loadend", events.join());
  });
});

Yuzuko.test("an unreadable file fails each read", async () => {
  await withDroppedFile(async (file, path) => {
    Yuzuko.removeSync(path);
    const failed = await file.arrayBuffer().then(() => "", (error) => {
      return (error as Error).message;
    });
    assert(failed === "The blob could not be read", failed);
    const reader = new FileReader();
    await new Promise<void>((resolve) => {
      reader.onloadend = () => resolve();
      reader.readAsArrayBuffer(file);
    });
    assert(reader.error?.name === "NotReadableError", `${reader.error?.name}`);
    assert(reader.result === null, "result");
    const stream = await new Response(file.stream()).bytes().then(
      () => false,
      () => true,
    );
    assert(stream, "stream");
    const body = await new Response(file).text().then(() => false, () => true);
    assert(body, "body");
  });
});

Yuzuko.test("bodies made from a dropped file read it when consumed", async () => {
  await withDroppedFile(async (file) => {
    const response = new Response(file);
    assert(response.body !== null, "body");
    const bytes = await timerFirst(() => response.bytes());
    assert(bytes.length === SIZE && same(bytes), "response");
    assert(response.bodyUsed, "used");

    const request = new Request("http://127.0.0.1/", {
      method: "POST",
      body: file,
    });
    const text = await timerFirst(() => request.text());
    assert(text.length === SIZE, "request");

    const form = new FormData();
    form.append("file", file);
    form.append("after", "x");
    const posted = await timerFirst(() =>
      new Response(form).formData() as Promise<FormData>
    );
    const part = posted.get("file");
    assert(part instanceof File && part.size === SIZE, "form part");
    assert(posted.get("after") === "x", "form text");

    const cache = await caches.open("file-body");
    await timerFirst(() =>
      cache.put("http://127.0.0.1/file", new Response(file))
    );
    const hit = await cache.match("http://127.0.0.1/file");
    assert((await hit!.arrayBuffer()).byteLength === SIZE, "cached");
    await caches.delete("file-body");
  });
});

Yuzuko.test("a clipboard item reads a dropped file when it is used", async () => {
  await withDroppedFile(async (file) => {
    const window = new Yuzuko.Window({ width: 80, height: 60, title: "clip" });
    try {
      Yuzuko.__test.inject(window, [
        { kind: "focus" },
        { kind: "pointer", type: "pointerdown", x: 4, y: 6, button: 0 },
        { kind: "pointer", type: "pointerup", x: 4, y: 6, button: 0 },
      ]);
      const part = file.slice(0, 16, "text/plain");
      const item = new ClipboardItem({ "text/plain": part });
      const blob = await item.getType("text/plain");
      assert(await blob.text() === "abcdefghijklmnop", "getType");
      await navigator.clipboard.write([item]);
      const text = await navigator.clipboard.readText();
      assert(text === "abcdefghijklmnop", text);
    } finally {
      window.close();
    }
  });
});

Yuzuko.test("createImageBitmap reads a dropped image off the thread", async () => {
  const root = Yuzuko.makeTempDirSync({ prefix: "yuzuko-image-" });
  const path = `${root}${Yuzuko.build.os === "windows" ? "\\" : "/"}a.png`;
  const canvas = new OffscreenCanvas(64, 32);
  const context = canvas.getContext("2d")!;
  context.fillStyle = "#f00";
  context.fillRect(0, 0, 64, 32);
  const encoded = await canvas.convertToBlob();
  Yuzuko.writeFileSync(path, await encoded.bytes());
  const window = new Yuzuko.Window({ width: 80, height: 60, title: "image" });
  try {
    let file: File | undefined;
    window.addEventListener("drop", (event) => {
      event.preventDefault();
      file = event.dataTransfer?.files[0];
    });
    Yuzuko.__test.inject(window, [{ kind: "filedrop", paths: [path] }]);
    const dropped = file!;
    const bitmap = await timerFirst(() => createImageBitmap(dropped));
    assert(bitmap.width === 64 && bitmap.height === 32, `${bitmap.width}`);
    Yuzuko.removeSync(path);
    const failed = await createImageBitmap(dropped).then(
      () => "",
      (error) => (error as DOMException).name,
    );
    assert(failed === "NotReadableError", failed);
  } finally {
    window.close();
    Yuzuko.removeSync(root, { recursive: true });
  }
});

/** Accepts one connection and returns the bytes of each request it reads. */
async function receive(
  conn: Yuzuko.TcpConn,
  done: (received: Uint8Array) => boolean,
): Promise<Uint8Array> {
  let received = new Uint8Array(0);
  const chunk = new Uint8Array(65536);
  while (!done(received)) {
    const count = await conn.read(chunk);
    assert(count !== null, "closed early");
    const next = new Uint8Array(received.length + count);
    next.set(received);
    next.set(chunk.subarray(0, count), received.length);
    received = next;
  }
  return received;
}

async function writeText(conn: Yuzuko.TcpConn, text: string) {
  let bytes = new TextEncoder().encode(text);
  while (bytes.length > 0) {
    bytes = bytes.subarray(await conn.write(bytes));
  }
}

function headerEnd(bytes: Uint8Array): number {
  for (let index = 0; index + 4 <= bytes.length; index++) {
    if (
      bytes[index] === 13 && bytes[index + 1] === 10 && bytes[index + 2] === 13
      && bytes[index + 3] === 10
    ) {
      return index + 4;
    }
  }
  return -1;
}

Yuzuko.test("fetch and XMLHttpRequest send a dropped file", async () => {
  await withDroppedFile(async (file) => {
    const listener = Yuzuko.listen({ port: 0, hostname: "127.0.0.1" });
    const url = `http://127.0.0.1:${listener.addr.port}/`;
    const serve = async () => {
      const conn = await listener.accept();
      const all = await receive(conn, (bytes) => {
        const head = headerEnd(bytes);
        return head >= 0 && bytes.length - head >= SIZE;
      });
      await writeText(
        conn,
        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
      );
      conn.close();
      const body = all.subarray(headerEnd(all));
      assert(body.length === SIZE && same(body), "sent body");
    };
    try {
      await Promise.all([serve(), fetch(url, { method: "POST", body: file })]);
      await Promise.all([
        serve(),
        fetch(new Request(url, { method: "POST", body: file })),
      ]);
      await Promise.all([
        serve(),
        new Promise<void>((resolve, reject) => {
          const xhr = new XMLHttpRequest();
          xhr.onload = () => resolve();
          xhr.onerror = () => reject(new Error("xhr failed"));
          xhr.open("POST", url);
          xhr.send(file);
        }),
      ]);
    } finally {
      listener.close();
    }
  });
});

Yuzuko.test("WebSocket sends a dropped file in order", async () => {
  await withDroppedFile(async (file) => {
    const listener = Yuzuko.listen({ port: 0, hostname: "127.0.0.1" });
    const serve = async () => {
      const conn = await listener.accept();
      const head = await receive(conn, (bytes) => headerEnd(bytes) >= 0);
      const key = /sec-websocket-key: *(\S+)/i.exec(
        new TextDecoder().decode(head),
      )![1]!;
      const digest = await crypto.subtle.digest(
        "SHA-1",
        new TextEncoder().encode(`${key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`),
      );
      const accept = btoa(String.fromCharCode(...new Uint8Array(digest)));
      await writeText(
        conn,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
          + `Connection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`,
      );
      // A masked binary frame with a 64-bit length, then a text frame.
      const binary = 2 + 8 + 4 + SIZE;
      const frames = await receive(
        conn,
        (bytes) => bytes.length >= binary + 2 + 4 + 5,
      );
      assert(frames[0] === 0x82, `binary first ${frames[0]}`);
      assert(frames[binary] === 0x81, `then text ${frames[binary]}`);
      const mask = frames.subarray(10, 14);
      const payload = frames.slice(14, binary);
      for (let index = 0; index < payload.length; index++) {
        payload[index]! ^= mask[index % 4]!;
      }
      assert(same(payload), "payload");
      conn.close();
    };
    try {
      const served = serve();
      const socket = new WebSocket(`ws://127.0.0.1:${listener.addr.port}/`);
      socket.onopen = () => {
        socket.send(file);
        assert(socket.bufferedAmount === SIZE, `${socket.bufferedAmount}`);
        socket.send("after");
      };
      await served;
    } finally {
      listener.close();
    }
  });
});
