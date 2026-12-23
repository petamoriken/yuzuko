// Heavy work leaves the event loop running: a timer set before the call fires
// before the promise settles.

async function timerRunsBefore(work: () => Promise<unknown>): Promise<boolean> {
  let fired = false;
  setTimeout(() => fired = true, 0);
  await work();
  return fired;
}

function noise(length: number): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(length);
  let seed = 1;
  for (let index = 0; index < length; index++) {
    seed = (seed * 1103515245 + 12345) >>> 0;
    bytes[index] = seed >>> 16;
  }
  return bytes;
}

async function transform(
  bytes: Uint8Array<ArrayBuffer>,
  stream: CompressionStream | DecompressionStream,
): Promise<Uint8Array<ArrayBuffer>> {
  const piped = new Blob([bytes]).stream().pipeThrough(stream);
  return new Uint8Array(await new Response(piped).arrayBuffer());
}

Yuzuko.test("a large chunk is compressed off the thread", async () => {
  const bytes = noise(4 * 1024 * 1024);
  let packed = bytes;
  assert(
    await timerRunsBefore(async () => {
      const writer = new CompressionStream("gzip");
      const read = new Response(writer.readable).arrayBuffer();
      const input = writer.writable.getWriter();
      await input.write(bytes);
      await input.close();
      packed = new Uint8Array(await read);
    }),
    "timer",
  );
  const unpacked = await transform(packed, new DecompressionStream("gzip"));
  assert(unpacked.length === bytes.length, `${unpacked.length}`);
  assert(unpacked.every((value, index) => value === bytes[index]), "bytes");
});

Yuzuko.test("convertToBlob encodes off the thread", async () => {
  const canvas = new OffscreenCanvas(512, 512);
  const context = canvas.getContext("2d")!;
  context.fillStyle = "red";
  context.fillRect(0, 0, 512, 512);
  let blob = new Blob();
  assert(
    await timerRunsBefore(async () => {
      const pending = canvas.convertToBlob();
      context.clearRect(0, 0, 512, 512);
      blob = await pending;
    }),
    "timer",
  );
  const bitmap = await createImageBitmap(blob);
  context.drawImage(bitmap, 0, 0);
  assert(context.getImageData(0, 0, 1, 1).data[0] === 255, "pixel");
});

Yuzuko.test("createImageBitmap rasterizes and resizes off the thread", async () => {
  const canvas = new OffscreenCanvas(1024, 1024);
  const context = canvas.getContext("2d")!;
  context.fillStyle = "red";
  context.fillRect(0, 0, 1024, 1024);
  let bitmap: ImageBitmap | undefined;
  assert(
    await timerRunsBefore(async () => {
      const pending = createImageBitmap(canvas);
      context.clearRect(0, 0, 1024, 1024);
      bitmap = await pending;
    }),
    "canvas",
  );
  context.drawImage(bitmap!, 0, 0);
  const pixel = context.getImageData(0, 0, 1, 1).data;
  assert(pixel[0] === 255 && pixel[3] === 255, "snapshot");

  const data = new ImageData(1024, 1024);
  assert(
    await timerRunsBefore(async () => {
      bitmap = await createImageBitmap(data, {
        resizeWidth: 2048,
        resizeQuality: "high",
      });
    }),
    "resize",
  );
  assert(bitmap!.width === 2048 && bitmap!.height === 2048, "size");
});

