(function(
  yuzuko,
  start,
  next,
  enter,
  respond,
  write,
  finish,
  watch,
  shutdown,
  setReferenced,
  ResponseCtor,
) {
  "use strict";
  const reflectApply = Reflect.apply;
  const PromiseCtor = Promise;
  const then = Promise.prototype.then;
  const TypeErrorCtor = TypeError;
  const defineProperty = Object.defineProperty;
  const getDescriptor = Object.getOwnPropertyDescriptor;
  const responseBody = getDescriptor(ResponseCtor.prototype, "body").get;
  const getReader = ReadableStream.prototype.getReader;
  const Reader = getReader.call(new ReadableStream()).constructor;
  const read = Reader.prototype.read;
  const cancelReader = Reader.prototype.cancel;
  const addEventListener = EventTarget.prototype.addEventListener;
  const AbortControllerCtor = AbortController;
  const signalOf = getDescriptor(AbortController.prototype, "signal").get;
  const abort = AbortController.prototype.abort;
  const log = console.log;
  const logError = console.error;

  function deferred() {
    let resolve;
    const promise = new PromiseCtor((fulfill) => {
      resolve = fulfill;
    });
    return { __proto__: null, promise, resolve };
  }

  function failure(error) {
    logError(error);
    return new ResponseCtor("Internal Server Error", { status: 500 });
  }

  function swallow(promise) {
    reflectApply(then, promise, [undefined, () => {}]);
  }

  async function pump(rid, response, ended) {
    const reader = reflectApply(
      getReader,
      reflectApply(responseBody, response, []),
      [],
    );
    let over = false;
    // The client may leave while the body waits for its next chunk.
    reflectApply(then, ended, [() => {
      if (!over) {
        swallow(reflectApply(cancelReader, reader, []));
      }
    }]);
    try {
      for (;;) {
        const { value, done: end } = await reflectApply(read, reader, []);
        if (end) {
          break;
        }
        await write(rid, value);
      }
      over = true;
      finish(rid, false);
    } catch (error) {
      over = true;
      finish(rid, true);
      swallow(reflectApply(cancelReader, reader, [error]));
    }
  }

  async function exchange(handler, onError, item) {
    const rid = item[0];
    const completed = deferred();
    const info = {
      remoteAddr: { transport: "tcp", hostname: item[2], port: item[3] },
      completed: completed.promise,
    };
    // What `enter` sets lasts for this job and what follows it, and must not
    // reach the loop that takes the next request.
    await undefined;
    const controller = new AbortControllerCtor();
    enter(rid, item[1], reflectApply(signalOf, controller, []));
    const ended = watch(rid);
    reflectApply(then, ended, [(complete) => {
      if (!complete) {
        reflectApply(abort, controller, []);
      }
      completed.resolve();
    }]);
    let response;
    let stream;
    try {
      response = await handler(item[1], info);
      stream = respond(rid, response);
    } catch (error) {
      try {
        response = await onError(error);
        stream = respond(rid, response);
      } catch (second) {
        response = failure(second);
        stream = respond(rid, response);
      }
    }
    if (stream) {
      await pump(rid, response, ended);
    }
  }

  function serve(first, second) {
    let options;
    let handler;
    if (typeof first === "function") {
      options = {};
      handler = first;
    } else {
      options = first === undefined ? {} : first;
      if (options === null || typeof options !== "object") {
        throw new TypeErrorCtor("Options must be an object.");
      }
      handler = typeof second === "function" ? second : options.handler;
    }
    if (typeof handler !== "function") {
      throw new TypeErrorCtor("Yuzuko.serve needs a handler function.");
    }
    const onError = options.onError === undefined ? failure : options.onError;
    const onListen = options.onListen;
    const signal = options.signal;
    const { hostname = "0.0.0.0", port = 8000, reusePort, cert, key } = options;
    const http3 = !!options.http3;
    const address = { __proto__: null, hostname, port, reusePort };
    const [id, boundHost, boundPort, secure] = start(address, cert, key, http3);
    const addr = { transport: "tcp", hostname: boundHost, port: boundPort };

    const finished = deferred();
    const server = {
      addr,
      finished: finished.promise,
      shutdown() {
        shutdown(id);
        return finished.promise;
      },
      ref() {
        setReferenced(id, true);
      },
      unref() {
        setReferenced(id, false);
      },
    };
    if (typeof Symbol.asyncDispose === "symbol") {
      defineProperty(server, Symbol.asyncDispose, {
        __proto__: null,
        writable: true,
        configurable: true,
        value: server.shutdown,
      });
    }

    if (signal !== undefined && signal !== null) {
      if (signal.aborted) {
        shutdown(id);
      } else {
        reflectApply(addEventListener, signal, ["abort", () => shutdown(id), {
          once: true,
        }]);
      }
    }

    (async () => {
      for (;;) {
        const item = await next(id);
        if (item === null) {
          break;
        }
        swallow(exchange(handler, onError, item));
      }
      finished.resolve();
    })();

    if (onListen === undefined) {
      const host = boundHost.includes(":") ? `[${boundHost}]` : boundHost;
      log(`Listening on ${secure ? "https" : "http"}://${host}:${boundPort}/`);
    } else {
      onListen(addr);
    }
    return server;
  }

  defineProperty(yuzuko, "serve", {
    __proto__: null,
    writable: true,
    enumerable: true,
    configurable: true,
    value: serve,
  });
});
