// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

async function collected(ref: WeakRef<object>): Promise<boolean> {
  for (let turn = 0; turn < 20; turn++) {
    // A `WeakRef` keeps its target until the current task ends.
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    if (ref.deref() === undefined) {
      return true;
    }
  }
  return false;
}

// Runs `create` a few times, then makes more streams so the runtime sweeps the
// dead ones. One value may stay, held by a stale reference the collector found.
// A leak keeps every one of them.
async function freed(create: () => Promise<object> | object): Promise<boolean> {
  const refs: WeakRef<object>[] = [];
  for (let i = 0; i < 4; i++) {
    refs.push(new WeakRef(await create()));
  }
  // A wrapper can be finalized some collections after it dies, so sweeps have
  // to keep happening until the values are gone.
  for (let round = 0; round < 12; round++) {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    for (let i = 0; i < 2000; i++) {
      new ReadableStream();
    }
    gc();
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
    if (alive(refs) <= 1) {
      return true;
    }
  }
  return false;
}

// Outside `freed`, so that no suspended local holds a dereferenced value.
function alive(refs: WeakRef<object>[]): number {
  return refs.filter((ref) => ref.deref() !== undefined).length;
}

async function sweep(): Promise<void> {
  await freed(() => ({}));
}

async function serve(
  body: Uint8Array<ArrayBuffer>,
  run: (url: string) => Promise<void>,
): Promise<void> {
  const server = Yuzuko.listenHttp({ hostname: "127.0.0.1", port: 0 });
  // Answers every request until the server closes. An aborted response may
  // fail to send.
  (async () => {
    while (true) {
      const request = await server.accept();
      request.respond(body).catch(() => {});
    }
  })().catch(() => {});
  try {
    await run(`http://127.0.0.1:${server.addr.port}/`);
  } finally {
    server.close();
  }
}

Yuzuko.test("a finished fetch releases its abort signal", async () => {
  await serve(new Uint8Array(16), async (url) => {
    const signal = await (async () => {
      const controller = new AbortController();
      const response = await fetch(url, { signal: controller.signal });
      await response.arrayBuffer();
      return new WeakRef(controller.signal);
    })();
    if (!await collected(signal)) {
      throw new Error("the signal is still alive");
    }
  });
});

Yuzuko.test("an unread response releases its abort signal", async () => {
  await serve(new Uint8Array(1024 * 1024), async (url) => {
    const released = await freed(async () => {
      const controller = new AbortController();
      await fetch(url, { signal: controller.signal });
      // Lets the pump fill the queue and pause.
      await new Promise<void>((resolve) => setTimeout(resolve, 200));
      return controller.signal;
    });
    if (!released) {
      throw new Error("the signal is still alive");
    }
  });
});

Yuzuko.test("aborting a paused response body finishes the request", async () => {
  // The server's largest body, which is also what the pump queues before it
  // waits for a read.
  await serve(new Uint8Array(1024 * 1024), async (url) => {
    const controller = new AbortController();
    await fetch(url, { signal: controller.signal });
    // Lets the pump fill the queue and pause.
    await new Promise<void>((resolve) => setTimeout(resolve, 200));
    controller.abort();
    for (let turn = 0; turn < 50; turn++) {
      if (performance.getEntriesByName(url).length === 1) {
        return;
      }
      await new Promise<void>((resolve) => setTimeout(resolve, 10));
    }
    throw new Error("no resource entry");
  });
});

