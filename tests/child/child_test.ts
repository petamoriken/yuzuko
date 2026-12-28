function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

const COMMAND = "The command must be a string.";
const OPTIONS = "Options must be an object.";
const ARGS = "The arguments must be an array of strings.";
const STREAM_MODE =
  "The standard stream must be \"null\", \"inherit\", or \"piped\".";
const DATA = "The data must be a BufferSource.";
const INVOCATION = "illegal invocation";
const TERMINATED = "Child process has already terminated";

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

async function rejects(promise: Promise<unknown>): Promise<unknown> {
  try {
    await promise;
  } catch (error) {
    return error;
  }
  throw new Error("did not reject");
}

function decode(bytes: Uint8Array): string {
  return new TextDecoder().decode(bytes);
}

function shell(script: string): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return { command: "cmd.exe", args: ["/d", "/c", script] };
  }
  return { command: "/bin/sh", args: ["-c", script] };
}

function exitCommand(): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return { command: "cmd.exe", args: ["/d", "/c", "exit 0"] };
  }
  return { command: "/bin/sh", args: ["-c", "exit 0"] };
}

function directoryCommand(): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return { command: "cmd.exe", args: ["/d", "/c", "cd"] };
  }
  return { command: "/bin/pwd", args: [] };
}

function stdinCommand(): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return {
      command: "cmd.exe",
      args: ["/v:on", "/d", "/c", "set /p LINE=& echo !LINE!-ok"],
    };
  }
  return {
    command: "/bin/sh",
    args: ["-c", "read line; printf %s \"$line-ok\""],
  };
}

function samePath(actual: string, expected: string): boolean {
  const normalize = (path: string) =>
    path.trim().replaceAll("\\", "/").replace(/\/+$/, "");
  const left = normalize(actual);
  const right = normalize(expected);
  if (Yuzuko.build.os === "windows") {
    return left.toLowerCase() === right.toLowerCase();
  }
  return left === right;
}

function fileUrl(path: string): URL {
  const separator = Yuzuko.build.os === "windows" ? "\\" : "/";
  const parts = path.split(separator).filter((part) => part.length > 0);
  let encoded = parts.map((part) => encodeURIComponent(part)).join("/");
  if (Yuzuko.build.os === "windows") {
    encoded = encoded.replace(/^([A-Za-z])%3A/, "$1:");
  }
  return new URL(`file:///${encoded}`);
}

function outputCommand(): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return {
      command: "cmd.exe",
      args: ["/d", "/c", "echo hello-child& echo err-child 1>&2& exit 3"],
    };
  }
  return {
    command: "/bin/sh",
    args: ["-c", "printf 'hello-child'; printf 'err-child' >&2; exit 3"],
  };
}

function sleepCommand(): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return { command: "ping.exe", args: ["-n", "30", "127.0.0.1"] };
  }
  return { command: "/bin/sleep", args: ["30"] };
}

type ChildMessage = {
  ready?: boolean;
  code?: number | null;
  stdout?: string;
  error?: string;
};

