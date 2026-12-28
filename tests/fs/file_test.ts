function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

async function rejectsWith(run: () => Promise<unknown>, name: string) {
  try {
    await run();
  } catch (error) {
    assert(error instanceof Error && error.name === name, `${name}: ${error}`);
    return;
  }
  throw new Error(`expected ${name}`);
}

async function temporary(run: (dir: string) => Promise<void>) {
  const dir = Yuzuko.makeTempDirSync();
  try {
    await run(dir);
  } finally {
    Yuzuko.removeSync(dir, { recursive: true });
  }
}

Yuzuko.test("file returns a File for a path", async () => {
  await temporary(async (dir) => {
    const path = `${dir}/a.txt`;
    Yuzuko.writeTextFileSync(path, "hello");
    for (const file of [await Yuzuko.file(path), Yuzuko.fileSync(path)]) {
      assert(file instanceof File, "instance");
      assert(file.name === "a.txt" && file.size === 5, "name and size");
      assert(file.type === "text/plain", file.type);
      assert(file.lastModified > 0, "lastModified");
      assert(await file.text() === "hello", "text");
      assert(await file.slice(1, 3).text() === "el", "slice");
      assert(await new Response(file.stream()).text() === "hello", "stream");
    }
  });
});

Yuzuko.test("file rejects a path that is not a regular file", async () => {
  await temporary(async (dir) => {
    await rejectsWith(() => Yuzuko.file(`${dir}/missing`), "NotFound");
    await rejectsWith(() => Yuzuko.file(dir), "IsADirectory");
  });
});

Yuzuko.test("a File of a changed file is not readable", async () => {
  await temporary(async (dir) => {
    const changes: ((path: string) => void)[] = [
      (path) => Yuzuko.writeTextFileSync(path, "longer text"),
      (path) => Yuzuko.removeSync(path),
      (path) => {
        // Same size and modification time, but another file.
        const { atime, mtime } = Yuzuko.statSync(path);
        Yuzuko.writeTextFileSync(`${path}.new`, "other");
        Yuzuko.utimeSync(`${path}.new`, atime!, mtime!);
        Yuzuko.renameSync(`${path}.new`, path);
      },
    ];
    for (const [index, change] of changes.entries()) {
      const path = `${dir}/${index}.txt`;
      Yuzuko.writeTextFileSync(path, "hello");
      // Whole seconds survive the round trip through `utime`.
      Yuzuko.utimeSync(path, 1_000_000, 1_000_000);
      const file = Yuzuko.fileSync(path);
      change(path);
      await rejectsWith(() => file.text(), "NotReadableError");
      await rejectsWith(() => file.arrayBuffer(), "NotReadableError");
      await rejectsWith(
        () => file.stream().getReader().read(),
        "NotReadableError",
      );
      await rejectsWith(() => new Response(file).text(), "NotReadableError");
    }
  });
});

Yuzuko.test("structuredClone of a File does not read the file", async () => {
  await temporary(async (dir) => {
    const path = `${dir}/a.txt`;
    Yuzuko.writeTextFileSync(path, "hello");
    const file = Yuzuko.fileSync(path);
    const copy = structuredClone(file);
    assert(copy instanceof File && copy !== file, "instance");
    assert(copy.name === file.name && copy.size === 5, "name and size");
    assert(copy.lastModified === file.lastModified, "lastModified");
    assert(await copy.text() === "hello", "text");

    Yuzuko.removeSync(path);
    const late = structuredClone(file);
    await rejectsWith(() => late.text(), "NotReadableError");
  });
});

Yuzuko.test("a File posted to a worker reads there", async () => {
  await temporary(async (dir) => {
    const path = `${dir}/a.txt`;
    Yuzuko.writeTextFileSync(path, "hello");
    const script = new URL("../workers/file_reply.js", import.meta.url).href;
    const worker = new Worker(script, { type: "module" });
    try {
      const reply = new Promise<string[]>((resolve, reject) => {
        worker.onmessage = (event) => resolve(event.data);
        worker.onerror = (event) => reject(new Error(event.message));
      });
      worker.postMessage(Yuzuko.fileSync(path));
      assert((await reply).join() === "a.txt,hello", "reply");
    } finally {
      worker.terminate();
    }
  });
});

Yuzuko.test("a failure names the call and its paths, as Deno does", async () => {
  await temporary(async (dir) => {
    const missing = `${dir}/missing`;
    const other = `${dir}/other`;
    const message = async (run: () => unknown) => {
      try {
        await run();
      } catch (error) {
        return (error as Error).message;
      }
      return "no error";
    };
    const read = await message(() => Yuzuko.readTextFile(missing));
    assert(read.endsWith(`: readfile '${missing}'`), read);
    const stat = await message(() => Yuzuko.statSync(missing));
    assert(stat.endsWith(`: stat '${missing}'`), stat);
    const rename = await message(() => Yuzuko.rename(missing, other));
    assert(rename.endsWith(`: rename '${missing}' -> '${other}'`), rename);
  });
});
