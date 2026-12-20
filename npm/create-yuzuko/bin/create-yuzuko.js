#!/usr/bin/env node

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const PROJECT_FILES = [
  "package.json",
  "tsconfig.json",
  "main.ts",
  "main_test.ts",
  "src/window.ts",
];

const TYPESCRIPT_VERSION = "7.1.2";

const MAIN_TS = `// src/window.ts creates the window. Saving this file keeps it.
import { window } from "./src/window.ts";

const context = window.surface.getContext("2d");
if (context === null) {
  throw new Error("The 2d context is unavailable.");
}
const ratio = window.devicePixelRatio;
context.setTransform(ratio, 0, 0, ratio, 0, 0);

export function paint(
  ctx: OffscreenCanvasRenderingContext2D,
  width: number,
  height: number,
): void {
  ctx.fillStyle = "#141820";
  ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = "#f4f0e6";
  ctx.font = "64px sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("Hello, Yuzuko!", width / 2, height / 2);
}

window.requestAnimationFrame(() => {
  paint(context, window.clientWidth, window.clientHeight);
});
`;

const WINDOW_TS = `export const window = new Yuzuko.Window({
  title: "Yuzuko",
  width: 720,
  height: 420,
});

window.addEventListener("keydown", (event) => {
  if (event.code === "Escape") {
    window.close();
  }
});
`;

const MAIN_TEST_TS = `import { window } from "./src/window.ts";
import { paint } from "./main.ts";

// Importing main.ts opens the window. Close it so the test run can finish.
window.close();

Yuzuko.test("paint", () => {
  const canvas = new OffscreenCanvas(720, 420);
  const ctx = canvas.getContext("2d");
  if (ctx === null) {
    throw new Error("The 2d context is unavailable.");
  }
  paint(ctx, canvas.width, canvas.height);
  const pixel = ctx.getImageData(0, 0, 1, 1).data;
  const [red, green, blue, alpha] = pixel;
  if (red !== 20 || green !== 24 || blue !== 32 || alpha !== 255) {
    throw new Error("background");
  }
});
`;

const TSCONFIG = {
  compilerOptions: {
    lib: ["ESNext"],
    target: "ESNext",
    module: "ESNext",
    moduleResolution: "bundler",
    moduleDetection: "force",
    allowImportingTsExtensions: true,
    noEmit: true,
    types: ["@yuzuko/types"],
    strict: true,
    allowUnusedLabels: false,
    allowUnreachableCode: false,
    exactOptionalPropertyTypes: true,
    noFallthroughCasesInSwitch: true,
    noImplicitOverride: true,
    noImplicitReturns: true,
    noPropertyAccessFromIndexSignature: true,
    noUncheckedIndexedAccess: true,
    noUncheckedSideEffectImports: true,
    noUnusedLocals: true,
    noUnusedParameters: true,
    verbatimModuleSyntax: true,
    isolatedModules: true,
    skipLibCheck: true,
  },
  include: ["main.ts", "main_test.ts", "src"],
};

export function packageName(directoryName) {
  let name = directoryName
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[-._]+|[-._]+$/g, "");
  if (name.length > 214) {
    name = name.slice(0, 214).replace(/[-._]+$/g, "");
  }
  if (!/^[a-z0-9][a-z0-9._-]*$/.test(name)) return "yuzuko-app";
  return name;
}

export function dependencyRange(version) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error(`The runtime version must be a semver, got ${version}.`);
  }
  return `^${version}`;
}

export function projectFiles(name, version) {
  const range = dependencyRange(version);
  const manifest = {
    name,
    private: true,
    type: "module",
    scripts: {
      start: "yuzuko run main.ts",
      dev: "yuzuko run --watch-hmr main.ts",
      test: "yuzuko test",
      check: "tsc",
    },
    devDependencies: {
      "@yuzuko/cli": range,
      "@yuzuko/types": range,
      typescript: TYPESCRIPT_VERSION,
    },
  };
  return {
    "package.json": `${JSON.stringify(manifest, null, 2)}\n`,
    "tsconfig.json": `${JSON.stringify(TSCONFIG, null, 2)}\n`,
    "main.ts": MAIN_TS,
    "main_test.ts": MAIN_TEST_TS,
    "src/window.ts": WINDOW_TS,
  };
}

