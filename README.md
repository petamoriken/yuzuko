# Yuzuko

Desktop JavaScript and TypeScript runtime built on [rusty_v8](https://github.com/denoland/rusty_v8), inspired by [Deno Desktop](https://docs.deno.com/runtime/desktop/). A program draws its own pixels and presents them in native windows. There is no WebView and no HTML document.

```js
const window = new Yuzuko.Window({ title: "yuzuko", width: 1280, height: 720 });
const ctx = window.surface.getContext("2d");

window.addEventListener("pointerdown", (e) => {
  ctx.fillRect(e.offsetX, e.offsetY, 4, 4);
});

window.requestAnimationFrame(function frame() {
  window.requestAnimationFrame(frame);
});
```

Startup opens no window. `new Yuzuko.Window()` opens one, and drawing happens on `window.surface`. TypeScript runs as written: types are erased in place, and the runtime does not typecheck. `enum` and other syntax with runtime code need `--transform-types`.

Web-standard and WinterTC APIs are properties of `globalThis`. APIs that belong to this runtime are properties of `Yuzuko`.

A published build includes windows and input, Canvas 2D, WebGPU, WebGL, images, fonts, Web Audio, H.264, AV1, VP9, Opus, and Vorbis decoding, AAC decoding on Darwin and Windows, fetch, WebSocket, WebTransport, files, datagrams, TCP, an HTTP server, signals, child processes, foreign functions, workers, `Intl`, OpenTelemetry export, and an accessibility tree.

## Documentation

- [Overview](docs/overview.md): the APIs by feature
- [Specification](docs/spec.md): the behavior
- [Deviations](docs/deviations.md): differences from the web platform
- [Development](docs/development.md): building and testing the runtime

## Install

```sh
npm install -g @yuzuko/cli
```

`@yuzuko/cli` requires Node.js 22 or newer. Each [GitHub release](https://github.com/petamoriken/yuzuko/releases) also has a binary for each supported platform.

## New project

```sh
npm create yuzuko my-app
```

The command asks for a template: Canvas 2D (`2d`), WebGL (`webgl`), WebGPU (`webgpu`), Three.js (`three`), or PixiJS (`pixi`). `--template` selects one, as in `npm create yuzuko my-app -- --template webgl`. In the new project, run `npm install`, then:

- `npm start` runs `main.ts`.
- `npm run dev` runs it with `--watch-hmr`. Saving `main.ts` redraws in the same window.
- `npm test` runs the tests.
- `npm run check` typechecks.

[create-yuzuko](npm/create-yuzuko/README.md) describes the generated files.

In an existing project, `npm install -D @yuzuko/types` adds the type declarations. See [@yuzuko/types](npm/types/README.md).

## Commands

```text
yuzuko run <entry.ts> [arg...]
yuzuko run --watch [--no-clear-screen] <entry.ts> [arg...]
yuzuko run --watch-hmr [--no-clear-screen] <entry.ts> [arg...]
yuzuko test [<path>...] [--filter <substring>]
yuzuko package <entry.ts> [--config <file>] [--output <path>]
yuzuko repl
yuzuko --v8-options
```

`yuzuko` with no command starts the same session as `yuzuko repl`. `yuzuko --help` prints the usage above.

`yuzuko run` evaluates an ES module. Tokens after the entry become `Yuzuko.args`.

- `--watch` restarts that module in a new realm when a loaded file changes.
- `--watch-hmr` re-evaluates a changed module and the modules that statically import it, in the same realm. A `Yuzuko.Window` or playing `AudioContext` created by a module that is not re-evaluated stays.
- `--no-clear-screen` leaves the terminal contents in place between those runs.

`--transform-types` is a flag of `run`, `test`, `package`, and `repl`. It accepts the TypeScript syntax that type erasure cannot remove: `enum`, `namespace`, parameter properties, import aliases, and `<T>value`. An import that names only types needs `import type` with and without the flag.

`run`, `test`, and `repl` pass any other flag to V8, as Node.js does. For example, `yuzuko run --max-old-space-size=4096 main.ts` raises the heap limit. `yuzuko --v8-options` lists the flags.

`flags` in `yuzuko.json` holds `--transform-types` and V8 flags for `run`, `test`, and a packaged application: `"flags": ["--transform-types", "--max-old-space-size=4096"]`.

`yuzuko test` runs the tests registered with `Yuzuko.test`. That function exists only in this command. Discovery follows `*_test.js`, `*.test.js`, `*_test.ts`, and `*.test.ts`. `--filter` keeps tests whose names contain the substring.

`yuzuko repl` evaluates classic-script chunks from the terminal. The prompt is `> `.

## Examples

The programs in [`examples/`](examples/) open a window, and Escape closes it. Run these commands from a clone of this repository.

```sh
yuzuko run examples/hello.ts      # a title
yuzuko run examples/breakout.ts   # a paddle game
yuzuko run examples/paint.ts      # drawing with the pointer
yuzuko run examples/clock.ts      # a clock
yuzuko run examples/webgl.ts      # a lit cube
yuzuko run --allow-read=examples/assets/bipbop-av1.mp4 examples/player.ts   # video playback
```

## Permissions

Host access is modeled on [Deno's permissions](https://docs.deno.com/runtime/fundamentals/security/): `read`, `write`, `net`, `env`, `run`, and `ffi`, granted with `--allow-*` and `--deny-*`. Flags go before the entry:

```sh
yuzuko run --allow-read=./assets --allow-net=updates.example.com game.ts
```

`-A` allows everything. `yuzuko run` asks on a terminal when a grant is missing, unless `--no-prompt` is set. `yuzuko.json` can also supply the grants. See [Permissions](docs/spec.md#permissions).

## Packaging

`yuzuko package` reads `yuzuko.json` or `yuzuko.jsonc` and writes an application that starts from a double click. Discovery starts at the entry's directory and walks toward the root. `--config` names the file and skips that walk.

macOS output is an ad-hoc-signed `.app`. Windows and Linux outputs are directories. The bundle contains the executable that ran the command, the module graph, and the assets listed in the config.

```json
{
  "name": "My Game",
  "version": "1.0.0",
  "identifier": "com.example.mygame",
  "output": {
    "macos": "./dist/MyGame.app",
    "windows": "./dist/MyGame",
    "linux": "./dist/my-game"
  },
  "permissions": {
    "read": ["./assets"],
    "net": ["updates.example.com"]
  }
}
```

`--output` replaces the `output` path for this operating system. A command-line value wins over the file. Field definitions are in [docs/spec.md](docs/spec.md#packaging).

## Platforms

| OS | Architecture |
| --- | --- |
| macOS | arm64, x86_64 |
| Windows | x86_64 |
| Linux | arm64, x86_64 |

Linux needs the GTK 3, libxdo, libudev, libayatana-appindicator, and ALSA shared libraries, and glibc 2.31 or later. A window in an X11 session also needs libxkbcommon-x11, which Ubuntu installs as `libxkbcommon-x11-0`.

## License

[MIT](LICENSE.md)
