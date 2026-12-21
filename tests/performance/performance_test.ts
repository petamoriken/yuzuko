function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function throws(run: () => unknown, name: string): void {
  try {
    run();
  } catch (error) {
    const actual = error instanceof DOMException
      ? error.name
      : error instanceof TypeError
      ? "TypeError"
      : String(error);
    assert(actual === name, `${name} was ${actual}`);
    return;
  }
  throw new Error(`${name} was not thrown`);
}

function reset(): void {
  performance.clearMarks();
  performance.clearMeasures();
}

Yuzuko.test("user timing records marks and measures", () => {
  reset();
  const constructed = new PerformanceMark("ctor");
  assert(constructed instanceof PerformanceEntry, "instanceof entry");
  assert(constructed.id === 1, "constructor id");
  assert(constructed.navigationId === 0, "navigation id");
  const detail = { n: 1 };
  const cloned = performance.mark("detail", { detail, startTime: 1 });
  detail.n = 2;
  assert(cloned.detail.n === 1, "detail is a copy");
  assert(cloned.id === constructed.id + 1, "ids increase");
  assert(performance.getEntriesByName("ctor").length === 0, "constructor");
  assert(cloned.toJSON().id === cloned.id, "toJSON id");
  assert(cloned.toJSON().navigationId === 0, "toJSON navigationId");
  reset();
  performance.mark("m1", { startTime: 5 });
  performance.measure("s", { start: 5, duration: 0 });
  performance.mark("m2", { startTime: 5 });
  assert(
    performance
      .getEntries()
      .filter((entry) =>
        entry.entryType === "mark" || entry.entryType === "measure"
      )
      .map((entry) => entry.name)
      .join(",") === "m1,m2,s",
    "equal startTime keeps mark order",
  );
  const marked = performance.mark("navigationStart");
  assert(marked.entryType === "mark", "timing name is a mark");
  throws(
    () => performance.measure("span", "navigationStart"),
    "TypeError",
  );
  const named = performance.measure("navigationStart");
  assert(named.entryType === "measure", "measure name");
  throws(() => performance.mark("negative", { startTime: -1 }), "TypeError");
  throws(() => performance.measure("missing", "absent-mark"), "SyntaxError");
  throws(
    () => performance.measure("bad", { start: 1, duration: -1 }),
    "TypeError",
  );
  performance.mark("late", { startTime: 10 });
  performance.mark("early", { startTime: 4 });
  const negative = performance.measure("back", "late", "early");
  assert(negative.duration < 0, "negative duration");
  performance.clearMarks();
  assert(performance.getEntriesByType("mark").length === 0, "marks cleared");
  assert(
    performance.getEntriesByName("s").length === 1,
    "measures remain",
  );
  performance.clearMeasures();
  const left = performance.getEntries();
  assert(left.length === 1, "measures cleared");
  assert(left[0]?.entryType === "navigation", "navigation remains");
  assert(performance.getEntriesByType("resource").length === 0, "no resource");
});

Yuzuko.test("PerformanceObserver reports marks on a later task", async () => {
  reset();
  const types = PerformanceObserver.supportedEntryTypes;
  assert(Object.isFrozen(types), "frozen supported types");
  assert(
    types.join(",") === "event,mark,measure,navigation,resource",
    "supported types",
  );
  assert(PerformanceObserver.supportedEntryTypes === types, "same array");
  let seen = false;
  const observer = new PerformanceObserver((list) => {
    seen = list.getEntries().some((entry) => entry.name === "later");
  });
  observer.observe({ type: "mark" });
  performance.mark("early");
  const buffered = await new Promise<string[]>((resolve) => {
    const previous = new PerformanceObserver((list) => {
      previous.disconnect();
      resolve(list.getEntries().map((entry) => entry.name));
    });
    previous.observe({ type: "mark", buffered: true });
  });
  assert(buffered.includes("early"), "buffered mark");
  performance.mark("later");
  await Promise.resolve();
  assert(!seen, "callback waits for a task");
  await new Promise<void>((resolve) => {
    setTimeout(resolve, 0);
  });
  assert(seen, "callback ran");
  const mode = new PerformanceObserver(() => {});
  mode.observe({ entryTypes: ["mark"] });
  mode.disconnect();
  throws(
    () => mode.observe({ type: "mark" }),
    "InvalidModificationError",
  );
  throws(
    () => mode.observe({ entryTypes: ["mark"], buffered: true }),
    "TypeError",
  );
  const taken = new PerformanceObserver(() => {
    throw new Error("takeRecords should empty the buffer");
  });
  taken.observe({ type: "measure" });
  performance.measure("taken");
  const records = taken.takeRecords();
  assert(records.length === 1, "takeRecords");
  const takenEntry = records[0];
  assert(takenEntry !== undefined, "taken entry");
  assert(takenEntry.name === "taken", "taken name");
  await new Promise<void>((resolve) => {
    setTimeout(resolve, 0);
  });
  observer.disconnect();
  mode.disconnect();
  taken.disconnect();
});

