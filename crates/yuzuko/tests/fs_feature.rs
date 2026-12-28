use std::path::PathBuf;
use std::process::Command;

#[cfg(feature = "fs")]
use std::fs;
#[cfg(feature = "fs")]
use std::io::Read;
#[cfg(feature = "fs")]
use std::process::Stdio;
#[cfg(feature = "fs")]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(feature = "fs")]
use std::thread;
#[cfg(feature = "fs")]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn types() -> String {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["run", "tests/fs/fs_build.ts"])
    .output()
    .expect("spawn yuzuko");
  assert_eq!(
    output.status.code(),
    Some(0),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[cfg(feature = "fs")]
#[test]
fn a_file_object_from_a_path() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/fs/file_test.ts"])
    .output()
    .expect("yuzuko runs");
  assert!(
    output.status.success(),
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
}

#[cfg(feature = "fs")]
#[test]
fn fs_feature_installs_the_file_system() {
  assert_eq!(
    types(),
    "function function function function function function function function function object object function"
  );
}

#[cfg(not(feature = "fs"))]
#[test]
fn fs_feature_omits_the_file_system() {
  assert_eq!(
    types(),
    "undefined undefined undefined undefined undefined undefined undefined undefined undefined undefined object undefined"
  );
}

#[cfg(feature = "fs")]
#[test]
fn fs_feature_round_trip() {
  static NEXT: AtomicU64 = AtomicU64::new(0);
  let tick = NEXT.fetch_add(1, Ordering::Relaxed);
  let nanos = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|duration| duration.as_nanos())
    .unwrap_or(0);
  let dir = std::env::temp_dir().join(format!(
    "yuzuko-fs-roundtrip-{}-{}-{}",
    std::process::id(),
    nanos,
    tick
  ));
  fs::create_dir_all(&dir).expect("temp dir");
  let _guard = DirGuard(dir.clone());
  fs::write(dir.join("main.js"), MAIN).expect("main.js");
  fs::write(dir.join("worker.js"), WORKER).expect("worker.js");

  let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
  command.current_dir(&dir).args(["run", "-A", "main.js"]);
  let (code, stdout, stderr) =
    output_with_timeout(command, Duration::from_secs(45));
  assert_eq!(
    (code, stdout.trim()),
    (Some(0), "ok"),
    "stdout:\n{stdout}\nstderr:\n{stderr}"
  );
}

