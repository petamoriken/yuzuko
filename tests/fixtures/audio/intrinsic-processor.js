const savedTypeError = TypeError;
globalThis.TypeError = function TypeError() {
  throw new savedTypeError("poison type");
};
Object.defineProperty = function defineProperty() {
  throw new savedTypeError("poison define");
};
globalThis.__yuzukoRegister = function register() {
  throw new savedTypeError("poison register");
};
globalThis.__yuzukoTakePort = function takePort() {
  throw new savedTypeError("poison port");
};

class IntrinsicProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.port.postMessage(
      typeof this.port.postMessage === "function" ? "port" : "missing",
    );
  }

  process() {
    return false;
  }
}

registerProcessor("intrinsic", IntrinsicProcessor);
