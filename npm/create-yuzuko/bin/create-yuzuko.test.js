import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { Readable, Writable } from "node:stream";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { workspaceVersion } from "../../versions.mjs";
import {
  commandPath,
  createProject,
  DEFAULT_DIRECTORY,
  dependencyRange,
  packageName,
  projectFiles,
  PromptCancelled,
  promptSelect,
  promptText,
  run,
  runtimeVersion,
  startedMessage,
  TEMPLATES,
  usage,
} from "./create-yuzuko.js";

const root = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../..",
);
const script = fileURLToPath(new URL("./create-yuzuko.js", import.meta.url));

function temporaryDirectory() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "create-yuzuko-"));
}

test("turns a directory name into an npm package name", () => {
  assert.equal(packageName("my-app"), "my-app");
  assert.equal(packageName("My App"), "my-app");
  assert.equal(packageName("Hello_World"), "hello_world");
  assert.equal(packageName(".hidden"), "hidden");
  assert.equal(packageName("アプリ"), "yuzuko-app");
  assert.equal(packageName("..."), "yuzuko-app");
  assert.equal(packageName(""), "yuzuko-app");
  assert.equal(packageName("a".repeat(300)).length <= 214, true);
  assert.match(packageName("a".repeat(300)), /^a+$/);
});

test("rejects a runtime version that is not a semver", () => {
  assert.equal(dependencyRange("1.2.3"), "^1.2.3");
  assert.throws(() => dependencyRange("^1.2.3"), /semver/);
  assert.throws(() => dependencyRange("1.2"), /semver/);
});

