function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function read<T>(value: T): T {
  return value;
}

function svgBlob(text: string): Blob {
  return new Blob([text]);
}

async function bitmapOf(text: string): Promise<ImageBitmap> {
  return await createImageBitmap(svgBlob(text));
}

async function pixels(
  bitmap: ImageBitmap,
  width = bitmap.width,
  height = bitmap.height,
): Promise<Uint8ClampedArray> {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  assert(context, "2d");
  context.drawImage(bitmap, 0, 0, width, height);
  return context.getImageData(0, 0, width, height).data;
}

function at(
  data: Uint8ClampedArray,
  width: number,
  x: number,
  y: number,
): [number, number, number, number] {
  const index = (y * width + x) * 4;
  return [data[index]!, data[index + 1]!, data[index + 2]!, data[index + 3]!];
}

function same(left: Uint8ClampedArray, right: Uint8ClampedArray): boolean {
  if (left.length !== right.length) {
    return false;
  }
  for (let index = 0; index < left.length; index += 1) {
    if (left[index] !== right[index]) {
      return false;
    }
  }
  return true;
}

function ink(data: Uint8ClampedArray): number {
  let count = 0;
  for (let index = 3; index < data.length; index += 4) {
    if (data[index]! > 128) {
      count += 1;
    }
  }
  return count;
}

async function rejected(run: () => Promise<unknown>): Promise<DOMException> {
  try {
    await run();
  } catch (error) {
    // @ts-expect-error the rejection is a DOMException.
    const exception: DOMException = error;
    return exception;
  }
  throw new Error("expected a rejection");
}

const RED = `<svg width="8" height="8" xmlns="http://www.w3.org/2000/svg">
  <rect width="8" height="8" fill="red"/>
</svg>`;

Yuzuko.test("svgUseLoadedFonts defaults to false", () => {
  assert(Yuzuko.svgUseLoadedFonts === false, "default");
});

Yuzuko.test("a rectangle and a gradient paint", async () => {
  const red = await pixels(await bitmapOf(RED));
  assert(at(red, 8, 4, 4).join() === "255,0,0,255", "red");

  const gradient = await bitmapOf(
    `<svg width="20" height="4" xmlns="http://www.w3.org/2000/svg">
    <defs>
      <linearGradient id="g" x1="0" y1="0" x2="20" y2="0">
        <stop offset="0" stop-color="black"/>
        <stop offset="1" stop-color="white"/>
      </linearGradient>
    </defs>
    <rect width="20" height="4" fill="url(#g)"/>
  </svg>`,
  );
  const row = await pixels(gradient);
  assert(at(row, 20, 1, 2)[0] < at(row, 20, 18, 2)[0], "gradient");
});

Yuzuko.test("a viewBox sets the size and close clears it", async () => {
  const bitmap = await bitmapOf(
    `<svg viewBox="0 0 32 24" xmlns="http://www.w3.org/2000/svg"></svg>`,
  );
  assert(bitmap.width === 32 && bitmap.height === 24, "viewBox");
  bitmap.close();
  let width: number = read<number>(bitmap.width);
  let height: number = read<number>(bitmap.height);
  assert(width === 0 && height === 0, "closed");
});

Yuzuko.test("clips follow the shape and a translated group", async () => {
  const clipped = await pixels(
    await bitmapOf(
      `<svg width="20" height="20" xmlns="http://www.w3.org/2000/svg">
    <clipPath id="c"><rect width="10" height="10"/></clipPath>
    <rect width="20" height="20" fill="red" clip-path="url(#c)"/>
  </svg>`,
    ),
  );
  assert(at(clipped, 20, 5, 5).join() === "255,0,0,255", "inside");
  assert(at(clipped, 20, 15, 15).join() === "0,0,0,0", "outside");

  const moved = await pixels(
    await bitmapOf(
      `<svg width="40" height="40" xmlns="http://www.w3.org/2000/svg">
    <clipPath id="c"><rect width="10" height="10"/></clipPath>
    <g transform="translate(10,10)">
      <rect width="20" height="20" fill="red" clip-path="url(#c)"/>
    </g>
  </svg>`,
    ),
  );
  assert(at(moved, 40, 15, 15).join() === "255,0,0,255", "translated");
  assert(at(moved, 40, 5, 5).join() === "0,0,0,0", "before");
  assert(at(moved, 40, 25, 25).join() === "0,0,0,0", "after");
});

