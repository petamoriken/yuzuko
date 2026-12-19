function assert(condition: unknown, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

Yuzuko.test(
  "a mapped range cannot be enqueued into a byte stream",
  async () => {
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) {
      throw new Error("adapter");
    }
    const device = await adapter.requestDevice();
    const buffer = device.createBuffer({
      size: 16,
      usage: GPUBufferUsage.MAP_WRITE | GPUBufferUsage.COPY_SRC,
    });
    await buffer.mapAsync(GPUMapMode.WRITE);
    const mapped = buffer.getMappedRange();
    const view = new Uint8Array(mapped);
    view[0] = 7;
    let message = "";
    new ReadableStream({
      type: "bytes",
      start(controller) {
        try {
          controller.enqueue(view);
        } catch (caught) {
          message = caught instanceof TypeError ? caught.message : "other";
        }
      },
    });
    assert(message === "The buffer cannot be transferred", message);
    assert(mapped.byteLength === 16, `length ${mapped.byteLength}`);
    assert(view[0] === 7, `byte ${view[0]}`);
    await Promise.resolve();
    assert(view[0] === 7, "still mapped");
    buffer.unmap();
    device.destroy();
  },
);