export function runtimeVersion(packageJsonText, cargoText) {
  const json = JSON.parse(packageJsonText);
  if (typeof json.version === "string" && json.version !== "") {
    return json.version;
  }
  if (cargoText != null) {
    const match = cargoText.match(
      /\[workspace\.package\][^[]*^version = "([^"]+)"/m,
    );
    if (match) return match[1];
  }
  throw new Error("create-yuzuko has no version.");
}

function packageDirectory() {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
}

// Repository package.json leaves version unset until publish.
function readInstalledVersion() {
  const root = packageDirectory();
  const packageJson = fs.readFileSync(path.join(root, "package.json"), "utf8");
  const cargoPath = path.resolve(root, "../..", "Cargo.toml");
  const cargoText = fs.existsSync(cargoPath)
    ? fs.readFileSync(cargoPath, "utf8")
    : undefined;
  return runtimeVersion(packageJson, cargoText);
}

export function occupiedFiles(directory) {
  const found = PROJECT_FILES.filter((name) =>
    fs.existsSync(path.join(directory, name))
  );
  const src = path.join(directory, "src");
  if (fs.existsSync(src) && !fs.statSync(src).isDirectory()) {
    found.push("src");
  }
  return found;
}

export function commandPath(relative) {
  if (/^[A-Za-z0-9._@/+\\:-]+$/.test(relative)) return relative;
  return `"${relative.replaceAll("\"", "\\\"")}"`;
}

export function createProject(directory, version) {
  const root = path.resolve(directory);
  if (fs.existsSync(root) && !fs.statSync(root).isDirectory()) {
    throw new Error(`${root} is not a directory.`);
  }
  const occupied = fs.existsSync(root) ? occupiedFiles(root) : [];
  if (occupied.length > 0) {
    const lines = occupied.map((name) => `  ${name}`).join("\n");
    throw new Error(`Refusing to overwrite:\n${lines}`);
  }
  const name = packageName(path.basename(root));
  const files = projectFiles(name, version);
  fs.mkdirSync(root, { recursive: true });
  for (const [file, contents] of Object.entries(files)) {
    const target = path.join(root, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    // wx fails when the name appears between the check and this write.
    fs.writeFileSync(target, contents, { flag: "wx" });
  }
  return { directory: root, name };
}

export function usage() {
  return `create-yuzuko [directory]

Write package.json, tsconfig.json, main.ts, main_test.ts, and
src/window.ts.
npm create yuzuko runs this command.
`;
}

export function startedMessage(directory, cwd) {
  const lines = [
    "Project initialized",
    "",
    "Run these commands to get started",
    "",
  ];
  const relative = path.relative(cwd, directory);
  if (relative !== "") {
    lines.push(`  cd ${commandPath(relative)}`, "");
  }
  lines.push(
    "  npm install",
    "",
    "  # Run the program",
    "  npm start",
    "",
    "  # Reload main.ts and keep the window",
    "  npm run dev",
    "",
    "  # Run the tests",
    "  npm test",
    "",
  );
  return lines.join("\n");
}

export function run(args, options = {}) {
  const cwd = options.cwd ?? process.cwd();
  if (args.length === 1 && (args[0] === "--help" || args[0] === "-h")) {
    return { code: 0, stdout: usage(), stderr: "" };
  }
  if (args.length > 1 || (args[0]?.startsWith("-") ?? false)) {
    return { code: 1, stdout: "", stderr: usage() };
  }
  const directory = path.resolve(cwd, args[0] ?? ".");
  const version = options.version ?? readInstalledVersion();
  try {
    const created = createProject(directory, version);
    return {
      code: 0,
      stdout: startedMessage(created.directory, cwd),
      stderr: "",
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { code: 1, stdout: "", stderr: `${message}\n` };
  }
}

// npm create symlinks this file. The link path is not import.meta.url, and
// on macOS the link can use /var while the module URL uses /private/var.
function invokedDirectly() {
  const invoked = process.argv[1];
  if (!invoked) {
    return false;
  }
  try {
    return import.meta.url === pathToFileURL(fs.realpathSync(invoked)).href;
  } catch {
    return false;
  }
}

if (invokedDirectly()) {
  const result = run(process.argv.slice(2));
  if (result.stdout) process.stdout.write(result.stdout);
  if (result.stderr) process.stderr.write(result.stderr);
  process.exit(result.code);
}
