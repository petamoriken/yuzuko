import { trace } from "@opentelemetry/api";

await new Promise<void>((resolve) => {
  trace.getTracer("app").startActiveSpan("worker-parent", (span) => {
    const worker = new Worker(
      new URL("./otel_worker_child.ts", import.meta.url),
      { type: "module" },
    );
    span.end();
    worker.onmessage = () => {
      worker.terminate();
      resolve();
    };
    worker.onerror = (event) => {
      console.error(`worker-failed ${event.message}`);
      worker.terminate();
      resolve();
    };
  });
});
