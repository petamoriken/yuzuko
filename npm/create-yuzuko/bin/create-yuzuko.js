#!/usr/bin/env node

import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";

export const TEMPLATES = [
  { id: "2d", title: "Canvas 2D" },
  { id: "webgl", title: "WebGL" },
  { id: "webgpu", title: "WebGPU" },
  { id: "three", title: "Three.js" },
  { id: "pixi", title: "PixiJS" },
];

export const DEFAULT_DIRECTORY = "yuzuko-app";

const DEFAULT_TEMPLATE = "2d";

export class PromptCancelled extends Error {
  constructor() {
    super("Operation cancelled.");
    this.name = "PromptCancelled";
  }
}

class UsageError extends Error {}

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

function packageDirectory() {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
}

function templateIds() {
  return TEMPLATES.map((template) => template.id).join(", ");
}

function templateRoot(id) {
  if (!TEMPLATES.some((template) => template.id === id)) {
    throw new Error(`Unknown template "${id}". Templates: ${templateIds()}.`);
  }
  const root = path.join(packageDirectory(), "templates", id);
  if (!fs.existsSync(root) || !fs.statSync(root).isDirectory()) {
    throw new Error(`The ${id} template is missing.`);
  }
  return root;
}

function listFiles(root, relative = "") {
  const entries = fs.readdirSync(path.join(root, relative), {
    withFileTypes: true,
  });
  const files = [];
  for (const entry of entries) {
    // Finder writes .DS_Store beside the templates.
    if (entry.name.startsWith(".")) continue;
    const name = relative === "" ? entry.name : `${relative}/${entry.name}`;
    if (entry.isDirectory()) {
      files.push(...listFiles(root, name));
    } else if (entry.isFile()) {
      files.push(name);
    }
  }
  return files;
}

function renderManifest(text, name, version) {
  const manifest = JSON.parse(text);
  manifest.name = name;
  const range = dependencyRange(version);
  if (manifest.devDependencies == null) {
    throw new Error("The template package.json has no devDependencies.");
  }
  manifest.devDependencies["@yuzuko/cli"] = range;
  manifest.devDependencies["@yuzuko/types"] = range;
  return `${JSON.stringify(manifest, null, 2)}\n`;
}

export function projectFiles(name, version, template = DEFAULT_TEMPLATE) {
  const root = templateRoot(template);
  const files = {};
  for (const relative of listFiles(root).sort()) {
    const text = fs.readFileSync(path.join(root, relative), "utf8");
    files[relative] = relative === "package.json"
      ? renderManifest(text, name, version)
      : text;
  }
  if (files["package.json"] == null) {
    throw new Error(`The ${template} template has no package.json.`);
  }
  return files;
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

export function occupiedFiles(directory, relativePaths) {
  const found = [];
  for (const relative of relativePaths) {
    const parts = relative.split("/");
    let current = directory;
    for (let index = 0; index < parts.length; index += 1) {
      current = path.join(current, parts[index]);
      if (!fs.existsSync(current)) break;
      const last = index === parts.length - 1;
      if (last || !fs.statSync(current).isDirectory()) {
        found.push(parts.slice(0, index + 1).join("/"));
        break;
      }
    }
  }
  return found;
}

export function commandPath(relative) {
  if (/^[A-Za-z0-9._@/+\\:-]+$/.test(relative)) return relative;
  return `"${relative.replaceAll("\"", "\\\"")}"`;
}

function formatDirectory(value) {
  const trimmed = value.trim().replace(/\/+$/u, "");
  return trimmed === "" ? "." : trimmed;
}

export function createProject(
  directory,
  version,
  template = DEFAULT_TEMPLATE,
) {
  const root = path.resolve(directory);
  if (fs.existsSync(root) && !fs.statSync(root).isDirectory()) {
    throw new Error(`${root} is not a directory.`);
  }
  const name = packageName(path.basename(root));
  const files = projectFiles(name, version, template);
  const occupied = fs.existsSync(root)
    ? occupiedFiles(root, Object.keys(files))
    : [];
  if (occupied.length > 0) {
    const lines = occupied.map((file) => `  ${file}`).join("\n");
    throw new Error(`Refusing to overwrite:\n${lines}`);
  }
  fs.mkdirSync(root, { recursive: true });
  for (const [file, contents] of Object.entries(files)) {
    const target = path.join(root, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    // wx fails when the name appears between the check and this write.
    fs.writeFileSync(target, contents, { flag: "wx" });
  }
  return { directory: root, name, template };
}

export function usage() {
  const names = TEMPLATES.map((template) =>
    `  ${template.id.padEnd(12)} ${template.title}`
  ).join("\n");
  return `create-yuzuko [directory] [--template <name>]

Create a Yuzuko project.
When the terminal can ask, a missing directory or template is asked for.
The project name defaults to ${DEFAULT_DIRECTORY}. "." is the current directory.

Options:
  -t, --template <name>  template to write
  --interactive          ask even when standard input is not a terminal
  --no-interactive       skip the questions
  -h, --help             show this help

Templates:
${names}

A missing directory is the current directory when the command does not ask.
A missing template is ${DEFAULT_TEMPLATE} when the command does not ask.
npm create yuzuko runs this command.
`;
}

export function startedMessage(directory, cwd, templateTitle = "Canvas 2D") {
  const lines = [
    "Project initialized",
    "",
    `Template: ${templateTitle}`,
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

export function parseArgs(args) {
  if (args.includes("--help") || args.includes("-h")) {
    return { help: true };
  }
  let directory;
  let template;
  let interactive;
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index];
    if (arg === "--interactive") {
      interactive = true;
      continue;
    }
    if (arg === "--no-interactive") {
      interactive = false;
      continue;
    }
    if (arg === "--template" || arg === "-t") {
      const value = args[index + 1];
      if (value == null || value.startsWith("-")) {
        throw new UsageError("missing template");
      }
      template = value;
      index += 1;
      continue;
    }
    if (arg.startsWith("--template=")) {
      const value = arg.slice("--template=".length);
      if (value === "") throw new UsageError("missing template");
      template = value;
      continue;
    }
    if (arg.startsWith("-")) throw new UsageError(arg);
    if (directory != null) throw new UsageError("extra");
    directory = arg;
  }
  return { help: false, directory, template, interactive };
}

function templateTitle(id) {
  return TEMPLATES.find((template) => template.id === id)?.title ?? id;
}

export function promptText({ message, defaultValue, input, output }) {
  const stdin = input ?? process.stdin;
  const stdout = output ?? process.stdout;
  const rl = readline.createInterface({
    input: stdin,
    output: stdout,
    terminal: Boolean(stdin.isTTY),
  });
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (settle, value) => {
      if (settled) return;
      settled = true;
      rl.close();
      settle(value);
    };
    rl.on("SIGINT", () => {
      finish(reject, new PromptCancelled());
    });
    rl.question(`${message} (${defaultValue}): `, (answer) => {
      const value = answer.trim();
      finish(resolve, value === "" ? defaultValue : value);
    });
  });
}

