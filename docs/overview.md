# Supported APIs

Yuzuko is a desktop JavaScript and TypeScript runtime built on rusty_v8. A script draws its own pixels and presents them in native windows. There is no WebView and no HTML document.

Web-standard and WinterTC APIs are properties of `globalThis`. APIs that belong to this runtime are properties of `Yuzuko`. `Yuzuko` is present on the main realm and in a dedicated worker in every build. There is no global `Window` constructor and no `window` binding.

The default build enables every feature on this page. `cargo build -p yuzuko --no-default-features` is the JavaScript runtime alone. `yuzuko package` copies the executable that invoked it, so a packaged application keeps that build's features. Supported targets are macOS arm64 and Intel, Windows x86_64, and Linux arm64 and x86_64.

This page introduces the APIs by feature. The type declarations are in [`yuzuko.d.ts`](../yuzuko.d.ts).

Normative behavior is [spec.md](spec.md). Intentional divergences from the web platform are [deviations.md](deviations.md).

## Where a name lives

`globalThis` is the execution realm. It inherits from `EventTarget`, and `self` is that same object. `window` is absent.

`onerror` and `onunhandledrejection` are delivered to `globalThis`. Pointer and key events go to the window that received them.

A dedicated worker runs on its own thread, in its own isolate. It receives the JavaScript runtime and the feature APIs that are not tied to an OS window: fetch, sockets, files, datagrams, TCP, the HTTP server, signals, child processes, foreign functions, Web Audio, WebCodecs, images, Canvas 2D on an `OffscreenCanvas`, fonts, WebGPU, and WebGL.

A worker has `requestAnimationFrame` and `cancelAnimationFrame`. It does not have `requestIdleCallback`, `Yuzuko.Window`, `Screen`, the application menu, tray, dock, dialog labels, clipboard, gamepad, screen Wake Lock, or the accessibility nodes.

An `AudioWorklet` processor realm has `Intl`, `AudioWorkletProcessor`, the processor `port`, `WorkletPerformance`, and a replaceable `performance`. `Yuzuko` and the feature APIs are not installed there.

A name from a feature that was not enabled is absent. An unimplemented method throws `NotSupportedError`.

- `image`, `canvas`, `webgpu`, `webgl`, `codec`, and `accessibility` enable `window`.
- `audio`, `fs`, `udp`, `tcp`, `http`, `signal`, `child`, and `ffi` do not enable `window`.
- `fetch` and `socket` are independent of each other.
- The `http` server enables neither `fetch` nor `tcp`.

## JavaScript runtime

These names are in every build.

Events and tasks: `Event`, `EventTarget`, `CustomEvent`, `ErrorEvent`, `PromiseRejectionEvent`, `DOMException`, `AbortController`, `AbortSignal`, `queueMicrotask`, `reportError`, and `structuredClone`.

Geometry: `DOMPoint`, `DOMPointReadOnly`, `DOMRect`, `DOMRectReadOnly`, `DOMQuad`, `DOMRectList`, `DOMMatrix`, and `DOMMatrixReadOnly`.

Time and text: `setTimeout`, `clearTimeout`, `setInterval`, `clearInterval`, `performance`, `console`, `atob`, `btoa`, `TextEncoder`, `TextDecoder`, `TextEncoderStream`, `TextDecoderStream`, `URL`, `URLSearchParams`, and `URLPattern`.

Bytes: `Blob`, `File`, `FormData`, streams, `CompressionStream`, and `DecompressionStream`. `crypto`, `CryptoKey`, and `SubtleCrypto` provide digests, signatures, encryption, key derivation, and the additional algorithms recorded in [deviations.md](deviations.md).

`MessageChannel` and dedicated workers are in every build. The main global has `postMessage`, which posts to that same realm. A dedicated worker's `postMessage` posts to its owner.

The main realm has `requestIdleCallback` and `cancelIdleCallback`. The main global has no `requestAnimationFrame`. A frame belongs to a window, or to a dedicated worker that draws into a transferred canvas.

`Intl` uses the full ICU locale data linked into this V8 build. `WebAssembly` includes streaming compilation, a direct `.wasm` import, `import source`, and `import defer`. `import source` of JavaScript or TypeScript yields a `ModuleSource` for `new Worker`. Text and bytes imports use `with { type: "text" }` and `with { type: "bytes" }`.

