Yuzuko.test("AbortSignal.any follows sources without retaining them", () => {
  const empty = AbortSignal.any([]);
  if (empty.aborted) {
    throw new Error("empty");
  }

  const controller = new AbortController();
  const followed = AbortSignal.any([controller.signal]);
  if (followed === controller.signal || followed.aborted) {
    throw new Error("fresh");
  }
  if (followed.reason !== undefined) {
    throw new Error("reason before abort");
  }
  let saw = false;
  followed.onabort = (event) => {
    if (event.target !== followed) {
      throw new Error("target");
    }
    saw = true;
  };
  controller.abort("because");
  if (!saw || !followed.aborted || followed.reason !== "because") {
    throw new Error("follow");
  }

  const first = new AbortController();
  const second = new AbortController();
  first.abort("one");
  second.abort("two");
  const already = AbortSignal.any([
    first.signal,
    second.signal,
    first.signal,
  ]);
  if (!already.aborted || already.reason !== "one") {
    throw new Error("first reason");
  }

  const repeated = new AbortController();
  const once = AbortSignal.any([repeated.signal, repeated.signal]);
  repeated.abort("same");
  if (!once.aborted || once.reason !== "same") {
    throw new Error("duplicate");
  }

  const controllers = [0, 1, 2].map(() => new AbortController());
  const firstController = controllers[0];
  const secondController = controllers[1];
  const thirdController = controllers[2];
  if (!firstController || !secondController || !thirdController) {
    throw new Error("controllers");
  }
  const outer = AbortSignal.any([
    AbortSignal.any([firstController.signal, secondController.signal]),
    thirdController.signal,
  ]);
  secondController.abort();
  if (!outer.aborted || outer.reason.name !== "AbortError") {
    throw new Error("composed");
  }
});

Yuzuko.test("AbortSignal.any aborts dependents after the source event", () => {
  const controller = new AbortController();
  const signals = [];
  signals.push(controller.signal);
  signals.push(AbortSignal.any([controller.signal]));
  signals.push(AbortSignal.any([controller.signal]));
  const rootSignal = signals[0];
  const nestedSignal = signals[1];
  if (!rootSignal || !nestedSignal) {
    throw new Error("signals");
  }
  signals.push(AbortSignal.any([rootSignal]));
  signals.push(AbortSignal.any([nestedSignal]));
  let result = "";
  for (let index = 0; index < signals.length; index++) {
    const signal = signals[index];
    if (!signal) {
      throw new Error("signal");
    }
    signal.addEventListener("abort", () => {
      result += index;
    });
  }
  controller.abort("ordered");
  if (result !== "01234") {
    throw new Error(result);
  }
  const ordered = signals[4];
  if (!ordered || ordered.reason !== "ordered") {
    throw new Error("ordered reason");
  }

  const root = new AbortController();
  const inner = AbortSignal.any([root.signal]);
  const nested = AbortSignal.any([inner]);
  root.signal.addEventListener("abort", () => {
    const during = AbortSignal.any([nested]);
    if (!during.aborted || !inner.aborted || !nested.aborted) {
      throw new Error("during abort");
    }
    result = "during";
  });
  root.abort();
  // @ts-expect-error The earlier check narrowed result to "01234".
  if (result !== "during") {
    throw new Error("during listener");
  }
});

Yuzuko.test("AbortSignal.any marks every dependent before the first abort event", () => {
  const root = new AbortController();
  const left = AbortSignal.any([root.signal]);
  const right = AbortSignal.any([root.signal]);
  const child = AbortSignal.any([left]);
  const reason = { stop: true };
  left.addEventListener("abort", () => {
    if (!right.aborted || !child.aborted) {
      throw new Error("graph");
    }
    if (right.reason !== reason || child.reason !== reason) {
      throw new Error("reason");
    }
  });
  root.abort(reason);
  if (!left.aborted || left.reason !== reason) {
    throw new Error("left");
  }
});

Yuzuko.test("AbortSignal.any of an aborted signal shares its reason", () => {
  const reason = { code: "stop" };
  const controller = new AbortController();
  controller.abort(reason);
  let ran = false;
  const signal = AbortSignal.any([controller.signal]);
  signal.addEventListener("abort", () => {
    ran = true;
  });
  if (!signal.aborted || signal.reason !== reason || ran) {
    throw new Error("copied");
  }
  if (signal.reason !== controller.signal.reason) {
    throw new Error("identity");
  }
});

// The allocating test returns before the next one collects. A signal that
// the finished test still had in a local stays reachable until that frame
// returns, so the collection is observed here.
let heard = false;
let heldController: AbortController | undefined;
let heldRef: WeakRef<AbortSignal> | undefined;

Yuzuko.test("listen to a dependent AbortSignal", () => {
  const held = listenDependent(() => {
    heard = true;
  });
  if (held.ref.deref() === undefined) {
    throw new Error("missing");
  }
  heldController = held.controller;
  heldRef = held.ref;
});

Yuzuko.test("an abort listener keeps a dependent AbortSignal alive", () => {
  collect();
  const ref = heldRef;
  const controller = heldController;
  if (!ref || !controller || ref.deref() === undefined) {
    throw new Error("collected");
  }
  controller.abort("heard");
  if (!heard || ref.deref()?.reason !== "heard") {
    throw new Error("abort");
  }
});

