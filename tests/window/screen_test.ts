function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

const ILLEGAL = "Illegal constructor";

function message(error: unknown): string {
  return error instanceof Error ? error.message : "";
}

Yuzuko.test("Screen has no constructor and window.screen is one object", async () => {
  assert(typeof Screen === "function", "Screen");
  assert(Screen.name === "Screen", Screen.name);
  assert(Screen.length === 0, "length");
  assert(!("screen" in globalThis), "no global screen");
  assert(Screen.prototype.constructor === Screen, "constructor");

  let constructed = "";
  try {
    new Screen();
  } catch (error) {
    constructed = error instanceof TypeError ? error.message : message(error);
  }
  assert(constructed === ILLEGAL, `new Screen: ${constructed}`);

  let called = "";
  try {
    const call = Screen as unknown as () => void;
    call();
  } catch (error) {
    called = error instanceof TypeError ? error.message : message(error);
  }
  assert(called === ILLEGAL, `Screen(): ${called}`);

  const first = new Yuzuko.Window({ width: 64, height: 64, title: "screen" });
  const second = new Yuzuko.Window({ width: 48, height: 48, title: "other" });
  try {
    const screen = first.screen;
    assert(screen === first.screen, "same object");
    assert(screen !== second.screen, "per window");
    assert(screen instanceof Screen, "instanceof");
    assert(!(screen instanceof EventTarget), "not an event target");
    assert(Object.prototype.toString.call(screen) === "[object Screen]", "tag");
    assert(!Object.hasOwn(screen, "width"), "width is not own");
    const width = Object.getOwnPropertyDescriptor(Screen.prototype, "width");
    assert(width?.get !== undefined && width.set === undefined, "width getter");
    assert(!("orientation" in screen), "no orientation");

    for (
      const name of ["width", "height", "availWidth", "availHeight"] as const
    ) {
      const value = screen[name];
      assert(value === 0, `${name} ${value}`);
      assert(Number.isInteger(value), `${name} integer`);
    }
    assert(screen.colorDepth === 24, `colorDepth ${screen.colorDepth}`);
    assert(screen.pixelDepth === screen.colorDepth, "pixelDepth");
    assert(screen.availWidth <= screen.width, "avail width");
    assert(screen.availHeight <= screen.height, "avail height");

    let assigned = false;
    try {
      // @ts-expect-error The lengths are read-only.
      screen.width = 10;
    } catch (error) {
      assigned = error instanceof TypeError;
    }
    assert(assigned && screen.width === 0, "width stays 0");

    let replaced = false;
    try {
      // @ts-expect-error screen is read-only.
      first.screen = screen;
    } catch (error) {
      replaced = error instanceof TypeError;
    }
    assert(replaced && first.screen === screen, "screen stays");

    first.close();
    assert(first.screen === screen, "same after close");
    assert(first.screen.width === 0, "closed width");
    assert(first.screen.colorDepth === 24, "closed depth");
  } finally {
    first.close();
    second.close();
  }
});

Yuzuko.test("a dedicated worker has no Screen", async () => {
  const worker = new Worker(
    new URL("../workers/screen.js", import.meta.url).href,
  );
  const probe = await new Promise<{ screen: boolean; Screen: boolean }>(
    (resolve, reject) => {
      worker.onmessage = (event: MessageEvent) => {
        const value: { screen: boolean; Screen: boolean } = event.data;
        resolve(value);
      };
      worker.onerror = (event: ErrorEvent) => {
        reject(new Error(event.message || "worker error"));
      };
    },
  );
  worker.terminate();
  assert(probe.screen === false, "worker screen");
  assert(probe.Screen === false, "worker Screen");
});
