const names = [
  typeof AbortController,
  typeof AbortSignal,
  typeof EventTarget,
  typeof DOMException,
  typeof URL,
  typeof TextEncoder,
  typeof Blob,
  typeof FormData,
  typeof crypto,
  typeof Worker,
  typeof setTimeout,
  typeof requestIdleCallback,
  typeof fetch,
  typeof WebSocket,
  typeof Yuzuko.readFile,
  typeof Yuzuko.listenDatagram,
  typeof Yuzuko.Datagram,
  typeof Yuzuko.listen,
  typeof Yuzuko.connect,
  typeof Yuzuko.TcpListener,
  typeof Yuzuko.TcpConn,
  typeof Yuzuko.serve,
  typeof Yuzuko.upgradeWebSocket,
  typeof Yuzuko.addSignalListener,
  typeof Yuzuko.removeSignalListener,
  typeof Yuzuko.Command,
  typeof Yuzuko.ChildProcess,
  typeof Yuzuko.dlopen,
  typeof Yuzuko.Library,
  typeof Yuzuko.UnsafeCallback,
  typeof Yuzuko.UnsafeFnPointer,
  typeof Yuzuko.UnsafePointer,
  typeof Yuzuko.UnsafePointerView,
  typeof Yuzuko.Window,
  typeof Yuzuko.AccessibleNode,
  typeof Yuzuko.ComputedAccessibleNode,
  typeof PointerEvent,
  typeof OffscreenCanvas,
  typeof createImageBitmap,
  typeof DOMMatrix,
  typeof Yuzuko.canvasRenderer,
  typeof navigator.gpu,
  typeof AudioContext,
  typeof VideoDecoder,
  typeof ImageDecoder,
  typeof Yuzuko.args,
  typeof Yuzuko.env,
  typeof Yuzuko.cwd,
  typeof Yuzuko.chdir,
  typeof Yuzuko.exit,
  typeof Yuzuko.build,
  typeof Yuzuko.execPath,
  typeof Yuzuko.pid,
  typeof Yuzuko.ppid,
  typeof Yuzuko.version,
  typeof Yuzuko.stdin,
  typeof Yuzuko.stdout,
  typeof Yuzuko.stderr,
  typeof Yuzuko.resolveDns,
  typeof Yuzuko.connectTls,
  typeof Yuzuko.startTls,
  typeof Yuzuko.TlsConn,
  typeof Yuzuko.memoryUsage,
  typeof Yuzuko.noColor,
  typeof Yuzuko.refTimer,
  typeof Yuzuko.unrefTimer,
].join(" ");

const worker = new Worker(new URL("./runtime_worker.ts", import.meta.url), {
  type: "module",
});
try {
  const reply = await new Promise((resolve, reject) => {
    worker.onmessage = (event) => resolve(event.data);
    worker.onerror = (event) => {
      reject(new Error(String(event.message || "worker error")));
    };
    worker.postMessage("go");
  });
  console.log(names);
  console.log(reply);
} finally {
  worker.terminate();
}
