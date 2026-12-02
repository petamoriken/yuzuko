const target = Yuzuko.args[0];
if (target === undefined) {
  throw new Error("missing url");
}
const response = await fetch(target);
await response.arrayBuffer();
await fetch(new URL("./otel_fetch.ts", import.meta.url));
console.log("fetched");
