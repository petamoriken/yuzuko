function assert(condition: unknown, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

declare const requestAnimationFrame: unknown;
declare const Window: unknown;
declare const WindowSurface: unknown;

Yuzuko.test("the realm has no window binding", () => {
  assert(!("window" in globalThis), "no window");
  assert(self === globalThis, "self");
  let replaced = false;
  try {
    // @ts-expect-error self is not an assignable property of globalThis.
    globalThis.self = globalThis;
  } catch (error) {
    replaced = error instanceof TypeError;
  }
  assert(replaced && self === globalThis, "self is read-only");
});

Yuzuko.test("OffscreenCanvas is a buffer and Window has a surface", () => {
  assert(typeof requestAnimationFrame === "undefined", "global rAF");
  assert(typeof Window === "undefined", "global Window");
  assert(typeof WindowSurface === "undefined", "global WindowSurface");
  assert(Yuzuko.Window.name === "Window", "constructor name");
  assert(Yuzuko.WindowSurface.name === "WindowSurface", "surface name");
  let illegal = false;
  try {
    new Yuzuko.WindowSurface();
  } catch (error) {
    illegal = error instanceof TypeError;
  }
  assert(illegal, "illegal surface");
  const buffer = new OffscreenCanvas(30, 40);
  assert(buffer instanceof EventTarget, "buffer target");
  assert(buffer.width === 30 && buffer.height === 40, "buffer size");
  buffer.width = 12;
  assert(buffer.width === 12, "assign width");
  assert(buffer.getContext("2d") !== null, "2d");
  assert(buffer.getContext("webgpu") === null, "webgpu");
  assert(buffer.getContext("bitmaprenderer") === null, "bitmap after 2d");
  const blob = buffer.convertToBlob();
  assert(typeof blob.then === "function", "convertToBlob");

  const window = new Yuzuko.Window({
    title: "tools",
    width: 200,
    height: 100,
  });
  try {
    assert(!(window instanceof OffscreenCanvas), "window is not a canvas");
    assert(
      // @ts-expect-error getContext is absent on Window.
      typeof window.getContext === "undefined",
      "no window context",
    );
    assert(window.surface instanceof Yuzuko.WindowSurface, "surface class");
    assert(
      !(window.surface instanceof OffscreenCanvas),
      "surface is not OffscreenCanvas",
    );
    assert(window.resizable === false, "resizable default");
    assert(window.surface.objectFit === "scale-down", "objectFit default");
    assert(window.surface.imageRendering === "auto", "imageRendering default");
    window.surface.imageRendering = "pixelated";
    assert(window.surface.imageRendering === "pixelated", "pixelated");
    window.surface.imageRendering = "optimizeSpeed";
    let rendering: string = window.surface.imageRendering;
    assert(rendering === "pixelated", "optimizeSpeed");
    window.surface.imageRendering = "crisp-edges";
    assert(window.surface.imageRendering === "crisp-edges", "crisp-edges");
    // @ts-expect-error An unknown imageRendering value is ignored.
    window.surface.imageRendering = "high-quality";
    assert(
      window.surface.imageRendering === "crisp-edges",
      "imageRendering ignored",
    );
    // @ts-expect-error imageRendering matching is case-insensitive.
    window.surface.imageRendering = "Pixelated";
    assert(
      window.surface.imageRendering === "pixelated",
      "imageRendering case",
    );
    window.surface.objectFit = "contain";
    assert(window.surface.objectFit === "contain", "objectFit contain");
    // @ts-expect-error An unknown objectFit value is ignored.
    window.surface.objectFit = "stretch";
    assert(window.surface.objectFit === "contain", "objectFit ignored");
    // @ts-expect-error objectFit matching is case-insensitive.
    window.surface.objectFit = "Cover";
    assert(window.surface.objectFit === "cover", "objectFit case");
    assert(window.surface.title === "tools", "title");
    assert(
      // @ts-expect-error title is absent on Window.
      typeof window.title === "undefined",
      "no window title",
    );
    assert(window.innerWidth === 200 && window.innerHeight === 100, "viewport");
    assert(
      !("clientWidth" in window) && !("clientHeight" in window),
      "no client size",
    );
    assert(
      window.outerWidth === 200 && window.outerHeight === 100,
      "headless frame",
    );
    assert(
      window.surface.width
          === Math.round(window.innerWidth * window.devicePixelRatio)
        && window.surface.height
          === Math.round(window.innerHeight * window.devicePixelRatio),
      "physical bitmap",
    );
    const ctx = window.surface.getContext("2d");
    assert(ctx !== null, "surface 2d");
    assert(window.devicePixelRatio === 1, "scale");
    assert(window.cursor === "default", "cursor");
    window.cursor = "pointer";
    assert(window.cursor === "pointer", "pointer cursor");
    window.cursor = "not-a-cursor";
    assert(window.cursor === "pointer", "unknown cursor");
    window.cursor = "Crosshair";
    assert(window.cursor === "crosshair", "cursor case");
    window.resizeTo(180, 90);
    assert(
      window.innerWidth === 180 && window.innerHeight === 90,
      "resizeTo",
    );
    assert(
      window.outerWidth === 180 && window.outerHeight === 90,
      "headless frame resize",
    );
    assert(
      window.surface.width === 200 && window.surface.height === 100,
      "surface ignores resize",
    );
    const flexible = new Yuzuko.Window({
      width: 20,
      height: 20,
      resizable: true,
    });
    assert(flexible.resizable === true, "resizable");
    flexible.resizable = false;
    assert(flexible.resizable === false, "resizable off");
    flexible.resizable = true;
    assert(flexible.resizable === true, "resizable on");
    flexible.close();
  } finally {
    window.close();
  }
});

Yuzuko.test("two surfaces keep independent pointer, key, and IME sequences", () => {
  const left = new Yuzuko.Window({ width: 200, height: 100, title: "left" });
  const right = new Yuzuko.Window({ width: 220, height: 120, title: "right" });
  const leftEvents: Event[] = [];
  const rightEvents: Event[] = [];
  record(left, leftEvents);
  record(right, rightEvents);
  try {
    left.setImeAllowed(true);
    Yuzuko.__test.inject(left, [
      { kind: "pointer", type: "pointermove", x: 4, y: 6 },
      { kind: "pointer", type: "pointermove", x: 8, y: 9 },
      { kind: "pointer", type: "pointerdown", x: 8, y: 9, button: 0 },
      { kind: "pointer", type: "pointerup", x: 8, y: 9, button: 0 },
      { kind: "pointer", type: "pointerdown", x: 8, y: 9, button: 0 },
      { kind: "pointer", type: "pointerup", x: 8, y: 9, button: 0 },
      { kind: "key", type: "keydown", key: "a", code: "KeyA", text: "a" },
      { kind: "key", type: "keyup", key: "a", code: "KeyA" },
      { kind: "ime", action: "enabled" },
      { kind: "ime", action: "preedit", data: "ka" },
      { kind: "key", type: "keydown", key: "a", code: "KeyA" },
      { kind: "ime", action: "commit", data: "か" },
    ]);
    assert(rightEvents.length === 0, "right stayed quiet");
    assert(
      describe(leftEvents) === [
        "pointerrawupdate:1:mouse:4,6:-1:0,0:0",
        "pointerrawupdate:1:mouse:8,9:-1:4,3:0",
        "pointermove:1:mouse:8,9:-1:4,3:0",
        "mousemove:1:mouse:8,9:0:4,3:0",
        "pointerdown:1:mouse:8,9:0:0,0:0.5",
        "mousedown:1:mouse:8,9:0:0,0:0.5",
        "pointerup:1:mouse:8,9:0:0,0:0",
        "mouseup:1:mouse:8,9:0:0,0:0",
        "click:1:mouse:8,9:0:0,0:0",
        "pointerdown:1:mouse:8,9:0:0,0:0.5",
        "mousedown:1:mouse:8,9:0:0,0:0.5",
        "pointerup:1:mouse:8,9:0:0,0:0",
        "mouseup:1:mouse:8,9:0:0,0:0",
        "click:1:mouse:8,9:0:0,0:0",
        "dblclick:1:mouse:8,9:0:0,0:0",
        "keydown:a:KeyA:false",
        "beforeinput:insertText:a:false",
        "keyup:a:KeyA:false",
        "compositionstart:",
        "compositionupdate:ka",
        "beforeinput:insertCompositionText:ka:true",
        "keydown:a:KeyA:true",
        "compositionend:か",
        "beforeinput:insertText:か:false",
      ].join("\n"),
      describe(leftEvents),
    );
    // @ts-expect-error The recorded move is a PointerEvent.
    const move: PointerEvent = leftEvents[2];
    assert(move.type === "pointermove", "coalesced host");
    assert(move.clientX === 8 && move.clientY === 9, "client origin");
    assert(move.offsetX === 8 && move.offsetY === 9, "offset origin");
    assert(move.pageX === 8 && move.pageY === 9, "page origin");
    assert(move.getCoalescedEvents().length === 2, "coalesced");
    assert(move.getCoalescedEvents()[1]!.clientX === 8, "last coalesced");
    assert(move.getCoalescedEvents()[1]!.clientY === 9, "last coalesced y");
    // @ts-expect-error The recorded raw update is a PointerEvent.
    const rawMove: PointerEvent = leftEvents[0];
    assert(rawMove.getCoalescedEvents().length === 1, "raw coalesced");
    assert(
      rawMove.getCoalescedEvents()[0]!.type === "pointerrawupdate",
      "raw coalesced type",
    );
    // @ts-expect-error The recorded click is a UIEvent.
    assert(leftEvents[8].detail === 1, "click detail");
    // @ts-expect-error The recorded double-click is a UIEvent.
    assert(leftEvents[14].detail === 2, "dblclick detail");

    left.close();
    let closed = false;
    try {
      Yuzuko.__test.inject(left, [{
        kind: "pointer",
        type: "pointermove",
        x: 1,
        y: 1,
      }]);
    } catch (error) {
      closed = error instanceof DOMException
        && error.name === "InvalidStateError";
    }
    assert(closed, "closed inject");
    Yuzuko.__test.inject(right, [
      { kind: "pointer", type: "pointerdown", x: 3, y: 4, button: 2 },
      { kind: "pointer", type: "pointerup", x: 3, y: 4, button: 2 },
    ]);
    assert(
      describe(rightEvents) === [
        "pointerdown:1:mouse:3,4:2:0,0:0.5",
        "mousedown:1:mouse:3,4:2:0,0:0.5",
        "pointerup:1:mouse:3,4:2:0,0:0",
        "mouseup:1:mouse:3,4:2:0,0:0",
        "auxclick:1:mouse:3,4:2:0,0:0",
        "contextmenu:1:mouse:3,4:2:0,0:0",
      ].join("\n"),
      describe(rightEvents),
    );
    assert(leftEvents.length === 24, "left did not grow");
  } finally {
    left.close();
    right.close();
  }
});

Yuzuko.test("pointerrawupdate fires for each move, including while locked", async () => {
  const window = new Yuzuko.Window({ width: 80, height: 60 });
  const order: string[] = [];
  const raw: PointerEvent[] = [];
  const moves: PointerEvent[] = [];
  window.addEventListener("pointerrawupdate", (event) => {
    order.push("capture");
    assert(event.eventPhase === Event.CAPTURING_PHASE, "capture phase");
    assert(event.target === window.surface, "capture target");
    assert(event.bubbles === true, "bubbles");
    assert(event.cancelable === false, "cancelable");
    assert(event.composed === true, "composed");
  }, true);
  window.surface.addEventListener("pointerrawupdate", (event) => {
    order.push("surface");
    raw.push(event);
    assert(event.eventPhase === Event.AT_TARGET, "target phase");
    assert(event.currentTarget === window.surface, "surface current");
  });
  window.addEventListener("pointerrawupdate", () => {
    order.push("bubble");
  });
  window.addEventListener("pointermove", (event) => {
    moves.push(event);
  });
  try {
    Yuzuko.__test.inject(window, [
      {
        kind: "pointer",
        type: "pointermove",
        x: 4,
        y: 6,
        pointerId: 3,
        pointerType: "mouse",
      },
      {
        kind: "pointer",
        type: "pointermove",
        x: 11,
        y: 8,
        pointerId: 3,
      },
    ]);
    assert(
      order.join(",") === "capture,surface,bubble,capture,surface,bubble",
      order.join(","),
    );
    assert(raw.length === 2, "two raw updates");
    assert(raw[0]!.clientX === 4 && raw[0]!.clientY === 6, "first point");
    assert(
      raw[0]!.movementX === 0 && raw[0]!.movementY === 0,
      "first movement",
    );
    assert(raw[0]!.pointerId === 3, "pointer id");
    const first = raw[0]!.getCoalescedEvents();
    assert(first.length === 1, "one coalesced raw");
    assert(first[0]!.type === "pointerrawupdate", "coalesced type");
    assert(first[0]!.isTrusted === true, "coalesced trusted");
    assert(first[0]!.bubbles === false, "coalesced bubbles");
    assert(first[0]!.cancelable === false, "coalesced cancelable");
    assert(first[0]!.composed === false, "coalesced composed");
    assert(
      first[0]!.clientX === 4 && first[0]!.clientY === 6,
      "coalesced point",
    );
    assert(first[0]!.pointerId === 3, "coalesced id");
    assert(raw[1]!.clientX === 11 && raw[1]!.clientY === 8, "second point");
    assert(
      raw[1]!.movementX === 7 && raw[1]!.movementY === 2,
      "second movement",
    );
    assert(moves.length === 1, "one coalesced move");
    assert(
      moves[0]!.movementX === 7 && moves[0]!.movementY === 2,
      "summed movement",
    );
    assert(moves[0]!.getCoalescedEvents().length === 2, "move coalesced");
    assert(
      moves[0]!.getCoalescedEvents()[0]!.clientX === 4,
      "move matches first raw",
    );
    assert(
      moves[0]!.getCoalescedEvents()[0]!.type === "pointermove",
      "move child type",
    );

    await window.requestPointerLock();
    order.length = 0;
    raw.length = 0;
    moves.length = 0;
    Yuzuko.__test.inject(window, [
      {
        kind: "pointer",
        type: "pointermove",
        x: 11,
        y: 8,
        pointerId: 3,
        movementX: 2,
        movementY: -5,
      },
    ]);
    assert(order.join(",") === "capture,surface,bubble", order.join(","));
    assert(raw.length === 1, "locked raw");
    assert(raw[0]!.target === window.surface, "locked target");
    assert(
      raw[0]!.movementX === 2 && raw[0]!.movementY === -5,
      "locked movement",
    );
    assert(raw[0]!.clientX === 11 && raw[0]!.clientY === 8, "locked position");
    const lockedChild = raw[0]!.getCoalescedEvents();
    assert(lockedChild.length === 1, "locked coalesced");
    assert(
      lockedChild[0]!.type === "pointerrawupdate",
      "locked coalesced type",
    );
    assert(
      lockedChild[0]!.movementX === 2 && lockedChild[0]!.movementY === -5,
      "locked child movement",
    );
    assert(moves.length === 1, "locked move");
    assert(
      moves[0]!.movementX === 2 && moves[0]!.movementY === -5,
      "locked move movement",
    );
  } finally {
    await window.exitPointerLock();
    window.close();
  }
});

Yuzuko.test("preventDefault on keydown skips text and close is cancelable", () => {
  const window = new Yuzuko.Window({ width: 40, height: 40 });
  const events: Event[] = [];
  record(window, events);
  window.addEventListener("keydown", (event) => {
    if (event.key === "b") {
      event.preventDefault();
    }
  });
  try {
    Yuzuko.__test.inject(window, [
      { kind: "key", type: "keydown", key: "b", code: "KeyB", text: "b" },
    ]);
    assert(describe(events) === "keydown:b:KeyB:false", describe(events));
    let prevented = false;
    window.addEventListener("close", (event) => {
      event.preventDefault();
      prevented = true;
    }, { once: true });
    window.close();
    assert(prevented, "close fired");
    Yuzuko.__test.inject(window, [
      { kind: "focus" },
    ]);
    assert(events[events.length - 1]!.type === "focus", "still open");
  } finally {
    window.close();
  }
});

Yuzuko.test("animation frames run once per frame and pointer lock resolves", async () => {
  const window = new Yuzuko.Window({ width: 64, height: 32 });
  let phase = 0;
  let locked = 0;
  window.addEventListener("pointerlockchange", () => {
    locked += 1;
  });
  try {
    await window.requestPointerLock();
    assert(locked === 1, "locked");
    await window.exitPointerLock();
    assert(locked === 2, "unlocked");
    await window.requestFullscreen();
    await window.exitFullscreen();
    await new Promise<void>((resolve) => {
      window.requestAnimationFrame(() => {
        assert(phase === 0, "first frame");
        phase = 1;
        window.requestAnimationFrame(() => {
          assert(phase === 1, "second frame");
          phase = 2;
          window.close();
          resolve();
        });
        assert(phase === 1, "inner waits");
      });
    });
    assert(phase === 2, "finished");
  } finally {
    window.close();
  }
});

// A loaded CI runner can stretch the frame period past the bound.
Yuzuko.test(
  "animation frames keep a display cadence",
  { retry: 2 },
  async () => {
    const window = new Yuzuko.Window({ width: 32, height: 32 });
    try {
      const gaps = await new Promise<number[]>((resolve) => {
        const samples: number[] = [];
        let last = 0;
        let left = 8;
        window.requestAnimationFrame(function frame(now) {
          if (last !== 0) {
            samples.push(now - last);
          }
          last = now;
          left -= 1;
          if (left === 0) {
            resolve(samples);
            return;
          }
          window.requestAnimationFrame(frame);
        });
      });
      const average = gaps.reduce((sum, gap) => sum + gap, 0) / gaps.length;
      // The window follows the monitor. Below 10 Hz the runtime uses 60 Hz,
      // so 100 ms is the slowest period this test should still accept.
      assert(average < 120, "average frame " + average.toFixed(1));
      assert(gaps.every((gap) => gap < 250), "frame gap");
    } finally {
      window.close();
    }
  },
);

Yuzuko.test("animation callbacks in one frame share its start time", async () => {
  const window = new Yuzuko.Window({ width: 32, height: 32 });
  try {
    const frames = await new Promise<[number, number, number][]>((resolve) => {
      const seen: [number, number, number][] = [];
      const queue = () => {
        let first = -1;
        let calledAt = -1;
        window.requestAnimationFrame((time) => {
          first = time;
          calledAt = performance.now();
          const until = calledAt + 2;
          while (performance.now() < until) {
            // Let the clock move before the second callback runs.
          }
        });
        window.requestAnimationFrame((time) => {
          seen.push([first, time, calledAt]);
          if (seen.length === 4) {
            resolve(seen);
          } else {
            queue();
          }
        });
      };
      queue();
    });
    let previous = -Infinity;
    for (const [first, second, calledAt] of frames) {
      assert(first === second, `${first} ${second}`);
      assert(first <= calledAt, "timestamp after performance.now()");
      assert(first > previous, "timestamps increase");
      previous = first;
    }
  } finally {
    window.close();
  }
});

Yuzuko.test("a closed window requestAnimationFrame returns 0", async () => {
  const window = new Yuzuko.Window({ width: 40, height: 40 });
  const clock = new Yuzuko.Window({ width: 8, height: 8 });
  let orphan = null;
  try {
    const first = window.requestAnimationFrame(() => {});
    assert(first === 1, "first handle");
    window.cancelAnimationFrame(first);
    window.cancelAnimationFrame(0);

    let kept = 0;
    let keptHandle = 0;
    window.requestAnimationFrame(() => {
      kept += 1;
    });
    window.addEventListener("close", (event) => {
      event.preventDefault();
      keptHandle = window.requestAnimationFrame(() => {
        kept += 1;
      });
    }, { once: true });
    window.close();
    assert(keptHandle > 0, "queued during close");
    await nextFrame(window);
    assert(kept === 2, "cancelled close kept both frames");

    let dropped = 0;
    let droppedHandle = 0;
    let after = -1;
    window.addEventListener("close", () => {
      droppedHandle = window.requestAnimationFrame(() => {
        dropped += 1;
      });
    }, { once: true });
    await new Promise<void>((resolve) => {
      window.requestAnimationFrame(() => {
        window.close();
        after = window.requestAnimationFrame(() => {
          dropped += 1;
        });
        window.cancelAnimationFrame(after);
        window.cancelAnimationFrame(0);
        resolve();
      });
    });
    assert(droppedHandle > 0, "queued before destroy");
    assert(after === 0, "returns 0 after close");
    const outside = window.requestAnimationFrame(() => {
      dropped += 1;
    });
    assert(outside === 0, "already closed");
    window.cancelAnimationFrame(1);
    let bad = false;
    try {
      // @ts-expect-error A number is not a frame callback.
      window.requestAnimationFrame(1);
    } catch (error) {
      bad = error instanceof TypeError;
    }
    assert(bad, "callback type");
    let rejected = false;
    try {
      window.resizeTo(10, 10);
    } catch (error) {
      rejected = error instanceof DOMException
        && error.name === "InvalidStateError";
    }
    assert(rejected, "resize still throws");

    orphan = new Yuzuko.Window({ width: 8, height: 8 });
    let ran = 0;
    orphan.requestAnimationFrame(() => {
      ran += 1;
    });
    orphan.close();
    assert(
      orphan.requestAnimationFrame(() => {
        ran += 1;
      }) === 0,
      "closed from outside",
    );
    await nextFrames(clock, 2);
    assert(dropped === 0, "destroyed queue");
    assert(ran === 0, "cleared before its frame");
  } finally {
    window.close();
    clock.close();
    if (orphan !== null) {
      orphan.close();
    }
  }
});

Yuzuko.test("matchMedia tracks size, pixel ratio, and preferences", () => {
  const window = new Yuzuko.Window({ width: 400, height: 200 });
  try {
    const wide = window.matchMedia("(min-width: 300px)");
    assert(wide.matches, "min-width");
    assert(wide.media === "(min-width: 300px)", "media text");
    assert(window.matchMedia("(width >= 400px)").matches, "width >=");
    assert(!window.matchMedia("(width > 400px)").matches, "width >");
    assert(window.matchMedia("(200px <= width <= 500px)").matches, "range");
    assert(window.matchMedia("(orientation: landscape)").matches, "landscape");
    assert(!window.matchMedia("(orientation: portrait)").matches, "portrait");
    assert(
      window.matchMedia("(min-width: 100px) and (orientation: landscape)")
        .matches,
      "and",
    );
    assert(
      window.matchMedia("(orientation: portrait), (pointer: fine)").matches,
      "comma or",
    );
    assert(window.matchMedia("(pointer: fine)").matches, "fine pointer");
    assert(!window.matchMedia("(pointer: coarse)").matches, "not coarse");
    assert(window.matchMedia("(pointer)").matches, "boolean pointer");
    const dpr = window.devicePixelRatio;
    assert(
      window.matchMedia(`(resolution >= ${dpr}dppx)`).matches,
      "resolution",
    );
    assert(
      window.matchMedia(`(device-pixel-ratio >= ${dpr})`).matches,
      "device-pixel-ratio",
    );
    assert(window.matchMedia("(color-gamut: srgb)").matches, "srgb");
    const p3 = window.matchMedia("(color-gamut: p3)").matches;
    const rec2020 = window.matchMedia("(color-gamut: rec2020)").matches;
    assert(!rec2020 || p3, "rec2020 implies p3");
    assert(
      !p3 || window.matchMedia("(color-gamut: srgb)").matches,
      "p3 implies srgb",
    );
    const light = window.matchMedia("(prefers-color-scheme: light)").matches;
    const dark = window.matchMedia("(prefers-color-scheme: dark)").matches;
    assert(light !== dark, "one scheme");
    const reduce =
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const motion =
      window.matchMedia("(prefers-reduced-motion: no-preference)").matches;
    assert(reduce !== motion, "one motion");
    const contrasts = ["no-preference", "less", "more", "custom"].filter((
      value,
    ) => window.matchMedia(`(prefers-contrast: ${value})`).matches);
    assert(contrasts.length === 1, contrasts.join(","));
    assert(!window.matchMedia("((((").matches, "invalid");
    assert(wide instanceof MediaQueryList, "list type");
    let illegalList = false;
    try {
      new MediaQueryList();
    } catch (error) {
      illegalList = error instanceof TypeError;
    }
    assert(illegalList, "illegal list");
    let illegalEvent = false;
    try {
      new MediaQueryListEvent("change");
    } catch (error) {
      illegalEvent = error instanceof TypeError;
    }
    assert(illegalEvent, "illegal event");
    let changes = 0;
    let legacy = 0;
    let attribute = 0;
    const hear = () => {
      legacy += 1;
    };
    wide.addListener(hear);
    wide.addListener(hear);
    wide.onchange = () => {
      attribute += 1;
    };
    wide.addEventListener("change", (event) => {
      changes += 1;
      assert(event instanceof MediaQueryListEvent, "change event");
      if (!(event instanceof MediaQueryListEvent)) {
        throw new Error("change event");
      }
      assert(event.matches === false, "now narrow");
      assert(event.media === "(min-width: 300px)", "event media");
    });
    window.resizeTo(40, 80);
    assert(!wide.matches, "resized");
    assert(changes === 1, "change fired");
    assert(legacy === 1, "addListener");
    assert(attribute === 1, "onchange");
    assert(
      window.matchMedia("(orientation: portrait)").matches,
      "now portrait",
    );
  } finally {
    window.close();
  }
});

Yuzuko.test("visibilityState tracks occlusion, not focus", () => {
  const window = new Yuzuko.Window({ width: 80, height: 40 });
  try {
    const surface = window.surface;
    assert(surface.visibilityState === "visible", "starts visible");
    assert(
      // @ts-expect-error visibilityState is absent on OffscreenCanvas.
      new OffscreenCanvas(1, 1).visibilityState === undefined,
      "buffer",
    );
    const states: string[] = [];
    surface.addEventListener("visibilitychange", (event) => {
      assert(event.target === surface, "target");
      assert(event.isTrusted === true, "trusted");
      states.push(surface.visibilityState);
    });
    Yuzuko.__test.inject(window, [{ kind: "blur" }]);
    assert(surface.visibilityState === "visible", "blur stays visible");
    assert(states.length === 0, "blur is quiet");
    Yuzuko.__test.inject(window, [{ kind: "visibility", state: "hidden" }]);
    assert(surface.visibilityState === "hidden", "occluded");
    Yuzuko.__test.inject(window, [{ kind: "visibility", state: "hidden" }]);
    assert(states.join(",") === "hidden", "one hide");
    Yuzuko.__test.inject(window, [{ kind: "visibility", state: "visible" }]);
    assert(surface.visibilityState === "visible", "shown");
    assert(states.join(",") === "hidden,visible", states.join(","));
    let rejected = false;
    try {
      Yuzuko.__test.inject(window, [{
        kind: "visibility",
        state: "prerender",
      }]);
    } catch (error) {
      rejected = error instanceof TypeError;
    }
    assert(rejected, "bad state");
    assert(surface.visibilityState === "visible", "unchanged");
    window.close();
    assert(surface.visibilityState === "hidden", "closed");
    assert(states.join(",") === "hidden,visible,hidden", states.join(","));
  } finally {
    window.close();
  }
});

Yuzuko.test("focus and blur are FocusEvents on the window", () => {
  const window = new Yuzuko.Window({ width: 80, height: 40 });
  try {
    const seen: string[] = [];
    const onSurface: string[] = [];
    window.surface.addEventListener("focus", () => {
      onSurface.push("focus");
    });
    window.surface.addEventListener("blur", () => {
      onSurface.push("blur");
    });
    window.addEventListener("focus", (event) => {
      assert(event.target === window, "focus target");
      assert(event instanceof FocusEvent, "focus event");
      assert(event.relatedTarget === null, "focus related");
      assert(event.bubbles === false, "focus bubbles");
      seen.push("focus");
    });
    window.addEventListener("blur", (event) => {
      assert(event.target === window, "blur target");
      assert(event instanceof FocusEvent, "blur event");
      assert(event.relatedTarget === null, "blur related");
      seen.push("blur");
    });
    Yuzuko.__test.inject(window, [
      { kind: "focus" },
      { kind: "blur" },
      { kind: "focus" },
    ]);
    assert(seen.join(",") === "focus,blur,focus", seen.join(","));
    assert(onSurface.length === 0, "not the surface");
  } finally {
    window.close();
  }
});

Yuzuko.test("pointer events propagate from the window to its surface", () => {
  const window = new Yuzuko.Window({ width: 80, height: 40 });
  try {
    const order: string[] = [];
    const capture = (event: PointerEvent) => {
      order.push("capture");
      assert(event.eventPhase === Event.CAPTURING_PHASE, "capture phase");
      assert(event.currentTarget === window, "capture current");
      assert(event.target === window.surface, "target");
      const path = event.composedPath();
      assert(path[0] === window.surface && path[1] === window, "path");
    };
    const atSurface = (event: PointerEvent) => {
      order.push("surface");
      assert(event.eventPhase === Event.AT_TARGET, "target phase");
      assert(event.currentTarget === window.surface, "surface current");
    };
    const bubble = (event: PointerEvent) => {
      order.push("bubble");
      assert(event.eventPhase === Event.BUBBLING_PHASE, "bubble phase");
      assert(event.currentTarget === window, "bubble current");
    };
    window.addEventListener("pointerdown", capture, true);
    window.surface.addEventListener("pointerdown", atSurface);
    window.addEventListener("pointerdown", bubble);
    Yuzuko.__test.inject(window, [
      { kind: "pointer", type: "pointerdown", x: 3, y: 4, button: 0 },
    ]);
    assert(order.join(",") === "capture,surface,bubble", order.join(","));

    window.removeEventListener("pointerdown", capture, true);
    window.surface.removeEventListener("pointerdown", atSurface);
    window.removeEventListener("pointerdown", bubble);

    const stopped: string[] = [];
    const stopCapture = (event: PointerEvent) => {
      stopped.push("capture");
      event.stopPropagation();
    };
    const missed = () => stopped.push("later");
    window.addEventListener("pointerdown", stopCapture, true);
    window.surface.addEventListener("pointerdown", missed);
    window.addEventListener("pointerdown", missed);
    Yuzuko.__test.inject(window, [
      { kind: "pointer", type: "pointerdown", x: 3, y: 4, button: 0 },
    ]);
    assert(stopped.join(",") === "capture", stopped.join(","));

    window.removeEventListener("pointerdown", stopCapture, true);
    window.surface.removeEventListener("pointerdown", missed);
    window.removeEventListener("pointerdown", missed);

    const immediate: string[] = [];
    const stopNow = (event: PointerEvent) => {
      immediate.push("first");
      event.stopImmediatePropagation();
    };
    const second = () => immediate.push("second");
    window.addEventListener("pointerdown", stopNow, true);
    window.addEventListener("pointerdown", second, true);
    window.surface.addEventListener("pointerdown", second);
    Yuzuko.__test.inject(window, [
      { kind: "pointer", type: "pointerdown", x: 3, y: 4, button: 0 },
    ]);
    assert(immediate.join(",") === "first", immediate.join(","));

    window.removeEventListener("pointerdown", stopNow, true);
    window.removeEventListener("pointerdown", second, true);
    window.surface.removeEventListener("pointerdown", second);

    const fromSurface: string[] = [];
    const stopAtSurface = (event: PointerEvent) => {
      fromSurface.push("surface");
      event.stopPropagation();
    };
    const alsoSurface = () => fromSurface.push("surface-next");
    const after = () => fromSurface.push("bubble");
    window.addEventListener(
      "pointerdown",
      () => fromSurface.push("capture"),
      true,
    );
    window.surface.addEventListener("pointerdown", stopAtSurface);
    window.surface.addEventListener("pointerdown", alsoSurface);
    window.addEventListener("pointerdown", after);
    Yuzuko.__test.inject(window, [
      { kind: "pointer", type: "pointerdown", x: 3, y: 4, button: 0 },
      { kind: "pointer", type: "pointerup", x: 3, y: 4, button: 0 },
    ]);
    assert(
      fromSurface.join(",") === "capture,surface,surface-next",
      fromSurface.join(","),
    );

    const mouse: string[] = [];
    window.surface.addEventListener("mousedown", () => mouse.push("mousedown"));
    window.surface.addEventListener("mouseup", () => mouse.push("mouseup"));
    window.surface.addEventListener("click", (event) => {
      mouse.push("click");
      assert(event.target === window.surface, "click target");
    });
    Yuzuko.__test.inject(window, [
      { kind: "pointer", type: "pointerdown", x: 5, y: 6, button: 0 },
      { kind: "pointer", type: "pointerup", x: 5, y: 6, button: 0 },
    ]);
    assert(mouse.join(",") === "mousedown,mouseup,click", mouse.join(","));

    let keys = 0;
    window.surface.addEventListener("keydown", () => {
      keys += 1;
    });
    Yuzuko.__test.inject(window, [
      { kind: "key", type: "keydown", key: "a", code: "KeyA" },
    ]);
    assert(keys === 0, "keys stay on the window");
  } finally {
    window.close();
  }
});

Yuzuko.test("window geometry follows the frame and the client", () => {
  const plain = new Yuzuko.Window({ width: 200, height: 100 });
  try {
    assert(plain.outerX === 0 && plain.outerY === 0, "default origin");
    assert(plain.screenX === 0 && plain.screenY === 0, "default client");
    assert(
      plain.screenLeft === plain.screenX && plain.screenTop === plain.screenY,
      "aliases",
    );
    assert(
      plain.innerX === plain.screenX && plain.innerY === plain.screenY,
      "inner",
    );
    assert(
      plain.innerWidth === 200 && plain.innerHeight === 100,
      "viewport",
    );
    assert(
      plain.outerWidth === plain.innerWidth
        && plain.outerHeight === plain.innerHeight,
      "headless frame",
    );
    assert(plain.visible === true, "visible");
    assert(plain.alwaysOnTop === false, "alwaysOnTop default");
    assert(plain.decorations === true, "decorations default");
    const bare = new Yuzuko.Window({
      width: 20,
      height: 20,
      decorations: false,
      transparent: true,
    });
    try {
      assert(bare.decorations === false, "no decorations");
      assert(bare.transparent === true, "transparent");
      assert(
        bare.outerWidth === bare.innerWidth
          && bare.outerHeight === bare.innerHeight,
        "bare frame",
      );
    } finally {
      bare.close();
    }
    assert(plain.active === true, "active default");
    assert(plain.maximized === false, "maximized default");
    assert(plain.transparent === false, "opaque default");
    assert(
      plain.minWidth === undefined && plain.maxHeight === undefined,
      "no limits",
    );
    assert(
      // @ts-expect-error reload is absent on Window.
      typeof plain.reload === "undefined",
      "no reload",
    );
  } finally {
    plain.close();
  }

  const window = new Yuzuko.Window({
    title: "placed",
    width: 200,
    height: 100,
    x: 40,
    y: -15,
    alwaysOnTop: true,
    active: false,
  });
  const other = new Yuzuko.Window({ width: 50, height: 40, x: 0, y: 0 });
  try {
    assert(window.outerX === 40 && window.outerY === -15, "placed");
    assert(window.screenX === 40 && window.screenY === -15, "headless client");
    assert(window.active === false, "inactive");
    assert(window.alwaysOnTop === true, "alwaysOnTop");
    window.alwaysOnTop = false;
    assert(window.alwaysOnTop === false, "alwaysOnTop off");
    window.moveTo(10, 20);
    assert(window.outerX === 10 && window.outerY === 20, "moveTo");
    assert(window.screenX === 10 && window.innerY === 20, "moveTo client");
    window.moveBy(5, -4);
    assert(window.outerX === 15 && window.outerY === 16, "moveBy");
    window.resizeBy(8, -10);
    assert(
      window.innerWidth === 208 && window.innerHeight === 90,
      "resizeBy",
    );
    assert(
      window.surface.width === 200 && window.surface.height === 100,
      "bitmap stays",
    );
    window.surface.title = "renamed";
    assert(window.surface.title === "renamed", "surface title");
    window.hide();
    assert(window.visible === false, "hide");
    assert(window.surface.visibilityState === "visible", "occlusion stays");
    window.show();
    assert(window.visible === true, "show");
    const seen: string[] = [];
    other.addEventListener("focus", () => seen.push("other-focus"));
    other.addEventListener("blur", () => seen.push("other-blur"));
    window.addEventListener("focus", () => seen.push("focus"));
    other.focus();
    window.focus();
    window.focus();
    assert(seen.join(",") === "other-focus,other-blur,focus", seen.join(","));
    let bad = false;
    try {
      window.moveTo(Number.NaN, 1);
    } catch (error) {
      bad = error instanceof TypeError;
    }
    assert(bad, "nan position");
    let shrunk = false;
    try {
      window.resizeBy(-1000, 0);
    } catch (error) {
      shrunk = error instanceof TypeError;
    }
    assert(shrunk, "negative size");
    const limited = new Yuzuko.Window({
      width: 50,
      height: 20,
      visible: false,
      maximized: true,
      minWidth: 80,
      minHeight: 40,
      maxWidth: 400,
      maxHeight: 300,
    });
    try {
      assert(limited.visible === false, "starts hidden");
      assert(limited.maximized === true, "maximized");
      assert(
        limited.innerWidth === 80 && limited.innerHeight === 40,
        "opened inside min",
      );
      assert(limited.minWidth === 80 && limited.minHeight === 40, "min");
      assert(limited.maxWidth === 400 && limited.maxHeight === 300, "max");
      assert(
        limited.minHeight !== undefined && limited.maxWidth !== undefined,
        "limits set",
      );
      limited.resizeTo(10, 500);
      assert(
        limited.innerWidth === 80 && limited.innerHeight === 300,
        "clamped",
      );
      limited.resizeBy(1000, -1000);
      assert(
        limited.innerWidth === 400 && limited.innerHeight === 40,
        "clamped by",
      );
      limited.show();
      assert(limited.visible === true, "shown");
    } finally {
      limited.close();
    }
    const wide = new Yuzuko.Window({ width: 100, height: 80, minWidth: 60 });
    try {
      assert(
        wide.minWidth === 60 && wide.minHeight === undefined,
        "one minimum",
      );
      wide.resizeTo(10, 10);
      assert(
        wide.innerWidth === 60 && wide.innerHeight === 10,
        "width floor",
      );
    } finally {
      wide.close();
    }
    let inverted = false;
    try {
      new Yuzuko.Window({ width: 50, height: 50, minWidth: 80, maxWidth: 40 });
    } catch (error) {
      inverted = error instanceof TypeError;
    }
    assert(inverted, "minimum above maximum");
  } finally {
    window.close();
    other.close();
  }
  let closed = false;
  try {
    window.moveTo(1, 1);
  } catch (error) {
    closed = error instanceof DOMException
      && error.name === "InvalidStateError";
  }
  assert(closed, "closed move");
  assert(window.screenX === 0 && window.outerY === 0, "closed origin");
  assert(
    window.innerWidth === 208 && window.innerHeight === 90,
    "closed viewport",
  );
  assert(window.outerWidth === 0 && window.outerHeight === 0, "closed frame");
  assert(window.visible === false, "closed visible");
});

function nextFrame(window: Yuzuko.Window): Promise<void> {
  return new Promise((resolve) => {
    window.requestAnimationFrame(() => resolve());
  });
}

function nextFrames(window: Yuzuko.Window, count: number): Promise<void> {
  return new Promise((resolve) => {
    const step = () => {
      count -= 1;
      if (count === 0) {
        resolve();
      } else {
        window.requestAnimationFrame(step);
      }
    };
    window.requestAnimationFrame(step);
  });
}

function record(window: Yuzuko.Window, into: Event[]): void {
  const types = [
    "pointerrawupdate",
    "pointermove",
    "pointerdown",
    "pointerup",
    "pointercancel",
    "mousemove",
    "mousedown",
    "mouseup",
    "click",
    "dblclick",
    "auxclick",
    "contextmenu",
    "keydown",
    "keyup",
    "compositionstart",
    "compositionupdate",
    "compositionend",
    "beforeinput",
    "focus",
    "blur",
    "wheel",
  ];
  for (const type of types) {
    window.addEventListener(type, (event: Event) => {
      into.push(event);
    });
  }
}

function describe(events: readonly Event[]): string {
  const lines: string[] = [];
  for (const event of events) {
    if (
      event.type.startsWith("pointer") || event.type.startsWith("mouse")
      || event.type === "click" || event.type === "dblclick"
      || event.type === "auxclick" || event.type === "contextmenu"
    ) {
      // @ts-expect-error Pointer and mouse events are PointerEvents.
      const point: PointerEvent = event;
      lines.push([
        point.type,
        point.pointerId,
        point.pointerType,
        point.clientX + "," + point.clientY,
        point.button,
        point.movementX + "," + point.movementY,
        point.pressure,
      ].join(":"));
    } else if (event.type === "keydown" || event.type === "keyup") {
      // @ts-expect-error Key events are KeyboardEvents.
      const key: KeyboardEvent = event;
      lines.push([key.type, key.key, key.code, key.isComposing].join(":"));
    } else if (event.type.startsWith("composition")) {
      // @ts-expect-error Composition events are CompositionEvents.
      const composition: CompositionEvent = event;
      lines.push(composition.type + ":" + composition.data);
    } else if (event.type === "beforeinput") {
      // @ts-expect-error beforeinput is an InputEvent.
      const input: InputEvent = event;
      lines.push(
        [input.type, input.inputType, input.data, input.isComposing].join(":"),
      );
    } else {
      lines.push(event.type);
    }
  }
  return lines.join("\n");
}

Yuzuko.test("an unobserved MediaQueryList is collected", () => {
  const window = new Yuzuko.Window({ width: 80, height: 60, title: "media" });
  try {
    for (let i = 0; i < 1000; i++) {
      window.matchMedia("(min-width: 10px)").matches;
    }
    let changes = 0;
    window.matchMedia("(min-width: 100px)").addEventListener("change", () => {
      changes += 1;
    });
    Yuzuko.__test.collectGarbage();
    // Only the list with a listener stays, and it still hears a change.
    const count = Yuzuko.__test.mediaListCount(window);
    assert(count === 1, `lists ${count}`);
    window.resizeTo(120, 60);
    assert(changes === 1, `changes ${changes}`);
  } finally {
    window.close();
  }
});

Yuzuko.test("closing a window releases its media query registrations", () => {
  const window = new Yuzuko.Window();
  const list = window.matchMedia("screen");
  list.addEventListener("change", () => {});
  window.close();
  assert(
    Yuzuko.__test.mediaListCount(window) === 0,
    "closed window retained a list",
  );
});
