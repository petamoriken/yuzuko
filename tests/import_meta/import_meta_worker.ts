import { main as imported } from "./import_meta_main.ts";

postMessage([import.meta.main, imported]);