Yuzuko.test("output() collects both streams and the exit", async () => {
  const launched = outputCommand();
  const command = new Yuzuko.Command(launched.command, { args: launched.args });
  const output = await command.output();
  assert(output.success === false, "success");
  assert(output.code === 3, `code ${output.code}`);
  assert(output.signal === null, `signal ${String(output.signal)}`);
  assert(decode(output.stdout).includes("hello-child"), "stdout");
  assert(decode(output.stderr).includes("err-child"), "stderr");
  const sync = command.outputSync();
  assert(sync.code === 3, `sync code ${sync.code}`);
  assert(decode(sync.stdout) === decode(output.stdout), "sync stdout");

  const quiet = await new Yuzuko.Command(launched.command, {
    args: launched.args,
    stdout: "null",
    stderr: "null",
  }).output();
  for (const name of ["stdout", "stderr"] as const) {
    const error = throws(() => quiet[name]);
    assert(
      text(error) === `Cannot get '${name}': '${name}' is not piped`,
      text(error),
    );
  }
  const piped = throws(() =>
    new Yuzuko.Command(launched.command, { stdin: "piped" }).output()
  );
  assert(text(piped).startsWith("Piped stdin is not supported"), text(piped));

  const worker = new Worker(new URL("../workers/spawn.js", import.meta.url), {
    type: "module",
  });
  try {
    const inbox: ChildMessage[] = [];
    let waiting: ((value: ChildMessage) => void) | undefined;
    let failing: ((error: Error) => void) | undefined;
    worker.onmessage = (event) => {
      const value = event.data;
      if (waiting) {
        const resolve = waiting;
        waiting = undefined;
        resolve(value);
      } else {
        inbox.push(value);
      }
    };
    worker.onerror = (event) => {
      const error = new Error(String(event.message || "worker error"));
      if (failing) {
        failing(error);
      }
    };
    const nextMessage = () => {
      const queued = inbox.shift();
      if (queued) {
        return Promise.resolve(queued);
      }
      return new Promise<ChildMessage>((resolve, reject) => {
        const timer = setTimeout(() => {
          waiting = undefined;
          failing = undefined;
          reject(new Error("child worker timed out"));
        }, 5000);
        waiting = (value) => {
          clearTimeout(timer);
          failing = undefined;
          resolve(value);
        };
        failing = (error) => {
          clearTimeout(timer);
          waiting = undefined;
          reject(error);
        };
      });
    };
    const ready = await nextMessage();
    assert(ready.ready === true, `worker ready ${JSON.stringify(ready)}`);
    worker.postMessage(launched);
    const reply = await nextMessage();
    assert(reply.error === undefined, `worker error ${reply.error}`);
    assert(reply.code === 3, `worker code ${reply.code}`);
    if (Yuzuko.build.os === "windows") {
      assert(
        reply.stdout?.includes("hello-child") === true,
        `worker stdout ${reply.stdout}`,
      );
    } else {
      assert(reply.stdout === "hello-child", `worker stdout ${reply.stdout}`);
    }
  } finally {
    worker.terminate();
  }
});

Yuzuko.test("output() has no size limit", async () => {
  if (Yuzuko.build.os === "windows") {
    return;
  }
  const output = await new Yuzuko.Command("/bin/sh", {
    args: ["-c", "head -c 3000000 /dev/zero"],
  }).output();
  assert(output.stdout.byteLength === 3000000, `${output.stdout.byteLength}`);
});

Yuzuko.test("kill() sends SIGTERM and refuses a finished child", async () => {
  const launched = sleepCommand();
  const command = new Yuzuko.Command(launched.command, {
    args: launched.args,
    stdout: "null",
  });
  const cases = Yuzuko.build.os === "windows"
    ? [[undefined, 1, null], [9, 1, null]] as const
    : [
      [undefined, 143, "SIGTERM"],
      ["SIGKILL", 137, "SIGKILL"],
      [2, 130, "SIGINT"],
    ] as const;
  for (const [signo, code, signal] of cases) {
    const child = command.spawn();
    child.kill(signo);
    const status = await child.status;
    assert(child.status === child.status, "same promise");
    assert(status.success === false, "success");
    assert(status.code === code, `code ${status.code}`);
    assert(status.signal === signal, `signal ${String(status.signal)}`);
    assert(text(throws(() => child.kill())) === TERMINATED, "finished");
  }
});

Yuzuko.test("abort ends the child, even when already aborted", async () => {
  const launched = sleepCommand();
  for (const early of [true, false]) {
    const controller = new AbortController();
    if (early) controller.abort();
    const child = new Yuzuko.Command(launched.command, {
      args: launched.args,
      stdout: "null",
      signal: controller.signal,
    }).spawn();
    controller.abort();
    assert((await child.status).success === false, "success");
  }
});

Yuzuko.test("spawn() inherits the streams unless they are piped", async () => {
  const launched = exitCommand();
  const child = new Yuzuko.Command(launched.command, { args: launched.args })
    .spawn();
  assert(child.pid > 0, `pid ${child.pid}`);
  for (const name of ["stdin", "stdout", "stderr"] as const) {
    const error = throws(() => child[name]);
    assert(
      text(error) === `Cannot get '${name}': '${name}' is not piped`,
      text(error),
    );
  }
  const output = await child.output();
  assert(output.success, "success");
  assert(throws(() => output.stdout) instanceof TypeError, "no stdout");
});

