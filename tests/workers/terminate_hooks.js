// Runs one host call whose user hook never returns, so that `terminate()`
// lands inside the host. The counter only moves if the script goes on.
onmessage = ({ data: { flags, name } }) => {
  const block = () => {
    Atomics.store(flags, 0, 1);
    for (;;) {
      // Until terminated.
    }
  };
  const calls = {
    headers: () =>
      new Headers({
        get a() {
          return block();
        },
      }),
    reportError: () =>
      reportError({
        get message() {
          return block();
        },
      }),
    console: () =>
      console.log(Object.defineProperty(new Error(), "stack", { get: block })),
    structuredClone: () =>
      structuredClone({
        get a() {
          return block();
        },
      }),
    digest: () =>
      crypto.subtle.digest({
        get name() {
          return block();
        },
      }, new Uint8Array()),
  };
  try {
    calls[name]();
  } catch {
    // A swallowed termination arrives here.
  }
  for (;;) {
    Atomics.add(flags, 1, 1);
  }
};
