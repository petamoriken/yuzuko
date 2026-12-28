# Agents

Implementation contract for Yuzuko. The product spec is `docs/spec.md`. Intentional specification divergences are `docs/deviations.md`. Read all three before implementing. Update `docs/spec.md` before changing the specification. `docs/overview.md` introduces the supported APIs by feature and is not a specification.

## Invariants

- Build the runtime on rusty_v8 (the `v8` crate). Do not depend on `deno` or `deno_core`.
- Do not add a WebView, CEF, an HTML parser, or a DOM tree.
- `getContext` returns a context only for `"2d"`, `"webgl"`, `"webgl2"`, `"webgpu"`, and `"bitmaprenderer"`. `"webgl"` and `"webgl2"` are present when the runtime is built with `webgl`, and return `null` otherwise.
- An unimplemented web API must not succeed as a no-op. An unimplemented method throws `NotSupportedError`. An unimplemented global is absent.
- Do not panic on user input or file bytes. Catch a decoder panic with `catch_unwind` and throw `InvalidStateError`.
- Record behavior that differs from a specification in `docs/deviations.md` in the same change. Add an entry under the section for that area.

## Where APIs live

Web-standard and WinterTC APIs go on `globalThis`. Everything else goes on `Yuzuko`. The `Yuzuko` object is present on the main realm and in a dedicated worker in every build. Do not add a global `Window` constructor. Do not install `window` as an alias of `globalThis`.

The main global has no `requestAnimationFrame`. Every build has `requestIdleCallback`, `cancelIdleCallback`, and `AbortController`. A dedicated worker has `requestAnimationFrame` and `cancelAnimationFrame`, and does not have `requestIdleCallback`.

These names follow the Cargo feature:

- `EventSource` is present with `fetch`, including in a dedicated worker.
- `WebSocket` and `WebSocketStream` are present with `socket`, including in a dedicated worker. `WebSocket` accepts `targetAddressSpace` of `loopback`, `local`, or `public`.
- `VideoDecoder`, `EncodedVideoChunk`, `VideoFrame`, `AudioDecoder`, `EncodedAudioChunk`, and `AudioData` are present with `codec`.
- With `otel`, while `OTEL_YUZUKO` enables export, the realm registers the OpenTelemetry JavaScript globals. Without that variable they are not set. There is no `Yuzuko.telemetry`. An `AudioWorklet` processor realm does not receive the globals. The exporter does not check the net permission.

The full matrix is Build features in `docs/spec.md`. A name from a feature that was not enabled is absent on the main realm and in a dedicated worker.

## Windows and threads

A window is `new Yuzuko.Window()`. It is an `EventTarget`. Drawing happens on `window.surface`, a `Yuzuko.WindowSurface`. That surface is not an `OffscreenCanvas` and cannot be transferred. `transferControlToOffscreen()` returns the `OffscreenCanvas` a worker draws. Presenting happens in that window's rendering update.

`window.surface.visibilityState` is `"visible"` or `"hidden"`, and `visibilitychange` fires on the surface. OS focus dispatches `focus` and `blur` as `FocusEvent`s on the window. Pointer events target `window.surface` and propagate through the window. `window.matchMedia` tracks that window's CSS size, `devicePixelRatio`, and a Media Queries Level 4 subset.

A dedicated worker runs on its own thread and enters only its own V8 isolate. winit stays on the main thread. A device is used from the thread that created it. Compiling a pipeline is the exception: it may run on the job pool, which pushes and pops its own error scopes there. Post other background completions to a task queue and wake that realm's event loop.

## How to proceed

Supported targets are the five triples in `docs/spec.md`. Write window, GPU, and input code through winit and wgpu. Do not hide a shared feature behind `target_os = "macos"`.

Do not add an API outside the requested scope. Public API names are fixed by the execution model in `docs/spec.md`. Do not add a second window type beside `Yuzuko.Window`.

On the main global, `Yuzuko.fonts` is the `FontFaceSet` when the runtime is built with `canvas`, and `globalThis.fonts` is absent. A dedicated worker exposes the same kind of set as `self.fonts` and `globalThis.fonts`.

