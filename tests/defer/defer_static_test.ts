import defer from "./default_value.ts";
import { events } from "./log.ts";
import defer * as valueNs from "./value.ts";
import defer * as hidden from "./then_export.ts";
import defer * as marker from "./marker.ts";
import defer * as plainNs from "./plain.js";
import defer * as thrown from "./throws.ts";
import defer * as uses from "./uses_tla.ts";
import defer * as direct from "./tla_dep.ts";
import defer * as data from "./data.json" with { type: "json" };
import defer * as bad from "./invalid.json" with { type: "json" };
import defer * as wasm from "../wasm/add.wasm";
import defer * as side from "./calls_side.wasm";

type DeferredNamespace = {
  readonly [Symbol.toStringTag]: string;
  readonly then: unknown;
  readonly default: { readonly ok: boolean };
};

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function count(name: string): number {
  return events.filter((event) => event === name).length;
}

function namespaceInstance(namespace: object): unknown {
  return WebAssembly.namespaceInstance(namespace);
}

function throws(fn: () => unknown): unknown {
  try {
    fn();
  } catch (error) {
    return error;
  }
  return undefined;
}

function has(object: object, key: string): boolean {
  return key in object;
}

Yuzuko.test("deferred modules stay unevaluated until observation", () => {
  assert(events.includes("default"), "default import evaluated at load");
  assert(defer === 5, "default binding");
  assert(count("default") === 1, "default once");
  assert(
    events.includes("tla"),
    "top-level await dependency evaluated at load",
  );
  assert(!events.includes("value"), "value deferred");
  assert(!events.includes("then"), "then export deferred");
  assert(!events.includes("marker"), "marker deferred");
  assert(!events.includes("plain"), "javascript deferred");
  assert(!events.includes("uses_tla"), "sync importer deferred");

  // @ts-expect-error The deferred namespace is not a DeferredNamespace.
  const valueView: DeferredNamespace = valueNs;
  assert(valueView[Symbol.toStringTag] === "Deferred Module", "tag");
  assert(
    Object.prototype.toString.call(valueNs) === "[object Deferred Module]",
    "toString",
  );
  assert(valueView.then === undefined, "missing then");
  assert(!events.includes("value"), "tag and then did not evaluate");

  assert(valueNs.value === 1, "value");
  assert(count("value") === 1, "value once");
  assert(
    valueView[Symbol.toStringTag] === "Deferred Module",
    "tag after evaluation",
  );
  assert(
    Object.prototype.toString.call(valueNs) === "[object Deferred Module]",
    "toString after evaluation",
  );
});

Yuzuko.test("an exported then is omitted from the deferred namespace", () => {
  assert(hidden.then === undefined, "omitted then");
  assert(!events.includes("then"), "get then did not evaluate");
  assert(!has(hidden, "then"), "then is not a binding");
  assert(!events.includes("then"), "has then did not evaluate");
  assert(hidden.other === 2, "other");
  assert(count("then") === 1, "other evaluated once");
  assert(hidden.then === undefined, "then stays omitted");
  assert(!has(hidden, "then"), "then stays absent");
  assert(count("then") === 1, "then read did not evaluate again");
});

Yuzuko.test("has and own keys evaluate a deferred module", () => {
  assert(!events.includes("plain"), "plain before has");
  assert("plain" in plainNs, "has");
  assert(events.includes("plain"), "has evaluated");
  assert(plainNs.plain === 9, "plain export");

  assert(!events.includes("marker"), "marker before keys");
  assert(Object.keys(marker).includes("kept"), "keys");
  assert(events.includes("marker"), "keys evaluated");
  assert(marker.kept === true, "kept");
});

Yuzuko.test("an evaluation error is cached on the deferred namespace", () => {
  const first = throws(() => thrown.missing);
  const second = throws(() => thrown.missing);
  assert(first instanceof Error, "threw");
  assert(String(first).includes("defer boom"), String(first));
  assert(first === second, "cached error");
});

Yuzuko.test("top-level await runs before the deferred importer", () => {
  assert(events.includes("tla"), "dependency already evaluated");
  assert(!events.includes("uses_tla"), "importer still deferred");
  assert(direct.n === 2, "deferred view of the evaluated dependency");
  assert(count("tla") === 1, "dependency once");
  assert(uses.doubled === 4, "observation");
  assert(count("uses_tla") === 1, "importer once");
  assert(count("tla") === 1, "dependency stayed evaluated");
});

Yuzuko.test("import.defer fulfills with the deferred namespace", async () => {
  const first = await import.defer("./dyn.ts");
  assert(!events.includes("dyn"), "dynamic defer waits");
  assert(first.value === 3, "dyn value");
  assert(count("dyn") === 1, "dyn once");
  const second = await import.defer("./dyn.ts");
  assert(second === first, "repeated import.defer");
  assert(count("dyn") === 1, "dyn still once");
  const shared = await import.defer("./value.ts");
  assert(shared === valueNs, "same namespace as the static defer import");
  assert(count("value") === 1, "shared module stayed evaluated");
});

Yuzuko.test("import.defer rejects when top-level await throws", async () => {
  const caught = await import.defer("./tla_throws.ts").then(
    () => undefined,
    (error: unknown) => error,
  );
  assert(caught instanceof Error, "rejected");
  assert(String(caught).includes("tla boom"), String(caught));
});

Yuzuko.test("deferred JSON is parsed on observation", async () => {
  // @ts-expect-error The deferred namespace is not a DeferredNamespace.
  const dataView: DeferredNamespace = data;
  assert(dataView[Symbol.toStringTag] === "Deferred Module", "json tag");
  assert(dataView.default.ok === true, "json value");
  const dynamic = await import.defer("./data.json", {
    with: { type: "json" },
  });
  assert(dynamic === data, "same json namespace");
  // @ts-expect-error The deferred namespace is not a DeferredNamespace.
  const badView: DeferredNamespace = bad;
  const first = throws(() => badView.default);
  const second = throws(() => badView.default);
  assert(first instanceof SyntaxError, String(first));
  assert(first === second, "json error cached");
});

Yuzuko.test("deferred Wasm instantiates on observation", () => {
  const plain = throws(() => namespaceInstance({}));
  assert(plain instanceof TypeError, "plain object");
  const early = throws(() => namespaceInstance(wasm));
  assert(early instanceof TypeError, "before instantiation");
  assert(wasm.add(2, 3) === 5, "add");
  assert(wasm.answer === 7, "answer");
  const instance = namespaceInstance(wasm);
  assert(instance instanceof WebAssembly.Instance, "namespace instance");
  const again = throws(() => namespaceInstance({}));
  assert(again instanceof TypeError, "plain object after refresh");

  const first = throws(() => side.run);
  const second = throws(() => side.run);
  assert(String(first).includes("side effect ran"), String(first));
  assert(first === second, "wasm evaluation error cached");
});
