import { metrics, trace } from "@opentelemetry/api";

const nanos = 1577934245006007008n;
const instant = Temporal.Instant.fromEpochNanoseconds(nanos);
const zoned = instant.toZonedDateTimeISO("Asia/Tokyo");
const tracer = trace.getTracer("app");
// @opentelemetry/api TimeInput does not include Temporal. This provider does.
const span = tracer.startSpan("work", {
  startTime: instant as unknown as number,
});
span.end(instant as unknown as number);
const zonedSpan = tracer.startSpan("zoned", {
  startTime: zoned as unknown as number,
});
zonedSpan.end(zoned as unknown as number);
metrics.getMeter("app").createCounter("requests").add(2);