The codecs are hardware H.264 (`avc1` and `avc3`), AV1 (`av01`, profiles 0–2 at 8, 10, and 12 bits; the platform hardware decoder for profile 0 at 8-bit or 10-bit 4:2:0 when it accepts the configuration, otherwise rav1d), VP9 (`vp09`, profiles 0–3 at 8, 10, and 12 bits when the chroma subsampling matches the profile; the platform hardware decoder for profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0 when it accepts the configuration, otherwise rusty_vp9), AAC (`mp4a`), Opus (`opus`, one or two channels), and Vorbis (`vorbis`). AAC is decoded by AudioToolbox on Darwin and by the Media Foundation AAC transform on Windows. Linux has no platform AAC decoder, so AAC is not decoded there. There is no software AAC decoder. Other codecs are not decoded. There is no `HTMLVideoElement`. `Yuzuko.demux` reads a progressive or fragmented MP4 file, or a WebM or Matroska file, into a `Yuzuko.Demuxer`. With `fs`, a branded `FsFile` is indexed by random access for Fast Start MP4 and for WebM or Matroska, and is otherwise copied. `read` copies one sample when the consumer reads it, and `seek` copies one sample. An MP4 file returns H.264, AV1, and AAC. A WebM or Matroska file returns VP9, AV1, Opus, and Vorbis. It does not advance frames.

A change to the JavaScript surface updates `yuzuko.d.ts` in the same change. That file is for programs that run on this runtime. `Yuzuko.__test` is declared in `ambient.d.ts` for tests and examples in this repository, and is absent from `yuzuko.d.ts`. ECMAScript types stay in TypeScript's lib; do not declare them here. A name that `@types/web` also declares follows that declaration and its doc comment. `@types/web` is the published form of `lib.dom.d.ts`. Keep the description, each `@deprecated` tag, and the MDN link. Copy that description as written. Do not add a description when the reference comment is only an MDN link, and do not restate the web specification in a custom essay.

