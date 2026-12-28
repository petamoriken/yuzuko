Yuzuko.test("exit from a test", () => {
  Yuzuko.exit(6);
});

Yuzuko.test("the next test still runs", () => {});