`navigator.userAgent` is `Yuzuko/<version>`. `navigator.hardwareConcurrency` is the number of logical processors available to the process, and it is at least 1. `navigator.language` is the first preferred language tag, and `navigator.languages` is a new frozen array of the operating-system list on each read.

`PerformanceObserver` reports these entry types:

- `"mark"` and `"measure"`: user timing from `performance.mark` and `performance.measure`.
- `"resource"`: resource timing from `fetch` and `XMLHttpRequest`.
- `"navigation"`: one entry, recorded on the first timeline read.
- `"event"`: event timing from trusted input events.

The application entry is an ES module. TypeScript types are replaced with spaces before V8 parses the module, so a stack trace has the positions of the `.ts` file. The runtime does not typecheck. `--transform-types`, on the command line or in `flags` of `yuzuko.json`, accepts `enum`, `namespace`, and parameter properties. Classic scripts run in a dedicated worker and in the REPL.

The Annex B `Object.prototype.__proto__` accessor is removed before user code runs. An object literal `{ __proto__: null }` still sets the prototype.

## Process

These members are in every build, on the main realm and in a dedicated worker:

- `Yuzuko.args`, `Yuzuko.env`, `Yuzuko.cwd`, `Yuzuko.chdir`, `Yuzuko.exit`
- `Yuzuko.execPath`, `Yuzuko.pid`, `Yuzuko.ppid`, `Yuzuko.version`, `Yuzuko.build`
- `Yuzuko.memoryUsage`, `Yuzuko.noColor`, `Yuzuko.refTimer`, `Yuzuko.unrefTimer`
- `Yuzuko.errors`, `Yuzuko.permissions`

What the main ones do:

- `args` holds the arguments after the entry. In a packaged application it holds the arguments the executable was given.
- `env` reads and writes the process environment.
- `cwd` and `chdir` read and set the process current directory.
- `exit(code)` ends the process with a status from 0 through 255.
- `execPath()` is the absolute path of this executable.
- `pid` and `ppid` are the ids of this process and its parent.
- `version` is `{ yuzuko, v8 }`.

`Yuzuko.build` reports this runtime's target triple. Its `os` is `darwin`, `linux`, or `windows`. Its `standalone` is `true` for a packaged application and `false` for `yuzuko run`, `yuzuko repl`, and `yuzuko test`.

## Permissions

The permission names are `read`, `write`, `net`, `env`, `run`, and `ffi`. A denied call throws `Yuzuko.errors.NotCapable`.

Permission flags before the entry grant or deny host access. `yuzuko run` asks on a terminal when a grant is missing, unless `--no-prompt` is set. `yuzuko repl` and `yuzuko test` never ask.

`permissions` in `yuzuko.json` supplies the grants for `yuzuko run` and for a packaged application. A packaged application that includes the object does not ask, and an omitted name is denied. A packaged application that omits the key allows every check.

## Windows and input

Feature: `window`.

`new Yuzuko.Window()` opens one native window. Startup does not open a window on its own.

The window is an `EventTarget`. Drawing happens on `window.surface`, a `Yuzuko.WindowSurface`, which has `getContext`, `convertToBlob`, and `transferToImageBitmap`. The surface is not an `OffscreenCanvas` and cannot be transferred.

`transferControlToOffscreen()` returns the `OffscreenCanvas` a worker draws. Each worker frame is copied into the window, which presents it on a later turn of the main event loop.

`getContext` returns a context for `"2d"`, `"webgl"`, `"webgl2"`, `"webgpu"`, and `"bitmaprenderer"` when the matching drawing feature is enabled.

Pointer events target the surface and propagate through the window. `pointerrawupdate` reports each move from the operating system, including while the pointer is locked.

Keyboard, IME composition, wheel, focus, blur, resize, and close target the window. IME stays off until `setImeAllowed(true)`. Focus and blur are `FocusEvent`s.

`requestPointerLock` and `requestFullscreen` belong to the surface. `matchMedia` follows that window's CSS size, `devicePixelRatio`, and a Media Queries Level 4 subset.

