Yuzuko.test("a readable stream passes one controller to start and pull", async () => {
  for (const type of [undefined, "bytes"] as const) {
    let started: unknown;
    const pulled: unknown[] = [];
    const reader = new ReadableStream({
      type: type as "bytes",
      start(controller) {
        started = controller;
      },
      pull(controller) {
        pulled.push(controller);
        controller.enqueue(new Uint8Array(1));
      },
    }).getReader();
    await reader.read();
    await reader.read();
    if (
      pulled.length < 2 || pulled.some((controller) => controller !== started)
    ) {
      throw new Error(`controller of ${type ?? "default"} stream`);
    }
  }
});

Yuzuko.test("a writable stream passes one controller to start and write", async () => {
  let started: unknown;
  const written: unknown[] = [];
  const writer = new WritableStream({
    start(controller) {
      started = controller;
    },
    write(_chunk, controller) {
      written.push(controller);
    },
  }).getWriter();
  await writer.write(1);
  await writer.write(2);
  if (
    written.length !== 2 || written.some((controller) => controller !== started)
  ) {
    throw new Error("controller");
  }
});

Yuzuko.test("a transformer receives one controller", async () => {
  const seen = new Set<unknown>();
  const { readable, writable } = new TransformStream<number, number>({
    start(controller) {
      seen.add(controller);
    },
    transform(chunk, controller) {
      seen.add(controller);
      controller.enqueue(chunk);
    },
    flush(controller) {
      seen.add(controller);
    },
  });
  const writer = writable.getWriter();
  writer.write(1);
  writer.close();
  for await (const _ of readable);
  if (seen.size !== 1) {
    throw new Error(`controllers: ${seen.size}`);
  }
});

Yuzuko.test("url.searchParams follows the query of its URL", () => {
  const url = new URL("https://example.com/?a=1");
  const params = url.searchParams;
  const expect = (actual: string) => {
    const read = [...params].join(";");
    if (read !== actual) {
      throw new Error(`${read} !== ${actual}`);
    }
  };
  expect("a,1");
  url.search = "?b=2";
  expect("b,2");
  url.href = "https://example.com/?c=3";
  expect("c,3");
  params.append("d", "4 '");
  expect("c,3;d,4 '");
  params.delete("c");
  params.delete("d");
  expect("");
});

Yuzuko.test("URLSearchParams.forEach visits the live list", () => {
  const params = new URLSearchParams("a=1&b=2&c=3");
  const seen: string[] = [];
  params.forEach((_value, name) => {
    seen.push(name);
    if (name === "a") {
      params.delete("b");
      params.append("d", "4");
    }
  });
  if (seen.join() !== "a,c,d") {
    throw new Error(seen.join());
  }
});

Yuzuko.test("a repeated base URL resolves the same way", () => {
  const bases = ["a", "b", "c", "d", "e"].map((name) =>
    `https://${name}.example/dir/`
  );
  for (const base of [...bases, ...bases.toReversed(), bases[0], bases[0]]) {
    const url = new URL("x", base);
    if (url.href !== `${base}x`) {
      throw new Error(url.href);
    }
    url.pathname = "/changed";
  }
});
