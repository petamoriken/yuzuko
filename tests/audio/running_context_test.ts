// A running context does not keep a finished test waiting.

let ended: Promise<void> | undefined;

function play(seconds: number): Promise<void> {
  const context = new AudioContext({ sinkId: { type: "none" } });
  const source = context.createConstantSource();
  source.connect(context.destination);
  const promise = new Promise<void>((resolve) =>
    source.onended = () => resolve()
  );
  source.start();
  source.stop(context.currentTime + seconds);
  return promise;
}

Yuzuko.test("a test leaves a context playing", () => {
  ended = play(0.2);
});

Yuzuko.test("a later test sees it end", async () => {
  await ended;
});

Yuzuko.test("a source that never stops", () => {
  const context = new AudioContext({ sinkId: { type: "none" } });
  const source = context.createConstantSource();
  source.connect(context.destination);
  // Starting another from `ended` must not restart rendering between tests.
  source.onended = () => play(0.1);
  source.start();
});

Yuzuko.test("a later context still plays", async () => {
  await play(0.1);
});
