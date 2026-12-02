import { trace } from "@opentelemetry/api";

const server = Yuzuko.listenHttp({ hostname: "127.0.0.1", port: 0 });
console.error("PORT " + server.addr.port);
const request = await server.accept();
const span = trace.getTracer("app").startSpan("inside");
const context = span.spanContext();
console.error("CHILD " + context.traceId + " " + context.spanId);
span.end();
await request.respond("ok", 200);
server.close();