// What a stream holds is collected only when its state is freed.
const finished: Record<string, () => Promise<object> | object> = {
  "a closed stream with an unread chunk"() {
    const chunk = {};
    new ReadableStream({
      start(controller) {
        controller.enqueue(chunk);
        controller.close();
      },
    });
    return chunk;
  },
  async "a stream read to its end through a locked reader"() {
    const error = new Error();
    const reader = new ReadableStream({
      pull(controller) {
        controller.error(error);
      },
    }).getReader();
    await reader.read().catch(() => {});
    return error;
  },
  async "a canceled stream whose source refers to it"() {
    const marker = {};
    const stream: ReadableStream = new ReadableStream({
      pull() {
        return [stream, marker] as unknown as void;
      },
    });
    await stream.cancel();
    return marker;
  },
  async "an errored byte stream"() {
    const error = new Error();
    const stream = new ReadableStream({
      type: "bytes",
      start(controller) {
        controller.error(error);
      },
    });
    await stream.getReader().read().catch(() => {});
    return error;
  },
  async "an errored writable stream"() {
    const error = new Error();
    const writer = new WritableStream({
      write() {
        throw error;
      },
    }).getWriter();
    await writer.write(1).catch(() => {});
    return error;
  },
  async "a failed pipe through a transform"() {
    const error = new Error();
    const source = new ReadableStream({
      start(controller) {
        controller.enqueue(1);
      },
    });
    const output = source.pipeThrough(
      new TransformStream({
        transform() {
          throw error;
        },
      }),
    );
    await output.getReader().read().catch(() => {});
    return error;
  },
};

for (const [name, create] of Object.entries(finished)) {
  Yuzuko.test(`${name} is freed`, async () => {
    if (!await freed(create)) {
      throw new Error("still alive");
    }
  });
}

Yuzuko.test("a reader alone keeps a pending read", async () => {
  let resume!: () => void;
  const gate = new Promise<void>((resolve) => resume = resolve);
  const reader = new ReadableStream({
    async pull(controller) {
      await gate;
      controller.enqueue("chunk");
    },
  }).getReader();
  const read = reader.read();
  await sweep();
  resume();
  if ((await read).value !== "chunk") {
    throw new Error("chunk");
  }
});

Yuzuko.test("a controller alone keeps a read with a dropped reader", async () => {
  let source!: ReadableStreamDefaultController<string>;
  const seen: unknown[] = [];
  (() => {
    const reader = new ReadableStream<string>({
      start(controller) {
        source = controller;
      },
    }).getReader();
    reader.read().then((result) => seen.push(result.value));
    reader.closed.then(() => seen.push("closed"));
  })();
  await sweep();
  source.enqueue("chunk");
  source.close();
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  if (seen.join() !== "chunk,closed") {
    throw new Error(seen.join());
  }
});

Yuzuko.test("a transform, a tee, and a pipe outlive their dropped ends", async () => {
  let transform!: TransformStreamDefaultController<number>;
  let source!: ReadableStreamDefaultController<number>;
  const seen: number[] = [];
  const written: number[] = [];
  const branch = (() => {
    const { readable } = new TransformStream<number, number>({
      start(controller) {
        transform = controller;
      },
    });
    readable.getReader().read().then((result) => seen.push(result.value!));
    new ReadableStream<number>({
      start(controller) {
        source = controller;
      },
    }).pipeTo(
      new WritableStream({
        write(chunk) {
          written.push(chunk);
        },
      }),
    );
    return new ReadableStream<number>({
      start(controller) {
        controller.enqueue(3);
        controller.close();
      },
    }).tee()[1];
  })();
  await sweep();
  transform.enqueue(1);
  source.enqueue(2);
  const third = (await branch.getReader().read()).value;
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  if (seen.join() !== "1" || written.join() !== "2" || third !== 3) {
    throw new Error(`${seen} ${written} ${third}`);
  }
});

Yuzuko.test("a released reader and a long-lived stream stay usable", async () => {
  const stream = new ReadableStream<number>({
    pull(controller) {
      controller.enqueue(1);
    },
  });
  const released = stream.getReader();
  released.releaseLock();
  for (let i = 0; i < 200; i++) {
    stream.getReader().releaseLock();
  }
  await sweep();
  await released.closed.then(
    () => {
      throw new Error("closed");
    },
    () => {},
  );
  if ((await stream.getReader().read()).value !== 1) {
    throw new Error("value");
  }
});