A Yuzuko difference is a later paragraph, or a `@throws`, `@param`, `@defaultValue`, or `@example` tag. It describes what a caller observes. Do not document the host: a crate, a brand check, a lock, or a pristine realm. The same rule covers a name that exists only on `Yuzuko`. When a member can throw `NotSupportedError`, the comment includes `@throws`. When an exception depends on the operating system, the comment names the platform and the condition. A web-standard interface, member, or function keeps an MDN link in the form used by [TypeScript-DOM-lib-generator](https://github.com/microsoft/TypeScript-DOM-lib-generator): a blank line, then `[MDN Reference](https://developer.mozilla.org/docs/Web/API/...)`. The URL may name the same member on the interface that declares it. A name that exists only on `Yuzuko` has no `lib.dom` description; that comment documents the API for a caller. Overloads keep the doc comment on the first signature. A later signature's comment replaces the first, so a later note repeats the standard text and then adds the extra paragraph. `node tools/types/lint-web-types.mjs` checks these comments against the pinned `@types/web`.

## Repository

```text
AGENTS.md                 implementation contract
docs/overview.md          feature introduction; not a specification
docs/spec.md              product spec
docs/development.md       building and testing the runtime
docs/deviations.md        divergences from the web platform
yuzuko.d.ts               TypeScript surface
ambient.d.ts              test and example types, including Yuzuko.__test
crates/yuzuko/            CLI
crates/yuzuko_core/       isolate, event loop, modules, extensions
crates/yuzuko_dom/
crates/yuzuko_winter/
crates/yuzuko_window/
crates/yuzuko_image/
crates/yuzuko_canvas/
crates/yuzuko_webgpu/
crates/yuzuko_webgl/
crates/yuzuko_audio/
crates/yuzuko_codec/
crates/yuzuko_otel/       OpenTelemetry pipeline and OTLP export
crates/yuzuko_macros/     #[op] host bindings
examples/
package.json              npm workspaces for tools/types and tests/otel
tools/types/              yuzuko.d.ts follow-up and test typecheck
tests/                    first-party programs, grouped by area
tests/fixtures/           images, media, audio, webcodecs, and canvas bytes
tests/fonts/              fonts the canvas tests load
tests/workers/            dedicated-worker scripts shared by those programs
tests/otel/               OpenTelemetry programs and their npm workspace
tests/wpt/suite/          web-platform-tests submodule
tests/wpt/expectations/
tests/webgpu/suite/       gpuweb/cts submodule
tests/webgpu/expectations/
tests/webgl/suite/        Khronos WebGL sdk/tests submodule
tests/webgl/expectations/
```

Feature crates depend on `yuzuko_core`. `yuzuko_core` does not depend on winit or wgpu. The binary calls each crate's `install`. The runtime crates are `yuzuko`, `yuzuko_core`, `yuzuko_dom`, `yuzuko_winter`, `yuzuko_window`, `yuzuko_image`, `yuzuko_canvas`, `yuzuko_webgpu`, `yuzuko_webgl`, `yuzuko_audio`, `yuzuko_codec`, and `yuzuko_otel`. `yuzuko_macros` is the binding macro and is not a runtime crate.

Identifiers, comments, commit messages, JavaScript exception messages, and docs are English.

People read `docs/` too. Keep one topic in a paragraph of at most four sentences. Put parallel facts, such as methods or error cases, in a list with one item per line. Add a subheading, unique within the file, where a section changes topic. In `docs/deviations.md`, each entry is a `###` heading under its area, not a table row. The table of observed operating-system differences is the exception.

## Bindings

- Host functions that take and return plain values use `#[op]` from `yuzuko_macros`. The macro converts arguments and the return value. `Err(OpError)` becomes a `TypeError`, a `RangeError`, or a `DOMException`. Throw `DOMException` with the constructor captured for the realm, not with a lookup of `globalThis.DOMException`.
- A host class is an inherent `#[op] impl` of a `v8::cppgc::GarbageCollected` struct. `#[constructor]` returns `Self`. Methods and accessors take `&self` and mutate through interior mutability. `#[static_method]`, `#[getter]`, `#[setter]`, and `#[rename("name")]` map onto the prototype or constructor. `#[op(inherit = Parent)]` sets the prototype parent and requires `#[repr(C)]` with a first field named `base`. `#[this]` passes the JavaScript receiver when it is not the cppgc object, which is how `globalThis` uses `EventTarget`. `#[construct_hook]` runs after the instance is wrapped. `Type::install` defines the constructor on `globalThis` as non-enumerable. `instanceof` follows that template chain.
- Embedded JavaScript closes over the intrinsics it needs while the realm is still pristine. Do not look those methods up again when the callback runs. Public prototypes stay extensible.
- A host decision does not trust a value the user can replace. Do not recognize an object with `instanceof`, `Symbol.hasInstance`, or a prototype walk. `Object.prototype.isPrototypeOf` captured at realm install is not a brand check.
- An ECMAScript built-in is recognized by its internal slot. While the realm is still pristine, capture the method or accessor from the intrinsic prototype with `get_real_named_property`, not a live `[[Get]]`, and call that function later. A throw means the slot is absent. A later replacement of the accessor, and an own property of the same name, are not observed.
- A host object is branded with `v8::Private::for_api`. The name is `std::any::type_name` of the Rust type, which keeps the isolate-wide private-symbol namespace qualified. `wrap_receiver` stamps that private, and stamps each `#[op(inherit)]` base, including on the receiver of a JavaScript subclass that called the host constructor. The brand check is `HasPrivate` through `brand::has` or `brand::of`. JavaScript cannot read, write, or copy that private. `host_ref` borrows the cppgc value; it is not the brand check.
- An accessor the host reads for its own bookkeeping is captured the same way at realm install and called later. Do not look it up again. Specified `ToString` and `ToNumber` at the web API boundary still run user hooks.
- Create an own data property on a host-made ordinary object with `v8::Object::create_data_property`. That covers a dictionary, a `toJSON` result, an iterator result, a constructor options object, a property descriptor, and a record the host later reads. `Object::set` and `Object::set_index` perform `[[Set]]`, so an accessor on `Object.prototype` or `Array.prototype` runs and the own property may not be created. A key supplied by the caller, including `__proto__`, uses `create_data_property` or `define_own_property`. `Object::set` remains correct when the specification says `[[Set]]`, when the property is installed on `globalThis`, `Yuzuko`, or a prototype during realm initialization, and for a function's `.length`. `v8::Map::set` stores a map entry. `js::set_value`, `js::set_function`, and `install_host_function` perform that install-time `[[Set]]`; do not use them to fill an object created after user code can run.
- A conversion the specification defines as `ToString` or `ToNumber` still uses that conversion, so a user `toString` or `valueOf` hook runs at the web API boundary. Internal bookkeeping does not go back through `globalThis` or a prototype.
- A cppgc struct uses `#[derive(yuzuko_macros::Collected)]`, and a struct or enum it traces implements `yuzuko_core::trace::Trace`. Do not write `GarbageCollected` by hand. `#[trace(skip)]` is for a field that holds no traced handle; on a field with a `v8::Global` it states that the handle is a strong root.
- A stream state struct uses `#[derive(yuzuko_macros::Handles)]`, and a table of such states is declared in `handle_tables!`. A `v8::Global` field says `#[handle(slot)]`, when `gc::park` lists it, or `#[handle(strong)]`.
- A new class needs a row in `tests/leaks/every_class_test.ts`.
- Host objects use cppgc. Build the prototype chain so `instanceof` matches the specification.
- `globalThis` inherits from `EventTarget` and is the execution realm, not a window. Deliver input events to `Yuzuko.Window`. Entries are ES modules only.
- Do not build an IDL compiler. WebGPU is a handwritten subset in `yuzuko_webgpu`. WebGL is a handwritten subset in `yuzuko_webgl`. Generating every interface would publish methods that must throw `NotSupportedError`.
- V8 returns no handle while `terminate()` or `Yuzuko.exit` is ending the script. Create a resolver or a function with `yuzuko_core::op`: `resolver`, `function`, and `build` when the host cannot go on without it, and the `try_` forms when it can return. `clippy.toml` refuses the V8 calls.
- Do not `unwrap` across a callback boundary. Map failure to `TypeError`, `RangeError`, or `DOMException`.
- Call an extension's `install` once, during isolate initialization.

## Tests

A behavior change includes its test in the same change.

- Web-platform behavior is an upstream WPT file under `tests/wpt/suite`, run with `cargo test -p yuzuko --test wpt`. There is no `yuzuko wpt` subcommand. Update `tests/wpt/expectations` in the same change when results change, including newly passing subtests.
- WebGPU conformance is the upstream gpuweb/cts pin at `tests/webgpu/suite`, run with `cargo test -p yuzuko --test webgpu_cts`. There is no `yuzuko cts` subcommand. Build `out/` with `npm ci --ignore-scripts` and `npx grunt standalone` in that directory before the cargo test. Update `tests/webgpu/expectations` in the same change when results change, including newly passing cases. Do not copy CTS cases into the repository.
- WebGL conformance is the upstream Khronos `sdk/tests` pin at `tests/webgl/suite` (`conformance` and `conformance2`, not `conformance-suites`), run with `cargo test -p yuzuko --test webgl_cts`. There is no `yuzuko` subcommand for that suite. Update `tests/webgl/expectations` in the same change when results change, including newly passing files. Do not copy those cases into the repository.
- Behavior WPT does not cover is a `Yuzuko.test` in a `*_test.js`, `*.test.js`, `*_test.ts`, or `*.test.ts` file, run with `yuzuko test`. `Yuzuko.test` exists only in that command. Those programs live in a directory named for the area they cover. A program that loads bytes with `file:` fetch from `tests/fixtures`, `tests/fonts`, or `tests/wpt` is an entry directly in `tests/`, so that URL stays under the entry module's directory. `FontFace` sources that are URLs and `AudioWorklet.addModule` use that fetch. `tests/worker_test.ts` is also an entry in `tests/`: its worker fetches `tests/fonts`, and `new Worker(undefined)` loads the sibling file `tests/undefined`. `tests/workers`, `tests/fixtures`, and `tests/fonts` are shared. Module fixtures stay in `tests/defer`, `tests/source`, `tests/text_bytes`, and `tests/wasm`. Do not put a first-party test under `tests/wpt`, `tests/webgpu`, or `tests/webgl`.
- Resolve imports with `oxc_resolver` and erase TypeScript in place with `loader/strip.rs`, which must not move a line or a column. `oxc_transformer` runs only under `--transform-types`, for a module that has runtime TypeScript syntax. Do not shell out to `tsc`, and do not typecheck during `run` or `test`. Type errors in the root `tsconfig.json` program are `node tools/types/lint-types.mjs`. `node tools/types/lint-web-types.mjs` compares `yuzuko.d.ts` with the pinned `@types/web` and `@webgpu/types`, including doc comments against `@types/web`.
- Do not copy WPT cases into the repository.
- Pixel comparisons for Canvas 2D use the vello CPU renderer. GPU present is a smoke test. Canvas 2D must fall back to the CPU when the GPU fails.
- Pin a new divergence with a test and add it to `docs/deviations.md`.
- `npm run fmt` formats TypeScript, JavaScript, and declaration files with dprint. The Format job runs `npm run fmt:check`. Do not sort imports. `tests/wpt/suite`, `tests/webgpu/suite`, `tests/webgl/suite`, and the syntax-error fixtures stay excluded.
