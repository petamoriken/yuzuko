function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function throws(body: () => unknown): string {
  try {
    body();
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
  throw new Error("did not throw");
}

async function rejects(body: () => Promise<unknown>): Promise<string> {
  try {
    await body();
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
  throw new Error("did not reject");
}

function hiding(constructor: Function, body: () => void): void {
  Object.defineProperty(constructor, Symbol.hasInstance, {
    configurable: true,
    value() {
      return false;
    },
  });
  try {
    body();
  } finally {
    Reflect.deleteProperty(constructor, Symbol.hasInstance);
  }
}

function claiming(constructor: Function, body: () => void): void {
  Object.defineProperty(constructor, Symbol.hasInstance, {
    configurable: true,
    value() {
      return true;
    },
  });
  try {
    body();
  } finally {
    Reflect.deleteProperty(constructor, Symbol.hasInstance);
  }
}

function reportedMessage(value: unknown): string {
  let message = "missing";
  let ran = false;
  const onError = (event: Event) => {
    event.preventDefault();
    ran = true;
    message = event instanceof ErrorEvent ? event.message : "not-error";
  };
  globalThis.addEventListener("error", onError);
  try {
    reportError(value);
  } finally {
    globalThis.removeEventListener("error", onError);
  }
  assert(ran, "error event");
  return message;
}

Yuzuko.test("a file URL is the host brand", () => {
  const url = new URL(import.meta.url);
  hiding(URL, () => {
    assert(Yuzuko.statSync(url).isFile === true, "stat");
  });
  const bare = new URL(import.meta.url);
  Object.setPrototypeOf(bare, null);
  assert(Yuzuko.statSync(bare).isFile === true, "null prototype");
  const shadowed = new URL(import.meta.url);
  Object.defineProperty(shadowed, "href", {
    value: "https://example.test/",
  });
  assert(Yuzuko.statSync(shadowed).isFile === true, "own href");
  const symbols = Object.getOwnPropertySymbols(new URL(import.meta.url));
  const copied: Record<symbol, unknown> = {};
  for (const symbol of symbols) {
    Object.defineProperty(copied, symbol, { value: true });
  }
  assert(
    throws(() =>
      // @ts-expect-error A symbol map is not a path.
      Yuzuko.statSync(copied)
    ) === "The path must be a string or a file URL.",
    "copied symbols",
  );
  const descriptor = Object.getOwnPropertyDescriptor(URL.prototype, "href");
  Object.defineProperty(URL.prototype, "href", {
    configurable: true,
    get() {
      return "https://example.test/";
    },
  });
  try {
    assert(Yuzuko.statSync(url).isFile === true, "replaced getter");
  } finally {
    Object.defineProperty(URL.prototype, "href", descriptor!);
  }
  claiming(URL, () => {
    assert(
      throws(() =>
        // @ts-expect-error An own href is not a URL.
        Yuzuko.statSync({ href: import.meta.url })
      ) === "The path must be a string or a file URL.",
      "impostor",
    );
  });
  assert(
    throws(() => Yuzuko.chdir(Object.create(URL.prototype)))
      === "The path must be a string or a file URL.",
    "chdir",
  );
});

Yuzuko.test("spawn accepts only a host AbortSignal", () => {
  const controller = new AbortController();
  controller.abort();
  hiding(AbortSignal, () => {
    const message = throws(() =>
      Yuzuko.spawn("true", { signal: controller.signal })
    );
    assert(message === "The signal has already been aborted.", message);
  });
  assert(
    throws(() =>
      Yuzuko.spawn("true", { signal: Object.create(AbortSignal.prototype) })
    ) === "The signal must be an AbortSignal.",
    "prototype",
  );
  claiming(AbortSignal, () => {
    assert(
      throws(() =>
        Yuzuko.spawn("true", {
          // @ts-expect-error An own aborted flag is not an AbortSignal.
          signal: { aborted: true },
        })
      ) === "The signal must be an AbortSignal.",
      "hasInstance",
    );
  });
  const bareSignal = controller.signal;
  Object.setPrototypeOf(bareSignal, null);
  assert(
    throws(() => Yuzuko.spawn("true", { signal: bareSignal }))
      === "The signal has already been aborted.",
    "null prototype",
  );
});

Yuzuko.test("pipeTo accepts only a host AbortSignal", async () => {
  const signal = new AbortController().signal;
  await hidingAsync(AbortSignal, async () => {
    await new ReadableStream({
      start(controller) {
        controller.close();
      },
    }).pipeTo(new WritableStream(), { signal });
  });
  const prototype = await rejects(() =>
    new ReadableStream().pipeTo(new WritableStream(), {
      signal: Object.create(AbortSignal.prototype),
    })
  );
  assert(prototype === "The signal is not an AbortSignal", prototype);
  const bare = new AbortController().signal;
  Object.setPrototypeOf(bare, null);
  const missing = await rejects(() =>
    new ReadableStream({
      start(controller) {
        controller.close();
      },
    }).pipeTo(new WritableStream(), { signal: bare })
  );
  assert(missing !== "The signal is not an AbortSignal", missing);
  assert(missing.includes("addEventListener"), missing);
});

function hidingAsync(
  constructor: Function,
  body: () => Promise<void>,
): Promise<void> {
  Object.defineProperty(constructor, Symbol.hasInstance, {
    configurable: true,
    value() {
      return false;
    },
  });
  return body().finally(() => {
    Reflect.deleteProperty(constructor, Symbol.hasInstance);
  });
}

Yuzuko.test("ImageDecoder accepts only a host ReadableStream", async () => {
  assert(
    throws(() =>
      new ImageDecoder({
        type: "image/png",
        data: Object.create(ReadableStream.prototype),
      })
    ) === "data is not a BufferSource or ReadableStream",
    "prototype",
  );
  claiming(ReadableStream, () => {
    assert(
      throws(() =>
        new ImageDecoder({
          type: "image/png",
          // @ts-expect-error An empty object is not image data.
          data: {},
        })
      ) === "data is not a BufferSource or ReadableStream",
      "hasInstance",
    );
  });
  const opened = await streamFailure(false);
  assert(opened !== "data is not a BufferSource or ReadableStream", opened);
  const bare = await streamFailure(true);
  assert(bare !== "data is not a BufferSource or ReadableStream", bare);
});

async function streamFailure(stripPrototype: boolean): Promise<string> {
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.close();
    },
  });
  if (stripPrototype) {
    Object.setPrototypeOf(stream, null);
  }
  let decoder: ImageDecoder;
  if (stripPrototype) {
    decoder = new ImageDecoder({ type: "image/png", data: stream });
  } else {
    hiding(ReadableStream, () => {
      decoder = new ImageDecoder({ type: "image/png", data: stream });
    });
  }
  const message = (error: unknown) =>
    error instanceof Error ? error.message : String(error);
  const completed = decoder!.completed.then(() => "", message);
  const ready = decoder!.tracks.ready.then(() => "", message);
  return (await completed) || (await ready);
}

