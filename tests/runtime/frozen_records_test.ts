function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function text(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function throws(run: () => void): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }
  throw new Error("did not throw");
}

Yuzuko.test("memoryUsage returns a frozen record", () => {
  const usage = Yuzuko.memoryUsage();
  assert(
    Object.keys(usage).join(",") === "rss,heapTotal,heapUsed,external",
    Object.keys(usage).join(","),
  );
  assert(Object.isFrozen(usage), "frozen");
  assert(Yuzuko.memoryUsage() !== usage, "fresh");
  const rss = usage.rss;
  const assigned = throws(() => {
    // @ts-expect-error rss is readonly.
    usage.rss = 1;
  });
  assert(assigned instanceof TypeError, text(assigned));
  assert(usage.rss === rss, "strict unchanged");
  const classic = new Function(
    "usage",
    "usage.rss = 1; return usage.rss;",
  ) as (usage: Yuzuko.MemoryUsage) => number;
  assert(classic(usage) === rss, "classic unchanged");
  assert(usage.rss === rss, "rss");
});

Yuzuko.test("querySync returns a frozen status", () => {
  const status = Yuzuko.permissions.querySync({
    name: "read",
    path: "Cargo.toml",
  });
  assert(status.state === "granted", status.state);
  assert(Object.isFrozen(status), "frozen");
  const assigned = throws(() => {
    // @ts-expect-error state is readonly.
    status.state = "denied";
  });
  assert(assigned instanceof TypeError, text(assigned));
  assert(status.state === "granted", "unchanged");
  const classic = new Function(
    "status",
    "status.state = 'denied'; return status.state;",
  ) as (status: Yuzuko.PermissionStatus) => string;
  assert(classic(status) === "granted", "classic");
});

Yuzuko.test("statSync freezes FileInfo and leaves dates mutable", () => {
  const info = Yuzuko.statSync("Cargo.toml");
  assert(info.isFile, "file");
  assert(Object.isFrozen(info), "frozen");
  const mtime = info.mtime;
  if (!(mtime instanceof Date)) {
    throw new Error("mtime");
  }
  assert(!Object.isFrozen(mtime), "date");
  const time = mtime.getTime();
  mtime.setTime(time + 1000);
  assert(mtime.getTime() === time + 1000, "setTime");
  mtime.setTime(time);
  const size = info.size;
  const assigned = throws(() => {
    // @ts-expect-error size is readonly.
    info.size = 0;
  });
  assert(assigned instanceof TypeError, text(assigned));
  assert(info.size === size, "size");
  const file = Yuzuko.openSync("Cargo.toml");
  try {
    const readable = file.readable;
    const readableDescriptor = Object.getOwnPropertyDescriptor(
      Yuzuko.FsFile.prototype,
      "readable",
    );
    assert(typeof readableDescriptor?.get === "function", "readable getter");
    assert(readableDescriptor?.set === undefined, "no readable setter");
    const rejected = throws(() => {
      // @ts-expect-error readable is readonly.
      file.readable = readable;
    });
    assert(rejected instanceof TypeError, text(rejected));
    assert(file.readable === readable, "same stream");
  } finally {
    file.close();
  }
});

Yuzuko.test("readDirSync freezes the array and each entry", () => {
  const entries = Yuzuko.readDirSync("tests/runtime");
  assert(entries.length > 0, "entries");
  assert(Object.isFrozen(entries), "array");
  const entry = entries[0];
  if (entry === undefined) {
    throw new Error("entry");
  }
  assert(Object.isFrozen(entry), "entry frozen");
  const name = entry.name;
  const assigned = throws(() => {
    // @ts-expect-error name is readonly.
    entry.name = "nope";
  });
  assert(assigned instanceof TypeError, text(assigned));
  assert(entry.name === name, "name");
  const pushed = throws(() => {
    entries.push(entry);
  });
  assert(pushed instanceof TypeError, text(pushed));
  assert(entries.length > 0, "length");
});

Yuzuko.test("an operating-system error code is a readonly accessor", () => {
  const missing = throws(() => {
    Yuzuko.statSync("tests/runtime/missing-frozen-record");
  });
  assert(missing instanceof Yuzuko.errors.NotFound, text(missing));
  if (!(missing instanceof Yuzuko.errors.NotFound)) {
    return;
  }
  assert(missing.code === "ENOENT", String(missing.code));
  assert(!Object.isFrozen(missing), "error");
  assert("code" in missing, "in");
  const descriptor = Object.getOwnPropertyDescriptor(missing, "code");
  if (descriptor === undefined || typeof descriptor.get !== "function") {
    throw new Error("descriptor");
  }
  assert(descriptor.set === undefined, "no setter");
  assert(descriptor.enumerable === true, "enumerable");
  assert(descriptor.configurable === false, "configurable");
  const message = missing.message;
  missing.message = `${message}!`;
  assert(missing.message === `${message}!`, "message");
  missing.message = message;
  const assigned = throws(() => {
    // @ts-expect-error code is readonly.
    missing.code = "EPERM";
  });
  assert(assigned instanceof TypeError, text(assigned));
  assert(missing.code === "ENOENT", "unchanged");
  const classic = new Function(
    "error",
    "error.code = 'EPERM'; return error.code;",
  ) as (error: Yuzuko.errors.NotFound) => string;
  assert(classic(missing) === "ENOENT", "classic");
  assert(Reflect.set(missing, "code", "EPERM") === false, "reflect");
  assert(missing.code === "ENOENT", "reflect unchanged");
  const deleted = throws(() => {
    // @ts-expect-error code is not configurable.
    delete missing.code;
  });
  assert(deleted instanceof TypeError, text(deleted));
  assert(missing.code === "ENOENT", "kept");
  const fresh = new Yuzuko.errors.NotFound("nope");
  assert(!("code" in fresh), "new");
  assert(fresh.code === undefined, "absent");
});
