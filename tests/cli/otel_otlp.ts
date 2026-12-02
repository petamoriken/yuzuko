import { metrics, trace } from "@opentelemetry/api";

const nanos = 1577934245006007008n;
const instant = Temporal.Instant.fromEpochNanoseconds(nanos);
const zoned = instant.toZonedDateTimeISO("Asia/Tokyo");
for (const ctor of [Temporal.Instant, Temporal.ZonedDateTime]) {
  Object.defineProperty(ctor, Symbol.hasInstance, {
    configurable: true,
    value() {
      return false;
    },
  });
}
Object.setPrototypeOf(instant, null);
Object.setPrototypeOf(zoned, null);
for (const value of [instant, zoned]) {
  Object.defineProperty(value, "epochNanoseconds", {
    configurable: true,
    get() {
      throw new Error("own epochNanoseconds");
    },
  });
}
for (const ctor of [Temporal.Instant, Temporal.ZonedDateTime]) {
  Object.defineProperty(ctor.prototype, "epochNanoseconds", {
    configurable: true,
    get() {
      throw new Error("polluted epochNanoseconds");
    },
  });
}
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
