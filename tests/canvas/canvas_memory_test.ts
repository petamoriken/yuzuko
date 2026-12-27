// Run with `--expose-gc`, which `ts_suites` passes.
declare const gc: () => void;

// Reports whether what `create` returns is collected. One value may stay, held
// by a stale reference the collector found. A leak keeps every one of them.
async function freed(create: () => object): Promise<boolean> {
  const refs = Array.from({ length: 4 }, () => new WeakRef(create()));
  for (let turn = 0; turn < 20; turn++) {
    // A `WeakRef` keeps its target until the current task ends.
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

const context = new OffscreenCanvas(8, 8).getContext("2d")!;
const source = new OffscreenCanvas(2, 2);
source.getContext("2d")!.fillRect(0, 0, 2, 2);

const unused: Record<string, () => object> = {
  "a gradient that was never assigned": () =>
    context.createLinearGradient(0, 0, 1, 1),
  "a pattern that was never assigned": () =>
    context.createPattern(source, "repeat")!,
  "a replaced gradient"() {
    const gradient = context.createLinearGradient(0, 0, 1, 1);
    context.fillStyle = gradient;
    context.strokeStyle = gradient;
    context.fillStyle = "red";
    context.strokeStyle = "red";
    // Released objects are dropped at the next assignment.
    context.fillStyle = context.createLinearGradient(0, 0, 1, 1);
    context.fillStyle = "red";
    return gradient;
  },
};

for (const [name, create] of Object.entries(unused)) {
  Yuzuko.test(`${name} is freed`, async () => {
    if (!await freed(create)) {
      throw new Error("still alive");
    }
  });
}

Yuzuko.test("a style stays while a drawing state uses it", async () => {
  const ref = (() => {
    const gradient = context.createLinearGradient(0, 0, 8, 0);
    gradient.addColorStop(0, "#f00");
    gradient.addColorStop(1, "#f00");
    context.fillStyle = gradient;
    return new WeakRef(gradient);
  })();
  context.save();
  context.fillStyle = "blue";
  // Another assignment, which drops the objects nothing uses.
  context.strokeStyle = context.createLinearGradient(0, 0, 1, 1);
  for (let turn = 0; turn < 3; turn++) {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    gc();
  }
  context.restore();
  if ((context.fillStyle as unknown) !== ref.deref()) {
    throw new Error("another object");
  }
  context.fillRect(0, 0, 8, 8);
  const [red, green] = context.getImageData(4, 4, 1, 1).data;
  if (red !== 255 || green !== 0) {
    throw new Error(`${red} ${green}`);
  }
});
