function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

declare const dlopen: unknown;
declare const Library: unknown;

const PATH_TYPE = "The path must be a string or a file URL.";
const PATH_EMPTY = "The path must not be empty.";
const PATH_NUL = "The path must not contain a null character.";
const SYMBOLS = "The symbols must be an object.";
const NAME_EMPTY = "The symbol name must not be empty.";
const NAME_NUL = "The symbol name must not contain a null character.";
const TOO_MANY = "There are too many symbols.";
const DEFINITION = "The symbol definition must be an object.";
const UNSUPPORTED = "The function type is not supported.";
const OPEN_FAIL = "The library could not be opened.";
const CLOSED = "The library is closed.";
const ILLEGAL = "Illegal constructor";
const INVOCATION = "illegal invocation";
const MISSING = "/no/such/yuzuko-ffi-library";

const SOURCE = `#if defined(_WIN32)
#define YUZUKO_EXPORT __declspec(dllexport)
#else
#define YUZUKO_EXPORT
#endif

YUZUKO_EXPORT int yuzuko_add(int left, int right) {
  return left + right;
}

YUZUKO_EXPORT double yuzuko_scale(double value) {
  return value * 2.0;
}

static int yuzuko_note_value = 0;

YUZUKO_EXPORT void yuzuko_note(int value) {
  yuzuko_note_value = value;
}

YUZUKO_EXPORT int yuzuko_seen(void) {
  return yuzuko_note_value;
}
`;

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

function isError(error: unknown): error is Error {
  return error instanceof Error && !(error instanceof TypeError);
}

function join(dir: string, name: string): string {
  const sep = Yuzuko.build.os === "windows" ? "\\" : "/";
  const base = dir.endsWith(sep) ? dir.slice(0, -1) : dir;
  return base + sep + name;
}

function libraryName(): string {
  if (Yuzuko.build.os === "windows") {
    return "add.dll";
  }
  if (Yuzuko.build.os === "linux") {
    return "libadd.so";
  }
  return "libadd.dylib";
}

function compileCommand(
  source: string,
  out: string,
): { command: string; args: string[] } {
  if (Yuzuko.build.os === "windows") {
    return { command: "clang", args: ["-shared", "-o", out, source] };
  }
  if (Yuzuko.build.os === "linux") {
    return { command: "cc", args: ["-shared", "-fPIC", "-o", out, source] };
  }
  if (Yuzuko.build.os === "darwin") {
    return { command: "clang", args: ["-dynamiclib", "-o", out, source] };
  }
  throw new Error(`no C compiler for ${Yuzuko.build.os}`);
}

type FfiMessage = {
  ready?: boolean;
  value?: number;
  error?: string;
};