export function promptSelect({ message, choices, input, output }) {
  const stdin = input ?? process.stdin;
  const stdout = output ?? process.stdout;
  if (typeof stdin.setRawMode !== "function") {
    return Promise.reject(
      new Error("The template prompt needs a terminal."),
    );
  }
  readline.emitKeypressEvents(stdin);
  try {
    stdin.setRawMode(true);
  } catch {
    return Promise.reject(new Error("The template prompt needs a terminal."));
  }
  stdin.resume();
  let index = 0;
  let first = true;
  const lineCount = choices.length + 1;
  const render = () => {
    if (!first) stdout.write(`\u001b[${lineCount}A`);
    first = false;
    const lines = [
      message,
      ...choices.map((choice, choiceIndex) =>
        `${choiceIndex === index ? ">" : " "} ${choice.title}`
      ),
    ];
    stdout.write(`${lines.join("\n")}\n`);
  };
  render();
  return new Promise((resolve, reject) => {
    const done = (error, value) => {
      stdin.off("keypress", onKey);
      stdin.setRawMode(false);
      stdin.pause();
      if (error) reject(error);
      else resolve(value);
    };
    const onKey = (_text, key) => {
      if (key?.name === "up") {
        index = (index + choices.length - 1) % choices.length;
        render();
        return;
      }
      if (key?.name === "down") {
        index = (index + 1) % choices.length;
        render();
        return;
      }
      if (key?.name === "return" || key?.name === "enter") {
        done(null, choices[index]);
        return;
      }
      if ((key?.ctrl && key?.name === "c") || key?.name === "escape") {
        done(new PromptCancelled());
      }
    };
    stdin.on("keypress", onKey);
  });
}

async function chooseMissing({ directory, template, input, output }) {
  let chosenDirectory = directory;
  let chosenTemplate = template;
  if (chosenDirectory == null) {
    chosenDirectory = await promptText({
      message: "Project name",
      defaultValue: DEFAULT_DIRECTORY,
      input,
      output,
    });
  }
  if (chosenTemplate == null) {
    const selected = await promptSelect({
      message: "Select a template",
      choices: TEMPLATES,
      input,
      output,
    });
    chosenTemplate = selected.id;
  }
  return { directory: chosenDirectory, template: chosenTemplate };
}

export async function run(args, options = {}) {
  const cwd = options.cwd ?? process.cwd();
  let parsed;
  try {
    parsed = parseArgs(args);
  } catch {
    return { code: 1, stdout: "", stderr: usage() };
  }
  if (parsed.help) {
    return { code: 0, stdout: usage(), stderr: "" };
  }
  const input = options.input ?? process.stdin;
  const output = options.output ?? process.stdout;
  const interactive = parsed.interactive ?? options.interactive
    ?? Boolean(input.isTTY);
  try {
    let directory = parsed.directory;
    let template = parsed.template;
    if (interactive && (directory == null || template == null)) {
      const choose = options.choose ?? chooseMissing;
      const chosen = await choose({ directory, template, input, output });
      directory = chosen.directory;
      template = chosen.template;
    }
    directory = formatDirectory(directory ?? ".");
    template ??= DEFAULT_TEMPLATE;
    const version = options.version ?? readInstalledVersion();
    const created = createProject(
      path.resolve(cwd, directory),
      version,
      template,
    );
    return {
      code: 0,
      stdout: startedMessage(
        created.directory,
        cwd,
        templateTitle(created.template),
      ),
      stderr: "",
    };
  } catch (error) {
    if (error instanceof PromptCancelled) {
      return { code: 1, stdout: "", stderr: "Operation cancelled.\n" };
    }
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
  const result = await run(process.argv.slice(2));
  if (result.stdout) process.stdout.write(result.stdout);
  if (result.stderr) process.stderr.write(result.stderr);
  process.exit(result.code);
}
