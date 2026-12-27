// The members of `DOMException` are accessors on its prototype, which
// subclasses inherit.

Yuzuko.test("DOMException members are accessors on its prototype", () => {
  for (const name of ["name", "message", "code"]) {
    const property = Object.getOwnPropertyDescriptor(
      DOMException.prototype,
      name,
    );
    const own = Object.hasOwn(new DOMException("a"), name);
    if (property?.get === undefined || own) {
      throw new Error(name);
    }
  }
});

Yuzuko.test("host subclasses read the inherited accessors", () => {
  // deno-lint-ignore no-explicit-any
  const scope = globalThis as any;
  for (
    const name of [
      "QuotaExceededError",
      "WebSocketError",
      "WebTransportError",
    ]
  ) {
    const error = new scope[name]("a");
    const seen = `${error.name} ${error.message} ${Object.keys(error)}`;
    if (seen !== `${name} a ` || !(error instanceof DOMException)) {
      throw new Error(seen);
    }
  }
});