`navigator.keyboard.lock` on the main global reserves keys for the focused window. `getLayoutMap` returns that keyboard's unmodified layout, and `layoutchange` fires when the layout identity changes.

`screen` on a `Yuzuko.Window` is the monitor that window is on. `Screen` is a main-global interface and has no constructor.

`requestAnimationFrame` on a window runs at the refresh rate of that monitor. A Canvas 2D or `bitmaprenderer` change is also presented on the next event-loop turn. `surface.visibilityState` is `"visible"` or `"hidden"`, and `visibilitychange` fires on the surface.

The window can move, resize, show, hide, and stay above other windows. `innerWidth` and `innerHeight` are the viewport in CSS pixels. `outerWidth` and `outerHeight` include the title bar and borders.

`alert`, `confirm`, `prompt`, and `pickFiles` are modal dialogs for that window. `pickFiles` returns a promise, and the event loop keeps running while its dialog is open. `Yuzuko.setDialogLabels`, on the main realm, replaces the button labels the runtime draws.

`dragenter`, `dragover`, `dragleave`, and `drop` on `window.surface` carry dropped files as a `DataTransfer`. Wayland does not report file drops. Reading a dropped `File` does not check read permission.

`Yuzuko.Menu` and `Yuzuko.setMenu` install one application menu. A selection dispatches `menuclick`.

- `window.setContextMenu` stores the menu that a context click shows.
- `window.showContextMenu` opens a menu at a client point.
- On Linux, the application menu is a GTK menu bar and a context menu is a GTK popup.

On the main global, `navigator.getGamepads()` reports connected gamepads.

`vibrationActuator.playEffect` runs `"dual-rumble"` and `"trigger-rumble"` when the device can play that effect. `hand` is `"left"` or `"right"` for a Joy-Con and `""` otherwise. `pose` and `touches` are filled from motion and touch reports when the pad sends them.

`navigator.clipboard` reads and writes the clipboard types `ClipboardItem.supports` accepts, after a recent pointer or key press on the focused window.

`navigator.wakeLock.request("screen")` asks the operating system to keep the display awake.

`Yuzuko.Tray` is a status item. `Yuzuko.dock` sets the badge, Dock visibility, Dock menu, and attention request. Tooltip, template icons, and several Dock calls throw `NotSupportedError` on the platforms named in the spec.

`YUZUKO_HEADLESS=1`, and `yuzuko test`, skip OS window creation. The drawing buffer and animation frames still run.

## Images

Feature: `image`. It enables `window`.

`createImageBitmap`, `ImageBitmap`, and `ImageData` decode and store pixels. A `Blob` is recognized by its signature: JPEG, PNG, WebP, JPEG XL, AVIF, GIF, or BMP. AVIF is profiles 0–2 at 8, 10, and 12 bits, stored as unorm8 sRGB.

`createImageBitmap` uses the first frame of an animation. For an animated AVIF it uses the still primary item, or the first sequence sample when that item is absent.

The stored color space is `"srgb"` or `"display-p3"`. Samples are unorm8 or float16. Decoding runs off the event loop.

With `canvas`, an SVG signature becomes a resolution-independent picture. A `<text inline-size>` wraps in horizontal writing mode. Other SVG text uses the SVG 1.1 layout. A reference that is not a `data:` URL or a fragment rejects that image.

## Canvas 2D and fonts

Feature: `canvas`. It enables `image` and `window`.

The GPU rasterizer is vello_gpu and the CPU rasterizer is vello_cpu. `Yuzuko.canvasRenderer` is `"gpu"` or `"cpu"`, chosen once at process startup.

- When the GPU cannot produce a device, or vello_gpu cannot be created on it, the CPU renderer produces the pixels and they are still presented.
- `YUZUKO_CANVAS=cpu` or `YUZUKO_CANVAS=gpu` overrides the choice.
- `YUZUKO_SKIP_GPU=1` selects `"cpu"`.

The context draws paths, text, gradients, patterns, images, layers, filters, and shadows, and it supports the compositing operators listed in the spec. `lang` selects localized glyphs. `convertToBlob` encodes PNG, JPEG, WebP, and JPEG XL.

