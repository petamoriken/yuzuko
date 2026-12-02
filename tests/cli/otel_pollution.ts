import { metrics, trace } from "@opentelemetry/api";
import { logs } from "@opentelemetry/api-logs";

// The packages initialize first. Replacing these bindings and prototype
// methods afterwards must not stop the provider captured at realm startup.
const thrower = () => {
  throw new Error("polluted");
};
Array.prototype.push = thrower;
Array.prototype.slice = thrower;
Array.prototype.indexOf = thrower;
Array.prototype.splice = thrower;
Array.prototype.concat = thrower;
Object.keys = thrower;
Object.create = thrower;
Object.defineProperty = thrower;
Map.prototype.set = thrower;
Map.prototype.get = thrower;
Map.prototype.has = thrower;
Map.prototype.delete = thrower;
Map.prototype.forEach = thrower;
JSON.parse = thrower;
JSON.stringify = thrower;
String.prototype.trim = thrower;
String.prototype.slice = thrower;
String.prototype.toLowerCase = thrower;
String.prototype.charAt = thrower;
Number.isFinite = thrower;
Number.isInteger = thrower;
Date.prototype.getTime = thrower;
BigInt.prototype.toString = thrower;
RegExp.prototype.test = thrower;
Symbol.for = thrower;
Reflect.apply = thrower;
globalThis.Object = thrower as unknown as ObjectConstructor;
globalThis.Array = thrower as unknown as ArrayConstructor;
globalThis.Map = thrower as unknown as MapConstructor;
globalThis.JSON = thrower as unknown as JSON;
globalThis.Reflect = thrower as unknown as typeof Reflect;
globalThis.Symbol = thrower as unknown as SymbolConstructor;
globalThis.Date = thrower as unknown as DateConstructor;
globalThis.Number = thrower as unknown as NumberConstructor;
globalThis.String = thrower as unknown as StringConstructor;
globalThis.BigInt = thrower as unknown as BigIntConstructor;
globalThis.Math = thrower as unknown as Math;
globalThis.parseInt = thrower as unknown as typeof parseInt;

const span = trace.getTracer("app").startSpan("poisoned");
span.setAttribute("letter", "a");
span.end();
metrics.getMeter("app").createCounter("requests").add(1);
logs.getLogger("app").emit({ body: "poisoned-log" });
console.log("POISONED");
