import { label } from "./module-label.js";

const topThis = this;
var leaked = "no";

const nested = (async () => {
  await Promise.resolve();
  return "async";
})();
void nested;

class ModuleProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.port.postMessage({
      url: import.meta.url,
      filename: import.meta.filename,
      label,
      leaked: globalThis.leaked === undefined,
      topThis: topThis === undefined,
    });
  }

  process() {
    return false;
  }
}

registerProcessor("module-probe", ModuleProcessor);