// Never closed, so only the controller would still refer to the stream.
const abandoned: Record<string, () => object> = {
  "an abandoned stream with start"() {
    const chunk = {};
    new ReadableStream({
      start(controller) {
        controller.enqueue(chunk);
      },
    });
    return chunk;
  },
  "an abandoned stream with pull"() {
    const marker = {};
    new ReadableStream({ pull: () => void marker });
    return marker;
  },
  "an abandoned byte stream"() {
    const marker = {};
    new ReadableStream({ type: "bytes", pull: () => void marker });
    return marker;
  },
  "an abandoned writable stream"() {
    const marker = {};
    new WritableStream({ write: () => void marker });
    return marker;
  },
  "an abandoned transform stream"() {
    const marker = {};
    new TransformStream({ transform: () => void marker });
    return marker;
  },
};

for (const [name, create] of Object.entries(abandoned)) {
  Yuzuko.test(`${name} is freed`, async () => {
    if (!await freed(create)) {
      throw new Error("still alive");
    }
  });
}

Yuzuko.test("a held controller keeps its stream's source", async () => {
  type Tagged = ReadableStreamDefaultController<number> & { tag?: number };
  let pulled: number | undefined;
  const controller = await (async () => {
    let held!: Tagged;
    new ReadableStream<number>(
      {
        start(controller) {
          held = controller;
          held.tag = 7;
        },
        pull(controller) {
          pulled = (controller as Tagged).tag;
        },
      },
      { highWaterMark: 2 },
    );
    return held;
  })();
  await sweep();
  controller.enqueue(1);
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  if (pulled !== 7 || controller.desiredSize !== 1) {
    throw new Error(`${pulled} ${controller.desiredSize}`);
  }
});

Yuzuko.test("a held stream keeps its controller", async () => {
  type Tagged = ReadableStreamDefaultController<number> & { tag?: number };
  const seen: (number | undefined)[] = [];
  const stream = new ReadableStream<number>(
    {
      start(controller) {
        (controller as Tagged).tag = 7;
      },
      pull(controller) {
        seen.push((controller as Tagged).tag);
        controller.enqueue(1);
      },
    },
    { highWaterMark: 0 },
  );
  await sweep();
  await sweep();
  await stream.getReader().read();
  if (seen.join() !== "7") {
    throw new Error(`${seen}`);
  }
});

// The callbacks refer back to their stream or its controller.
const cyclic: Record<string, () => object> = {
  "a source that refers to its controller"() {
    const marker = {};
    let controller!: ReadableStreamDefaultController;
    new ReadableStream({
      start(c) {
        controller = c;
      },
      pull: () => void [controller, marker],
    });
    return marker;
  },
  "a source that refers to its stream"() {
    const marker = {};
    const stream: ReadableStream = new ReadableStream({
      pull: () => void [stream, marker],
    });
    return marker;
  },
  "a byte source that refers to its stream"() {
    const marker = {};
    const stream: ReadableStream = new ReadableStream({
      type: "bytes",
      pull: () => void [stream, marker],
    });
    return marker;
  },
  "a sink that refers to its writer"() {
    const marker = {};
    const writer: WritableStreamDefaultWriter = new WritableStream({
      write: () => void [writer, marker],
    }).getWriter();
    return marker;
  },
  "a transformer that refers to its transform"() {
    const marker = {};
    const transform: TransformStream = new TransformStream({
      transform: () => void [transform, marker],
    });
    return marker;
  },
};

for (const [name, create] of Object.entries(cyclic)) {
  Yuzuko.test(`${name} is freed`, async () => {
    if (!await freed(create)) {
      throw new Error("still alive");
    }
  });
}

// What is left of a tee or a pending request once nothing refers to it.
const unanswered: Record<string, () => object> = {
  "a tee of an open stream"() {
    const marker = {};
    new ReadableStream({ pull: () => void marker }).tee();
    return marker;
  },
  "a tee of an open byte stream"() {
    const marker = {};
    new ReadableStream({ type: "bytes", pull: () => void marker }).tee();
    return marker;
  },
  "an unanswered byobRequest"() {
    const marker = {};
    let request: unknown;
    new ReadableStream({
      type: "bytes",
      autoAllocateChunkSize: 16,
      pull: (controller) => {
        request = (controller as ReadableByteStreamController).byobRequest;
        void [request, marker];
      },
    }).getReader().read();
    return marker;
  },
};

