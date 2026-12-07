await Promise.resolve();

class TlaProcessor extends AudioWorkletProcessor {
  process() {
    return false;
  }
}

registerProcessor("tla-probe", TlaProcessor);
