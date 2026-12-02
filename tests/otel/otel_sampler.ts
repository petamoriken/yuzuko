import { trace } from "@opentelemetry/api";

const span = trace.getTracer("app").startSpan("quiet");
console.log(span.isRecording() ? "RECORDING" : "QUIET");
span.end();
