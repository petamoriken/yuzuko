import { trace } from "@opentelemetry/api";

const tracer = trace.getTracer("app");
tracer.startActiveSpan("work", (span) => {
  span.setAttribute("letter", "a");
  console.log("hello-otel");
  span.end();
});
