// src/window.ts creates the window. Saving this file keeps it.
import { window } from "./src/window.ts";
import { prepare, paint } from "./src/triangle.ts";

const context = window.surface.getContext("webgl");
if (context === null) {
  throw new Error("The webgl context is unavailable.");
}

const triangle = prepare(context);

window.requestAnimationFrame(() => {
  paint(context, triangle);
});
