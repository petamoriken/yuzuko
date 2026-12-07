import { value } from "./tla-dep.js";

class TlaDepProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.port.postMessage(value);
  }

  process() {
    return false;
  }
}

registerProcessor("tla-dep-probe", TlaDepProcessor);
