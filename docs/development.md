# Development

[AGENTS.md](../AGENTS.md) is the implementation contract. Window, GPU, and input code uses winit and wgpu, so one implementation serves every target under Platforms in [spec.md](spec.md#platforms).

## Setup

Before the first build or test, fetch the test suites and the npm packages:

```sh
git submodule update --init --recursive
npm ci
```

A Linux build needs build tools and the GTK 3, xdo, udev, AppIndicator, and ALSA development packages:

```sh
sudo apt-get install build-essential pkg-config libgtk-3-dev libxdo-dev libudev-dev libayatana-appindicator3-dev libasound2-dev
```

The `ffi` feature builds libffi from its source, which needs a C compiler, and `make` on macOS and Linux.

## Building

```sh
cargo run -p yuzuko -- run examples/hello.ts
cargo build -p yuzuko
cargo build -p yuzuko --no-default-features
```

`cargo build -p yuzuko` is the full runtime. `cargo build -p yuzuko --no-default-features` is the JavaScript runtime alone. Cargo features are listed under Build features in [spec.md](spec.md#build-features).

`yuzuko package` copies the executable that invoked it and does not rebuild it.

Windows builds link the C runtime statically, which `.cargo/config.toml` sets for `x86_64-pc-windows-msvc`.

## Formatting

```sh
npm run fmt
npm run fmt:check
```

`npm run fmt` formats TypeScript, JavaScript, and declaration files with dprint.

CI runs `npm run fmt:check`, `cargo fmt --all -- --check`, and Clippy.

## Testing

```sh
cargo run -p yuzuko -- test tests/harness/pass_test.ts
cargo test -p yuzuko --lib --bins
```

`cargo test` also runs the integration tests, including WPT, the WebGPU CTS, and the WebGL CTS, so it needs the setup for those suites. `cargo test -p yuzuko --lib --bins` runs only the unit tests of the `yuzuko` crate. Script tests use `cargo run -p yuzuko -- test`.

Canvas pixel tests expect the CPU renderer, so set `YUZUKO_CANVAS=cpu` for them.

CI runs the test suite on macOS 15 arm64, Windows Server 2025 x86_64, and Ubuntu 20.04 x86_64.

### WPT

```sh
cargo test -p yuzuko --test wpt
```

This starts the WPT server with Python 3.9 through 3.14. There is no `yuzuko wpt` subcommand.

Before the first run, add the `web-platform.test` names to the hosts file. `./wpt make-hosts-file`, run in `tests/wpt/suite`, prints them.

### WebGPU CTS

```sh
(cd tests/webgpu/suite && npm ci --ignore-scripts && npx grunt standalone)
cargo test -p yuzuko --test webgpu_cts
```

The first command compiles the CTS into `out/`. The test runs the CTS pin in `tests/webgpu/suite`. There is no `yuzuko cts` subcommand.

- The enrolled queries are `unittests:*` and the `webgpu:` subset in [spec.md](spec.md#webgpu-cts).
- `tests/webgpu/expectations/` holds one JSON file per leading query component.
- `YUZUKO_CTS_FILTER` runs one query in place of the enrolled queries.

### WebGL CTS

```sh
cargo test -p yuzuko --test webgl_cts
```

This runs the Khronos WebGL pin in `tests/webgl/suite`. There is no `yuzuko` subcommand for that suite.

- The enrolled files are listed in [spec.md](spec.md#webgl-cts).
- `tests/webgl/expectations/` holds one JSON file per leading directory, such as `conformance.json`.
- `YUZUKO_WEBGL_CTS_FILTER` selects paths that contain the filter.

## Release

The manual Release workflow builds the default release binary for every supported triple. It uploads those binaries and `yuzuko.d.ts` to the GitHub release for the tag. It can also publish `@yuzuko/cli`, the platform packages, `@yuzuko/types`, and `create-yuzuko`.