On a `display-p3` or `float16` canvas, `putImageData` and `drawImage` keep samples of the same format, within the precision in the spec. Path, text, and gradient paints are rasterized in sRGB unorm8.

`FontFace` is on `globalThis`. On the main global the set is `Yuzuko.fonts`, and `globalThis.fonts` is absent. A dedicated worker exposes its own set as `self.fonts` and `globalThis.fonts`.

A source is font bytes, one URL, or a CSS `src` list of `url()` and `local()`. A URL is loaded with `fetch`. The formats are TTF, OTF, WOFF, and WOFF2.

`queryLocalFonts` and `FontData` list installed faces. `sans-serif`, `serif`, and `monospace` draw through the operating-system UI fonts. SVG text uses those system fonts and an in-file `data:` `@font-face`. `Yuzuko.svgUseLoadedFonts`, default `false`, also uses faces that have finished `load()` in that realm's set.

## WebGPU

Feature: `webgpu`. It enables `image` and `window`.

`navigator.gpu` is a handwritten WebGPU subset on wgpu. The main realm uses one process device, which Canvas 2D shares when it renders on the GPU. A dedicated worker's `navigator.gpu` creates its own device on that worker's thread. Each window has its own swapchain.

The subset covers adapters and devices, canvas configuration, shaders, render and compute passes, render bundles, buffers, textures, samplers, query sets, and `copyExternalImageToTexture` from an `ImageBitmap`, an `ImageData`, an `OffscreenCanvas`, or a `VideoFrame`. A method outside that subset throws `NotSupportedError`.

`YUZUKO_SKIP_GPU=1` makes `requestAdapter()` resolve `null`. A WebGPU device stays on the thread that created it.

## WebGL

Feature: `webgl`. It enables `window`.

`getContext("webgl")` and `getContext("webgl2")` return a WebGL 1 or WebGL 2 context on `OffscreenCanvas` and on `window.surface`, including an `OffscreenCanvas` in a dedicated worker. The drawing buffer is read with `readPixels` and is presented on the window. `texImage2D` and `texSubImage2D` upload an `OffscreenCanvas`, a window surface, an `ImageData`, an `ImageBitmap`, or a `VideoFrame`.

Shaders are GLSL ES, rewritten and compiled with naga. WebGL 2 adds vertex arrays, instanced draws, uniform buffers, and 3D textures.

A WebGL method that the runtime does not implement is absent. In a build without `webgl`, `getContext("webgl")` and `getContext("webgl2")` return `null`.

## Web Audio

Feature: `audio`.

`AudioContext` and `OfflineAudioContext` are on `globalThis`. `decodeAudioData` decodes WAV, FLAC, MP3, Ogg Vorbis, and Ogg Opus in Rust.

The graph includes buffer, oscillator, and constant sources, gain, delay, biquad and IIR filters, a wave shaper, stereo and spatial panners, a convolver, a compressor, an analyser, channel split and merge, `AudioWorklet`, `MediaStreamAudioSourceNode`, and `MediaStreamAudioDestinationNode`.

`Yuzuko.audioOutputDevices()` returns a promise for the host output names that `sinkId` accepts. `AudioWorklet.addModule` loads the processor with `fetch`.

## Pictures and video

Feature: `codec`. It enables `image` and `window`.

`VideoDecoder`, `EncodedVideoChunk`, `VideoFrame`, `AudioDecoder`, `EncodedAudioChunk`, `AudioData`, and `ImageDecoder` are on `globalThis`.

### Video decoding

The video codecs are H.264 (`avc1` and `avc3`, hardware only), AV1 (`av01`, profiles 0–2 at 8, 10, and 12 bits), and VP9 (`vp09`).

H.264 uses VideoToolbox on Darwin, Direct3D 11 on Windows, and VA-API on Linux.

AV1 uses a hardware decoder for profile 0 at 8-bit or 10-bit 4:2:0 when it accepts the configuration, and rav1d otherwise:

- VideoToolbox on Darwin.
- The Media Foundation transform on Windows.
- VA-API on Linux, when `VAProfileAV1Profile0` is present.