Yuzuko.test("a loaded function returns the sum", async () => {
  assert(typeof dlopen === "undefined", "global dlopen");
  assert(typeof Library === "undefined", "global Library");
  assert(Yuzuko.dlopen.length === 2, "dlopen length");
  assert(Yuzuko.Library.length === 0, "Library length");
  const ctor = throws(() => {
    // @ts-expect-error Library has no public constructor.
    new Yuzuko.Library();
  });
  assert(ctor instanceof TypeError, "ctor type");
  assert(text(ctor) === ILLEGAL, text(ctor));

  const dir = Yuzuko.makeTempDirSync({ prefix: "yuzuko-ffi-" });
  const source = join(dir, "add.c");
  const library = join(dir, libraryName());
  Yuzuko.writeTextFileSync(source, SOURCE);
  const command = compileCommand(source, library);
  const compiled = await new Yuzuko.Command(command.command, {
    args: command.args,
  }).output();
  const stdout = new TextDecoder().decode(compiled.stdout);
  const stderr = new TextDecoder().decode(compiled.stderr);
  assert(
    compiled.code === 0,
    `compiler ${compiled.code} stdout ${stdout} stderr ${stderr}`,
  );

  const symbols: { [name: string]: Yuzuko.ForeignFunction } = {
    yuzuko_add: { parameters: ["i32", "i32"], result: "i32" },
    yuzuko_scale: { parameters: ["f64"], result: "f64" },
    yuzuko_note: { parameters: ["i32"], result: "void" },
    yuzuko_seen: { result: "i32" },
  };
  let lib: Yuzuko.Library | undefined = Yuzuko.dlopen(library, symbols);
  let open = true;
  let worker: Worker | undefined;
  try {
    assert(lib.symbols === lib.symbols, "same symbols");
    assert(lib.close.length === 0, "close length");
    const keys = Object.keys(lib.symbols);
    assert(
      keys.join(",") === "yuzuko_add,yuzuko_scale,yuzuko_note,yuzuko_seen",
      `keys ${keys.join(",")}`,
    );
    const add = lib.symbols["yuzuko_add"]!;
    const scale = lib.symbols["yuzuko_scale"]!;
    const note = lib.symbols["yuzuko_note"]!;
    const seen = lib.symbols["yuzuko_seen"]!;
    assert(add.length === 2, `add length ${add.length}`);
    assert(add.name === "yuzuko_add", `add name ${add.name}`);
    assert(scale.length === 1, "scale length");
    assert(note.length === 1, "note length");
    assert(seen.length === 0, "seen length");
    assert(add(20, 22) === 42, `sum ${add(20, 22)}`);
    assert(add(-1, 1) === 0, `neg ${add(-1, 1)}`);
    assert(
      add(2147483647, 1) === -2147483648,
      `wrap ${add(2147483647, 1)}`,
    );
    assert(scale(21) === 42, "scale");
    assert(note(7) === undefined, "note");
    assert(seen() === 7, `seen ${seen()}`);

    // An argument is not converted: it must already have the declared type.
    for (const bad of ["1", 1.5, 2 ** 31, 1n, null, { valueOf: () => 1 }]) {
      const thrown = throws(() => {
        add(bad as never, 1);
      });
      assert(thrown instanceof TypeError, `${String(bad)} type`);
      assert(
        text(thrown) === "The argument is not a valid i32 value.",
        text(thrown),
      );
    }
    assert(add(2, 3) === 5, "still open");
    assert(
      text(throws(() => add(1))) === "Not enough arguments",
      "symbol arity",
    );

    const missing = throws(() => {
      Yuzuko.dlopen(library, {
        yuzuko_add: { parameters: ["i32", "i32"], result: "i32" },
        yuzuko_missing: { parameters: ["i32"], result: "i32" },
      });
    });
    assert(isError(missing), `missing type ${text(missing)}`);
    assert(text(missing) === OPEN_FAIL, text(missing));
    assert(add(1, 2) === 3, "original after missing");

    worker = new Worker(new URL("../workers/ffi.js", import.meta.url), {
      type: "module",
    });
    const inbox: FfiMessage[] = [];
    let waiting: ((value: FfiMessage) => void) | undefined;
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
      return new Promise<FfiMessage>((resolve, reject) => {
        const timer = setTimeout(() => {
          waiting = undefined;
          failing = undefined;
          reject(new Error("ffi worker timed out"));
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
    worker.postMessage({ path: library });
    const reply = await nextMessage();
    assert(reply.error === undefined, `worker error ${reply.error}`);
    assert(reply.value === 42, `worker value ${reply.value}`);

    const call = add;
    lib.close();
    open = false;
    assert(lib.symbols === lib.symbols, "symbols after close");
    const after = throws(() => {
      call(1, 1);
    });
    assert(isError(after), `after type ${text(after)}`);
    assert(text(after) === CLOSED, text(after));
    const again = throws(() => {
      lib?.close();
    });
    assert(isError(again), `again type ${text(again)}`);
    assert(text(again) === CLOSED, text(again));
    const invoked = throws(() => {
      Yuzuko.Library.prototype.close.call({});
    });
    assert(invoked instanceof TypeError, "invocation type");
    assert(text(invoked) === INVOCATION, text(invoked));
  } finally {
    worker?.terminate();
    if (open && lib) {
      open = false;
      try {
        lib.close();
      } catch {
        // The assertion failure may already have closed it.
      }
    }
  }
});

Yuzuko.test("a bad library does not stay open", () => {
  // @ts-expect-error The calls pass values dlopen rejects.
  const open: (
    path?: unknown,
    symbols?: unknown,
  ) => Yuzuko.Library = Yuzuko.dlopen;

  assert(text(throws(() => open())) === "Not enough arguments", "arity");
  assert(text(throws(() => open("lib"))) === "Not enough arguments", "one");

  let hooked = false;
  const evil = {
    toString() {
      hooked = true;
      return "/lib";
    },
  };
  const hook = throws(() => open(evil, {}));
  assert(hook instanceof TypeError, "hook type");
  assert(text(hook) === PATH_TYPE, text(hook));
  assert(hooked === false, "toString ran");

  const boxed = throws(() => open(Object("/lib"), {}));
  assert(boxed instanceof TypeError, "boxed type");
  assert(text(boxed) === PATH_TYPE, text(boxed));
  assert(text(throws(() => open("", {}))) === PATH_EMPTY, "empty");
  assert(text(throws(() => open("a\0b", {}))) === PATH_NUL, "nul");
  assert(text(throws(() => open(MISSING, undefined))) === SYMBOLS, "undefined");
  assert(text(throws(() => open(MISSING, 1))) === SYMBOLS, "number");

  const boom = new Error("getter");
  const throwing: Record<string, unknown> = {};
  Object.defineProperty(throwing, "yuzuko_add", {
    enumerable: true,
    get() {
      throw boom;
    },
  });
  assert(throws(() => open(MISSING, throwing)) === boom, "getter");

  assert(
    text(throws(() => open(MISSING, { nope: 1 }))) === DEFINITION,
    "definition",
  );
  assert(
    text(throws(() => open(MISSING, { nope: [] }))) === DEFINITION,
    "array",
  );
  // These load nothing only because the library is missing.
  for (
    const definition of [
      { parameters: ["i32", "f64"], result: "i32" },
      { parameters: ["u8", "i16", "u32", "u64", "f32", "bool"] },
      { parameters: [{ struct: ["u8", "f64"] }], result: "buffer" },
      { type: "u32" },
    ]
  ) {
    const thrown = throws(() => open(MISSING, { nope: definition }));
    assert(isError(thrown), text(thrown));
    assert(text(thrown) === OPEN_FAIL, text(thrown));
  }
  let resultHook = false;
  for (
    const definition of [
      { parameters: ["void"] },
      { parameters: ["int"] },
      { parameters: "i32" },
      { result: { struct: [] } },
      { result: { struct: ["void"] } },
      {
        result: {
          toString() {
            resultHook = true;
            return "i32";
          },
        },
      },
      { type: "void" },
    ]
  ) {
    const thrown = throws(() => open(MISSING, { nope: definition }));
    assert(thrown instanceof TypeError, text(thrown));
    assert(text(thrown) === UNSUPPORTED, text(thrown));
  }
  assert(resultHook === false, "result toString");
  assert(
    text(throws(() => open(MISSING, { "": { result: "i32" } }))) === NAME_EMPTY,
    "empty name",
  );
  assert(
    text(throws(() => open(MISSING, { "a\0b": { result: "i32" } })))
      === NAME_NUL,
    "nul name",
  );

  const many: Record<string, { result: "void" }> = {};
  for (let index = 0; index < 257; index += 1) {
    many[`s${index}`] = { result: "void" };
  }
  assert(text(throws(() => open(MISSING, many))) === TOO_MANY, "many");

  const hidden: Record<string, unknown> = {};
  Object.defineProperty(hidden, "bad", { enumerable: false, value: 1 });
  const absent = throws(() => open(MISSING, hidden));
  assert(isError(absent), `hidden type ${text(absent)}`);
  assert(text(absent) === OPEN_FAIL, text(absent));

  const missing = throws(() =>
    open(MISSING, { yuzuko_add: { parameters: ["i32"], result: "i32" } })
  );
  assert(isError(missing), `missing file ${text(missing)}`);
  assert(text(missing) === OPEN_FAIL, text(missing));
});

const WIDE = `#if defined(_WIN32)
#define YUZUKO_EXPORT __declspec(dllexport)
#else
#define YUZUKO_EXPORT
#endif

YUZUKO_EXPORT int yuzuko_fill(unsigned char *bytes, int length) {
  if (bytes == 0 || length < 4) {
    return -1;
  }
  bytes[0] = 1;
  bytes[1] = 2;
  bytes[2] = 3;
  bytes[3] = 4;
  return 4;
}

YUZUKO_EXPORT int yuzuko_length(const char *text) {
  if (text == 0) {
    return -1;
  }
  int length = 0;
  while (text[length] != 0) {
    length += 1;
  }
  return length;
}

YUZUKO_EXPORT int yuzuko_length_at(const char *text) {
  return yuzuko_length(text);
}

YUZUKO_EXPORT const char *yuzuko_word(void) {
  return "yuzuko";
}

YUZUKO_EXPORT const char *yuzuko_none(void) {
  return 0;
}

YUZUKO_EXPORT const char *yuzuko_bad_utf8(void) {
  return "a\\xff" "b";
}

YUZUKO_EXPORT void *yuzuko_identity(void *value) {
  return value;
}

static unsigned char yuzuko_slot[4];

YUZUKO_EXPORT void *yuzuko_store_ptr(void) {
  return yuzuko_slot;
}

YUZUKO_EXPORT int yuzuko_sum3(int a, int b, int c) {
  return a + b + c;
}

YUZUKO_EXPORT int yuzuko_sum4(int a, int b, int c, int d) {
  return a + b + c + d;
}

YUZUKO_EXPORT const char *yuzuko_echo(const char *text) {
  return text;
}
`;

const POINTER = "The value is not a pointer.";
const DATA = "The data must be a BufferSource.";
const DETACHED = "The buffer is detached.";
const STRING_TYPE = "The string must be a string.";
const STRING_NUL = "The string must not contain a null character.";

Yuzuko.test("pointers, buffers, and C strings cross the call", async () => {
  const dir = Yuzuko.makeTempDirSync({ prefix: "yuzuko-ffi-wide-" });
  const source = join(dir, "wide.c");
  const library = join(dir, libraryName());
  Yuzuko.writeTextFileSync(source, WIDE);
  const command = compileCommand(source, library);
  const compiled = await new Yuzuko.Command(command.command, {
    args: command.args,
  }).output();
  const stdout = new TextDecoder().decode(compiled.stdout);
  const stderr = new TextDecoder().decode(compiled.stderr);
  assert(
    compiled.code === 0,
    `compiler ${compiled.code} stdout ${stdout} stderr ${stderr}`,
  );

  const lib = Yuzuko.dlopen(library, {
    yuzuko_fill: { parameters: ["buffer", "i32"], result: "i32" },
    yuzuko_length: { parameters: ["cstring"], result: "i32" },
    yuzuko_length_at: { parameters: ["pointer"], result: "i32" },
    yuzuko_word: { result: "cstring" },
    yuzuko_none: { result: "cstring" },
    yuzuko_bad_utf8: { result: "cstring" },
    yuzuko_identity: { parameters: ["pointer"], result: "pointer" },
    yuzuko_store_ptr: { result: "pointer" },
    yuzuko_sum3: { parameters: ["i32", "i32", "i32"], result: "i32" },
    yuzuko_sum4: { parameters: ["i32", "i32", "i32", "i32"], result: "i32" },
    yuzuko_echo: { parameters: ["cstring"], result: "cstring" },
  });
  let open = true;
  try {
    const fill = lib.symbols["yuzuko_fill"]!;
    const length = lib.symbols["yuzuko_length"]!;
    const lengthAt = lib.symbols["yuzuko_length_at"]!;
    const word = lib.symbols["yuzuko_word"]!;
    const none = lib.symbols["yuzuko_none"]!;
    const badUtf8 = lib.symbols["yuzuko_bad_utf8"]!;
    const identity = lib.symbols["yuzuko_identity"]!;
    const store = lib.symbols["yuzuko_store_ptr"]!;
    const sum3 = lib.symbols["yuzuko_sum3"]!;
    const sum4 = lib.symbols["yuzuko_sum4"]!;
    const echo = lib.symbols["yuzuko_echo"]!;
    assert(fill.length === 2, "fill length");
    assert(sum3.length === 3, "sum3 length");
    assert(sum4.length === 4, "sum4 length");
    assert(word.length === 0, "word length");
    assert(identity.length === 1, "identity length");

    const raw = new Uint8Array(8);
    const view = raw.subarray(2);
    assert(fill(view, view.byteLength) === 4, "fill view");
    assert(raw[0] === 0 && raw[1] === 0, "fill left the prefix");
    assert(
      raw[2] === 1 && raw[3] === 2 && raw[4] === 3 && raw[5] === 4,
      `fill bytes ${raw.join(",")}`,
    );
    const short = new Uint8Array(4);
    assert(fill(short, 3) === -1, "fill short");
    assert(short[0] === 0 && short[1] === 0, "fill short wrote");

    const buffer = new ArrayBuffer(4);
    assert(fill(buffer, 4) === 4, "fill buffer");
    const bufferBytes = new Uint8Array(buffer);
    assert(
      bufferBytes[0] === 1
        && bufferBytes[1] === 2
        && bufferBytes[2] === 3
        && bufferBytes[3] === 4,
      "fill buffer bytes",
    );
    const shared = new SharedArrayBuffer(4);
    assert(fill(shared, 4) === 4, "fill shared");
    const sharedBytes = new Uint8Array(shared);
    assert(sharedBytes[0] === 1 && sharedBytes[3] === 4, "fill shared bytes");
    const empty = new Uint8Array(0);
    assert(fill(empty, 0) === -1, "fill empty");

    assert(length("yuzuko") === 6, "length");
    assert(length("") === 0, "empty string");
    assert(echo("hello") === "hello", "echo");
    assert(echo("") === "", "echo empty");
    assert(word() === "yuzuko", `word ${String(word())}`);
    assert(none() === null, `none ${String(none())}`);
    assert(badUtf8() === "a\uFFFDb", `utf8 ${badUtf8()}`);
    assert(sum3(20, 21, 1) === 42, "sum3");
    assert(sum4(1, 2, 3, 4) === 10, "sum4");
    assert(sum4(-1, 1, 0, 0) === 0, "sum4 sign");

    assert(identity(null) === null, "null pointer");
    const slot = store() as Yuzuko.PointerValue;
    assert(slot !== null && typeof slot === "object", "slot");
    assert(Object.getPrototypeOf(slot) === null, "slot prototype");
    assert(
      Yuzuko.UnsafePointer.equals(slot, store() as Yuzuko.PointerValue),
      "stable slot",
    );
    assert(
      Yuzuko.UnsafePointer.equals(
        slot,
        identity(slot) as Yuzuko.PointerValue,
      ),
      "identity slot",
    );
    assert(lengthAt(null) === -1, "length at null");
    assert(lengthAt(slot) === 0, "length at slot");
    for (const bad of [undefined, 0n, 1, Object(1), {}]) {
      const thrown = throws(() => identity(bad as never));
      assert(text(thrown) === POINTER, `${String(bad)} ${text(thrown)}`);
    }

    let stringHook = false;
    const evil = {
      toString() {
        stringHook = true;
        return "hi";
      },
    };
    const stringError = throws(() => {
      // @ts-expect-error A cstring rejects a non-string.
      length(evil);
    });
    assert(stringError instanceof TypeError, "cstring type");
    assert(text(stringError) === STRING_TYPE, text(stringError));
    assert(stringHook === false, "cstring toString");
    const numeric = throws(() => length(1 as never));
    assert(text(numeric) === STRING_TYPE, "cstring number");
    assert(
      text(throws(() => length("a\0b"))) === STRING_NUL,
      "cstring nul",
    );
    assert(fill(null, 4) === -1, "null buffer");
    assert(text(throws(() => fill(1 as never, 4))) === DATA, "not a buffer");

    const detachedBuffer = new ArrayBuffer(4);
    const detachedView = new Uint8Array(detachedBuffer);
    structuredClone(detachedView, { transfer: [detachedBuffer] });
    const detached = throws(() => fill(detachedView, 4));
    assert(detached instanceof TypeError, "detached type");
    assert(text(detached) === DETACHED, text(detached));

    lib.close();
    open = false;
    const after = throws(() => word());
    assert(isError(after), `after close ${text(after)}`);
    assert(text(after) === CLOSED, text(after));
  } finally {
    if (open) {
      open = false;
      try {
        lib.close();
      } catch {
        // The assertion failure may already have closed it.
      }
    }
  }
});

const FULL = `#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#if defined(_WIN32)
#include <windows.h>
#define YUZUKO_EXPORT __declspec(dllexport)
#else
#include <pthread.h>
#define YUZUKO_EXPORT
#endif

YUZUKO_EXPORT uint32_t yuzuko_version = 7;
YUZUKO_EXPORT int64_t yuzuko_big = -5;

YUZUKO_EXPORT double yuzuko_mix(
    uint8_t a, int16_t b, uint32_t c, int64_t d, float e, double f, bool g) {
  return a + b + c + (double)d + e + f + (g ? 1000 : 0);
}
YUZUKO_EXPORT uint64_t yuzuko_u64(uint64_t value) { return value; }
YUZUKO_EXPORT int8_t yuzuko_i8(int8_t value) { return value; }
YUZUKO_EXPORT float yuzuko_half(float value) { return value / 2; }
YUZUKO_EXPORT bool yuzuko_not(bool value) { return !value; }

typedef struct { uint8_t tag; double x; int32_t y; } Point;
YUZUKO_EXPORT Point yuzuko_move(Point point) {
  point.tag += 1;
  point.x += 0.5;
  point.y -= 1;
  return point;
}

typedef int (*Binary)(int, int);
static int yuzuko_sub(int a, int b) { return a - b; }
YUZUKO_EXPORT Binary yuzuko_subtract(void) { return yuzuko_sub; }
YUZUKO_EXPORT int yuzuko_apply(Binary run, int a, int b) { return run(a, b); }

typedef Point (*Shift)(Point, const char *);
YUZUKO_EXPORT double yuzuko_shift(Shift shift) {
  Point point = { 1, 2.5, 3 };
  Point moved = shift(point, "from c");
  return moved.tag + moved.x + moved.y;
}

typedef struct { Binary run; int result; } Call;
#if defined(_WIN32)
static DWORD WINAPI yuzuko_call(void *data) {
  Call *call = data;
  call->result = call->run(30, 12);
  return 0;
}
YUZUKO_EXPORT int yuzuko_on_thread(Binary run) {
  Call call = { run, 0 };
  HANDLE thread = CreateThread(0, 0, yuzuko_call, &call, 0, 0);
  WaitForSingleObject(thread, INFINITE);
  CloseHandle(thread);
  return call.result;
}
#else
static void *yuzuko_call(void *data) {
  Call *call = data;
  call->result = call->run(30, 12);
  return 0;
}
YUZUKO_EXPORT int yuzuko_on_thread(Binary run) {
  Call call = { run, 0 };
  pthread_t thread;
  pthread_create(&thread, 0, yuzuko_call, &call);
  pthread_join(thread, 0);
  return call.result;
}
#endif

static unsigned char yuzuko_bytes[32] = {
  1, 0xff, 2, 0, 0xfe, 0xff, 3, 0, 0, 0, 'h', 'i', 0
};
YUZUKO_EXPORT void *yuzuko_memory(void) { return yuzuko_bytes; }
`;

async function build(
  name: string,
  code: string,
): Promise<{ dir: string; library: string }> {
  const dir = Yuzuko.makeTempDirSync({ prefix: `yuzuko-ffi-${name}-` });
  const source = join(dir, `${name}.c`);
  const library = join(dir, libraryName());
  Yuzuko.writeTextFileSync(source, code);
  const command = compileCommand(source, library);
  const compiled = await new Yuzuko.Command(command.command, {
    args: command.args,
  }).output();
  const stderr = new TextDecoder().decode(compiled.stderr);
  assert(compiled.code === 0, `compiler ${compiled.code} ${stderr}`);
  return { dir, library };
}

const POINT = { struct: ["u8", "f64", "i32"] } as const;
const BINARY = { parameters: ["i32", "i32"], result: "i32" } as const;

function point(tag: number, x: number, y: number): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(24);
  const view = new DataView(bytes.buffer);
  view.setUint8(0, tag);
  view.setFloat64(8, x, true);
  view.setInt32(16, y, true);
  return bytes;
}

function fields(bytes: Uint8Array): number[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset);
  return [
    view.getUint8(0),
    view.getFloat64(8, true),
    view.getInt32(16, true),
  ];
}

Yuzuko.test("every type, callbacks, and the Unsafe classes", async () => {
  const { library } = await build("full", FULL);
  const lib = Yuzuko.dlopen(new URL(`file://${library}`), {
    version: { name: "yuzuko_version", type: "u32" },
    yuzuko_big: { type: "i64" },
    absent: { parameters: [], result: "void", optional: true },
    yuzuko_mix: {
      parameters: ["u8", "i16", "u32", "i64", "f32", "f64", "bool"],
      result: "f64",
    },
    yuzuko_u64: { parameters: ["u64"], result: "u64" },
    yuzuko_i8: { parameters: ["i8"], result: "i8" },
    yuzuko_half: { parameters: ["f32"], result: "f32" },
    yuzuko_not: { parameters: ["bool"], result: "bool" },
    yuzuko_move: { parameters: [POINT], result: POINT },
    yuzuko_subtract: { result: "function" },
    yuzuko_apply: { parameters: ["function", "i32", "i32"], result: "i32" },
    yuzuko_shift: { parameters: ["function"], result: "f64" },
    later: {
      name: "yuzuko_on_thread",
      parameters: ["function"],
      result: "i32",
      nonblocking: true,
    },
    yuzuko_memory: { result: "pointer" },
  });
  const s = lib.symbols as any;
  assert(s.version === 7, `version ${s.version}`);
  assert(s.yuzuko_big === -5n, `big ${s.yuzuko_big}`);
  assert(s.absent === null, "optional");
  const mixed = s.yuzuko_mix(200, -2, 3_000_000_000, -4n, 1.5, 0.25, true);
  assert(mixed === 3_000_001_195.75, `mix ${mixed}`);
  assert(s.yuzuko_u64(2n ** 64n - 1n) === 2n ** 64n - 1n, "u64");
  assert(s.yuzuko_u64(5) === 5n, "u64 from a number");
  assert(s.yuzuko_i8(-128) === -128, "i8");
  assert(s.yuzuko_half(3) === 1.5, "f32");
  assert(s.yuzuko_not(false) === true, "bool");
  const moved = s.yuzuko_move(point(1, 2, 3));
  assert(fields(moved).join() === "2,2.5,2", `struct ${fields(moved)}`);
  assert(
    text(throws(() => s.yuzuko_move(new Uint8Array(8))))
      === "The buffer is smaller than the struct.",
    "short struct",
  );

  const subtract = new Yuzuko.UnsafeFnPointer(s.yuzuko_subtract(), BINARY);
  assert(subtract.call(50, 8) === 42, "function pointer");

  let calls = 0;
  const add = new Yuzuko.UnsafeCallback(BINARY, (a, b) => {
    calls++;
    return a + b;
  });
  assert(add.pointer !== null, "callback pointer");
  assert(s.yuzuko_apply(add.pointer, 40, 2) === 42, "callback");
  assert(s.yuzuko_apply(subtract.pointer, 40, 2) === 38, "a C function");
  // A callback may call back into the library.
  const nested = new Yuzuko.UnsafeCallback(BINARY, (a, b) => {
    return s.yuzuko_apply(add.pointer, a, b) as number;
  });
  assert(s.yuzuko_apply(nested.pointer, 1, 2) === 3, "nested");

  const boom = new Error("boom");
  const failing = new Yuzuko.UnsafeCallback(BINARY, () => {
    throw boom;
  });
  assert(throws(() => s.yuzuko_apply(failing.pointer, 1, 2)) === boom, "throw");

  const shift = new Yuzuko.UnsafeCallback(
    { parameters: [POINT, "cstring"], result: POINT },
    (bytes: any, from: any) => {
      assert(from === "from c", `from ${from}`);
      const [tag, x, y] = fields(bytes);
      return point(tag! + 1, x! + 1, y! + 1);
    },
  );
  const shifted = s.yuzuko_shift(shift.pointer);
  assert(shifted === 9.5, `shift ${shifted}`);

  // C calls from a thread of its own while the call runs off this one.
  calls = 0;
  const value = await s.later(add.pointer);
  assert(value === 42 && calls === 1, `thread ${value} ${calls}`);

  // Closing a callback while it runs is allowed.
  const once = new Yuzuko.UnsafeCallback(BINARY, (a, b) => {
    once.close();
    return a * b;
  });
  assert(s.yuzuko_apply(once.pointer, 6, 7) === 42, "close inside");
  assert(once.callback === undefined, "closed");

  const safe = Yuzuko.UnsafeCallback.threadSafe(BINARY, (a, b) => a + b);
  assert(safe.ref() === 2 && safe.unref() === 1 && safe.unref() === 0, "refs");
  for (const callback of [add, nested, failing, shift, safe]) {
    callback.close();
  }

  const memory = s.yuzuko_memory() as Yuzuko.PointerObject;
  const view = new Yuzuko.UnsafePointerView(memory);
  assert(view.pointer === memory, "view pointer");
  assert(view.getUint8() === 1 && view.getBool(), "u8");
  assert(view.getInt8(1) === -1, "i8");
  assert(view.getUint16(2) === 2 && view.getInt16(4) === -2, "16 bits");
  assert(view.getUint32(6) === 3 && view.getInt32(6) === 3, "32 bits");
  assert(view.getCString(10) === "hi", "string");
  assert(
    Yuzuko.UnsafePointerView.getCString(memory, 10) === "hi",
    "static string",
  );
  const alias = new Uint8Array(view.getArrayBuffer(4, 10));
  const copy = new Uint8Array(2);
  view.copyInto(copy, 10);
  assert(copy.join() === "104,105", `copy ${copy}`);
  alias[0] = 72;
  assert(view.getCString(10) === "Hi", "the buffer is the memory");

  const { UnsafePointer } = Yuzuko;
  assert(UnsafePointer.create(0n) === null, "null");
  assert(UnsafePointer.value(null) === 0n, "null value");
  const address = UnsafePointer.value(memory);
  assert(
    UnsafePointer.equals(UnsafePointer.create(address), memory),
    "create",
  );
  assert(
    UnsafePointer.value(UnsafePointer.offset(memory, 10)) === address + 10n,
    "offset",
  );
  const own = new Uint8Array([9, 8, 7]);
  const pointer = UnsafePointer.of(own)!;
  assert(new Yuzuko.UnsafePointerView(pointer).getUint8(1) === 8, "of");

  lib.close();
});