function resourceNamed(name: string): PerformanceResourceTiming {
  const found = performance
    .getEntriesByType("resource")
    .find((entry) => entry.name === name);
  assert(found !== undefined, name);
  return found;
}

Yuzuko.test("fetch and XHR record resource timing", async () => {
  const response = await fetch("data:text/plain,hi");
  assert(await response.text() === "hi", "data body");
  const data = resourceNamed("data:text/plain,hi");
  assert(data.initiatorType === "fetch", "fetch initiator");
  assert(data.decodedBodySize === 2, "data size");
  assert(data.encodedBodySize === 2, "data encoded");
  assert(data.transferSize === 2, "data transfer");
  assert(data.responseStatus === 200, "data status");
  assert(data.contentType === "text/plain", "data type");
  assert(data.nextHopProtocol === "", "data protocol");
  assert(data.deliveryType === "", "delivery");
  assert(data.renderBlockingStatus === "non-blocking", "blocking");
  assert(data.serverTiming.length === 0, "server timing");
  assert(Object.isFrozen(data.serverTiming), "frozen server timing");
  assert(data.requestStart === data.fetchStart, "requestStart");
  assert(data.finalResponseHeadersStart === data.responseStart, "headers");
  assert(data.workerStart === 0, "worker");
  assert(data.connectStart === 0, "connect");

  const xhr = new XMLHttpRequest();
  xhr.open("GET", "data:text/plain,yo", false);
  xhr.send();
  const xhrEntry = resourceNamed("data:text/plain,yo");
  assert(xhrEntry.initiatorType === "xmlhttprequest", "xhr initiator");
  assert(xhrEntry.decodedBodySize === 2, "xhr size");
  assert(xhrEntry.responseStatus === 200, "xhr status");
  assert(xhrEntry.contentType === "text/plain", "xhr type");
  assert(xhrEntry.nextHopProtocol === "", "xhr protocol");

  const server = Yuzuko.listenHttp({ hostname: "127.0.0.1", port: 0 });
  try {
    const pending = server.accept();
    const fetching = fetch(`http://127.0.0.1:${server.addr.port}/pong`);
    const request = await pending;
    await request.respond("pong");
    const http = await fetching;
    assert(await http.text() === "pong", "pong");
    const entry = resourceNamed(
      `http://127.0.0.1:${server.addr.port}/pong`,
    );
    assert(
      entry.nextHopProtocol === "http/1.1",
      `protocol ${entry.nextHopProtocol}`,
    );
    assert(entry.decodedBodySize === 4, `http size ${entry.decodedBodySize}`);
    assert(
      entry.encodedBodySize === 4,
      `http encoded ${entry.encodedBodySize}`,
    );
    assert(entry.transferSize === 4, `http transfer ${entry.transferSize}`);
    assert(entry.contentType === "text/plain", `type ${entry.contentType}`);
    assert(entry.responseStatus === 200, "http status");
    assert(entry.initiatorType === "fetch", "http initiator");
  } finally {
    server.close();
  }
});