test("writes the starter files", () => {
  const files = projectFiles("demo", "1.2.3");
  assert.deepEqual(Object.keys(files), [
    "main.ts",
    "main_test.ts",
    "package.json",
    "src/window.ts",
    "tsconfig.json",
  ]);
  assert.match(
    files["main.ts"],
    /import \{ window \} from "\.\/src\/window\.ts"/,
  );
  assert.match(files["main.ts"], /getContext\("2d"\)/);
  assert.match(
    files["main.ts"],
    /context\.setTransform\(ratio, 0, 0, ratio, 0, 0\)/,
  );
  assert.equal(
    files["main.ts"].match(/requestAnimationFrame/g)?.length,
    1,
  );
  assert.match(
    files["main.ts"],
    /paint\(context, window\.innerWidth, window\.innerHeight\)/,
  );
  assert.match(files["main.ts"], /fillText\("Hello, Yuzuko!"/);
  assert.doesNotMatch(files["main.ts"], /new Yuzuko\.Window/);
  assert.doesNotMatch(files["main.ts"], /\bawait\b/);
  assert.doesNotMatch(files["main.ts"], /import\(/);
  assert.match(
    files["src/window.ts"],
    /export const window = new Yuzuko\.Window/,
  );
  assert.match(files["src/window.ts"], /event\.code === "Escape"/);
  assert.doesNotMatch(files["src/window.ts"], /getContext\("2d"\)/);
  assert.doesNotMatch(files["src/window.ts"], /main\.ts/);
  const testSource = files["main_test.ts"];
  const windowImport = testSource.indexOf("from \"./src/window.ts\"");
  const mainImport = testSource.indexOf("from \"./main.ts\"");
  assert.equal(windowImport >= 0 && windowImport < mainImport, true);
  assert.match(testSource, /window\.close\(\)/);
  assert.match(files["main_test.ts"], /Yuzuko\.test\("paint"/);
  assert.match(files["main_test.ts"], /new OffscreenCanvas\(720, 420\)/);
  const manifest = JSON.parse(files["package.json"]);
  assert.equal(manifest.name, "demo");
  assert.equal(manifest.private, true);
  assert.equal(manifest.type, "module");
  assert.equal(manifest.scripts.start, "yuzuko run main.ts");
  assert.equal(manifest.scripts.dev, "yuzuko run --watch-hmr main.ts");
  assert.equal(manifest.scripts.test, "yuzuko test");
  assert.equal(manifest.scripts.check, "tsc");
  assert.equal(manifest.devDependencies["@yuzuko/cli"], "^1.2.3");
  assert.equal(manifest.devDependencies["@yuzuko/types"], "^1.2.3");
  assert.equal(manifest.devDependencies.typescript, "7.1.2");
  const tsconfig = JSON.parse(files["tsconfig.json"]);
  assert.deepEqual(tsconfig.compilerOptions, {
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
    erasableSyntaxOnly: true,
    isolatedModules: true,
    skipLibCheck: true,
  });
});

test("reads the package version before the workspace version", () => {
  assert.equal(
    runtimeVersion(
      "{\"name\":\"create-yuzuko\",\"version\":\"9.9.9\"}\n",
      undefined,
    ),
    "9.9.9",
  );
  const cargo = fs.readFileSync(path.join(root, "Cargo.toml"), "utf8");
  assert.equal(
    runtimeVersion("{\"name\":\"create-yuzuko\"}\n", cargo),
    workspaceVersion(root),
  );
  assert.throws(
    () => runtimeVersion("{\"name\":\"create-yuzuko\"}\n", undefined),
    /no version/,
  );
});

test("quotes a directory that the shell would split", () => {
  assert.equal(commandPath("my-app"), "my-app");
  assert.equal(commandPath("my app"), "\"my app\"");
});

test("creates a directory and refuses to replace a project file", () => {
  const parent = temporaryDirectory();
  try {
    const directory = path.join(parent, "My App");
    const created = createProject(directory, "1.2.3");
    assert.equal(created.name, "my-app");
    assert.equal(
      JSON.parse(fs.readFileSync(path.join(directory, "package.json"), "utf8"))
        .name,
      "my-app",
    );
    const main = fs.readFileSync(path.join(directory, "main.ts"), "utf8");
    assert.throws(() => createProject(directory, "1.2.3"), /package\.json/);
    assert.equal(
      fs.readFileSync(path.join(directory, "main.ts"), "utf8"),
      main,
    );
    const blocked = path.join(parent, "partial");
    fs.mkdirSync(blocked);
    fs.writeFileSync(path.join(blocked, "main.ts"), "keep\n");
    assert.throws(() => createProject(blocked, "1.2.3"), /main\.ts/);
    assert.equal(fs.existsSync(path.join(blocked, "package.json")), false);
    assert.equal(
      fs.readFileSync(path.join(blocked, "main.ts"), "utf8"),
      "keep\n",
    );
    assert.equal(fs.existsSync(path.join(directory, "src/window.ts")), true);
    assert.equal(fs.existsSync(path.join(directory, "src/draw.ts")), false);
    const srcFile = path.join(parent, "src-file");
    fs.mkdirSync(srcFile);
    fs.writeFileSync(path.join(srcFile, "src"), "not a directory\n");
    assert.throws(() => createProject(srcFile, "1.2.3"), /src/);
    assert.equal(fs.existsSync(path.join(srcFile, "package.json")), false);
  } finally {
    fs.rmSync(parent, { recursive: true, force: true });
  }
});

test("rejects a path that is a file before writing", () => {
  const parent = temporaryDirectory();
  try {
    const file = path.join(parent, "file");
    fs.writeFileSync(file, "x");
    const missing = path.join(parent, "missing");
    assert.throws(() => createProject(file, "1.2.3"), /not a directory/);
    assert.throws(() => createProject(missing, "nope"), /semver/);
    assert.equal(fs.existsSync(missing), false);
  } finally {
    fs.rmSync(parent, { recursive: true, force: true });
  }
});

test("prints the next commands", () => {
  const cwd = temporaryDirectory();
  try {
    const directory = path.join(cwd, "my-app");
    const message = startedMessage(directory, cwd);
    assert.match(message, /^Project initialized\n/);
    assert.match(message, /\nTemplate: Canvas 2D\n/);
    assert.match(message, /\n {2}cd my-app\n/);
    assert.match(message, /\n {2}npm install\n/);
    assert.match(message, /\n {2}npm start\n/);
    assert.match(message, /\n {2}npm run dev\n/);
    assert.match(message, /\n {2}npm test\n$/);
    assert.equal(startedMessage(cwd, cwd).includes("cd "), false);
    const quoted = startedMessage(path.join(cwd, "my app"), cwd);
    assert.match(quoted, /cd "my app"/);
  } finally {
    fs.rmSync(cwd, { recursive: true, force: true });
  }
});

test("initializes the current directory or the named directory", async () => {
  const cwd = temporaryDirectory();
  try {
    const help = await run(["--help"], { cwd, version: "1.2.3" });
    assert.equal(help.code, 0);
    assert.equal(help.stdout, usage());
    assert.match(help.stdout, /^ {2}2d +Canvas 2D$/m);
    assert.match(help.stdout, /webgl/);
    assert.match(help.stdout, /webgpu/);
    assert.match(help.stdout, /^ {2}three +Three\.js$/m);
    assert.match(help.stdout, /^ {2}pixi +PixiJS$/m);
    assert.equal(fs.existsSync(path.join(cwd, "package.json")), false);
    const bad = await run(["--watch"], { cwd, version: "1.2.3" });
    assert.equal(bad.code, 1);
    assert.equal(bad.stderr, usage());
    const extra = await run(["my-app", "more"], { cwd, version: "1.2.3" });
    assert.equal(extra.code, 1);
    assert.equal(fs.existsSync(path.join(cwd, "my-app")), false);
    const here = await run([], { cwd, version: "1.2.3" });
    assert.equal(here.code, 0);
    assert.equal(here.stdout.includes("cd "), false);
    assert.match(here.stdout, /Template: Canvas 2D/);
    assert.equal(
      JSON.parse(fs.readFileSync(path.join(cwd, "package.json"), "utf8")).name,
      packageName(path.basename(cwd)),
    );
    const again = await run([], { cwd, version: "1.2.3" });
    assert.equal(again.code, 1);
    assert.match(again.stderr, /Refusing to overwrite/);
  } finally {
    fs.rmSync(cwd, { recursive: true, force: true });
  }
});

test("runs when the command path is a symlink", () => {
  const parent = temporaryDirectory();
  try {
    const link = path.join(parent, "create-yuzuko");
    fs.symlinkSync(script, link);
    const result = spawnSync(process.execPath, [link, "my-app"], {
      cwd: parent,
      encoding: "utf8",
    });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /cd my-app/);
    assert.equal(
      fs.existsSync(path.join(parent, "my-app", "main.ts")),
      true,
    );
  } finally {
    fs.rmSync(parent, { recursive: true, force: true });
  }
});

test("the command uses the workspace version", () => {
  const parent = temporaryDirectory();
  try {
    const result = spawnSync(process.execPath, [script, "my-app"], {
      cwd: parent,
      encoding: "utf8",
    });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /cd my-app/);
    assert.match(result.stdout, /npm test/);
    const manifest = JSON.parse(
      fs.readFileSync(path.join(parent, "my-app", "package.json"), "utf8"),
    );
    const range = `^${workspaceVersion(root)}`;
    assert.equal(manifest.devDependencies["@yuzuko/cli"], range);
    assert.equal(manifest.devDependencies["@yuzuko/types"], range);
    const second = spawnSync(process.execPath, [script, "my-app"], {
      cwd: parent,
      encoding: "utf8",
    });
    assert.equal(second.status, 1);
    assert.match(second.stderr, /package\.json/);
  } finally {
    fs.rmSync(parent, { recursive: true, force: true });
  }
});

test("the published package is create-yuzuko", () => {
  const manifest = JSON.parse(
    fs.readFileSync(
      path.join(root, "npm/create-yuzuko/package.json"),
      "utf8",
    ),
  );
  assert.equal(manifest.name, "create-yuzuko");
  assert.equal(manifest.version, undefined);
  assert.equal(manifest.type, "module");
  assert.equal(manifest.engines.node, ">=22");
  assert.equal(manifest.scripts, undefined);
  assert.equal(manifest.bin["create-yuzuko"], "bin/create-yuzuko.js");
  assert.equal(manifest.files.includes("templates"), true);
  assert.equal(manifest.files.includes("bin/create-yuzuko.test.js"), false);
});

test("writes the selected template", () => {
  assert.deepEqual(
    TEMPLATES.map((template) => template.id),
    ["2d", "webgl", "webgpu", "three", "pixi"],
  );
  const directory = path.join(root, "npm/create-yuzuko/templates");
  assert.deepEqual(
    fs.readdirSync(directory).filter((name) => !name.startsWith(".")).sort(),
    ["2d", "pixi", "three", "webgl", "webgpu"],
  );
  const webgl = projectFiles("demo", "1.2.3", "webgl");
  const webgpu = projectFiles("demo", "1.2.3", "webgpu");
  const canvas = projectFiles("other", "1.2.3");
  const shared = Object.keys(canvas);
  assert.deepEqual(
    Object.keys(webgl).sort(),
    [
      ...shared,
      "src/shaders.d.ts",
      "src/triangle.frag.glsl",
      "src/triangle.ts",
      "src/triangle.vert.glsl",
    ].sort(),
  );
  assert.deepEqual(
    Object.keys(webgpu).sort(),
    [
      ...shared,
      "src/shaders.d.ts",
      "src/triangle.ts",
      "src/triangle.wgsl",
    ].sort(),
  );
  assert.match(webgl["main.ts"], /getContext\("webgl"\)/);
  assert.doesNotMatch(webgl["main.ts"], /getContext\("2d"\)/);
  assert.match(
    webgl["src/triangle.ts"],
    /from "\.\/triangle\.vert\.glsl" with \{ type: "text" \}/,
  );
  assert.match(
    webgl["src/triangle.ts"],
    /from "\.\/triangle\.frag\.glsl" with \{ type: "text" \}/,
  );
  assert.match(webgl["src/triangle.vert.glsl"], /gl_Position/);
  assert.match(webgl["src/triangle.frag.glsl"], /gl_FragColor/);
  assert.match(webgl["src/shaders.d.ts"], /"\*\.glsl"/);
  assert.match(
    webgl["src/triangle.ts"],
    /gl\.drawArrays\(gl\.TRIANGLES, 0, 3\)/,
  );
  assert.doesNotMatch(webgl["src/triangle.ts"], /src\/window\.ts/);
  assert.match(webgl["main_test.ts"], /Yuzuko\.test\("paint"/);
  assert.match(webgl["main_test.ts"], /new OffscreenCanvas\(16, 16\)/);
  assert.match(
    webgl["main_test.ts"],
    /import \{ prepare, paint \} from "\.\/src\/triangle\.ts"/,
  );
  assert.doesNotMatch(webgl["main_test.ts"], /from "\.\/main\.ts"/);
  const webglFrame = webgl["main.ts"].slice(
    webgl["main.ts"].indexOf("requestAnimationFrame"),
  );
  assert.match(webglFrame, /paint\(context, triangle\)/);
  assert.doesNotMatch(
    webglFrame,
    /prepare\(|compileShader|createShader|shaderSource|bufferData/,
  );
  assert.match(webgpu["main.ts"], /getContext\("webgpu"\)/);
  assert.match(webgpu["main.ts"], /requestAdapter/);
  assert.match(
    webgpu["src/triangle.ts"],
    /from "\.\/triangle\.wgsl" with \{ type: "text" \}/,
  );
  assert.match(webgpu["src/triangle.wgsl"], /@vertex/);
  assert.match(webgpu["src/triangle.ts"], /pass\.draw\(3\)/);
  assert.doesNotMatch(webgpu["src/triangle.ts"], /src\/window\.ts/);
  assert.match(webgpu["main_test.ts"], /adapter === null/);
  assert.match(
    webgpu["main_test.ts"],
    /import \{ prepare, paint \} from "\.\/src\/triangle\.ts"/,
  );
  assert.doesNotMatch(webgpu["main_test.ts"], /from "\.\/main\.ts"/);
  const webgpuFrame = webgpu["main.ts"].slice(
    webgpu["main.ts"].indexOf("requestAnimationFrame"),
  );
  assert.match(webgpuFrame, /paint\(context, device, pipeline\)/);
  assert.doesNotMatch(
    webgpuFrame,
    /requestAdapter|requestDevice|configure\(|prepare\(|createShaderModule|createRenderPipeline/,
  );
  assert.equal(webgl["src/window.ts"], canvas["src/window.ts"]);
  assert.equal(webgl["tsconfig.json"], webgpu["tsconfig.json"]);
  assert.match(webgl["tsconfig.json"], /"allowArbitraryExtensions": true/);
  assert.equal(
    webgl["tsconfig.json"].replace(
      "\n    \"allowArbitraryExtensions\": true,",
      "",
    ),
    canvas["tsconfig.json"],
  );
  const parent = temporaryDirectory();
  try {
    const created = createProject(path.join(parent, "gpu"), "1.2.3", "webgpu");
    assert.equal(created.template, "webgpu");
    assert.match(
      fs.readFileSync(path.join(parent, "gpu", "main.ts"), "utf8"),
      /getContext\("webgpu"\)/,
    );
    assert.throws(
      () => createProject(path.join(parent, "missing"), "1.2.3", "skia"),
      /Unknown template "skia"/,
    );
    assert.equal(fs.existsSync(path.join(parent, "missing")), false);
  } finally {
    fs.rmSync(parent, { recursive: true, force: true });
  }
});

test("writes the library templates", () => {
  const canvas = projectFiles("demo", "1.2.3");
  const three = projectFiles("demo", "1.2.3", "three");
  const pixi = projectFiles("demo", "1.2.3", "pixi");
  const shared = Object.keys(canvas);
  assert.deepEqual(
    Object.keys(three).sort(),
    [...shared, "src/renderer.ts", "src/scene.ts"].sort(),
  );
  assert.deepEqual(
    Object.keys(pixi).sort(),
    [
      ...shared,
      "src/pixi.d.ts",
      "src/pixi.js",
      "src/renderer.ts",
      "src/stage.ts",
    ].sort(),
  );
  for (const files of [three, pixi]) {
    assert.equal(files["src/window.ts"], canvas["src/window.ts"]);
    assert.equal(files["tsconfig.json"], canvas["tsconfig.json"]);
    // The renderer stays when a saved main.ts is evaluated again.
    assert.doesNotMatch(files["main.ts"], /new WebGLRenderer/);
    assert.match(files["src/renderer.ts"], /canvas: window\.surface/);
    assert.match(files["main.ts"], /window\.requestAnimationFrame\(/);
    assert.match(files["main_test.ts"], /Yuzuko\.test\("render"/);
    assert.doesNotMatch(files["main_test.ts"], /src\/renderer\.ts/);
    const manifest = JSON.parse(files["package.json"]);
    assert.equal(manifest.devDependencies["@yuzuko/cli"], "^1.2.3");
    assert.equal(manifest.devDependencies["@yuzuko/types"], "^1.2.3");
    assert.deepEqual(
      manifest.scripts,
      JSON.parse(canvas["package.json"]).scripts,
    );
  }
  const threeManifest = JSON.parse(three["package.json"]);
  assert.deepEqual(threeManifest.dependencies, { three: "0.188.0" });
  assert.equal(threeManifest.devDependencies["@types/three"], "0.188.0");
  const pixiManifest = JSON.parse(pixi["package.json"]);
  assert.deepEqual(pixiManifest.dependencies, { "pixi.js": "8.24.0" });
  // The package entry imports CommonJS. Only the declarations may name it.
  for (const [file, text] of Object.entries(pixi)) {
    if (file === "src/pixi.d.ts") continue;
    assert.doesNotMatch(text, /from "pixi\.js"/, file);
  }
  assert.match(pixi["src/pixi.js"], /pixi\.js\/dist\/webworker\.mjs/);
  assert.match(pixi["src/pixi.js"], /Ticker\.system\.autoStart = false/);
});

test("selects a template from the command line", async () => {
  const cwd = temporaryDirectory();
  try {
    const missing = await run(["--template"], { cwd, version: "1.2.3" });
    assert.equal(missing.code, 1);
    assert.equal(missing.stderr, usage());
    const unknown = await run(["app", "--template", "nope"], {
      cwd,
      version: "1.2.3",
    });
    assert.equal(unknown.code, 1);
    assert.match(unknown.stderr, /Unknown template "nope"/);
    assert.equal(fs.existsSync(path.join(cwd, "app")), false);
    const created = await run(["--template=webgl", "my-app"], {
      cwd,
      version: "1.2.3",
    });
    assert.equal(created.code, 0);
    assert.match(created.stdout, /Template: WebGL/);
    assert.match(created.stdout, /cd my-app/);
    assert.match(
      fs.readFileSync(path.join(cwd, "my-app", "main.ts"), "utf8"),
      /getContext\("webgl"\)/,
    );
    const dot = await run([".", "-t", "2d"], {
      cwd: path.join(cwd, "my-app"),
      version: "1.2.3",
    });
    assert.equal(dot.code, 1);
    assert.match(dot.stderr, /Refusing to overwrite/);
  } finally {
    fs.rmSync(cwd, { recursive: true, force: true });
  }
});

class FakeInput extends Readable {
  constructor() {
    super();
    this.isTTY = true;
  }

  setRawMode() {}

  _read() {}
}

function captureOutput() {
  let text = "";
  const output = new Writable({
    write(chunk, _encoding, callback) {
      text += chunk.toString();
      callback();
    },
  });
  return {
    output,
    text: () => text,
  };
}

test("asks for a project name and a template", async () => {
  const typed = new Readable({ read() {} });
  const typedOutput = captureOutput();
  const typedAnswer = promptText({
    message: "Project name",
    defaultValue: DEFAULT_DIRECTORY,
    input: typed,
    output: typedOutput.output,
  });
  typed.push("My App\n");
  assert.equal(await typedAnswer, "My App");
  assert.match(typedOutput.text(), /Project name \(yuzuko-app\):/);
  const blank = new Readable({ read() {} });
  const blankAnswer = promptText({
    message: "Project name",
    defaultValue: DEFAULT_DIRECTORY,
    input: blank,
    output: captureOutput().output,
  });
  blank.push("\n");
  assert.equal(await blankAnswer, DEFAULT_DIRECTORY);

  const input = new FakeInput();
  const captured = captureOutput();
  const pending = promptSelect({
    message: "Select a template",
    choices: TEMPLATES,
    input,
    output: captured.output,
  });
  input.push("\u001b[B\r");
  const selected = await pending;
  assert.equal(selected.id, "webgl");
  assert.match(captured.text(), /> Canvas 2D/);
  assert.match(captured.text(), /WebGPU/);

  const cancelInput = new FakeInput();
  const cancelling = promptSelect({
    message: "Select a template",
    choices: TEMPLATES,
    input: cancelInput,
    output: captureOutput().output,
  });
  cancelInput.push("\u0003");
  await assert.rejects(cancelling, PromptCancelled);
});

test(
  "uses the answers when the terminal can ask",
  { timeout: 2000 },
  async () => {
    const cwd = temporaryDirectory();
    try {
      const tty = new FakeInput();
      const skipped = await run(["--no-interactive"], {
        cwd,
        version: "1.2.3",
        input: tty,
      });
      assert.equal(skipped.code, 0);
      assert.match(skipped.stdout, /Template: Canvas 2D/);
      assert.equal(
        fs.existsSync(path.join(cwd, "main.ts")),
        true,
      );
      const elsewhere = temporaryDirectory();
      const chosen = await run([], {
        cwd: elsewhere,
        version: "1.2.3",
        interactive: true,
        choose: async () => ({ directory: "demo", template: "webgl" }),
      });
      assert.equal(chosen.code, 0);
      assert.match(chosen.stdout, /Template: WebGL/);
      assert.match(
        fs.readFileSync(path.join(elsewhere, "demo", "main.ts"), "utf8"),
        /getContext\("webgl"\)/,
      );
      const cancelled = await run([], {
        cwd: elsewhere,
        version: "1.2.3",
        interactive: true,
        choose: async () => {
          throw new PromptCancelled();
        },
      });
      assert.equal(cancelled.code, 1);
      assert.equal(cancelled.stderr, "Operation cancelled.\n");
      assert.equal(
        fs.existsSync(path.join(elsewhere, DEFAULT_DIRECTORY)),
        false,
      );
      fs.rmSync(elsewhere, { recursive: true, force: true });
    } finally {
      fs.rmSync(cwd, { recursive: true, force: true });
    }
  },
);