Yuzuko.test("a dropped filter still draws the shape", async () => {
  const painted = await pixels(
    await bitmapOf(
      `<svg width="8" height="8" xmlns="http://www.w3.org/2000/svg">
    <filter id="f"><feGaussianBlur stdDeviation="2"/></filter>
    <rect width="8" height="8" fill="red" filter="url(#f)"/>
  </svg>`,
    ),
  );
  assert(at(painted, 8, 4, 4).join() === "255,0,0,255", "unfiltered");
});

Yuzuko.test("bad markup and external resources reject", async () => {
  const malformed = await rejected(() => bitmapOf("<svg"));
  assert(malformed.name === "InvalidStateError", malformed.name);
  assert(
    malformed.message === "The source image could not be decoded",
    malformed.message,
  );

  const missing = await rejected(() => bitmapOf("<svg></svg>"));
  assert(
    missing.message === "The source image could not be decoded",
    missing.message,
  );

  const percent = await rejected(() =>
    bitmapOf(`<svg width="50%" height="10"></svg>`)
  );
  assert(
    percent.message === "The source image could not be decoded",
    percent.message,
  );

  const external = await rejected(() =>
    bitmapOf(`<svg width="10" height="10" xmlns="http://www.w3.org/2000/svg">
      <image href="https://example.com/a.png" width="10" height="10"/>
    </svg>`)
  );
  assert(
    external.message === "The SVG image references an external resource",
    external.message,
  );

  const script = await rejected(() =>
    bitmapOf(`<svg width="10" height="10" xmlns="http://www.w3.org/2000/svg">
      <image href="javascript:alert(1)" width="10" height="10"/>
    </svg>`)
  );
  assert(
    script.message === "The SVG image references an external resource",
    script.message,
  );

  const css = await rejected(() =>
    bitmapOf(`<svg width="10" height="10" xmlns="http://www.w3.org/2000/svg">
      <rect width="10" height="10" style="fill:url(https://example.com/a.png)"/>
    </svg>`)
  );
  assert(
    css.message === "The SVG image references an external resource",
    css.message,
  );
});

Yuzuko.test("an anchor link is not a resource", async () => {
  const bitmap = await bitmapOf(
    `<svg width="8" height="8" xmlns="http://www.w3.org/2000/svg">
    <a href="https://example.com"><rect width="8" height="8" fill="red"/></a>
  </svg>`,
  );
  const painted = await pixels(bitmap);
  assert(at(painted, 8, 4, 4).join() === "255,0,0,255", "anchor");
});

Yuzuko.test("a data png is drawn", async () => {
  const source = new OffscreenCanvas(1, 1);
  const context = source.getContext("2d");
  assert(context, "2d");
  context.fillStyle = "blue";
  context.fillRect(0, 0, 1, 1);
  const bytes = new Uint8Array(
    await (await source.convertToBlob()).arrayBuffer(),
  );
  let binary = "";
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  const href = `data:image/png;base64,${btoa(binary)}`;
  const painted = await pixels(
    await bitmapOf(
      `<svg width="4" height="4" xmlns="http://www.w3.org/2000/svg">
    <image href="${href}" width="4" height="4"/>
  </svg>`,
    ),
  );
  assert(at(painted, 4, 1, 1).join() === "0,0,255,255", "blue");
});

Yuzuko.test("an upscaled edge stays sharp", async () => {
  const bitmap = await bitmapOf(
    `<svg width="2" height="2" xmlns="http://www.w3.org/2000/svg">
    <rect width="1" height="2" fill="red"/>
  </svg>`,
  );
  const canvas = new OffscreenCanvas(20, 20);
  const context = canvas.getContext("2d");
  assert(context, "2d");
  context.imageSmoothingEnabled = true;
  context.drawImage(bitmap, 0, 0, 20, 20);
  const data = context.getImageData(0, 0, 20, 20).data;
  assert(at(data, 20, 0, 10).join() === "255,0,0,255", "left");
  assert(at(data, 20, 8, 10).join() === "255,0,0,255", "before edge");
  assert(at(data, 20, 11, 10).join() === "0,0,0,0", "after edge");
  assert(at(data, 20, 19, 10).join() === "0,0,0,0", "right");
});

