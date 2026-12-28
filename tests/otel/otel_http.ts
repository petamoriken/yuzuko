import { trace } from "@opentelemetry/api";

const server = Yuzuko.serve(
  { hostname: "127.0.0.1", port: 0, onListen() {} },
  () => {
    const span = trace.getTracer("app").startSpan("inside");
    const context = span.spanContext();
    console.error("CHILD " + context.traceId + " " + context.spanId);
    span.end();
    server.shutdown();
    return new Response("ok");
  },
);
console.error("PORT " + server.addr.port);
await server.finished;
