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

Yuzuko.test("crypto.subtle computes off the thread", async () => {
  const password = await crypto.subtle.importKey(
    "raw",
    new Uint8Array([1, 2, 3]),
    "PBKDF2",
    false,
    ["deriveBits", "deriveKey"],
  );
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
            { name: "AES-GCM", length: 256 },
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

  const key = await crypto.subtle.generateKey(
    { name: "AES-GCM", length: 128 },
    false,
    ["encrypt", "decrypt"],
  );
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

Yuzuko.test("a file: body is read off the thread", async () => {
  const url = new URL("./offload_test.ts", import.meta.url);
  const source = await (await fetch(url)).text();
  assert(source.startsWith("// Heavy work"), "text");

  const whole = await fetch(url);
  let text = "";
  assert(
    await timerRunsBefore(async () => text = await whole.text()),
    "text timer",
  );
  assert(text === source && whole.bodyUsed, "whole");

  const streamed = await fetch(url);
  let length = 0;
  assert(
    await timerRunsBefore(async () => {
      for await (const chunk of streamed.body!) {
        length += chunk.length;
      }
    }),
    "stream timer",
  );
  assert(length === new TextEncoder().encode(source).length, `${length}`);

  // Reading the whole body after `body` was taken still works.
  const taken = await fetch(url);
  assert(taken.body !== null, "body");
  assert((await taken.text()) === source && taken.body.locked, "taken");
  const cloned = await fetch(url);
  const copy = cloned.clone();
  assert((await cloned.text()) === (await copy.text()), "clone");
});