VP9 supports profiles 0–3 at 8, 10, and 12 bits when the chroma subsampling matches the profile. The platform hardware decoder handles profile 0 at 8-bit 4:2:0 and profile 2 at 10-bit 4:2:0 when it accepts the configuration. rusty_vp9 decodes everything else.

`prefer-software` selects rav1d for AV1 and rusty_vp9 for VP9.

A `VideoFrame` can be drawn with `drawImage`, `createImageBitmap`, or `copyExternalImageToTexture`.

### Audio decoding

`AudioDecoder` decodes Opus (`opus`) and Vorbis (`vorbis`) on every target. It decodes AAC (`mp4a`) through AudioToolbox on Darwin and the Media Foundation AAC transform on Windows. Linux does not decode AAC.

An unsupported codec string closes the decoder and reports `NotSupportedError` to `error`.

### Image decoding

`ImageDecoder` returns every frame of an animated PNG, WebP, JPEG XL, or GIF. It decodes BMP and JPEG as one still frame, and decodes still and progressive animated AVIF at profiles 0–2 and 8, 10, and 12 bits. It does not play an animation by itself.

`preferAnimation` selects the animated track when the file has both a still primary and a sequence.

### Demuxing

`Yuzuko.demux` reads a progressive or fragmented MP4 file, or a WebM or Matroska file, into a `Yuzuko.Demuxer`. It does not decode or present the samples.

With `fs`, the input can also be a `Yuzuko.FsFile`. Fast Start MP4 and WebM or Matroska are indexed by random access, and any other file is copied.

`getDecoderConfig` does not copy a sample. `read` copies one sample when the consumer reads it, and `seek` copies one sample.

An MP4 file returns H.264, AV1, and AAC. A WebM or Matroska file returns VP9, AV1, Opus, and Vorbis.

## HTTP client

Feature: `fetch`.

`fetch` and `XMLHttpRequest` load `file:`, `blob:`, `data:`, `http:`, and `https:`. A `file:` URL stays under the entry module's directory. The feature also installs `Headers`, `Request`, `Response`, `caches`, and `EventSource`.

For `https:`:

- HTTP/3 is used when a DNS HTTPS record or an earlier `Alt-Svc` header offers `h3` and the net permission grants that host and port.
- When an address does not connect, the next permitted address is tried.
- The `ech` value of the DNS record is used when the runtime can use it.
- A record that offers `h2` or `http/1.1` sets the host and port of the TCP connection.

HTTP/3 requests to the same server share one QUIC connection, including with `WebTransport`. `http:` stays HTTP/1.1.

The client does not enforce CORS or forbidden headers. `EventSource` reads an `http:` or `https:` event stream.

## Sockets

Feature: `socket`.

`WebSocket` and `WebSocketStream` open `ws:` and `wss:`. The `WebSocket` constructor accepts `targetAddressSpace` of `loopback`, `local`, or `public`, and the connected address has to fall in that space. `WebSocketStream` exposes the socket as streams, and its binary chunks are `Uint8Array` values.

`WebTransport` opens an `https` session over HTTP/3, with datagrams and unidirectional and bidirectional streams.

## Files

Feature: `fs`.

File-system methods live on `Yuzuko` in the main realm and in a dedicated worker: `open`, `create`, `readFile`, `readTextFile`, `writeFile`, `writeTextFile`, `mkdir`, `remove`, `rename`, `stat`, `lstat`, `readDir`, `copyFile`, `realPath`, `truncate`, `makeTempDir`, `makeTempFile`, `chmod`, `chown`, `link`, `symlink`, `readLink`, `utime`, and `watchFs`. Each of those except `watchFs` has a synchronous twin. `umask` is synchronous.

`Yuzuko.file` and `Yuzuko.fileSync` return a `File` for a path, which is read only when its bytes are asked for.

`Yuzuko.FsFile` is the open descriptor, with reads, writes, seeks, locks, terminal mode, and `readable` and `writable` streams. `Yuzuko.FsWatcher` reports directory changes. Failures throw the classes on `Yuzuko.errors`.

A relative path is joined to the process current directory before the permission check, and that absolute path is opened. Each call checks the read or write permission before the operating-system call. A packaged application can read its bundle and cannot modify it. `file:` fetch stays inside the entry directory and does not use this feature.

