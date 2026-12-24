function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

async function withServer(run: (origin: string) => Promise<void>) {
  const worker = new Worker(
    new URL("../workers/xhr_stall.js", import.meta.url),
    { type: "module" },
  );
  try {
    const port = await new Promise<number>((resolve, reject) => {
      worker.onmessage = (event) => resolve(event.data);
      worker.onerror = (event) => reject(new Error(event.message));
    });
    await run(`http://127.0.0.1:${port}`);
  } finally {
    worker.terminate();
  }
}

function load(url: string, type: XMLHttpRequestResponseType) {
  return new Promise<XMLHttpRequest>((resolve) => {
    const xhr = new XMLHttpRequest();
    xhr.responseType = type;
    xhr.onloadend = () => resolve(xhr);
    xhr.open("GET", url);
    xhr.send();
  });
}

function throwsInvalidState(run: () => void): boolean {
  try {
    run();
  } catch (error) {
    return error instanceof DOMException && error.name === "InvalidStateError";
  }
  return false;
}

Yuzuko.test("XHR response follows responseType", async () => {
  const data = "data:application/json,%7B%22a%22%3A1%7D";

  const json = await load(data, "json");
  assert(json.response.a === 1, "json");
  assert(json.response === json.response, "same object");
  assert(throwsInvalidState(() => json.responseText), "responseText");
  assert(throwsInvalidState(() => json.responseType = "text"), "done");

  const buffer = await load(data, "arraybuffer");
  assert(buffer.response instanceof ArrayBuffer, "arraybuffer");
  assert(buffer.response.byteLength === 7, "length");

  const blob = await load(data, "blob");
  assert(blob.response instanceof Blob, "blob");
  assert(blob.response.type === "application/json", blob.response.type);

  const text = await load(data, "");
  assert(text.response === "{\"a\":1}", text.response);

  const bad = await load("data:text/plain,nope", "json");
  assert(bad.response === null, "invalid json");

  const unknown = URL.createObjectURL(new Blob(["x"]));
  URL.revokeObjectURL(unknown);
  const failed = await load(unknown, "arraybuffer");
  assert(failed.response === null, "failure");

  const ignored = new XMLHttpRequest();
  ignored.responseType = "document";
  assert(String(ignored.responseType) === "", "document");
  assert(ignored.response === "", "unsent");
});

function settle(url: string, timeout: number) {
  return new Promise<{ type: string; text: string; status: number }>(
    (resolve) => {
      const xhr = new XMLHttpRequest();
      for (const type of ["load", "error", "timeout", "abort"]) {
        xhr.addEventListener(type, () => {
          resolve({ type, text: xhr.responseText, status: xhr.status });
        });
      }
      xhr.open("GET", url);
      xhr.timeout = timeout;
      xhr.send();
    },
  );
}

Yuzuko.test(
  "XMLHttpRequest waits for a body that stalls past five seconds",
  async () => {
    await withServer(async (origin) => {
      const result = await settle(`${origin}/stall`, 30000);
      assert(
        result.type === "load" && result.text === "firstsecond",
        JSON.stringify(result),
      );
    });
  },
);

Yuzuko.test(
  "XMLHttpRequest reports a truncated body as a network error",
  async () => {
    await withServer(async (origin) => {
      const result = await settle(`${origin}/truncated`, 0);
      assert(
        result.type === "error" && result.text === "" && result.status === 0,
        JSON.stringify(result),
      );
    });
  },
);

Yuzuko.test(
  "an asynchronous XMLHttpRequest leaves the event loop running",
  async () => {
    await withServer(async (origin) => {
      const order: string[] = [];
      const slow = settle(`${origin}/stall`, 0).then(() => order.push("slow"));
      const fast = settle(`${origin}/fast`, 0).then(() => order.push("fast"));
      setTimeout(() => order.push("timer"), 100);
      await Promise.all([slow, fast]);
      assert(order.at(-1) === "slow" && order.includes("timer"), `${order}`);
    });
  },
);

Yuzuko.test("abort stops a loading XMLHttpRequest", async () => {
  await withServer(async (origin) => {
    for (const path of ["silent", "hang"]) {
      const xhr = new XMLHttpRequest();
      const events: string[] = [];
      for (const type of ["load", "error", "timeout", "abort", "loadend"]) {
        xhr.addEventListener(type, () => events.push(type));
      }
      xhr.open("GET", `${origin}/${path}`);
      xhr.send();
      await new Promise((resolve) => setTimeout(resolve, 100));
      xhr.abort();
      await new Promise((resolve) => setTimeout(resolve, 100));
      assert(`${events}` === "abort,loadend", `${path}: ${events}`);
    }
  });
});

Yuzuko.test("a timeout set after send bounds the request", async () => {
  await withServer(async (origin) => {
    for (const path of ["silent", "hang"]) {
      const xhr = new XMLHttpRequest();
      const type = await new Promise<string>((resolve) => {
        for (const name of ["load", "error", "timeout"]) {
          xhr.addEventListener(name, () => resolve(name));
        }
        xhr.open("GET", `${origin}/${path}`);
        xhr.send();
        xhr.timeout = 200;
      });
      assert(type === "timeout", `${path}: ${type}`);
    }
  });
});

Yuzuko.test("a synchronous XMLHttpRequest returns the whole body", async () => {
  await withServer(async (origin) => {
    await Promise.resolve();
    const xhr = new XMLHttpRequest();
    xhr.open("GET", `${origin}/fast`, false);
    xhr.send();
    assert(xhr.responseText === "firstsecond", xhr.responseText);
  });
});
