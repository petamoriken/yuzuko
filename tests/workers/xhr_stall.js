// A raw HTTP/1.1 server on its own thread. A synchronous XHR on the main thread
// therefore does not stop the response from being written.
const HEAD = "HTTP/1.1 200 OK\r\n"
  + "Content-Type: text/plain\r\n"
  + "Access-Control-Allow-Origin: *\r\n"
  + "Transfer-Encoding: chunked\r\n"
  + "Connection: close\r\n\r\n";

const listener = Yuzuko.listenTcp({ hostname: "127.0.0.1", port: 0 });
const bytes = (text) => new TextEncoder().encode(text);

async function serve(connection) {
  const buffer = new Uint8Array(4096);
  let request = "";
  while (!request.includes("\r\n\r\n")) {
    const count = await connection.read(buffer);
    if (count === null) {
      break;
    }
    request += new TextDecoder().decode(buffer.subarray(0, count));
  }
  // `/silent` sends nothing, so the client is still waiting for headers.
  if (request.startsWith("GET /silent ")) {
    await connection.read(buffer).catch(() => {});
    connection.close();
    return;
  }
  await connection.write(bytes(`${HEAD}5\r\nfirst\r\n`));
  if (request.startsWith("GET /stall ")) {
    await new Promise((resolve) => setTimeout(resolve, 6500));
  }
  // `/hang` never ends its body.
  if (request.startsWith("GET /hang ")) {
    await connection.read(buffer).catch(() => {});
    connection.close();
    return;
  }
  if (!request.startsWith("GET /truncated ")) {
    await connection.write(bytes("6\r\nsecond\r\n0\r\n\r\n"));
  }
  // `/truncated` closes without the terminating zero-length chunk.
  connection.close();
}

postMessage(listener.addr.port);
for (;;) {
  // Requests overlap, so one connection does not wait for another.
  serve(await listener.accept()).catch(() => {});
}