Yuzuko.test("a full resource buffer fires once and clear keeps the size", async () => {
  performance.clearResourceTimings();
  performance.setResourceTimingBufferSize(1);
  let full: number = 0;
  performance.onresourcetimingbufferfull = () => {
    full += 1;
  };
  try {
    await fetch("data:text/plain,a");
    assert(performance.getEntriesByType("resource").length === 1, "one");
    assert(full === 0, "first fits");
    await fetch("data:text/plain,b");
    assert(performance.getEntriesByType("resource").length === 1, "dropped");
    const fired: number = full;
    assert(fired === 1, "fired");
    performance.clearResourceTimings();
    assert(performance.getEntriesByType("resource").length === 0, "cleared");
    full = 0;
    await fetch("data:text/plain,c");
    assert(performance.getEntriesByType("resource").length === 1, "accepted");
    assert(full === 0, "size stayed");
  } finally {
    performance.onresourcetimingbufferfull = null;
    performance.setResourceTimingBufferSize(250);
    performance.clearResourceTimings();
  }
});

Yuzuko.test("the first timeline read records one navigation", () => {
  const entries = performance.getEntriesByType("navigation");
  assert(entries.length === 1, `navigation ${entries.length}`);
  const nav = entries[0] as PerformanceNavigationTiming;
  assert(nav.entryType === "navigation", "entry type");
  assert(nav.type === "navigate", "navigate");
  assert(nav.startTime === 0, "start");
  assert(nav.duration === 0, "duration");
  assert(nav.redirectCount === 0, "redirects");
  assert(nav.name.length > 0, "name");
  assert(nav.initiatorType === "navigation", "initiator");
  assert(nav.domComplete === 0, "domComplete");
  assert(nav.loadEventEnd === 0, "load");
  assert(nav.decodedBodySize === 0, "size");
});

Yuzuko.test("trusted input records event timing", async () => {
  const window = new Yuzuko.Window({
    width: 200,
    height: 100,
    title: "events",
  });
  const seen: string[] = [];
  let highSaw = false;
  const low = new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      if (entry.entryType === "event") {
        seen.push(entry.name);
      }
    }
  });
  const high = new PerformanceObserver(() => {
    highSaw = true;
  });
  try {
    low.observe({ type: "event", durationThreshold: 0 });
    high.observe({ type: "event" });
    const beforeDown = performance.eventCounts.get("pointerdown") ?? 0;
    const beforeCount = performance.interactionCount;
    Yuzuko.__test.inject(window, [
      { kind: "pointer", type: "pointerdown", x: 8, y: 9, button: 0 },
    ]);
    const stored = performance.getEntriesByType("event");
    const down = stored.find((entry) => entry.name === "pointerdown") as
      | PerformanceEventTiming
      | undefined;
    assert(down !== undefined, "pointerdown stored");
    assert(down.interactionId > 0, "interaction id");
    assert(down.processingStart === down.startTime, "processingStart");
    assert(down.target === null, "target");
    assert(down.cancelable === true, "cancelable");
    assert(
      performance.eventCounts.get("pointerdown") === beforeDown + 1,
      "pointerdown count",
    );
    assert(
      performance.interactionCount === beforeCount + 1,
      "interactionCount",
    );
    const mouse = stored.find((entry) => entry.name === "mousedown") as
      | PerformanceEventTiming
      | undefined;
    assert(mouse !== undefined, "mousedown stored");
    assert(mouse.interactionId === 0, "mousedown id");
    const beforeClick = performance.eventCounts.get("click") ?? 0;
    dispatchEvent(new Event("click"));
    assert(
      (performance.eventCounts.get("click") ?? 0) === beforeClick,
      "untrusted click",
    );
    await new Promise<void>((resolve) => {
      setTimeout(resolve, 0);
    });
    assert(seen.includes("pointerdown"), "zero threshold");
    assert(!highSaw, "104 ms observer");
  } finally {
    low.disconnect();
    high.disconnect();
    window.close();
  }
});

Yuzuko.test("event timing rejects a negative duration threshold", () => {
  const observer = new PerformanceObserver(() => {});
  throws(
    () => observer.observe({ type: "event", durationThreshold: -1 }),
    "TypeError",
  );
  observer.observe({ type: "mark", durationThreshold: -1 });
  const listed = new PerformanceObserver(() => {});
  listed.observe({ entryTypes: ["mark"], durationThreshold: -1 });
  observer.disconnect();
  listed.disconnect();
  throws(() => new PerformanceResourceTiming(), "TypeError");
  throws(() => new PerformanceNavigationTiming(), "TypeError");
  throws(() => new PerformanceEventTiming(), "TypeError");
  throws(() => new PerformanceServerTiming(), "TypeError");
  throws(() => new EventCounts(), "TypeError");
});
