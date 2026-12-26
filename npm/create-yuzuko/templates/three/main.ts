// src/window.ts creates the window. Saving this file keeps it.
import { window } from "./src/window.ts";
import { renderer } from "./src/renderer.ts";
import { prepare } from "./src/scene.ts";

const { scene, camera } = prepare(window.innerWidth / window.innerHeight);

window.requestAnimationFrame(() => {
  renderer.render(scene, camera);
});
