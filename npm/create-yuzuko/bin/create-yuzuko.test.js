import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { workspaceVersion } from "../../versions.mjs";
import {
  commandPath,
  createProject,
  dependencyRange,
  packageName,
  PROJECT_FILES,
  projectFiles,
  run,
  runtimeVersion,
  startedMessage,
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
  assert.deepEqual(Object.keys(files), PROJECT_FILES);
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
    /paint\(context, window\.clientWidth, window\.clientHeight\)/,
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

test("initializes the current directory or the named directory", () => {
  const cwd = temporaryDirectory();
  try {
    const help = run(["--help"], { cwd, version: "1.2.3" });
    assert.equal(help.code, 0);
    assert.equal(help.stdout, usage());
    assert.equal(fs.existsSync(path.join(cwd, "package.json")), false);
    const bad = run(["--watch"], { cwd, version: "1.2.3" });
    assert.equal(bad.code, 1);
    assert.equal(bad.stderr, usage());
    const extra = run(["my-app", "more"], { cwd, version: "1.2.3" });
    assert.equal(extra.code, 1);
    assert.equal(fs.existsSync(path.join(cwd, "my-app")), false);
    const here = run([], { cwd, version: "1.2.3" });
    assert.equal(here.code, 0);
    assert.equal(here.stdout.includes("cd "), false);
    assert.equal(
      JSON.parse(fs.readFileSync(path.join(cwd, "package.json"), "utf8")).name,
      packageName(path.basename(cwd)),
    );
    const again = run([], { cwd, version: "1.2.3" });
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
});
