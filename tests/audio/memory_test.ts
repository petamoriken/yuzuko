// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

const RATE = 8000;

async function turn(): Promise<void> {
  // A `WeakRef` keeps its target until the current task ends.
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  gc();
}

// Creates enough nodes that the runtime sweeps the ones script dropped.
async function sweep(context: BaseAudioContext): Promise<void> {
  for (let round = 0; round < 4; round++) {
    await turn();
    for (let i = 0; i < 400; i++) {
      context.createGain();
    }
    await turn();
  }
}

// Reports whether what `create` returns is collected. One value may stay, held
// by a stale reference the collector found. A leak keeps every one of them.
async function freed(
  context: BaseAudioContext,
  create: () => object,
): Promise<boolean> {
  const refs = Array.from({ length: 4 }, () => new WeakRef(create()));
  for (let round = 0; round < 3; round++) {
    await sweep(context);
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

function offline(frames = 256): OfflineAudioContext {
  return new OfflineAudioContext(1, frames, RATE);
}

async function last(context: OfflineAudioContext): Promise<number> {
  const rendered = await context.startRendering();
  return rendered.getChannelData(0)[rendered.length - 1]!;
}

function assert(condition: boolean, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

Yuzuko.test("a dropped AudioContext with a source keeps playing", async () => {
  const ended = (() => {
    const context = new AudioContext({ sinkId: { type: "none" } });
    const source = context.createConstantSource();
    source.connect(context.destination);
    const ended = new Promise<void>((resolve) =>
      source.onended = () => resolve()
    );
    source.start();
    source.stop(context.currentTime + 0.2);
    return ended;
  })();
  for (let round = 0; round < 3; round++) {
    await turn();
    offline();
  }
  await ended;
});

Yuzuko.test("an unused AudioBuffer is freed", async () => {
  const context = offline();
  assert(
    await freed(context, () => context.createBuffer(1, 16, RATE)),
    "still alive",
  );
});

Yuzuko.test("a dropped source releases its buffer", async () => {
  const context = offline();
  assert(
    await freed(context, () => {
      const source = context.createBufferSource();
      const buffer = context.createBuffer(1, 16, RATE);
      source.buffer = buffer;
      source.connect(context.destination);
      return buffer;
    }),
    "never started",
  );
  const playing = offline();
  const buffers: WeakRef<AudioBuffer>[] = [];
  const ended: Promise<void>[] = [];
  for (let i = 0; i < 4; i++) {
    const source = playing.createBufferSource();
    const buffer = playing.createBuffer(1, 16, RATE);
    source.buffer = buffer;
    ended.push(new Promise((resolve) => source.onended = () => resolve()));
    source.connect(playing.createGain()).connect(playing.destination);
    source.start();
    buffers.push(new WeakRef(buffer));
  }
  await playing.startRendering();
  await Promise.all(ended);
  for (let round = 0; round < 3 && alive(buffers) > 1; round++) {
    await sweep(playing);
  }
  assert(alive(buffers) <= 1, "ended");
});

Yuzuko.test("a dropped graph that is playing is still heard", async () => {
  const context = offline();
  let calls = 0;
  (() => {
    const source = context.createConstantSource();
    source.offset.value = 0.5;
    source.onended = () => calls++;
    const gain = context.createGain();
    gain.gain.value = 0.5;
    source.connect(gain).connect(context.destination);
    source.start();
    source.stop(128 / RATE);
    const held = context.createConstantSource();
    held.offset.value = 0.125;
    held.connect(context.createGain()).connect(context.destination);
    held.start();
  })();
  await sweep(context);
  const rendered = (await context.startRendering()).getChannelData(0);
  assert(rendered[0] === 0.375, `first: ${rendered[0]}`);
  assert(rendered[255] === 0.125, `last: ${rendered[255]}`);
  for (let i = 0; i < 20 && calls === 0; i++) {
    await turn();
  }
  assert(calls === 1, `ended: ${calls}`);
});

Yuzuko.test("a held node keeps what it feeds", async () => {
  const context = offline();
  const head = (() => {
    const head = context.createGain();
    head.connect(context.createStereoPanner()).connect(
      context.createBiquadFilter(),
    ).connect(context.destination);
    return head;
  })();
  await sweep(context);
  const source = context.createConstantSource();
  source.connect(head);
  source.start();
  const value = await last(context);
  assert(value > 0.1, `value: ${value}`);
});

Yuzuko.test("a held param keeps its node", async () => {
  const context = offline();
  const param = (() => {
    const source = context.createConstantSource();
    const gain = context.createGain();
    source.connect(gain).connect(context.destination);
    source.start();
    return gain.gain;
  })();
  await sweep(context);
  param.value = 0.25;
  const value = await last(context);
  assert(value === 0.25, `value: ${value}`);
});

Yuzuko.test("a node keeps returning its params", async () => {
  const context = offline();
  const gain = context.createGain();
  (gain.gain as AudioParam & { tag?: number }).tag = 7;
  await sweep(context);
  assert((gain.gain as AudioParam & { tag?: number }).tag === 7, "tag");
});

// Creating a context also releases the ones nothing can reach.
const unused: Record<string, () => object> = {
  "an unused OfflineAudioContext": () => offline(),
  "a context that its own objects refer back to"() {
    const context = offline() as OfflineAudioContext & { tag?: unknown };
    const gain = context.createGain();
    gain.connect(context.destination);
    Object.assign(context.destination, { context_: context, gain });
    Object.assign(context.listener, { context_: context });
    Object.assign(context.listener.positionX, { context_: context });
    Object.assign(gain.gain, { context_: context });
    return context;
  },
  "a silent AudioContext"() {
    const context = new AudioContext({ sinkId: { type: "none" } });
    context.createGain().connect(context.destination);
    return context;
  },
  "a closed AudioContext"() {
    const context = new AudioContext({ sinkId: { type: "none" } });
    const source = context.createOscillator();
    source.connect(context.destination);
    source.start();
    context.close();
    return context;
  },
};

for (const [name, create] of Object.entries(unused)) {
  Yuzuko.test(`${name} is freed`, async () => {
    const context = offline();
    const refs = Array.from({ length: 4 }, () => new WeakRef(create()));
    for (let round = 0; round < 3 && alive(refs) > 1; round++) {
      await turn();
      // Releases the nodes of closed contexts, then their wrappers go.
      offline();
      await sweep(context);
    }
    assert(alive(refs) <= 1, "still alive");
  });
}

Yuzuko.test("a context is kept by what still uses it", async () => {
  const rendering = offline().startRendering();
  const node = offline().createGain();
  const param = offline().createGain().gain;
  const destination = offline().destination;
  for (let round = 0; round < 3; round++) {
    await turn();
    offline();
    await turn();
  }
  assert((await rendering).length === 256, "rendering");
  assert(node.context.sampleRate === RATE, "node");
  param.setValueAtTime(0.5, 0);
  assert(destination.context.destination === destination, "destination");
});

Yuzuko.test("streams, tracks, and the worklet port keep identity", async () => {
  const context = new OfflineAudioContext(1, 128, 8000);
  const destination = context.createOscillator().context;
  // deno-lint-ignore no-explicit-any
  const mark = (object: any) => object.__seen = true;
  const made = new MediaStream();
  const realtime = new AudioContext({ sinkId: { type: "none" } });
  const out = realtime.createMediaStreamDestination();
  made.addTrack(out.stream.getTracks()[0]!);
  mark(out.stream);
  mark(made.getTracks()[0]);
  mark((destination as OfflineAudioContext).audioWorklet.port);
  for (let i = 0; i < 4; i++) {
    await new Promise((resolve) => setTimeout(resolve, 0));
    gc();
  }
  const kept = [
    out.stream,
    out.stream.getTracks()[0],
    made.getTracks()[0],
    context.audioWorklet.port,
  ] as unknown as { __seen?: boolean }[];
  if (!kept.every((object) => object.__seen)) {
    throw new Error(kept.map((object) => object.__seen).join(" "));
  }
  await realtime.close();
});
