let count = 0;
const stream = new ReadableStream({
  pull: (controller) => controller.enqueue(count++),
});
for await (const _ of stream) {
  // The loop only has to run.
}
