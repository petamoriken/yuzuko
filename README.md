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

Startup opens no window. `new Yuzuko.Window()` opens one. Drawing happens on `window.surface`. `getContext` accepts `"2d"`, `"webgl"`, `"webgl2"`, `"webgpu"`, and `"bitmaprenderer"`. Animation frames are requested on that window.

`yuzuko run game.ts` and `yuzuko run game.js` run the same kind of program. TypeScript is erased before it runs. The runtime does not typecheck.

Web-standard and WinterTC APIs are properties of `globalThis`. APIs that belong to this runtime are properties of `Yuzuko`. [docs/overview.md](docs/overview.md) introduces each surface. Behavior is specified in [docs/spec.md](docs/spec.md). Differences from the web platform are listed in [docs/deviations.md](docs/deviations.md).

A published build includes windows and input, Canvas 2D, WebGPU, WebGL, images, fonts, Web Audio, H.264, AV1, Opus, and Vorbis decoding, AAC decoding on Darwin and Windows, fetch, WebSocket, WebTransport, files, datagrams, TCP, an HTTP server, signals, child processes, foreign functions, and an accessibility tree. Workers and `Intl` are in every build.

## New project

```sh
npm create yuzuko
npm create yuzuko my-app
npm create yuzuko my-app -- --template webgl
```

`create-yuzuko` asks for a project name and a template when the terminal can ask. The templates are Canvas 2D (`canvas-2d`), WebGL (`webgl`), and WebGPU (`webgpu`). `--template` selects one without asking. Without a question, the command uses the current directory and Canvas 2D. Each template writes `package.json`, `tsconfig.json`, `main.ts`, `main_test.ts`, and `src/window.ts`. The WebGL and WebGPU templates also write shader source and `src/triangle.ts`. `src/window.ts` opens a window. `main.ts` draws one frame with `requestAnimationFrame`. Canvas 2D prepares a 2d context. WebGL and WebGPU load the shader with `{ type: "text" }`, prepare the draw before that frame, and the frame clears the surface and draws a white triangle. A directory argument creates that directory. `npm install` installs `@yuzuko/cli`, `@yuzuko/types`, and TypeScript 7.1.2. `npm start` runs `main.ts`. `npm run dev` runs it with `--watch-hmr`. Saving `main.ts` redraws and leaves the window in place. `npm test` runs `Yuzuko.test`. `npm run check` typechecks the project. An existing project file, or a `src` path that is not a directory, is left in place.

## Install

```sh
npm install -g @yuzuko/cli
yuzuko run game.ts
```

`@yuzuko/cli` requires Node.js 22 or newer. It depends on `@yuzuko/cli-darwin-arm64`, `@yuzuko/cli-darwin-x64`, `@yuzuko/cli-linux-arm64`, `@yuzuko/cli-linux-x64`, and `@yuzuko/cli-win32-x64`. npm installs the package for this machine, and that package contains the executable the command runs. A Linux install needs the shared libraries named under Platforms.