for (const [name, create] of Object.entries(unanswered)) {
  Yuzuko.test(`${name} is freed`, async () => {
    if (!await freed(create)) {
      throw new Error("still alive");
    }
  });
}

Yuzuko.test("a tee and a byobRequest work after sweeps", async () => {
  let source!: ReadableStreamDefaultController<number>;
  const [left, right] = new ReadableStream<number>({
    start(controller) {
      source = controller;
    },
  }).tee();
  let bytes!: ReadableByteStreamController;
  const reader = new ReadableStream({
    type: "bytes",
    autoAllocateChunkSize: 16,
    pull(controller) {
      bytes = controller as ReadableByteStreamController;
      void bytes.byobRequest;
    },
  }).getReader();
  const first = reader.read();
  const reads = [left.getReader().read(), right.getReader().read()];
  await sweep();
  source.enqueue(7);
  const request = bytes.byobRequest!;
  new Uint8Array(request.view!.buffer, request.view!.byteOffset)[0] = 9;
  request.respond(1);
  await sweep();
  const values = (await Promise.all(reads)).map((result) => result.value);
  const byte = (await first).value![0];
  if (values.join() !== "7,7" || byte !== 9) {
    throw new Error(`${values} ${byte}`);
  }
});

// Each is used after sweeps have moved its callbacks.
Yuzuko.test("callbacks still run after sweeps", async () => {
  const seen: string[] = [];
  const marker = (name: string) => void seen.push(name);
  const stream = new ReadableStream<number>(
    {
      pull(controller) {
        marker("pull");
        controller.enqueue(1);
      },
      cancel: () => marker("cancel"),
    },
    { highWaterMark: 0 },
  );
  const writer = new WritableStream(
    { write: () => marker("write"), close: () => marker("close") },
    { size: () => (marker("size"), 1) },
  ).getWriter();
  const { writable, readable } = new TransformStream<number, number>({
    transform(chunk, controller) {
      marker("transform");
      controller.enqueue(chunk);
    },
    flush: () => marker("flush"),
  });
  const piped = new ReadableStream<number>({
    start(controller) {
      controller.enqueue(2);
      controller.close();
    },
  });
  await sweep();
  const reader = stream.getReader();
  await sweep();
  await reader.read();
  await sweep();
  await reader.cancel();
  await sweep();
  await writer.write(1);
  await sweep();
  await writer.close();
  await sweep();
  const output: number[] = [];
  for await (const chunk of piped.pipeThrough({ writable, readable })) {
    output.push(chunk);
    await sweep();
  }
  const expected = "pull,cancel,size,write,close,transform,flush";
  if (seen.join() !== expected || output.join() !== "2") {
    throw new Error(`${seen} ${output}`);
  }
});

// A `Request` or `Response` reads a body it holds without going through the
// stream's own methods.
for (
  const [name, read] of Object.entries({
    "a response body": (response: Response) => response.text(),
    "a cloned response body": (response: Response) => response.clone().text(),
  })
) {
  Yuzuko.test(`${name} is read after sweeps`, async () => {
    let count = 0;
    const response = new Response(
      new ReadableStream(
        {
          pull(controller) {
            if (count < 2) {
              controller.enqueue(new Uint8Array([97 + count++]));
            } else {
              controller.close();
            }
          },
        },
        { highWaterMark: 0 },
      ),
    );
    await sweep();
    const text = await read(response);
    if (text !== "ab") {
      throw new Error(text);
    }
  });
}

