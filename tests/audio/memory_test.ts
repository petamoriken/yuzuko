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
