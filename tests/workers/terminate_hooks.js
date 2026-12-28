// Runs one host call whose user hook never returns, so that `terminate()`
// lands inside the host. The counter only moves if the script goes on.
onmessage = ({ data: { flags, name } }) => {
  const block = () => {
    // Counted, so that a second call after the termination is seen.
    Atomics.add(flags, 0, 1);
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
    consoleError: () => {
      const error = new Error();
      Object.defineProperty(error, "message", { get: block });
      Object.defineProperty(error, "stack", { get: block });
      console.log(error);
    },
    reportErrorStack: () =>
      reportError(Object.defineProperty(new Error(), "stack", { get: block })),
    rejection: () =>
      Promise.reject(
        Object.defineProperty(new Error(), "stack", { get: block }),
      ),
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
  // A rejection is reported only after the handler returns.
  if (name === "rejection") return;
  for (;;) {
    Atomics.add(flags, 1, 1);
  }
};
