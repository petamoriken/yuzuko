import { trace } from "@opentelemetry/api";

const tracer = trace.getTracer("app");
const span = tracer.startSpan("quiet");
console.log(span.isRecording() ? "RECORDING" : "QUIET");
console.log("hello-otel");
const apiKey = Symbol.for("opentelemetry.js.api.1");
console.log(
  typeof (globalThis as unknown as Record<symbol, unknown>)[apiKey],
);
Yuzuko.env.set("OTEL_YUZUKO", "true");
const again = tracer.startSpan("later");
console.log(again.isRecording() ? "RECORDING" : "STILL");
span.end();
again.end();
