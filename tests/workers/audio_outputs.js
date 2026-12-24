const names = await Yuzuko.audioOutputDevices();
self.postMessage({
  fn: typeof Yuzuko.audioOutputDevices === "function",
  names,
});