## Datagrams

Feature: `udp`.

`Yuzuko.listenDatagram` binds a UDP socket and returns a `Yuzuko.Datagram`. The bind hostname is an IP address or `localhost`, and a DNS name is rejected.

- `send` and `receive` each move one datagram.
- `connect` stores a default peer.
- `setBroadcast` sets `SO_BROADCAST`.
- `joinMulticast` and `leaveMulticast` join or leave a group.
- `reusePort: true` sets `SO_REUSEPORT` before the bind on macOS and Linux.

## TCP

Feature: `tcp`.

`Yuzuko.listenTcp` returns a `Yuzuko.TcpListener`, and its `accept` resolves a `Yuzuko.TcpConn`. `Yuzuko.connectTcp` opens a connection. `read` and `write` copy bytes.

- The `listenTcp` hostname is an IP address or `localhost`, and a DNS name is rejected. `connectTcp` also accepts a DNS name.
- `reusePort: true` sets `SO_REUSEPORT` before the bind on macOS and Linux.
- A `TcpConn` is plain TCP. `Yuzuko.connectTls` opens a TLS connection and `Yuzuko.startTls` upgrades an open `TcpConn`. Both resolve a `Yuzuko.TlsConn`.

`Yuzuko.resolveDns`, installed with `tcp` or `udp`, looks up DNS records.

## HTTP server

Feature: `http`.

`Yuzuko.listenHttp` returns a `Yuzuko.HttpServer` for HTTP/1.0, HTTP/1.1, and HTTP/2.

The `tls` option takes a PEM certificate chain and private key. A connection that negotiates `h2` through ALPN, or starts with the cleartext HTTP/2 preface, carries one HTTP/2 request.

`accept` resolves a `Yuzuko.HttpRequest` with `method`, `url`, and `body`. `respond` writes the response, with any headers the caller passes, and closes the connection.

`reusePort: true` sets `SO_REUSEPORT` before the bind on macOS and Linux. This feature does not install the HTTP client or the TCP types.

## Signals

Feature: `signal`.

`Yuzuko.addSignalListener` and `Yuzuko.removeSignalListener` catch the Unix signals in the spec, including `SIGINT` and `SIGTERM`. The first listener replaces that signal's default terminate action. On Windows only `SIGINT` (Ctrl+C) and `SIGTERM` (Ctrl+Break) can be caught. A listener does not keep the process alive.

## Child processes

Feature: `child`.

`Yuzuko.spawn` starts a program without a shell and returns a `Yuzuko.Child`. Standard input defaults to closed. Standard output and standard error default to collected output, each up to 1048576 bytes. `"piped"` exposes those streams as web streams.

`clearEnv` starts from an empty environment. `uid` and `gid` are Unix ids. An `AbortSignal` can abort the child.

`output` and `status` report how the process ends, and `kill` signals it. On Unix, `kill()` sends `SIGKILL` and `kill(signal)` can send another signal. On Windows, `kill()` terminates the process.

## Foreign functions

Feature: `ffi`.

`Yuzuko.dlopen` loads a shared library and returns a `Yuzuko.Library`. Each symbol is one `extern "C"` function. Parameters are `"i32"`, `"f64"`, `"pointer"`, `"buffer"`, or `"cstring"`, in the combinations the spec allows.

- The loader is `dlopen` on Unix.
- On Windows a bare name is `LoadLibraryW`, and a path is `LoadLibraryExW` of the absolute file.
- A name with no path separator is allowed only when `ffi` is granted as a whole.
- A buffer or C-string pointer is valid only for that call.

## Accessibility

Feature: `accessibility`. It enables `window`. The names are installed on the main realm only.

`Yuzuko.AccessibleNode` is a virtual accessibility node. `surface.attachAccessibleRoot()` attaches one tree to that window, and `appendChild` builds it. Assistive-technology actions arrive as events on the node.

The published tree is an AccessKit tree: `accesskit_macos` on macOS, UI Automation through `accesskit_windows` on Windows, and AT-SPI through `accesskit_unix` on Linux. `window.getComputedAccessibleNode` reads one published node as a `Yuzuko.ComputedAccessibleNode`.