#[cfg(feature = "fs")]
fn output_with_timeout(
  mut command: Command,
  timeout: Duration,
) -> (Option<i32>, String, String) {
  let mut child = command
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let mut stdout_pipe = child.stdout.take().expect("stdout");
  let mut stderr_pipe = child.stderr.take().expect("stderr");
  let stdout_thread = thread::spawn(move || {
    let mut buf = Vec::new();
    let _ = stdout_pipe.read_to_end(&mut buf);
    buf
  });
  let stderr_thread = thread::spawn(move || {
    let mut buf = Vec::new();
    let _ = stderr_pipe.read_to_end(&mut buf);
    buf
  });
  let started = Instant::now();
  let status = loop {
    match child.try_wait() {
      Ok(Some(status)) => break status,
      Ok(None) if started.elapsed() > timeout => {
        let _ = child.kill();
        let status = child.wait().expect("wait after kill");
        let stdout =
          String::from_utf8_lossy(&stdout_thread.join().unwrap_or_default())
            .into_owned();
        let stderr =
          String::from_utf8_lossy(&stderr_thread.join().unwrap_or_default())
            .into_owned();
        panic!(
          "timed out after {timeout:?}: {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
      }
      Ok(None) => thread::sleep(Duration::from_millis(50)),
      Err(error) => panic!("wait failed: {error}"),
    }
  };
  let stdout =
    String::from_utf8_lossy(&stdout_thread.join().expect("stdout thread"))
      .into_owned();
  let stderr =
    String::from_utf8_lossy(&stderr_thread.join().expect("stderr thread"))
      .into_owned();
  (status.code(), stdout, stderr)
}

#[cfg(feature = "fs")]
struct DirGuard(PathBuf);

#[cfg(feature = "fs")]
impl Drop for DirGuard {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

#[cfg(feature = "fs")]
const MAIN: &str = r#"
function check(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}

await Yuzuko.writeTextFile("note.txt", "hello");
check((await Yuzuko.readTextFile("note.txt")) === "hello", "readTextFile");
check(Yuzuko.readTextFileSync("note.txt") === "hello", "readTextFileSync");
const bytes = await Yuzuko.readFile("note.txt");
check(bytes.length === 5 && bytes[0] === 104, "readFile");
const syncBytes = Yuzuko.readFileSync("note.txt");
check(syncBytes.length === 5 && syncBytes[0] === 104, "readFileSync");

await Yuzuko.mkdir("sub/nested", { recursive: true });
const file = await Yuzuko.open("sub/nested/data.bin", {
  write: true,
  create: true,
  read: true,
});
const written = await file.write(new Uint8Array([120, 121, 122]));
check(written === 3, "write " + written);
const position = await file.seek(0, Yuzuko.SeekMode.Start);
check(position === 0, "seek " + position);
const view = new Uint8Array(3);
const count = await file.read(view);
check(
  count === 3 && view[0] === 120 && view[1] === 121 && view[2] === 122,
  "read " + count,
);
await file.close();

const info = await Yuzuko.stat("note.txt");
check(info.isFile === true && info.size === 5, "stat");
const linked = await Yuzuko.lstat("note.txt");
check(linked.isSymlink === false, "lstat");

const opened = Yuzuko.openSync("note.txt");
opened.close();
let closed = false;
try {
  opened.readSync(new Uint8Array(1));
} catch (error) {
  closed = error instanceof Yuzuko.errors.BadResource;
}
check(closed, "closed");

if (typeof Symbol.dispose === "symbol") {
  const disposable = Yuzuko.openSync("note.txt");
  disposable[Symbol.dispose]();
  let disposed = false;
  try {
    disposable.readSync(new Uint8Array(1));
  } catch (error) {
    disposed = error instanceof Yuzuko.errors.BadResource;
  }
  check(disposed, "dispose");
}

let exists = false;
try {
  Yuzuko.mkdirSync("sub");
} catch (error) {
  exists = error instanceof Yuzuko.errors.AlreadyExists;
}
check(exists, "mkdir exists");

let directory = false;
try {
  Yuzuko.readFileSync("sub");
} catch (error) {
  directory = error instanceof Yuzuko.errors.IsADirectory;
}
check(directory, "directory");

const names = [...Yuzuko.readDirSync(".")].map((entry) => entry.name);
const listed = [];
for await (const entry of Yuzuko.readDir(".")) listed.push(entry.name);
check(listed.sort().join() === [...names].sort().join(), "async readDir");

// An asynchronous function rejects where the synchronous one throws.
for (
  const call of [
    () => Yuzuko.readFile(1),
    () => Yuzuko.stat("absent"),
    () => Yuzuko.readDir("absent")[Symbol.asyncIterator]().next(),
  ]
) {
  const promise = call();
  check(promise instanceof Promise, "promise " + call);
  let rejected = false;
  await promise.catch(() => rejected = true);
  check(rejected, "rejects " + call);
}
Yuzuko.readDir("absent");

const aborted = AbortSignal.abort(new Error("stop"));
for (
  const call of [
    () => Yuzuko.readFile("note.txt", { signal: aborted }),
    () => Yuzuko.readTextFile("note.txt", { signal: aborted }),
    () => Yuzuko.writeFile("aborted", new Uint8Array(1), { signal: aborted }),
    () => Yuzuko.writeTextFile("aborted", "x", { signal: aborted }),
  ]
) {
  let reason;
  await call().catch((error) => reason = error);
  check(reason === aborted.reason, "aborted " + call);
}
check(!names.includes("aborted"), "nothing written");
const during = new AbortController();
const reading = Yuzuko.readTextFile("note.txt", { signal: during.signal });
during.abort();
let during_name;
await reading.catch((error) => during_name = error.name);
check(during_name === "AbortError", "abort while reading " + during_name);
check(
  names.includes("note.txt") && names.includes("sub"),
  "readDir " + names.join(","),
);

await Yuzuko.copyFile("note.txt", "copy.txt");
await Yuzuko.rename("copy.txt", "moved.txt");
Yuzuko.truncateSync("moved.txt", 2);
check(Yuzuko.readTextFileSync("moved.txt") === "he", "truncate");
check(Yuzuko.realPathSync("moved.txt").length > 0, "realPath");

const temp = Yuzuko.makeTempFileSync({ prefix: "yz-", suffix: ".txt" });
check(temp.includes("yz-") && temp.endsWith(".txt"), "temp " + temp);
Yuzuko.removeSync(temp);

Yuzuko.removeSync("sub", { recursive: true });
Yuzuko.removeSync("moved.txt");
let missing = false;
try {
  Yuzuko.statSync("moved.txt");
} catch (error) {
  missing = error instanceof Yuzuko.errors.NotFound;
}
check(missing, "missing");

await Yuzuko.writeTextFile("note.txt", "hello");
const worker = new Worker(new URL("./worker.js", import.meta.url), {
  type: "module",
});
try {
  const reply = await new Promise((resolve, reject) => {
    worker.onmessage = (event) => resolve(event.data);
    worker.onerror = (event) => {
      reject(new Error(String(event.message || "worker error")));
    };
  });
  check(reply === "hello", "worker " + reply);
} finally {
  worker.terminate();
}

const previousMask = Yuzuko.umask(0o077);
const duringMask = Yuzuko.umask(previousMask);
const unix = duringMask === 0o077;

await Yuzuko.writeTextFile("mode.txt", "m");
Yuzuko.chmodSync("mode.txt", 0o644);
await Yuzuko.chmod("mode.txt", 0o644);
if (unix) {
  const mode = Yuzuko.statSync("mode.txt").mode & 0o777;
  check(mode === 0o644, "chmod " + mode.toString(8));
}
Yuzuko.removeSync("mode.txt");

if (unix) {
  const info = Yuzuko.statSync("note.txt");
  Yuzuko.chownSync("note.txt", null, null);
  Yuzuko.chownSync("note.txt", info.uid, info.gid);
} else {
  let owner = false;
  try {
    Yuzuko.chownSync("missing-owner.txt", null, null);
  } catch (error) {
    owner = error instanceof Yuzuko.errors.NotSupported
      && error.message === "Changing the owner is not supported on Windows.";
  }
  check(owner, "chown");
}

let badMask = false;
try {
  Yuzuko.umask(null);
} catch (error) {
  badMask = error instanceof TypeError;
}
check(badMask, "umask");

Yuzuko.writeTextFileSync("link-src.txt", "L");
let hardLinked = false;
try {
  Yuzuko.linkSync("link-src.txt", "link-dst.txt");
  hardLinked = Yuzuko.readTextFileSync("link-dst.txt") === "L";
} catch (error) {
  hardLinked = !unix && error instanceof Yuzuko.errors.PermissionDenied;
}
check(hardLinked, "link");

let badType = false;
try {
  Yuzuko.symlinkSync("link-src.txt", "bad-link", { type: "nope" });
} catch (error) {
  badType = error instanceof TypeError;
}
check(badType, "link type");

let symlinked = false;
try {
  Yuzuko.symlinkSync("link-src.txt", "link-sym");
  symlinked = Yuzuko.readLinkSync("link-sym") === "link-src.txt";
  if (symlinked) {
    symlinked = (await Yuzuko.readLink("link-sym")) === "link-src.txt";
  }
} catch (error) {
  symlinked = !unix && error instanceof Yuzuko.errors.PermissionDenied;
}
check(symlinked, "symlink");

let badTime = false;
try {
  Yuzuko.utimeSync("note.txt", "1700000000", 0);
} catch (error) {
  badTime = error instanceof TypeError
    && error.message === "The time must be a Date or a finite number.";
}
check(badTime, "utime type");

let outOfRange = false;
try {
  Yuzuko.utimeSync("note.txt", 1e20, 0);
} catch (error) {
  outOfRange = error instanceof TypeError
    && error.message === "The time is out of range.";
}
check(outOfRange, "utime range");

const stamp = new Date(1700000000000);
Yuzuko.utimeSync("note.txt", stamp, 1700000000);
const timed = Yuzuko.statSync("note.txt");
check(
  timed.mtime instanceof Date
    && Math.abs(timed.mtime.getTime() - 1700000000000) < 2000,
  "utime",
);
const timedFile = Yuzuko.openSync("note.txt");
timedFile.utimeSync(1700000000, stamp);
timedFile.close();

const locked = Yuzuko.openSync("note.txt", { read: true, write: true });
const tried = locked.tryLockSync();
check(tried === true || tried === false, "tryLock");
if (tried) {
  locked.unlockSync();
}
await locked.lock(true);
await locked.unlock();
check(locked.isTerminal() === false, "isTerminal");
let raw = false;
try {
  locked.setRaw(true);
} catch (error) {
  raw = error instanceof Yuzuko.errors.NotSupported
    && error.message === "The file is not a terminal.";
}
check(raw, "setRaw");
locked.setRaw(false);

let readableThis = false;
try {
  Object.getOwnPropertyDescriptor(
    Yuzuko.FsFile.prototype,
    "readable",
  ).get.call(undefined);
} catch (error) {
  readableThis = error instanceof TypeError;
}
check(readableThis, "readable this");

Yuzuko.writeTextFileSync("brand.txt", "brand");
const brandFile = Yuzuko.openSync("brand.txt", { read: true, write: true });
const savedNamespace = globalThis.Yuzuko;
const savedFile = savedNamespace.FsFile;
const readableGet = Object.getOwnPropertyDescriptor(
  savedFile.prototype,
  "readable",
).get;
const writableGet = Object.getOwnPropertyDescriptor(
  savedFile.prototype,
  "writable",
).get;
const savedUint8 = Uint8Array;
const savedTypeError = TypeError;
const savedReadable = ReadableStream;
const savedWritable = WritableStream;
const savedArrayBuffer = ArrayBuffer;
const savedShared = SharedArrayBuffer;
const savedIsView = ArrayBuffer.isView;
const savedIsPrototypeOf = Object.prototype.isPrototypeOf;
const savedRead = savedFile.prototype.read;
const savedWrite = savedFile.prototype.write;
const controllerProto = ReadableStreamDefaultController.prototype;
const savedEnqueue = controllerProto.enqueue;
const savedClose = controllerProto.close;
const uint8Descriptor = Object.getOwnPropertyDescriptor(globalThis, "Uint8Array");
const typeDescriptor = Object.getOwnPropertyDescriptor(globalThis, "TypeError");
const readableDescriptor = Object.getOwnPropertyDescriptor(globalThis, "ReadableStream");
const writableDescriptor = Object.getOwnPropertyDescriptor(globalThis, "WritableStream");
const bufferDescriptor = Object.getOwnPropertyDescriptor(globalThis, "ArrayBuffer");
const sharedDescriptor = Object.getOwnPropertyDescriptor(globalThis, "SharedArrayBuffer");
const poisonBytes = new savedUint8([65, 66]);
const poisonView = new DataView(new savedArrayBuffer(1));
poisonView.setUint8(0, 67);
const poisonRaw = new savedArrayBuffer(1);
new savedUint8(poisonRaw)[0] = 68;
const wideBuffer = new savedArrayBuffer(2);
new savedUint8(wideBuffer).set([69, 70]);
const wide = new Uint16Array(wideBuffer);
const shared = new savedShared(1);
new savedUint8(shared)[0] = 71;
try {
  savedNamespace.FsFile = function FsFile() {};
  Object.defineProperty(savedFile, Symbol.hasInstance, {
    configurable: true,
    value: (candidate) => !savedFile.prototype.isPrototypeOf(candidate),
  });
  Object.defineProperty(savedUint8, Symbol.hasInstance, {
    configurable: true,
    value: (candidate) => !savedUint8.prototype.isPrototypeOf(candidate),
  });
  Object.defineProperty(savedArrayBuffer, Symbol.hasInstance, {
    configurable: true,
    value: (candidate) => !savedArrayBuffer.prototype.isPrototypeOf(candidate),
  });
  Object.defineProperty(savedShared, Symbol.hasInstance, {
    configurable: true,
    value: (candidate) => !savedShared.prototype.isPrototypeOf(candidate),
  });
  globalThis.Uint8Array = function Uint8Array() { throw new savedTypeError("poison uint8"); };
  globalThis.TypeError = function TypeError() { throw new savedTypeError("poison type"); };
  globalThis.ReadableStream = function ReadableStream() { throw new savedTypeError("poison readable"); };
  globalThis.WritableStream = function WritableStream() { throw new savedTypeError("poison writable"); };
  globalThis.ArrayBuffer = function ArrayBuffer() { throw new savedTypeError("poison buffer"); };
  globalThis.SharedArrayBuffer = function SharedArrayBuffer() { throw new savedTypeError("poison shared"); };
  ArrayBuffer.isView = function isView() { throw new savedTypeError("poison view"); };
  savedFile.prototype.read = function read() { throw new savedTypeError("poison read"); };
  savedFile.prototype.write = function write() { throw new savedTypeError("poison write"); };
  controllerProto.enqueue = function enqueue() { throw new savedTypeError("poison enqueue"); };
  controllerProto.close = function close() { throw new savedTypeError("poison close"); };
  Object.prototype.isPrototypeOf = function isPrototypeOf() {
    throw new savedTypeError("poison prototype");
  };
  let prototypeIgnored = false;
  try {
    prototypeIgnored = writableGet.call(brandFile) !== undefined;
  } catch (error) {
    prototypeIgnored = false;
  }
  Object.prototype.isPrototypeOf = savedIsPrototypeOf;
  check(prototypeIgnored, "writable ignores isPrototypeOf");
  const fake = Object.create(savedFile.prototype);
  let fakeRejected = false;
  try {
    writableGet.call(fake);
  } catch (error) {
    fakeRejected = error instanceof savedTypeError
      && error.message === "illegal invocation";
  }
  check(fakeRejected, "writable prototype is not the brand");
  delete globalThis.Yuzuko;
  const replacedWritable = writableGet.call(brandFile);
  check(savedWritable.prototype.isPrototypeOf(replacedWritable), "writable after poison");
  check(writableGet.call(brandFile) === replacedWritable, "same writable");
  let branded = false;
  try {
    writableGet.call({});
  } catch (error) {
    branded = error instanceof savedTypeError
      && error.message === "illegal invocation";
  }
  check(branded, "writable brand");
  const writer = replacedWritable.getWriter();
  await writer.write(poisonBytes);
  await writer.write(poisonView);
  await writer.write(poisonRaw);
  await writer.write(wide);
  await writer.write(shared);
  brandFile.seekSync(0, 0);
  const replacedReadable = readableGet.call(brandFile);
  check(savedReadable.prototype.isPrototypeOf(replacedReadable), "readable after poison");
  check(readableGet.call(brandFile) === replacedReadable, "same readable");
  const reader = replacedReadable.getReader();
  const chunk = await reader.read();
  const streamBytes = chunk.value;
  check(
    chunk.done === false
      && streamBytes
      && streamBytes.length === 7
      && streamBytes[0] === 65
      && streamBytes[1] === 66
      && streamBytes[2] === 67
      && streamBytes[3] === 68
      && streamBytes[4] === 69
      && streamBytes[5] === 70
      && streamBytes[6] === 71,
    "poison bytes",
  );
  await reader.cancel();
  let source = false;
  try {
    await writer.write({});
  } catch (error) {
    source = error instanceof savedTypeError
      && error.message === "Data must be a BufferSource.";
  }
  check(source, "buffer source");
} finally {
  if (uint8Descriptor) Object.defineProperty(globalThis, "Uint8Array", uint8Descriptor);
  if (typeDescriptor) Object.defineProperty(globalThis, "TypeError", typeDescriptor);
  if (readableDescriptor) Object.defineProperty(globalThis, "ReadableStream", readableDescriptor);
  if (writableDescriptor) Object.defineProperty(globalThis, "WritableStream", writableDescriptor);
  if (bufferDescriptor) Object.defineProperty(globalThis, "ArrayBuffer", bufferDescriptor);
  if (sharedDescriptor) Object.defineProperty(globalThis, "SharedArrayBuffer", sharedDescriptor);
  ArrayBuffer.isView = savedIsView;
  Object.prototype.isPrototypeOf = savedIsPrototypeOf;
  savedFile.prototype.read = savedRead;
  savedFile.prototype.write = savedWrite;
  controllerProto.enqueue = savedEnqueue;
  controllerProto.close = savedClose;
  Reflect.deleteProperty(savedFile, Symbol.hasInstance);
  Reflect.deleteProperty(savedUint8, Symbol.hasInstance);
  Reflect.deleteProperty(savedArrayBuffer, Symbol.hasInstance);
  Reflect.deleteProperty(savedShared, Symbol.hasInstance);
  savedNamespace.FsFile = savedFile;
  globalThis.Yuzuko = savedNamespace;
}
let brandClosed = false;
try {
  brandFile.close();
} catch (error) {
  brandClosed = error instanceof Yuzuko.errors.BadResource;
}
check(brandClosed, "cancelling readable closed the file");

check(locked.writable === locked.writable, "writable");
const writer = locked.writable.getWriter();
await writer.write(new Uint8Array([33]));
await writer.close();
let lockedClosed = false;
try {
  locked.readSync(new Uint8Array(1));
} catch (error) {
  lockedClosed = error instanceof Yuzuko.errors.BadResource;
}
check(lockedClosed, "closing writable closed the file");
const again = Yuzuko.openSync("note.txt");
again.seekSync(1, 0);
check(again.readable === again.readable, "readable");
const reader = again.readable.getReader();
const chunk = await reader.read();
const streamBytes = chunk.value;
check(
  chunk.done === false
    && streamBytes
    && streamBytes.length === 4
    && streamBytes[0] === 101
    && streamBytes[1] === 108
    && streamBytes[2] === 108
    && streamBytes[3] === 111,
  "stream",
);
await reader.cancel();

let constructed = false;
try {
  new Yuzuko.FsWatcher();
} catch (error) {
  constructed = error instanceof TypeError;
}
check(constructed, "FsWatcher");

let invoked = false;
try {
  Yuzuko.FsWatcher.prototype[Symbol.asyncIterator].call({});
} catch (error) {
  invoked = error instanceof TypeError;
}
check(invoked, "asyncIterator");

function nextEvent(watcher) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(function () {
      reject(new Error("watch timed out"));
    }, 10000);
    watcher.next().then(function (value) {
      clearTimeout(timer);
      resolve(value);
    }, function (error) {
      clearTimeout(timer);
      reject(error);
    });
  });
}