let bareController: AbortController | undefined;
let bareRef: WeakRef<AbortSignal> | undefined;

Yuzuko.test("drop a dependent AbortSignal that has no listeners", () => {
  const bare = bareDependent();
  if (bare.ref.deref() === undefined) {
    throw new Error("missing");
  }
  bareController = bare.controller;
  bareRef = bare.ref;
});

Yuzuko.test("a dependent AbortSignal without listeners can be collected", () => {
  collect();
  const ref = bareRef;
  const controller = bareController;
  if (!ref || !controller || ref.deref() !== undefined) {
    throw new Error("retained");
  }
  controller.abort();
});

let removedRef: WeakRef<AbortSignal> | undefined;

Yuzuko.test("remove the abort listener from a dependent AbortSignal", () => {
  const ref = removedListener();
  if (ref.deref() === undefined) {
    throw new Error("missing");
  }
  removedRef = ref;
});

Yuzuko.test("removing the abort listener lets a dependent AbortSignal be collected", () => {
  collect();
  const ref = removedRef;
  if (!ref || ref.deref() !== undefined) {
    throw new Error("retained");
  }
});

let went = false;
let gateController: AbortController | undefined;
let gateTarget: EventTarget | undefined;
let gateRef: WeakRef<AbortSignal> | undefined;

Yuzuko.test("use a dependent AbortSignal as an event signal", () => {
  const held = gateListener(() => {
    went = true;
  });
  if (held.ref.deref() === undefined) {
    throw new Error("missing");
  }
  gateController = held.controller;
  gateTarget = held.target;
  gateRef = held.ref;
});

Yuzuko.test("an event signal option keeps a dependent AbortSignal alive", () => {
  collect();
  const ref = gateRef;
  const controller = gateController;
  const target = gateTarget;
  if (!ref || !controller || !target || ref.deref() === undefined) {
    throw new Error("collected");
  }
  controller.abort();
  target.dispatchEvent(new Event("go"));
  if (went) {
    throw new Error("listener ran");
  }
});

let longController: AbortController | undefined;
let abortedRef: WeakRef<AbortSignal> | undefined;

Yuzuko.test("abort one source of a dependent AbortSignal", () => {
  const long = new AbortController();
  const ref = abortOneSource(long);
  if (ref.deref() === undefined) {
    throw new Error("missing");
  }
  longController = long;
  abortedRef = ref;
});

Yuzuko.test("an aborted dependent AbortSignal is dropped from its other sources", () => {
  collect();
  const ref = abortedRef;
  const long = longController;
  if (!ref || !long || ref.deref() !== undefined) {
    throw new Error("retained");
  }
  long.abort();
});

Yuzuko.test("Request.clone aborts with the request signal", () => {
  const controller = new AbortController();
  const request = new Request("https://example.test/", {
    signal: controller.signal,
  });
  const clone = request.clone();
  const reason = { code: "req" };
  let order = "";
  request.signal.addEventListener("abort", () => {
    order += "request";
    if (!clone.signal.aborted || clone.signal.reason !== reason) {
      throw new Error("clone marked");
    }
  });
  clone.signal.addEventListener("abort", () => {
    order += "clone";
  });
  controller.abort(reason);
  if (order !== "requestclone") {
    throw new Error(order);
  }
  if (request.signal.reason !== reason || clone.signal.reason !== reason) {
    throw new Error("reason");
  }
});

function collect(): void {
  Yuzuko.__test.collectGarbage();
  Yuzuko.__test.collectGarbage();
}

function listenDependent(listener: () => void): {
  controller: AbortController;
  ref: WeakRef<AbortSignal>;
} {
  const controller = new AbortController();
  const signal = AbortSignal.any([controller.signal]);
  signal.addEventListener("abort", listener);
  return { controller, ref: new WeakRef(signal) };
}

function bareDependent(): {
  controller: AbortController;
  ref: WeakRef<AbortSignal>;
} {
  const controller = new AbortController();
  const signal = AbortSignal.any([controller.signal]);
  return { controller, ref: new WeakRef(signal) };
}

function removedListener(): WeakRef<AbortSignal> {
  const controller = new AbortController();
  const signal = AbortSignal.any([controller.signal]);
  const listener = () => {};
  signal.addEventListener("abort", listener);
  signal.removeEventListener("abort", listener);
  return new WeakRef(signal);
}

function gateListener(listener: () => void): {
  controller: AbortController;
  target: EventTarget;
  ref: WeakRef<AbortSignal>;
} {
  const controller = new AbortController();
  const target = new EventTarget();
  const signal = AbortSignal.any([controller.signal]);
  target.addEventListener("go", listener, { signal });
  return { controller, target, ref: new WeakRef(signal) };
}

function abortOneSource(long: AbortController): WeakRef<AbortSignal> {
  const short = new AbortController();
  const signal = AbortSignal.any([long.signal, short.signal]);
  signal.addEventListener("abort", () => {});
  short.abort("gone");
  return new WeakRef(signal);
}
