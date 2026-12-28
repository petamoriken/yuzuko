// A finished `readable` or `writable` stream closes its file, as in Deno.

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function closed(file: Yuzuko.FsFile): boolean {
  try {
    file.close();
    return false;
  } catch (error) {
    assert(error instanceof Yuzuko.errors.BadResource, String(error));
    return true;
  }
}

async function withFile(
  run: (path: string) => Promise<void>,
): Promise<void> {
  const path = await Yuzuko.makeTempFile();
  try {
    await Yuzuko.writeTextFile(path, "hello");
    await run(path);
  } finally {
    await Yuzuko.remove(path);
  }
}

const read = { read: true };
const write = { write: true };

Yuzuko.test("reading to the end closes the file", () =>
  withFile(async (path) => {
    const file = await Yuzuko.open(path, read);
    const text = await new Response(file.readable).text();
    assert(text === "hello", text);
    assert(closed(file), "still open");
  }));

Yuzuko.test("cancelling readable closes the file", () =>
  withFile(async (path) => {
    const file = await Yuzuko.open(path, read);
    await file.readable.cancel();
    assert(closed(file), "still open");
  }));

Yuzuko.test("a failed read closes the file", () =>
  withFile(async (path) => {
    // The descriptor cannot be read.
    const file = await Yuzuko.open(path, write);
    let failed = false;
    await file.readable.getReader().read().catch(() => failed = true);
    assert(failed, "the read succeeded");
    assert(closed(file), "still open");
  }));

Yuzuko.test("closing writable closes the file", () =>
  withFile(async (path) => {
    const file = await Yuzuko.open(path, write);
    const writer = file.writable.getWriter();
    await writer.write(new TextEncoder().encode("HE"));
    await writer.close();
    assert(closed(file), "still open");
    const text = await Yuzuko.readTextFile(path);
    assert(text === "HEllo", text);
  }));

Yuzuko.test("aborting writable closes the file", () =>
  withFile(async (path) => {
    const file = await Yuzuko.open(path, write);
    await file.writable.abort();
    assert(closed(file), "still open");
  }));

Yuzuko.test("a failed write closes the file", () =>
  withFile(async (path) => {
    const file = await Yuzuko.open(path, write);
    let failed = false;
    // @ts-expect-error a string is not a buffer source.
    await file.writable.getWriter().write("x").catch(() => failed = true);
    assert(failed, "the write succeeded");
    assert(closed(file), "still open");
  }));

Yuzuko.test("a pipe closes both files", () =>
  withFile(async (path) => {
    const source = await Yuzuko.open(path, read);
    const target = await Yuzuko.open(path, write);
    await source.readable.pipeTo(target.writable);
    assert(closed(source), "the source is open");
    assert(closed(target), "the target is open");
  }));

Yuzuko.test("an options object reads only when it says so", () =>
  withFile(async (path) => {
    using writer = await Yuzuko.open(path, write);
    let refused = false;
    await writer.read(new Uint8Array(1)).catch(() => refused = true);
    assert(refused, "a write-only file was read");
    using reader = await Yuzuko.open(path);
    assert(await reader.read(new Uint8Array(1)) === 1, "not read");
    let message = "";
    try {
      await Yuzuko.open(path, {});
    } catch (error) {
      message = (error as Error).message;
    }
    assert(message !== "", "an empty object opened the file");
  }));

Yuzuko.test("a created file can be read back", () =>
  withFile(async (path) => {
    using file = await Yuzuko.create(path);
    await file.write(new TextEncoder().encode("new"));
    await file.seek(0, Yuzuko.SeekMode.Start);
    const bytes = new Uint8Array(8);
    assert(await file.read(bytes) === 3, "not read back");
    using again = Yuzuko.createSync(path);
    assert(again.readSync(bytes) === null, "not truncated");
  }));

Yuzuko.test("leaving a using block after the file closed is fine", () =>
  withFile(async (path) => {
    {
      using source = await Yuzuko.open(path, read);
      await using target = await Yuzuko.open(path, write);
      await source.readable.pipeTo(target.writable);
    }
    using file = await Yuzuko.open(path);
    file.close();
  }));

Yuzuko.test("cancelling standard input leaves it open", async () => {
  await Yuzuko.stdin.readable.cancel();
  // A closed file has no status.
  await Yuzuko.stdin.stat();
});