Each [GitHub release](https://github.com/petamoriken/yuzuko/releases) also contains one binary for each supported machine, and `yuzuko.d.ts`.

```sh
npm install -D @yuzuko/types
```

`@yuzuko/types` is the `yuzuko.d.ts` from that release. It declares the main realm of a default build. Include it beside other types with `/// <reference types="@yuzuko/types" />`. Listing `@yuzuko/types` in `compilerOptions.types` also loads it, and that list replaces the default `@types` set.

## Commands

```text
yuzuko run <entry.ts> [arg...]
yuzuko run --watch [--no-clear-screen] <entry.ts> [arg...]
yuzuko run --watch-hmr [--no-clear-screen] <entry.ts> [arg...]
yuzuko test [<path>...] [--filter <substring>]
yuzuko package <entry.ts> [--config <file>] [--output <path>]
yuzuko repl
```

`yuzuko` with no command starts the same session as `yuzuko repl`. `yuzuko --help` prints the usage above.

`yuzuko run` evaluates an ES module. Tokens after the entry become `Yuzuko.args`. `--watch` restarts that module in a new realm when a loaded file changes. `--watch-hmr` re-evaluates a changed module and the modules that import it, in the same realm. A `Yuzuko.Window` or playing `AudioContext` created by a module that is not re-evaluated stays. `--no-clear-screen` leaves the terminal contents in place between those runs.

`yuzuko test` runs `Yuzuko.test`. That function exists only for this command. Discovery follows `*_test.js`, `*.test.js`, `*_test.ts`, and `*.test.ts`. `--filter` keeps tests whose names contain the substring.

`yuzuko repl` evaluates classic-script chunks from the terminal. The prompt is `> `.

The programs in `examples/` open a window and draw on its surface. Escape closes the window.

```sh
yuzuko run examples/hello.ts
yuzuko run examples/breakout.ts
yuzuko run examples/paint.ts
yuzuko run examples/clock.ts
yuzuko run examples/webgl.ts
yuzuko run --allow-read=examples/assets/bipbop-av1.mp4 examples/player.ts
```

`hello.ts` draws a title. `breakout.ts` is a paddle game: the pointer or the arrow keys move the paddle, and a click or Space serves. `paint.ts` draws with the pointer. `clock.ts` draws the time. `webgl.ts` draws a lit cube. Drag turns it. `player.ts` plays an AV1 picture and, on Darwin and Windows, AAC audio from the 960×540 sample in [video_av1_samples](https://github.com/SPBTV/video_av1_samples). The read grant names that file. Each animation frame decodes a short stretch ahead of an `AudioContext` clock. One decoded slice plays through its own `AudioBufferSourceNode`, and `VideoDecoder` presents the frame at that time. A slice that has already ended is not played.

## Permissions

Host access is modeled on [Deno's permissions](https://docs.deno.com/runtime/fundamentals/security/): `read`, `write`, `net`, `env`, `run`, and `ffi`, granted with `--allow-*` and `--deny-*`. `yuzuko run` asks on a terminal when a grant is missing. A denied call throws `Yuzuko.errors.NotCapable`.

Flags belong before the entry:

```text
-A, --allow-all
--allow-read[=<path>...] (-R), --allow-write[=<path>...] (-W)
--allow-net[=<host>...] (-N), --allow-env[=<name>...] (-E)
--allow-run[=<command>...]
--allow-ffi[=<path>...]
```

The matching `--deny-*` flags remove grants. `--no-prompt` skips the question. A bare flag covers the whole kind. A value after `=` is a comma-separated list.

`yuzuko repl` and `yuzuko test` do not ask. `permissions` in `yuzuko.json` supplies the grants for `yuzuko run` and for a packaged application. A packaged application that includes the object does not ask, and an omitted name is denied. A packaged application that omits the key allows every check. The rules are in [docs/spec.md](docs/spec.md#permissions).

## Packaging

`yuzuko package` reads `yuzuko.json` or `yuzuko.jsonc` and writes an application that starts from a double click. Discovery starts at the entry's directory and walks toward the root. `--config` names the file and skips that walk. macOS output is an ad-hoc-signed `.app`. Windows and Linux outputs are directories. The bundle contains the executable that ran the command, the module graph, and the assets listed in the config.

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

`--output` replaces the path for this operating system. A command-line value wins over the file. Field definitions are in [docs/spec.md](docs/spec.md#packaging).

## Platforms

| Triple | OS | Architecture |
| --- | --- | --- |
| `aarch64-apple-darwin` | macOS | arm64 |
| `x86_64-apple-darwin` | macOS | Intel |
| `x86_64-pc-windows-msvc` | Windows | x86_64 |
| `aarch64-unknown-linux-gnu` | Linux | arm64 |
| `x86_64-unknown-linux-gnu` | Linux | x86_64 |

A Linux machine that runs a published binary needs the GTK 3, libxdo, libudev, libayatana-appindicator, and ALSA shared libraries, and glibc 2.31 or later. A window in an X11 session also needs libxkbcommon-x11, which Ubuntu installs as `libxkbcommon-x11-0`.

## License

[MIT](LICENSE.md)

## Development

[AGENTS.md](AGENTS.md) is the implementation contract. Window, GPU, and input code uses winit and wgpu, so one implementation serves every target above.

```sh
cargo run -p yuzuko -- run examples/hello.ts
cargo run -p yuzuko -- test tests/harness/pass_test.ts
cargo test -p yuzuko --test wpt
cargo test -p yuzuko --test webgpu_cts
npm run fmt
npm run fmt:check
```

`npm run fmt` formats TypeScript, JavaScript, and declaration files with dprint. `npm run fmt:check` is the check CI runs. `cargo build -p yuzuko` is the full runtime. `cargo build -p yuzuko --no-default-features` is the JavaScript runtime alone. `yuzuko package` copies the executable that invoked it and does not rebuild it. Cargo features are listed under Build features in [docs/spec.md](docs/spec.md#build-features).

The test suite runs on macOS arm64, Windows 11 x86_64, and Ubuntu 20.04 x86_64 under WSL2. Windows builds link the C runtime statically, which `.cargo/config.toml` sets for `x86_64-pc-windows-msvc`. A Linux build needs the GTK 3, xdo, udev, AppIndicator, and ALSA development packages:

```sh
sudo apt-get install libgtk-3-dev libxdo-dev libudev-dev libayatana-appindicator3-dev libasound2-dev
```

`cargo test -p yuzuko --test wpt` starts the WPT server with Python 3.9 or later and expects the `web-platform.test` names from `./wpt make-hosts-file` in the hosts file. There is no `yuzuko wpt` subcommand. Rust unit tests use `cargo test`. Script tests use `yuzuko test`.

`cargo test -p yuzuko --test webgpu_cts` runs the WebGPU CTS pin in `tests/webgpu/suite`. From that directory, `npm ci --ignore-scripts` and `npx grunt standalone` compile `out/` first. There is no `yuzuko cts` subcommand. The enrolled queries are `unittests:*` and the `webgpu:` subset in [docs/spec.md](docs/spec.md#webgpu-cts). `tests/webgpu/expectations/` holds one JSON file per leading query component. `YUZUKO_CTS_FILTER` selects one other query.

`cargo test -p yuzuko --test webgl_cts` runs the Khronos WebGL pin in `tests/webgl/suite`. There is no `yuzuko` subcommand for that suite. The enrolled files are listed in [docs/spec.md](docs/spec.md#webgl-cts). `tests/webgl/expectations/` holds one JSON file per leading directory, such as `conformance.json`. `YUZUKO_WEBGL_CTS_FILTER` selects paths that contain the filter.

The manual Release workflow builds the default release binary for every supported triple. It uploads those binaries and `yuzuko.d.ts` to the GitHub release for the tag, and it can publish `@yuzuko/cli`, the platform packages, and `@yuzuko/types`.
