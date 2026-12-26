// The "pixi.js" entry imports CommonJS packages, which Yuzuko does not run.
// This build of the same package bundles them and does not need a document.
import { Ticker } from "../node_modules/pixi.js/dist/webworker.mjs";

// The ticker calls a global requestAnimationFrame. Yuzuko has one per window,
// so main.ts updates the ticker in the window's animation frame.
Ticker.system.autoStart = false;

export * from "../node_modules/pixi.js/dist/webworker.mjs";
