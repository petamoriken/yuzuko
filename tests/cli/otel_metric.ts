import { metrics } from "@opentelemetry/api";

metrics.getMeter("app").createCounter("requests").add(2);