Yuzuko.test("crypto.subtle computes off the thread", async () => {
  const password = await crypto.subtle.importKey(
    "raw",
    new Uint8Array([1, 2, 3]),
    "PBKDF2",
    false,
    ["deriveBits", "deriveKey"],
  );
  const aes256 = { name: "AES-GCM", length: 256 };
  const pbkdf2 = {
    name: "PBKDF2",
    hash: "SHA-256",
    salt: new Uint8Array(16),
    iterations: 1_000_000,
  };
  const bytes = noise(16 * 1024 * 1024);
  const rsa = {
    name: "RSA-PSS",
    modulusLength: 2048,
    publicExponent: new Uint8Array([1, 0, 1]),
    hash: "SHA-256",
  };
  for (
    const [name, work] of [
      ["deriveBits", () => crypto.subtle.deriveBits(pbkdf2, password, 256)],
      [
        "deriveKey",
        () =>
          crypto.subtle.deriveKey(
            pbkdf2,
            password,
            aes256,
            false,
            ["encrypt"],
          ),
      ],
      ["generateKey", () => crypto.subtle.generateKey(rsa, false, ["sign"])],
      ["digest", () => crypto.subtle.digest("SHA-256", bytes)],
    ] as const
  ) {
    assert(await timerRunsBefore(work), name);
  }

  const aes128 = { name: "AES-GCM", length: 128 };
  const key = await crypto.subtle.generateKey(
    aes128,
    false,
    ["encrypt", "decrypt"],
  ) as CryptoKey;
  const gcm = { name: "AES-GCM", iv: new Uint8Array(12) };
  const data = bytes.slice();
  const pending = crypto.subtle.encrypt(gcm, key, data);
  // The input is copied in the call.
  data.fill(0);
  const sealed = new Uint8Array(await pending);
  const opened = new Uint8Array(await crypto.subtle.decrypt(gcm, key, sealed));
  assert(opened.every((value, index) => value === bytes[index]), "bytes");
  sealed[0]! ^= 1;
  const failed = await crypto.subtle.decrypt(gcm, key, sealed).then(
    () => "resolved",
    (error: Error) => error.name,
  );
  assert(failed === "OperationError", failed);
});

function assert(value: unknown, message: string): asserts value {
  if (!value) {
    throw new Error(message);
  }
}

Yuzuko.test("a file: body is read and streamed", async () => {
  const url = new URL("./offload_test.ts", import.meta.url);
  const source = await (await fetch(url)).text();
  assert(source.startsWith("// Heavy work"), "text");

  const whole = await fetch(url);
  const text = await whole.text();
  assert(text === source && whole.bodyUsed, "whole");

  const streamed = await fetch(url);
  let length = 0;
  for await (const chunk of streamed.body!) {
    length += chunk.length;
  }
  assert(length === new TextEncoder().encode(source).length, `${length}`);

  // Reading the whole body after `body` was taken still works.
  const taken = await fetch(url);
  assert(taken.body !== null, "body");
  assert((await taken.text()) === source && taken.body.locked, "taken");
  const cloned = await fetch(url);
  const copy = cloned.clone();
  assert((await cloned.text()) === (await copy.text()), "clone");
});