Yuzuko.test("createImageBitmap of an SVG bitmap stays sharp", async () => {
  const bitmap = await bitmapOf(
    `<svg width="2" height="2" xmlns="http://www.w3.org/2000/svg">
    <rect width="1" height="2" fill="red"/>
  </svg>`,
  );
  const again = await createImageBitmap(bitmap);
  const canvas = new OffscreenCanvas(20, 20);
  const context = canvas.getContext("2d");
  assert(context, "2d");
  context.drawImage(again, 0, 0, 20, 20);
  const data = context.getImageData(0, 0, 20, 20).data;
  assert(at(data, 20, 0, 10).join() === "255,0,0,255", "kept");
  assert(at(data, 20, 19, 10).join() === "0,0,0,0", "kept clear");
});

const LETTER = `<svg width="64" height="32" xmlns="http://www.w3.org/2000/svg">
  <text x="1" y="26" font-size="28" font-family="YuzukoSvg">A</text>
</svg>`;

Yuzuko.test("a custom font is ignored unless svgUseLoadedFonts is set", async () => {
  Yuzuko.svgUseLoadedFonts = false;
  try {
    const fallback = await pixels(await bitmapOf(LETTER));
    const bytes = new Uint8Array(
      await (await fetch(new URL("./fonts/YuzukoTest.ttf", import.meta.url)))
        .arrayBuffer(),
    );
    let binary = "";
    for (const byte of bytes) {
      binary += String.fromCharCode(byte);
    }
    const embedded = await pixels(
      await bitmapOf(
        `<svg width="64" height="32" xmlns="http://www.w3.org/2000/svg">
        <style>
          @font-face { font-family: Embed; src: url("data:font/ttf;base64,${
            btoa(binary)
          }"); }
        </style>
        <text x="1" y="26" font-size="28" font-family="Embed">A</text>
      </svg>`,
      ),
    );
    assert(ink(embedded) > 0, "embedded ink");
    assert(!same(embedded, fallback), "embedded differs");

    const face = new FontFace("YuzukoSvg", bytes);
    Yuzuko.fonts.add(await face.load());
    const ignored = await pixels(await bitmapOf(LETTER));
    assert(same(ignored, fallback), "flag false ignores the set");
    Yuzuko.svgUseLoadedFonts = true;
    const used = await pixels(await bitmapOf(LETTER));
    assert(!same(used, fallback), "flag true uses the set");
  } finally {
    Yuzuko.svgUseLoadedFonts = false;
  }
});

Yuzuko.test("a worker reads the flag and self.fonts", async () => {
  const font =
    await (await fetch(new URL("./fonts/YuzukoTest.ttf", import.meta.url)))
      .arrayBuffer();
  const probe = async (enabled: boolean) => {
    const worker = new Worker(
      new URL("./workers/svg.js", import.meta.url).href,
    );
    const result = new Promise<{
      before: boolean;
      flag: boolean;
      fontsOnYuzuko: boolean;
      fontsOnSelf: boolean;
      ink: number;
      error?: string;
    }>((resolve, reject) => {
      worker.onmessage = (event: MessageEvent) => resolve(event.data);
      worker.onerror = (event: ErrorEvent) => {
        reject(new Error(event.message || "worker error"));
      };
    });
    worker.postMessage({ svg: LETTER, font, enabled });
    const settled = await result;
    worker.terminate();
    if (settled.error) {
      throw new Error(settled.error);
    }
    return settled;
  };
  const off = await probe(false);
  assert(off.before === false, "worker default");
  assert(off.flag === false, "worker flag");
  assert(off.fontsOnYuzuko === false, "no Yuzuko.fonts");
  assert(off.fontsOnSelf === true, "self.fonts");
  const on = await probe(true);
  assert(on.flag === true, "worker enabled");
  assert(on.ink !== off.ink, `worker ink ${on.ink} vs ${off.ink}`);
});
