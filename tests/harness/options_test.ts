let attempts = 0;
Yuzuko.test({ name: "retried", retry: 2 }, () => {
  attempts++;
  if (attempts < 2) throw new Error("not yet");
});

let runs = 0;
Yuzuko.test("repeated", { repeats: 2 }, () => {
  runs++;
});

Yuzuko.test("counted", () => {
  if (attempts !== 2 || runs !== 3) throw new Error(`${attempts} ${runs}`);
});

Yuzuko.test("out of attempts", { retry: 1 }, () => {
  throw new Error("never");
});

Yuzuko.test("a timer is left", { sanitizeOps: false }, () => {
  setTimeout(() => {}, 1);
});

Yuzuko.test("exit is allowed", { sanitizeExit: false }, () => {
  Yuzuko.exit(7);
});
