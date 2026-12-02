console.error(new TypeError("boom-otel"));
console.log("plain-otel");
console.error("left", new Error("right-otel"));

const tricky = new TypeError("hidden-otel");
Object.defineProperty(tricky, "stack", {
  get() {
    throw new Error("stack-getter");
  },
});
console.error(tricky);
console.error("after-getter");
