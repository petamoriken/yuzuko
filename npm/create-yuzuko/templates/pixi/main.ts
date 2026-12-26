// src/window.ts creates the window. Saving this file keeps it.
import { window } from "./src/window.ts";
import { Ticker } from "./src/pixi.js";
import { renderer } from "./src/renderer.ts";
import { prepare } from "./src/stage.ts";

const stage = prepare(window.innerWidth, window.innerHeight);

window.requestAnimationFrame((time) => {
  Ticker.system.update(time);
  renderer.render(stage);
});