// `closed` and `ready` move to the reader or writer while nothing but
// JavaScript holds the stream.
Yuzuko.test("closed and ready still settle after sweeps", async () => {
  let source!: ReadableStreamDefaultController;
  const reader = new ReadableStream({
    start(controller) {
      source = controller;
    },
  }).getReader();
  let release!: () => void;
  const writer = new WritableStream({
    write: () => new Promise<void>((resolve) => release = resolve),
  }).getWriter();
  await writer.ready;
  const written = writer.write("a");
  const seen: unknown[] = [];
  const settled = [
    reader.closed.then(() => seen.push(reader)),
    writer.ready.then(() => seen.push(writer)),
    written.then(() => writer.close()),
    writer.closed.then(() => seen.push(writer.closed)),
  ];
  await sweep();
  await sweep();
  source.close();
  release();
  await Promise.all(settled);
  if (seen.length !== 3) {
    throw new Error(`${seen.length} settled`);
  }
});

// A stream stays while something can still settle what it waits on, even if
// no JavaScript object of the stream is held.
async function later(run: () => void): Promise<void> {
  await sweep();
  await sweep();
  run();
}

Yuzuko.test("a pipe fed only through its controller finishes", async () => {
  const seen: unknown[] = [];
  let source!: ReadableStreamDefaultController;
  const done = new ReadableStream({
    start(controller) {
      source = controller;
    },
  }).pipeTo(
    new WritableStream({
      write(chunk) {
        seen.push(chunk);
      },
    }),
  );
  await later(() => {
    source.enqueue("a");
    source.close();
  });
  await done;
  if (seen.join() !== "a") {
    throw new Error(seen.join());
  }
});

Yuzuko.test("queued writes finish when the sink's promise does", async () => {
  const releases: (() => void)[] = [];
  const writes = (() => {
    const writer = new WritableStream({
      write: () => new Promise<void>((resolve) => releases.push(resolve)),
    }).getWriter();
    return [writer.write("a"), writer.write("b"), writer.close()];
  })();
  let finished = false;
  const all = Promise.all(writes).then(() => finished = true);
  await later(() => releases[0]!());
  while (releases.length < 2) {
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  await later(() => releases[1]!());
  await all;
  if (!finished) {
    throw new Error("not finished");
  }
});

Yuzuko.test("a transform write finishes once it is read", async () => {
  const stream = new TransformStream();
  const written = (() => {
    const writer = stream.writable.getWriter();
    return writer.write("a");
  })();
  await later(() => {});
  const { value } = await stream.readable.getReader().read();
  await written;
  if (value !== "a") {
    throw new Error(String(value));
  }
});

// Each chunk runs operations of its own, and nothing releases a stream while
// the pipe runs, so what they leave behind must not wait for a sweep.
Yuzuko.test("a long pipe does not grow", async () => {
  const total = 600_000;
  let count = 0;
  let early = 0;
  let late = 0;
  await new ReadableStream({
    pull(controller) {
      if (count === total) {
        controller.close();
      } else {
        controller.enqueue(count++);
      }
    },
  }).pipeTo(
    new WritableStream({
      write(chunk) {
        if (chunk === total / 6) {
          early = Yuzuko.memoryUsage().rss;
        } else if (chunk === total - 1) {
          late = Yuzuko.memoryUsage().rss;
        }
      },
    }),
  );
  if (late - early > 40_000_000) {
    throw new Error(`grew by ${late - early} bytes`);
  }
});

// The signal is all that can still end this pipe.
Yuzuko.test("an unheld pipe still follows its signal", async () => {
  const controller = new AbortController();
  const done: string[] = [];
  let finished!: () => void;
  const canceled = new Promise<void>((resolve) => finished = resolve);
  (() => {
    new ReadableStream({
      cancel(reason) {
        done.push(`cancel ${reason}`);
        finished();
      },
    }).pipeTo(
      new WritableStream({
        abort(reason) {
          done.push(`abort ${reason}`);
        },
      }),
      { signal: controller.signal },
    ).catch(() => {});
  })();
  await later(() => controller.abort("stop"));
  await canceled;
  if (done.join() !== "abort stop,cancel stop") {
    throw new Error(done.join());
  }
});