Yuzuko.mkdirSync("watched");
const watcher = Yuzuko.watchFs("watched");
try {
  check(watcher[Symbol.asyncIterator]() === watcher, "iterator");
  Yuzuko.writeTextFileSync("watched/child.txt", "w");
  const event = await nextEvent(watcher);
  const kind = event.value && event.value.kind;
  const paths = event.value && event.value.paths;
  const known = kind === "access" || kind === "create" || kind === "modify"
    || kind === "remove" || kind === "rename" || kind === "any"
    || kind === "other";
  check(
    event.done === false && known
      && (kind === "any" || (paths && paths.length > 0)),
    "watch " + JSON.stringify(event.value),
  );
} finally {
  watcher.close();
}

// A change to the contents of a file in a watched directory names the file.
Yuzuko.writeTextFileSync("watched/existing.txt", "before");
const contents = Yuzuko.watchFs("watched");
try {
  Yuzuko.writeTextFileSync("watched/existing.txt", "after");
  for (;;) {
    const { value } = await nextEvent(contents);
    if (
      value.kind === "modify" &&
      value.paths.some((path) => path.endsWith("existing.txt"))
    ) {
      break;
    }
  }
} finally {
  contents.close();
}

if (Yuzuko.build.os === "linux" || Yuzuko.build.os === "windows") {
  // `sub` holds a directory, so the rename below fails on Windows when the
  // watcher keeps a handle open inside the tree.
  Yuzuko.mkdirSync("watched/sub/inner", { recursive: true });
  const tree = Yuzuko.watchFs("watched");
  try {
    Yuzuko.renameSync("watched/sub", "moved");
    Yuzuko.mkdirSync("watched/sub");
    // A later event on the root separates the topology change from writes
    // to the replacement directory.
    Yuzuko.writeTextFileSync("watched/ready", "");
    async function untilNamed(name) {
      for (;;) {
        const { value } = await nextEvent(tree);
        check(!value.paths.some(path => path.endsWith("old-entry")), "stale directory watch");
        if (value.paths.some(path => path.endsWith(name))) return;
      }
    }
    await untilNamed("ready");
    Yuzuko.writeTextFileSync("moved/old-entry", "");
    Yuzuko.writeTextFileSync("watched/sub/new-entry", "");
    await untilNamed("new-entry");
    Yuzuko.removeSync("watched/sub", { recursive: true });
    Yuzuko.mkdirSync("watched/sub");
    Yuzuko.writeTextFileSync("watched/recreated", "");
    await untilNamed("recreated");
    Yuzuko.writeTextFileSync("watched/sub/replacement-entry", "");
    await untilNamed("replacement-entry");
    // Removing a tree reports its files, although their directories are
    // gone by the time the watcher reads those events.
    Yuzuko.mkdirSync("watched/gone/inner", { recursive: true });
    Yuzuko.writeTextFileSync("watched/gone-ready", "");
    await untilNamed("gone-ready");
    Yuzuko.writeTextFileSync("watched/gone/inner/file", "");
    await untilNamed("file");
    Yuzuko.removeSync("watched/gone", { recursive: true });
    for (;;) {
      const { value } = await nextEvent(tree);
      if (value.kind === "remove" && value.paths.some(path => path.endsWith("file"))) break;
    }
  } finally {
    tree.close();
  }
}

const quiet = Yuzuko.watchFs("watched");
try {
  const done = await quiet.return();
  check(done.done === true, "return");
  const after = await nextEvent(quiet);
  check(
    after.done === true,
    "next after return " + JSON.stringify(after && after.value),
  );
} finally {
  let watcherClosed = false;
  try {
    quiet.close();
  } catch (error) {
    watcherClosed = error instanceof Yuzuko.errors.BadResource
      && error.message === "The watcher is closed.";
  }
  check(watcherClosed, "watcher closed");
}

let badPaths = false;
try {
  Yuzuko.watchFs([]);
} catch (error) {
  badPaths = error instanceof TypeError;
}
check(badPaths, "watch paths");

Yuzuko.removeSync("note.txt");
console.log("ok");
"#;

#[cfg(feature = "fs")]
const WORKER: &str = r#"
try {
  const text = await Yuzuko.readTextFile("note.txt");
  postMessage(text);
} catch (error) {
  postMessage("error:" + error.name + ":" + error.message);
}
"#;