Yuzuko.test("import() reads and transforms files off the thread", async () => {
  const root = Yuzuko.makeTempDirSync({ prefix: "yuzuko-import-" });
  const separator = Yuzuko.build.os === "windows" ? "\\" : "/";
  const write = (name: string, text: string) => {
    Yuzuko.writeTextFileSync(`${root}${separator}${name}`, text);
  };
  const url = (name: string) => {
    const path = `${root}${separator}${name}`.replaceAll("\\", "/");
    return new URL(`file://${path.startsWith("/") ? "" : "/"}${path}`).href;
  };
  const record = `(globalThis as { order?: string[] }).order`;
  try {
    write(
      "first.ts",
      `import { b } from "./dep.ts";\nimport data from "./data.json" with { type: "json" };\n`
        + `import text from "./data.json" with { type: "text" };\n`
        + `${record}!.push("first");\nexport const value: number = b + data.n + text.length;`,
    );
    write(
      "dep.ts",
      `import { c } from "./leaf.ts";\n${record}!.push("dep");\nexport const b: number = c;`,
    );
    write("leaf.ts", `${record}!.push("leaf");\nexport const c: number = 1;`);
    write("data.json", `{"n":2}`);
    write("second.ts", `${record}!.push("second");`);
    write("bad.ts", `import "./broken.ts";\n${record}!.push("bad");`);
    write("broken.ts", "const = 1;");
    write("throws.ts", `throw new RangeError("boom");`);
    write("deferred.ts", `${record}!.push("deferred");\nexport const d = 4;`);

    // Enough TypeScript that erasing it outlasts a turn of the event loop.
    const filler = Array.from(
      { length: 5000 },
      (_, index) => `function f${index}(x: number): number { return x; }`,
    );
    write("slow.ts", `${filler.join("\n")}\nexport const s: number = 1;`);

    // A module large enough to compile ahead of the import: `f` returns 42,
    // and a custom section fills it out.
    const head = [
      ...[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
      ...[0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f],
      ...[0x03, 0x02, 0x01, 0x00],
      ...[0x07, 0x05, 0x01, 0x01, 0x66, 0x00, 0x00],
      ...[0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, 0x2a, 0x0b],
      // A custom section of 100000 bytes named "p".
      ...[0x00, 0xa0, 0x8d, 0x06, 0x01, 0x70],
    ];
    const large = new Uint8Array(head.length + 100000 - 2);
    large.set(head);
    Yuzuko.writeFileSync(`${root}${separator}large.wasm`, large);

    assert(
      await timerRunsBefore(() => import(url("slow.ts"))),
      "timer",
    );

    const wasm = await import(url("large.wasm"));
    assert(wasm.f() === 42, "large wasm");

    const order: string[] = [];
    Object.assign(globalThis, { order });

    const first = import(url("first.ts"));
    const second = import(url("second.ts"));
    assert(order.length === 0, "evaluated in the call");
    const [{ value }] = await Promise.all([first, second]);
    assert(value === 1 + 2 + 7, `${value}`);
    assert(order.join() === "leaf,dep,first,second", order.join());

    const again = await import(url("first.ts"));
    assert(again === await import(url("first.ts")), "same namespace");

    const failure = async (name: string) => {
      try {
        await import(url(name));
      } catch (error) {
        return error as Error;
      }
      throw new Error(`${name} loaded`);
    };
    const missing = failure("missing.ts");
    const broken = failure("bad.ts");
    const thrown = failure("throws.ts");
    assert((await missing) instanceof TypeError, "missing");
    const syntax = await broken;
    assert(syntax instanceof TypeError, "syntax");
    assert(syntax.message.includes("broken.ts"), syntax.message);
    assert((await thrown) instanceof RangeError, "thrown");
    assert(!order.includes("bad"), "bad was evaluated");

    const namespace = await import.defer(url("deferred.ts"));
    assert(!order.includes("deferred"), "evaluated early");
    assert(namespace.d === 4 && order.includes("deferred"), "defer");
  } finally {
    Yuzuko.removeSync(root, { recursive: true });
  }
});

Yuzuko.test("RSA operations run off the thread", async () => {
  const usages: KeyUsage[] = ["encrypt", "decrypt", "wrapKey", "unwrapKey"];
  const parameters = {
    name: "RSA-OAEP",
    modulusLength: 2048,
    publicExponent: new Uint8Array([1, 0, 1]),
    hash: "SHA-256",
  };
  const pair = await crypto.subtle.generateKey(
    parameters,
    false,
    usages,
  ) as CryptoKeyPair;
  const oaep = { name: "RSA-OAEP" };
  const data = new Uint8Array([1, 2, 3, 4]);
  const sealed = await crypto.subtle.encrypt(oaep, pair.publicKey, data);
  assert(
    await timerRunsBefore(() =>
      crypto.subtle.decrypt(oaep, pair.privateKey, sealed)
    ),
    "decrypt",
  );

  const aes128 = { name: "AES-GCM", length: 128 };
  const secret = await crypto.subtle.generateKey(
    aes128,
    true,
    ["encrypt"],
  ) as CryptoKey;
  const raw = new Uint8Array(await crypto.subtle.exportKey("raw", secret));
  for (const format of ["raw", "jwk"] as const) {
    const wrapped = await crypto.subtle.wrapKey(
      format,
      secret,
      pair.publicKey,
      oaep,
    );
    const algorithm = { name: "AES-GCM" };
    const uses: KeyUsage[] = ["encrypt"];
    const pending = crypto.subtle.unwrapKey(
      format,
      wrapped,
      pair.privateKey,
      oaep,
      algorithm,
      true,
      uses,
    );
    // Both are read in the call.
    algorithm.name = "HMAC";
    uses.push("sign");
    const unwrapped = await pending;
    assert(unwrapped.algorithm.name === "AES-GCM", format);
    assert(unwrapped.usages.join() === "encrypt", unwrapped.usages.join());
    const exported = new Uint8Array(
      await crypto.subtle.exportKey("raw", unwrapped),
    );
    assert(exported.join() === raw.join(), format);
  }

  const failed = await crypto.subtle.unwrapKey(
    "raw",
    new Uint8Array(256),
    pair.privateKey,
    oaep,
    "AES-GCM",
    false,
    ["encrypt"],
  ).then(() => "resolved", (error: Error) => error.name);
  assert(failed === "OperationError", failed);
});
