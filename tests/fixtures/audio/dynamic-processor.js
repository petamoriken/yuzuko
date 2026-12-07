let dynamicName = "missing";
let deferName = "missing";
let dynamicMessage = "";
let dynamicLoaded = false;

import("./dynamic-side.js").then(
  () => {
    dynamicName = "loaded";
  },
  (error) => {
    dynamicName = typeof error.name === "string" ? error.name : "";
    dynamicMessage = String(error);
  },
);

import.defer("./dynamic-side.js").then(
  () => {
    deferName = "loaded";
  },
  (error) => {
    deferName = typeof error.name === "string" ? error.name : "";
    dynamicLoaded = globalThis.workletDynamicLoaded === true;
  },
);

class DynamicProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.port.postMessage({
      dynamicName,
      deferName,
      dynamicMessage,
      dynamicLoaded,
    });
  }

  process() {
    return false;
  }
}

registerProcessor("dynamic-probe", DynamicProcessor);