Yuzuko.test("Touch and clipboard data use the host brand", () => {
  const target = new EventTarget();
  hiding(EventTarget, () => {
    assert(new Touch({ identifier: 1, target }).target === target, "touch");
  });
  Object.setPrototypeOf(target, null);
  assert(new Touch({ identifier: 1, target }).target === target, "null target");
  const signal = new AbortController().signal;
  assert(
    new Touch({ identifier: 1, target: signal }).target === signal,
    "subclass",
  );
  assert(
    throws(() => new Touch({ identifier: 1, target: globalThis }))
      === "The provided value is not of type 'EventTarget'.",
    "global",
  );
  assert(
    throws(() =>
      new Touch({
        identifier: 1,
        target: Object.create(EventTarget.prototype),
      })
    ) === "The provided value is not of type 'EventTarget'.",
    "touch impostor",
  );
  const data = new DataTransfer();
  hiding(DataTransfer, () => {
    assert(
      new ClipboardEvent("copy", { clipboardData: data }).clipboardData
        === data,
      "clipboard",
    );
    assert(
      new DragEvent("drag", { dataTransfer: data }).dataTransfer === data,
      "drag",
    );
  });
  Object.setPrototypeOf(data, null);
  assert(
    new ClipboardEvent("copy", { clipboardData: data }).clipboardData === data,
    "null clipboard",
  );
  assert(
    new DragEvent("drag", { dataTransfer: data }).dataTransfer === data,
    "null drag",
  );
  const impostor = Object.create(DataTransfer.prototype);
  assert(
    throws(() => new ClipboardEvent("copy", { clipboardData: impostor }))
      === "clipboardData is not a DataTransfer",
    "clipboard impostor",
  );
  assert(
    throws(() => new DragEvent("drag", { dataTransfer: impostor }))
      === "The provided value is not of type 'DataTransfer'.",
    "drag impostor",
  );
});

Yuzuko.test("autoUpdate accepts a host URL", async () => {
  await hidingAsync(URL, async () => {
    await Yuzuko.autoUpdate({ url: new URL("https://example.test/feed") });
  });
  const owned = new URL("https://example.test/feed");
  Object.setPrototypeOf(owned, null);
  Object.defineProperty(owned, "href", { value: "not a url" });
  await Yuzuko.autoUpdate({ url: owned });
  claiming(URL, () => {
    assert(
      throws(() =>
        Yuzuko.autoUpdate({
          // @ts-expect-error An own href is not a URL.
          url: { href: "https://example.test/feed" },
        })
      ) === "url must be an absolute http or https URL.",
      "impostor",
    );
  });
});

Yuzuko.test("URLPattern uses the URL host brand", () => {
  const pattern = new URLPattern({ pathname: "/files/*" });
  const url = new URL("https://example.test/files/a");
  Object.defineProperty(url, "pathname", { value: "/nope" });
  Object.defineProperty(url, Symbol.toStringTag, { value: "nope" });
  const matched = pattern.exec(url);
  assert(matched !== null, "real url");
  assert(matched!.pathname.input === "/files/a", matched!.pathname.input);
  const fake = { pathname: "/files/a" };
  Object.defineProperty(fake, Symbol.toStringTag, { value: "URL" });
  const asInit = pattern.exec(fake);
  assert(asInit !== null, "tag");
  assert(asInit!.pathname.input === "/files/a", "init");
});

Yuzuko.test("reportError reads message only for an error brand", () => {
  const exception = new DOMException("boom", "NotFoundError");
  hiding(DOMException, () => {
    assert(reportedMessage(exception) === "boom", "dom");
    const pipeline = new GPUPipelineError("pipe", { reason: "validation" });
    assert(reportedMessage(pipeline) === "pipe", "pipeline");
  });
  const bare = new DOMException("bare", "NotFoundError");
  Object.setPrototypeOf(bare, null);
  assert(reportedMessage(bare) === "bare", "null dom");
  const socket = new WebSocketError("socket down");
  Object.setPrototypeOf(socket, null);
  hiding(WebSocketError, () => {
    assert(reportedMessage(socket) === "socket down", "socket");
  });
  const quota = new QuotaExceededError("too big");
  Object.setPrototypeOf(quota, null);
  assert(reportedMessage(quota) === "too big", "quota");
  let read = false;
  const plain = {};
  Object.defineProperty(plain, "message", {
    get() {
      read = true;
      throw new Error("getter");
    },
  });
  assert(reportedMessage(plain) === "[object Object]", "plain");
  assert(read === false, "getter ran");
});
