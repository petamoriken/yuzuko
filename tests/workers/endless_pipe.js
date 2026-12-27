let count = 0;
new ReadableStream({ pull: (controller) => controller.enqueue(count++) })
  .pipeTo(new WritableStream());
