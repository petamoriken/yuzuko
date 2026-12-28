const server = Yuzuko.serve(
  { port: 0, hostname: "127.0.0.1", onListen() {} },
  () => new Response("in worker"),
);
postMessage(server.addr.port);
onmessage = async () => {
  await server.shutdown();
  postMessage("stopped");
  close();
};