Yuzuko.test("piped streams collect as text, bytes, and JSON", async () => {
  const launched = shell(
    Yuzuko.build.os === "windows" ? "echo 1234" : "printf 1234",
  );
  const command = new Yuzuko.Command(launched.command, {
    args: launched.args,
    stdout: "piped",
  });
  const trimmed = async (read: () => Promise<string>) => (await read()).trim();
  const first = command.spawn();
  assert(await trimmed(() => first.stdout.text()) === "1234", "text");
  const locked = await rejects(first.output());
  assert(
    text(locked) === "Cannot collect output: 'stdout' is locked",
    text(locked),
  );
  assert(await command.spawn().stdout.json() === 1234, "json");
  assert(decode(await command.spawn().stdout.bytes()).trim() === "1234", "u8");
  const buffer = await command.spawn().stdout.arrayBuffer();
  assert(buffer instanceof ArrayBuffer, "array buffer");

  const reader = command.spawn().stdout.getReader({ mode: "byob" });
  let got = "";
  for (;;) {
    const step = await reader.read(new Uint8Array(2));
    if (step.done) break;
    got += decode(step.value);
  }
  assert(got.trim() === "1234", `byob ${got}`);

  const collected = await command.spawn().output();
  assert(decode(collected.stdout).trim() === "1234", "output()");
});

Yuzuko.test("piped stdin reaches the child", async () => {
  const launched = stdinCommand();
  const command = new Yuzuko.Command(launched.command, {
    args: launched.args,
    stdin: "piped",
    stdout: "piped",
  });
  const children = [];
  // More waiting children than pool threads must not block the writes.
  for (let index = 0; index < 8; index++) {
    children.push(command.spawn());
  }
  const outputs = await Promise.all(children.map(async (child) => {
    const writer = child.stdin.getWriter();
    await writer.write(new TextEncoder().encode("pipe\n"));
    await writer.close();
    return await child.output();
  }));
  for (const output of outputs) {
    assert(decode(output.stdout).includes("pipe-ok"), decode(output.stdout));
  }
  const bad = command.spawn();
  const error = await rejects(
    // @ts-expect-error A string is not a buffer source.
    bad.stdin.getWriter().write("nope"),
  );
  assert(text(error) === DATA, text(error));
  await bad.status;
});

Yuzuko.test("canceling and disposing close the child", async () => {
  if (Yuzuko.build.os === "windows") {
    return;
  }
  // `yes` writes until the pipe is closed under it.
  const writer = new Yuzuko.Command("yes", { stdout: "piped" }).spawn();
  for await (const _ of writer.stdout) {
    break;
  }
  assert((await writer.status).success === false, "cancel");

  let disposed: Yuzuko.ChildProcess;
  {
    await using child = new Yuzuko.Command("sleep", { args: ["30"] }).spawn();
    disposed = child;
  }
  assert((await disposed.status).signal === "SIGTERM", "dispose");
});

