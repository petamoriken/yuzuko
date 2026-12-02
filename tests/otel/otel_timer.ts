import { trace } from "@opentelemetry/api";

const tracer = trace.getTracer("app");
await new Promise((resolve) => {
  tracer.startActiveSpan("outer", (span) => {
    span.setAttribute("letter", "a");
    setTimeout(() => {
      const inner = tracer.startSpan("inner");
      const outerId = span.spanContext().traceId;
      const innerId = inner.spanContext().traceId;
      console.log(outerId === innerId ? "SAME" : "DIFFERENT");
      console.log("hello-otel");
      inner.end();
      span.end();
      resolve(undefined);
    }, 0);
  });
});
