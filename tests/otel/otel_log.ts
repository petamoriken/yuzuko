import { logs } from "@opentelemetry/api-logs";

logs.getLogger("app").emit({ body: "from-package" });
console.log("hello-otel");
console.warn("careful");
console.debug("detail");
console.error("bad");