## Packaging and updates

`yuzuko package` reads `yuzuko.json` or `yuzuko.jsonc` and writes an application that starts from a double click. macOS output is an ad-hoc-signed `.app`. Windows and Linux outputs are directories that carry an application id and an icon. The bundle contains the `yuzuko` executable that ran the command, the module graph, and the assets listed in the config.

`Yuzuko.appVersion` is the packaged manifest version, or `null` during `yuzuko run`, `yuzuko repl`, and `yuzuko test`.

`Yuzuko.autoUpdate({ url, publicKey })` reads `{url}/feed.json` and stages a signed newer payload. `url` is an absolute `http:` or `https:` URL, or a `URL`. `publicKey` is standard base64 of the Ed25519 public key.

The next launch verifies the staged update with the key stored beside it, replaces the `app/` tree, and leaves the executable and icons in place. A later version of the application can pass a different key and a different URL.

`Yuzuko.appVersion` and `Yuzuko.autoUpdate` are on the main global and absent in a dedicated worker.

## Commands

### Running and testing programs

- `yuzuko run` evaluates an ES module.
- `yuzuko run --watch` restarts that module in a new realm when a loaded file changes.
- `yuzuko run --watch-hmr` re-evaluates a changed module and the modules that statically import it, in the same realm.
- `yuzuko test` runs the tests registered with `Yuzuko.test`. That function exists only in this command.
- `yuzuko repl`, and `yuzuko` with no command, evaluate classic-script chunks from the terminal.

Under `--watch-hmr`, a `Yuzuko.Window` or playing `AudioContext` created by a module that is not re-evaluated stays. A window or context created by a re-evaluated module is closed unless the new evaluation replaces it or it is still reachable from `globalThis`.

### npm packages and project templates

`@yuzuko/cli` requires Node.js 22 or newer and runs the executable from its `@yuzuko/cli-*` optional dependency. `@yuzuko/types` publishes the repository's `yuzuko.d.ts`.

`npm create yuzuko` runs `create-yuzuko`. In a terminal, it asks for a missing project name or template (Canvas 2D, WebGL, WebGPU, Three.js, or PixiJS). `--template` selects one without asking.

Each template creates the window in `src/window.ts`, draws one frame from `main.ts` with `requestAnimationFrame`, and depends on TypeScript 7.1.2.

`npm start` runs `main.ts`. `npm run dev` runs it with `--watch-hmr`, so saving `main.ts` redraws and leaves the window in place.

The programs in [`examples/`](../examples/) open a window and draw on its surface.

## OpenTelemetry

Feature: `otel`. It does not enable a window, `fetch`, or `http`.

There is no `Yuzuko.telemetry`. Export starts when `OTEL_YUZUKO` is `true`, `1`, or `yes`. The default export is OTLP HTTP protobuf to `http://localhost:4318`. `OTEL_EXPORTER_OTLP_PROTOCOL=console` prints spans, logs, and metrics on stderr.

`http:` and `https:` `fetch` calls and `Yuzuko.listenHttp` requests are traced when those features are also enabled. `console` lines are exported with the active span. While export is on, the realm registers the globals that an installed `@opentelemetry/api` and `@opentelemetry/api-logs` delegate to.

Unless the metrics exporter is `none`, each metrics export also records V8 heap, garbage-collection, and referenced-timer metrics. The exporter does not check the net permission.

`YUZUKO_AUDIT_PERMISSIONS` records each permission check as a log or as a JSONL file. A rejected evaluation and an unhandled rejection that fails the process are exported as logs.

There is no gRPC exporter and no cron instrumentation. A dedicated worker copies the parent's trace context at `new Worker()`.

## Out of scope

- A WebView, CEF, an HTML parser, CSS, a DOM tree, `document`, and `HTMLCanvasElement`.
- WebRTC and WebXR.
- Node compatibility, an npm client, `node:` builtins, CommonJS evaluation, and JSX.
- `navigator.permissions`, and prompts for clipboard, geolocation, notifications, and MIDI.
- `HTMLVideoElement`, a media presentation clock, and video or audio encoders.
- Shared workers, service workers, and worklets other than `AudioWorklet`.
- CSS `@font-face`.