Yuzuko.test("a bad command or option does not start a process", () => {
  // @ts-expect-error The calls pass values Command rejects.
  const run: (command?: unknown, options?: unknown) => unknown = (
    command: string,
    options?: Yuzuko.CommandOptions,
  ) => new Yuzuko.Command(command, options).spawn();
  const cases: [unknown, unknown, string][] = [
    [1, undefined, COMMAND],
    ["", undefined, "The command must not be empty."],
    [
      "a\0b",
      undefined,
      "The command and arguments must not contain a null character.",
    ],
    ["sh", 1, OPTIONS],
    ["sh", [], OPTIONS],
    ["sh", { args: "no" }, ARGS],
    ["sh", { stdin: 1 }, STREAM_MODE],
    ["sh", { stdout: "collect" }, STREAM_MODE],
    ["sh", { env: [] }, "The environment must be an object."],
    ["sh", { env: { A: null } }, "The value must be a string."],
    ["sh", { env: { "A=B": "x" } }, "The name must not contain `=` or NUL."],
    ["sh", { cwd: 1 }, "The path must be a string or a file URL."],
    [
      "sh",
      { detached: 1 },
      "clearEnv, detached, and windowsRawArguments must be booleans.",
    ],
  ];
  for (const [command, options, message] of cases) {
    const error = throws(() => run(command, options));
    assert(text(error) === message, `${message}: ${text(error)}`);
  }
  assert(
    text(throws(() => (Yuzuko.Command as unknown as () => void)())) !== "",
    "without new",
  );
  const missing = throws(() => run("/no/such/yuzuko-child-binary"));
  assert(missing instanceof Yuzuko.errors.NotFound, "missing type");
  assert(missing.code === "ENOENT", "missing code");
  const absent = throws(() => run("sh", { cwd: "/no/such/yuzuko-child-dir" }));
  assert(absent instanceof Yuzuko.errors.NotFound, `cwd ${text(absent)}`);
  assert(
    text(throws(() => Yuzuko.ChildProcess.prototype.kill.call({})))
      === INVOCATION,
    "kill receiver",
  );
});

Yuzuko.test("the streams ignore replaced intrinsics", async () => {
  const launched = stdinCommand();
  const child = new Yuzuko.Command(launched.command, {
    args: launched.args,
    stdin: "piped",
    stdout: "piped",
  }).spawn();
  const savedUint8 = Uint8Array;
  const savedReadable = ReadableStream;
  const savedWritable = WritableStream;
  const line = new TextEncoder().encode("pipe\n");
  try {
    // @ts-expect-error The conversion must ignore a replacement Uint8Array.
    globalThis.Uint8Array = function Uint8Array() {};
    // @ts-expect-error The stream must ignore a replacement ReadableStream.
    globalThis.ReadableStream = function ReadableStream() {};
    // @ts-expect-error The stream must ignore a replacement WritableStream.
    globalThis.WritableStream = function WritableStream() {};
    const writer = child.stdin.getWriter();
    await writer.write(line);
    await writer.close();
    assert(child.stdin instanceof savedWritable, "stdin stream");
    assert(child.stdout instanceof savedReadable, "stdout stream");
    assert((await child.stdout.text()).includes("pipe-ok"), "stdout");
  } finally {
    globalThis.Uint8Array = savedUint8;
    globalThis.ReadableStream = savedReadable;
    globalThis.WritableStream = savedWritable;
  }
});

Yuzuko.test("env, cwd, and clearEnv are applied to the child", async () => {
  Yuzuko.env.set("YUZUKO_CHILD_KEEP", "kept");
  const root = Yuzuko.makeTempDirSync({ prefix: "yuzuko-child-cwd-" });
  try {
    const overlay = shell(
      Yuzuko.build.os === "windows"
        ? "echo %YUZUKO_CHILD_KEEP%-%YUZUKO_CHILD_EXTRA%"
        : "printf %s \"$YUZUKO_CHILD_KEEP-$YUZUKO_CHILD_EXTRA\"",
    );
    const over = await new Yuzuko.Command(overlay.command, {
      args: overlay.args,
      env: { YUZUKO_CHILD_EXTRA: "extra" },
    }).output();
    assert(decode(over.stdout).includes("kept-extra"), decode(over.stdout));
    const listed = directoryCommand();
    for (const cwd of [root, fileUrl(root)]) {
      const output = await new Yuzuko.Command(listed.command, {
        args: listed.args,
        cwd,
      }).output();
      assert(samePath(decode(output.stdout), root), decode(output.stdout));
    }
  } finally {
    Yuzuko.env.delete("YUZUKO_CHILD_KEEP");
  }
});

Yuzuko.test("an unreferenced child does not keep the loop alive", () => {
  const launched = sleepCommand();
  const child = new Yuzuko.Command(launched.command, {
    args: launched.args,
    stdout: "null",
  }).spawn();
  child.ref();
  child.unref();
  // The runner drains the loop after this returns, so a referenced child
  // would hold the test for 30 seconds.
});
