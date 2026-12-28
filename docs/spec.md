# Yuzuko

Desktop JavaScript runtime built on rusty_v8. It has no WebView and no HTML document. Scripts draw their own pixels and present them in native windows.

The default Cargo features include every surface below. Build features lists the JavaScript runtime that remains when no feature is enabled.

[overview.md](overview.md) introduces those surfaces by feature. This file is the product spec. The implementation contract is `AGENTS.md` at the repository root. Intentional divergences from the web platform live in [deviations.md](deviations.md).

## Contents

**Runtime**

- [Product](#product)
- [Platforms](#platforms)
- [Out of scope](#out-of-scope)
- [Build features](#build-features)
- [Namespaces](#namespaces)
- [Process](#process)
- [Permissions](#permissions)

**Windows and input**

- [Execution model](#execution-model)
  - [Dialog labels](#dialog-labels)
  - [File picker](#file-picker)
  - [File drop](#file-drop)
  - [Frame order](#frame-order)
  - [Headless mode](#headless-mode)
- [Input](#input)
  - [Keyboard and IME](#keyboard-and-ime)
  - [Keyboard lock](#keyboard-lock)
- [Gamepad](#gamepad)
- [Clipboard](#clipboard)
- [Screen Wake Lock](#screen-wake-lock)
- [Menu bar](#menu-bar)
- [Context menu](#context-menu)
- [Tray and dock](#tray-and-dock)

**Drawing**

- [Images](#images)
- [Resource fetching](#resource-fetching)
- [OffscreenCanvas](#offscreencanvas)
  - [Canvas 2D](#canvas-2d)
  - [WebGPU](#webgpu)
- [FontFace](#fontface)

**Media**

- [Web Audio](#web-audio)
- [WebCodecs](#webcodecs)
- [Workers](#workers)

**Web platform**

- [WinterTC](#wintertc)
- [Internationalization](#internationalization)
- [Server messages](#server-messages)

**Accessibility**

- [Virtual accessibility nodes](#virtual-accessibility-nodes)
- [Computed accessibility tree](#computed-accessibility-tree)

**Host services**

- [File system](#file-system)
- [Datagrams](#datagrams)
- [TCP](#tcp)
- [DNS](#dns)
- [TLS](#tls)
- [Socket errors](#socket-errors)
- [HTTP](#http)
- [Signals](#signals)
- [Child processes](#child-processes)
- [Foreign functions](#foreign-functions)

**Modules, console, and tests**

- [Modules](#modules)
  - [WebAssembly modules](#webassembly-modules)
  - [Text and bytes modules](#text-and-bytes-modules)
  - [Deferred evaluation](#deferred-evaluation)
- [Console](#console)
- [OpenTelemetry](#opentelemetry)
- [CLI](#cli)
- [Tests](#tests)
  - [Yuzuko.test](#yuzukotest)
  - [WPT](#wpt)
  - [WebGPU CTS](#webgpu-cts)
  - [WebGL CTS](#webgl-cts)

**Packaging**

- [Packaging](#packaging)
- [Automatic updates](#automatic-updates)
- [Distribution](#distribution)

**Implementation**

- [Architecture](#architecture)
- [Risks](#risks)

## Product

`yuzuko run game.ts` or `yuzuko run game.js` evaluates an ES module in V8. TypeScript types are erased before V8 parses it. Startup does not open a window. Each `new Yuzuko.Window()` opens one native window.

Standard APIs live on `globalThis`. APIs that are in neither the web platform nor WinterTC live on `Yuzuko`. There is no global `Window` constructor and no `window` binding.

The runtime provides:

- Multiple `Yuzuko.Window` objects. Each is an input `EventTarget`. Its `surface` is the `Yuzuko.WindowSurface` presented on screen.
- Pointer events delivered to that surface, and wheel, keyboard, and IME composition events delivered to the window. IME is off by default.
- `createImageBitmap` for JPEG, PNG, WebP, JPEG XL, GIF, BMP, and AVIF, and for SVG when Canvas 2D is enabled.
- Canvas 2D on the GPU through vello_gpu when the environment can use it, and on the CPU through vello_cpu otherwise. WebGPU uses the process wgpu device.
- Presenting that surface when its Canvas 2D or `bitmaprenderer` contents change, and at the end of a due `requestAnimationFrame` callback.
- The WinterTC Minimum Common API (the ECMA-429 2025 snapshot; the draft is dated 31 July 2026), as specified below.
- ECMA-402 `Intl` with the full ICU locale data linked into this V8 build.
- Dedicated workers in every build. Web Audio when the runtime is built with `audio`. H.264, AV1, VP9, AAC, Opus, and Vorbis decoding when it is built with `codec`. Packaging and automatic updates are part of the CLI.
- `Yuzuko` file-system methods when the runtime is built with the `fs` feature.

## Platforms

The supported targets are:

| Triple | OS | Architecture |
| --- | --- | --- |
| `aarch64-apple-darwin` | macOS | arm64 |
| `x86_64-apple-darwin` | macOS | Intel |
| `x86_64-pc-windows-msvc` | Windows | x86_64 |
| `aarch64-unknown-linux-gnu` | Linux | arm64 |
| `x86_64-unknown-linux-gnu` | Linux | x86_64 |

Window, GPU, and input code uses winit and wgpu so every target stays reachable. A shared feature is not implemented behind `target_os = "macos"` alone. An OS-specific gap, such as an IME or Display P3 surface difference, is a row in `docs/deviations.md` with the OS name.

## Out of scope

Do not add these as a side effect. Update this section before adding one.

- WebView, CEF, an HTML parser, CSS, a DOM tree, `document`, `HTMLCanvasElement`, and navigation
- Node compatibility, an npm client, `node:` builtins, CommonJS evaluation, and JSX or TSX. TypeScript runs by type erasure, not by type checking
- A dependency on `deno` or `deno_core`.
- `navigator.permissions`, and prompts for clipboard, geolocation, notifications, and midi
- WebRTC and WebXR
- `HTMLVideoElement` and a media presentation clock
- CSS `@font-face`

Host read, write, net, env, run, and ffi access is in scope and is specified in Permissions. Which optional surfaces are present is chosen when the runtime is built. See Build features.

## Build features

Cargo features of the `yuzuko` package select optional surfaces. The default set enables every feature, so `cargo build -p yuzuko` is the full runtime. `cargo build -p yuzuko --no-default-features` is the JavaScript runtime alone. `cargo build -p yuzuko --no-default-features --features fetch,fs` selects a subset. `yuzuko package` copies the executable that invoked it and does not rebuild it, and there is no `yuzuko.json` key for features.

These names are compiled into every build. They are not Cargo features.

- `Event`, `EventTarget`, `CustomEvent`, `ErrorEvent`, `PromiseRejectionEvent`, `DOMException`
- `AbortController`, `AbortSignal`
- `DOMPoint`, `DOMPointReadOnly`, `DOMRect`, `DOMRectReadOnly`, `DOMQuad`, `DOMRectList`, `DOMMatrix`, and `DOMMatrixReadOnly`
- `atob`, `btoa`, `setTimeout`, `clearTimeout`, `setInterval`, `clearInterval`, `queueMicrotask`, `reportError`, `structuredClone`, `postMessage`, `performance`, `console`, `crossOriginIsolated`, `navigator.userAgent`, `navigator.language`, `navigator.languages`, `navigator.hardwareConcurrency`
- `TextEncoder`, `TextDecoder`, `URL`, `URLSearchParams`, `URLPattern`, `Blob`, `File`
- Streams, `FormData`, `CompressionStream`, `DecompressionStream`
- `Crypto`, `CryptoKey`, `SubtleCrypto`
- `MessageChannel`, dedicated workers, and a dedicated worker's `requestAnimationFrame` and `FileReaderSync`
- `requestIdleCallback` on the main realm
- `Intl` and `WebAssembly`
- The `Yuzuko` object on the main realm and in a dedicated worker. Members are attached by the features below

`Yuzuko.appVersion` and `Yuzuko.autoUpdate` stay in the CLI. They are installed on the main global. `appVersion` is `null` when the process is not a packaged application. Both are absent in a dedicated worker. The feed client is not one of these features.

| Feature | Installed names | Also enables |
| --- | --- | --- |
| `fetch` | `fetch`, `Headers`, `Request`, `Response`, `caches`, `XMLHttpRequest`, `EventSource`, and the HTTP client, including HTTP/3 | |
| `fs` | The `Yuzuko` file system, including `Yuzuko.stdin`, `Yuzuko.stdout`, and `Yuzuko.stderr` | |
| `socket` | `WebSocket`, `WebSocketStream`, `WebTransport` | |
| `udp` | `Yuzuko.listenDatagram` and `Yuzuko.Datagram` | |
| `tcp` | `Yuzuko.listenTcp`, `Yuzuko.connectTcp`, `Yuzuko.connectTls`, `Yuzuko.startTls`, `Yuzuko.TcpListener`, `Yuzuko.TcpConn`, and `Yuzuko.TlsConn` | |
| `http` | `Yuzuko.listenHttp`, `Yuzuko.HttpServer`, and `Yuzuko.HttpRequest` | |
| `signal` | `Yuzuko.addSignalListener` and `Yuzuko.removeSignalListener` | |
| `child` | `Yuzuko.spawn` and `Yuzuko.Child` | |
| `ffi` | `Yuzuko.dlopen` and `Yuzuko.Library` | |
| `window` | `Yuzuko.Window`, `Screen`, pointer events including `pointerrawupdate`, key, and the other input events, the application menu, tray, dock, clipboard, gamepad, and screen Wake Lock. `OffscreenCanvas` is installed here | |
| `accessibility` | `Yuzuko.AccessibleNode`, `Yuzuko.ComputedAccessibleNode`, `WindowSurface.attachAccessibleRoot`, `WindowSurface.accessibleRoot`, and `Window.getComputedAccessibleNode` | `window` |
| `image` | `createImageBitmap`, `ImageBitmap`, `ImageData` | `window` |
| `canvas` | Canvas 2D, `bitmaprenderer`, `Path2D`, `FontFace`, `FontData`, `queryLocalFonts`, `Yuzuko.fonts`, `Yuzuko.canvasRenderer`, `Yuzuko.svgUseLoadedFonts` | `image` |
| `webgpu` | `navigator.gpu` and the WebGPU surface | `image` |
| `webgl` | `WebGLRenderingContext`, `WebGL2RenderingContext`, `WebGLContextEvent`, `WebGLObject`, and the other WebGL object brands | `window` |
| `audio` | Web Audio and `Yuzuko.audioOutputDevices` | |
| `codec` | `VideoDecoder`, `EncodedVideoChunk`, `VideoFrame`, `AudioDecoder`, `EncodedAudioChunk`, `AudioData`, `ImageDecoder`, `Yuzuko.Demuxer`, `Yuzuko.demux` | `image` |
| `otel` | OpenTelemetry JavaScript globals while `OTEL_YUZUKO` enables export | |

`image`, `canvas`, `webgpu`, `webgl`, `codec`, and `accessibility` enable `window`. `image`, `canvas`, `webgpu`, and `codec` do so because image sources share the window canvas snapshot. `webgl` enables `window` because the context is created on `OffscreenCanvas` and `Yuzuko.WindowSurface`. `audio`, `fetch`, `fs`, `socket`, `udp`, `tcp`, `http`, `signal`, `child`, `ffi`, and `otel` do not.

`fetch` and `socket` are separate: a build can include the HTTP client without `WebSocket`, and `WebSocket` without the HTTP client. The `http` feature is the server and does not enable `fetch` or `tcp`.

- With `window` and without `canvas`, `getContext("2d")` and `getContext("bitmaprenderer")` return `null`.
- With `window` and without `webgpu`, `getContext("webgpu")` returns `null`.
- With `window` and without `webgl`, `getContext("webgl")` and `getContext("webgl2")` return `null`.

A name from a feature that was not enabled is absent on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not gain the file system, datagram sockets, TCP sockets, an HTTP server, signal listeners, a child process, foreign functions, virtual accessibility nodes, or the OpenTelemetry globals.

`Yuzuko.resolveDns` is installed when `tcp` or `udp` is enabled.

## Namespaces

### The globalThis names

`globalThis` holds the JavaScript runtime in every build, plus the web-standard constructors for the enabled features.

- In every build: `navigator.language`, `navigator.languages`, user timing, and `PerformanceObserver`.
- In every build, on the main realm and in a dedicated worker: `DOMPoint`, `DOMPointReadOnly`, `DOMRect`, `DOMRectReadOnly`, `DOMQuad`, `DOMRectList`, `DOMMatrix`, and `DOMMatrixReadOnly`.
- `window`: `OffscreenCanvas`, which is present in a dedicated worker.
- `window`, absent in a dedicated worker: `UIEvent`, `FocusEvent`, `MouseEvent`, `WheelEvent`, `DragEvent`, `KeyboardEvent`, `CompositionEvent`, `InputEvent`, `PointerEvent`, `Touch`, `TouchList`, `TouchEvent`, and `Screen`.
- `window`: `navigator.wakeLock`, `navigator.keyboard`, and `navigator.maxTouchPoints`.
- `image`: `createImageBitmap`.
- `canvas`: `queryLocalFonts` and `FontData`.
- `webgpu`: `navigator.gpu`.
- `webgl`: `WebGLRenderingContext`, `WebGL2RenderingContext`, `WebGLContextEvent`, `WebGLObject`, and the other WebGL object brands.

### The Yuzuko namespace

`Yuzuko` is present on the main realm and in a dedicated worker in every build. Runtime-specific APIs live here. The members that each feature adds are listed in Build features.

- `permissions` is part of the object in every build.
- `build`, the frozen target description, is in every build, on the main realm and in a dedicated worker.
- `test` exists only under `yuzuko test`.
- `Window`, `Menu`, `setMenu`, and `setDialogLabels` require `window` and are on the main realm only. `Menu` and `setMenu` install the application menu. `setDialogLabels` sets dialog button labels.
- `canvasRenderer`, `svgUseLoadedFonts`, and `fonts` require `canvas`.
- On the main global, `Yuzuko.fonts` is the `FontFaceSet` and `globalThis.fonts` is absent. A dedicated worker exposes that set as `self.fonts` and `globalThis.fonts` instead.
- The members that `fs`, `udp`, `tcp`, `http`, `signal`, `child`, `ffi`, `audio`, and `codec` add are on the main global and in a dedicated worker.
- `AccessibleNode`, `ComputedAccessibleNode`, `WindowSurface.attachAccessibleRoot`, `WindowSurface.accessibleRoot`, and `Window.getComputedAccessibleNode` require `accessibility`. They are installed on the main realm only, are absent in a dedicated worker, and are not on `globalThis`.
- `appVersion` and `autoUpdate` are on the main global only. See Build features.

`Yuzuko.build`, `Yuzuko.args`, `Yuzuko.env`, `Yuzuko.cwd`, `Yuzuko.chdir`, `Yuzuko.exit`, `Yuzuko.execPath`, `Yuzuko.pid`, `Yuzuko.ppid`, `Yuzuko.version`, `Yuzuko.memoryUsage`, `Yuzuko.noColor`, `Yuzuko.refTimer`, `Yuzuko.unrefTimer`, and `Yuzuko.errors` are installed with the `Yuzuko` object in every build, including a build with no Cargo features. A dedicated worker has them. An AudioWorklet processor context does not receive the `Yuzuko` object.

### Error classes

`Yuzuko.errors` is an object of classes:

- `NotFound`
- `PermissionDenied`
- `ConnectionRefused`
- `ConnectionReset`
- `ConnectionAborted`
- `NotConnected`
- `AddrInUse`
- `AddrNotAvailable`
- `BrokenPipe`
- `AlreadyExists`
- `InvalidData`
- `TimedOut`
- `Interrupted`
- `WriteZero`
- `WouldBlock`
- `UnexpectedEof`
- `BadResource`
- `Http`
- `Busy`
- `NotSupported`
- `FilesystemLoop`
- `IsADirectory`
- `NetworkUnreachable`
- `NotADirectory`
- `NotCapable`

Each extends `Error`. `name` is the class name. The constructor passes the message and the optional options object to `Error`, which uses that object for `cause`.

An omitted or `undefined` message is `""`. The thrown value is the constructor captured when the realm started. Replacing a property later does not change it. `instanceof` that class and `instanceof Error` are both true.

An operating-system failure may set `code` to the errno name Deno uses for that error, such as `ENOENT`. When it is set, `code` is an own accessor with no setter.

In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. `Reflect.set` returns false.

`"code" in error` is true. The error object is not frozen, so `message`, `name`, and `stack` stay assignable. A value constructed with `new` does not set `code`.

- `NotCapable` is described in Permissions.
- File-system failures use these classes as described in File system.
- Socket and HTTP failures use them as described in Socket errors.

### The global object

`globalThis` is the execution realm and inherits from `EventTarget`. `self === globalThis`, and assigning to `self` leaves that binding unchanged. `window` is absent in every realm. `onerror` and `onunhandledrejection` are delivered here.

A throw inside `queueMicrotask` is reported with `reportError` on that realm: the `error` event's `error` is the thrown value. During `yuzuko test`, a throw inside a `queueMicrotask` callback fails the test. A throw inside a pointer or key event listener does not.

`reportError` reads `message` only for a native error or a host `DOMException`, `QuotaExceededError`, `WebSocketError`, or `WebTransportError`. `GPUPipelineError` is a `DOMException`. `Symbol.hasInstance` and the prototype are not consulted. For any other value, including an object that only inherits `Error.prototype`, the message is the value converted with `ToString`.

### Navigator properties

`navigator.hardwareConcurrency` is present on the main global and in a dedicated worker in every build. It is the number of logical processors available to the process, and it is at least 1. When the operating system does not report a count, the value is 1.

`navigator.appCodeName` is `"Mozilla"`, `navigator.appName` is `"Netscape"`, `navigator.appVersion` is `"5.0"`, and `navigator.product` is `"Gecko"`. These are present on the main global and in a dedicated worker.

`navigator.onLine` is present on the main global and in a dedicated worker. It is true when a non-loopback network interface is up, and false when the host has none. A failure to read the interfaces leaves it true.

The main realm and a dedicated worker read the same value. The getter reads the current value, not a snapshot from process start.

When the value changes, a trusted `online` or `offline` event fires on that realm. A waiting event loop samples the host about once a second, including while the REPL is awaiting a top-level promise, so the event does not depend on another task waking the realm. The event does not bubble and is not cancelable.

The main realm has no `ononline` or `onoffline` attribute. A dedicated worker's `ononline` and `onoffline` stay null. Listeners use `addEventListener`.

`navigator.language` and `navigator.languages` are present on the main global and in a dedicated worker in every build. `language` is the first preferred language tag. `languages` is a new frozen array of those tags on each read.

The list comes from the operating system: `CFLocaleCopyPreferredLanguages` on macOS, `GetUserPreferredUILanguages` on Windows, and on Linux `LANGUAGE`, then `LC_ALL`, then `LC_MESSAGES`, then `LANG`. In a POSIX locale name, `_` becomes a hyphen, and the codeset and modifier are dropped. `C` and `POSIX` are skipped.

An empty list is `en`. Duplicate tags are removed, keeping the first.

A dedicated worker reports the same list. The getters read the current list, not a snapshot from process start.

When the list changes, a trusted `languagechange` event fires on that realm. A waiting event loop samples the host about once a second, including while the REPL is awaiting a top-level promise, so the event does not depend on another task waking the realm.

The event does not bubble and is not cancelable. There is no `onlanguagechange` attribute. Listeners use `addEventListener`.

### User timing and performance observers

`performance.mark`, `performance.measure`, `performance.clearMarks`, `performance.clearMeasures`, `performance.getEntries`, `performance.getEntriesByName`, and `performance.getEntriesByType` record user timing in every build, on the main global and in a dedicated worker. `PerformanceEntry`, `PerformanceMark`, `PerformanceMeasure`, `PerformanceObserver`, `PerformanceObserverEntryList`, `PerformanceResourceTiming`, `PerformanceNavigationTiming`, `PerformanceEventTiming`, `PerformanceServerTiming`, and `EventCounts` are also in every build, on the main global and in a dedicated worker.

`new PerformanceMark` does not record an entry. `performance.mark` does.

`PerformanceObserver.supportedEntryTypes` is one frozen array, the same array on each read, of `"event"`, `"mark"`, `"measure"`, `"navigation"`, and `"resource"` in that order. An unknown type is ignored and does not throw. There is no console warning.

The global is not a `Window`, so a `PerformanceTiming` attribute name is a valid mark name, and measuring with that name throws `TypeError`. `Performance.navigation` and `Performance.timing` are absent.

`PerformanceEntry.navigationId` is `0`. `id` increases by 1 for each entry created in the realm.

An `AudioWorklet` processor realm has `WorkletPerformance`, described in Web Audio. `Performance`, user timing, and `PerformanceObserver` are absent there.

### Resource timing entries

`fetch` and `XMLHttpRequest` add a `PerformanceResourceTiming` when the body ends.

- `initiatorType` is `"fetch"` or `"xmlhttprequest"`.
- `name` is the response URL.
- `startTime` is `fetchStart`.
- `duration` is `responseEnd` minus `fetchStart`.
- `responseStart` is when the response headers reach the realm.
- `responseEnd` is when the body ends.
- `requestStart` equals `fetchStart`.
- `finalResponseHeadersStart` equals `responseStart`.
- `redirectStart`, `redirectEnd`, `domainLookupStart`, `domainLookupEnd`, `connectStart`, `connectEnd`, `secureConnectionStart`, `workerStart`, `workerCacheLookupStart`, `workerRouterEvaluationStart`, and `firstInterimResponseStart` are 0.
- `nextHopProtocol` is `http/1.0`, `http/1.1`, `h2`, or `h3` for an HTTP response, and `""` for `file:`, `blob:`, and `data:`.
- `responseStatus` is the HTTP status, or 200 for `file:`, `blob:`, and `data:`.
- `contentType` is the media type without parameters.
- `deliveryType` is `""`.
- `renderBlockingStatus` is `"non-blocking"`.
- `serverTiming` is a frozen empty array, a new array for each entry.
- `decodedBodySize` is the decoded body length.

When `Content-Length` is present, `encodedBodySize` and `transferSize` are that length. Otherwise they are `decodedBodySize`. A `file:`, `blob:`, or `data:` body is complete when the response is created.

### Resource timing buffer

The resource buffer holds 250 entries. `clearResourceTimings` removes those entries and does not change the buffer size. `setResourceTimingBufferSize` sets the limit. A full buffer fires `resourcetimingbufferfull` on `performance` and records no more until the entries are cleared or the limit is raised above the number of entries.

A `fetch` or `XMLHttpRequest` that fails before a response does not add an entry. A body that fails after the headers still adds an entry for the bytes read so far and the HTTP status. No other load adds one.

### Navigation timing entry

The first time the timeline is read, one `PerformanceNavigationTiming` is created. Reading is `getEntries`, `getEntriesByName`, `getEntriesByType`, or `observe`. `name` is the realm's entry URL. When that URL is not set yet, the entry waits for a later read.

- `startTime` and `duration` are 0.
- `type` is `"navigate"`.
- `redirectCount` is 0.
- `unloadEventStart`, `unloadEventEnd`, `domInteractive`, `domContentLoadedEventStart`, `domContentLoadedEventEnd`, `domComplete`, `loadEventStart`, and `loadEventEnd` are 0.
- The inherited resource timestamps and sizes are 0, and the inherited resource strings are empty, except `initiatorType`, which is `"navigation"`.

There is no document navigation. Creating a mark or a measure does not create this entry. A dedicated worker gets the same entry.

### Event timing

A trusted `click`, `contextmenu`, `dblclick`, `pointerdown`, `pointerup`, `pointermove`, `keydown`, `keyup`, `wheel`, `mousedown`, `mouseup`, `touchstart`, or `touchend` increments `performance.eventCounts` for that type. `performance.interactionCount` increases by 1 for `pointerdown`, `keydown`, and `click`, including when the entry is not stored.

A `PerformanceEventTiming` is stored when its `duration` is at least the smallest `durationThreshold` among `"event"` observers registered at that moment, or 104 when none are registered. An observer receives the entry only when `duration` is at least that observer's threshold.

`durationThreshold` defaults to 104. A negative value throws `TypeError`. `0` records every considered event.

The field is ignored unless `type` is `"event"`. `entryTypes` uses 104 for `"event"`.

- `startTime` and `processingStart` are the start of dispatch.
- `processingEnd` is the end of dispatch.
- `duration` is the difference.
- `cancelable` is the event's `cancelable`.
- `target` is null.
- `interactionId` is a new positive integer for `pointerdown`, `keydown`, and `click`, and 0 for the other considered types.

An event that was not stored is not visible to an observer registered later with a lower threshold. `first-input` is absent. An untrusted event does not increment `eventCounts` and does not add an entry.

### Canvas renderer and SVG fonts

`Yuzuko.canvasRenderer` is `"gpu"` or `"cpu"`. It is chosen once at process startup and does not change. `"gpu"` is vello_gpu and `"cpu"` is vello_cpu. `YUZUKO_CANVAS=cpu` or `YUZUKO_CANVAS=gpu` overrides the choice. A GPU request that fails to produce a device, or whose renderer cannot be created, selects `"cpu"`.

`Yuzuko.svgUseLoadedFonts` is a boolean data property, installed with `canvas` on the main realm and in a dedicated worker. The default is `false`.

Assigning `true` lets an SVG `createImageBitmap` also use faces that have finished `load()` in that realm's `FontFaceSet`, under the CSS family passed to `FontFace`. On the main global the set is `Yuzuko.fonts`. In a dedicated worker it is `self.fonts`. The flag and those bytes are read on the realm thread when `createImageBitmap` starts.

System fonts and an in-file `data:` `@font-face` are used either way. A font URL that is not `data:` still rejects the image. A build without `canvas` does not install the property.

## Process

The process members listed under Namespaces are installed on the main realm and in a dedicated worker when that realm starts. `env` and `chdir` follow Permissions; the others do not.

`Yuzuko.args` is a frozen array of strings. The property on `Yuzuko` is writable. Assigning it in one realm leaves the other realm's array unchanged. `push` and other mutations of the array throw `TypeError`.

`yuzuko run` records the tokens after the entry, described in CLI. `yuzuko repl` and `yuzuko test` record an empty array. Their flags and paths are not script arguments.

A packaged executable records the arguments it was given, except every token whose text starts with `-psn_`. macOS may insert those tokens in any position. A packaged entry cannot receive an argument that starts with `-psn_`.

A dedicated worker receives the same strings this process recorded at launch.

`Yuzuko.env` has these methods:

- `Yuzuko.env.get(name)` returns the stored string, or `undefined` when `name` is absent.
- `set(name, value)` stores a string.
- `delete(name)` removes `name`, and removing a name that is absent succeeds.
- `has(name)` returns a boolean.

`get`, `has`, and iteration may run while a host lookup is inside `getaddrinfo`. Host lookups may overlap one another and those reads. `set` and `delete` wait until those reads and lookups finish, and they do not run at the same time as each other or as `chdir`.

`env[Symbol.iterator]()` returns a fresh EnvIterator over a snapshot of permitted [name, value] pairs, in OS enumeration order and spelling. EnvIterator inherits from Iterator and is not a global constructor.

The methods do not read `this`. Extra arguments are ignored.

`get`, `delete`, and `has` have length 1. `set` has length 2. `[Symbol.iterator]` has length 0.

`name` and `value` must be string primitives. Another type does not run `ToString`.

A name that is not a string throws `TypeError` with `The name must be a string.` An empty name throws `The name must not be empty.` A name that contains `=` or NUL throws `The name must not contain `=` or NUL.` A value that is not a string throws `The value must be a string.` A value that contains NUL throws `The value must not contain NUL.`

On Windows a lookup ignores ASCII case, and `set` of a name that differs only by that case updates the existing variable. On the other targets the name is case-sensitive. Bytes that are not UTF-8 become U+FFFD.

The environment is process-wide. A change in one realm is visible to a later read in every realm.

`Yuzuko.cwd()` returns the process current directory as an absolute path. The string has no trailing separator except for a root. A component that is not UTF-8 uses U+FFFD for those bytes. When the operating system cannot report the directory, the call throws `DOMException` `OperationError` with `The current directory could not be read.` `cwd` has length 0. `cwd` may run during a host lookup.

### Working directory changes

`Yuzuko.chdir(directory)` sets the current directory of the process. `chdir` waits for a host lookup, for `cwd`, and for `set` or `delete`, and those wait for `chdir`. `directory` is a string or a `file:` URL.

A `URL` is recognized by the host brand. `Symbol.hasInstance` and the instance's prototype are not consulted. `Object.create(URL.prototype)`, and a value that only makes `Symbol.hasInstance` return true, are not URLs and throw `The path must be a string or a file URL.` A host `URL` stays a `URL` when `Symbol.hasInstance` returns false and when its prototype is null.

The brand is not a JavaScript property. Its `href` is the getter captured from `URL.prototype` when the realm is installed. Calling that getter reads the URL. A replaced accessor and an own `href` are not read.

A relative string is joined to the current directory before the read check, and that absolute path is the directory the call sets. An empty string names the current directory and succeeds without asking the operating system to change it. The directory may be inside a packaged bundle. The call does not modify the bundle.

- A path that is not a string or a file URL throws `TypeError` with `The path must be a string or a file URL.`
- Another URL scheme throws `The URL scheme must be file.`
- An unusable URL throws `The URL is invalid.`
- A `file:` URL that is not a path throws `The file URL is invalid.`
- A path that contains NUL throws `The path must not contain NUL.`
- A missing path throws `DOMException` `NotFoundError` with `The directory was not found.`
- A path that exists and is not a directory throws `InvalidStateError` with `The path is not a directory.`
- When the operating system denies the change, the call throws `NotAllowedError` with `The directory could not be changed.`
- Any other failure throws `OperationError` with the same message. Those messages do not include operating-system text.

`chdir` has length 1. File-system paths are relative to this directory. See File system.

### Build description

`Yuzuko.build` is a frozen object installed with the `Yuzuko` object in every build. The main realm and a dedicated worker each receive it when that realm starts. `yuzuko run`, `yuzuko repl`, `yuzuko test`, and a packaged application report the same target.

`standalone` is `true` when this process is a packaged application and `false` for `yuzuko run`, `yuzuko repl`, `yuzuko test`, and `yuzuko package`. A dedicated worker reports that same value. An AudioWorklet processor context does not receive the `Yuzuko` object.

The property on `Yuzuko` is writable. Assigning it in one realm leaves the other realm's object unchanged.

Assigning a field leaves the value unchanged. In strict mode that assignment throws `TypeError`. A classic script continues with the field unchanged.

Reading `Yuzuko.build` does not require a permission.

- `target` is the Rust target triple of this binary: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu`, or `x86_64-pc-windows-msvc`.
- `arch` is `x86_64` or `aarch64`.
- `os` is `darwin` (macOS), `linux`, or `windows`.
- `vendor` is `apple` on macOS, `unknown` on Linux, and `pc` on Windows.
- `env` is `gnu` on Linux and `msvc` on Windows.
- On macOS the triple has no environment component, so `env` is `undefined` and the property is still present.

The own enumerable names are `target`, `arch`, `os`, `vendor`, `env`, and `standalone`, in that order.

### Executable path, process ids, and version

`Yuzuko.execPath()` returns the absolute path of the running executable. The path is canonicalized when the operating system can, including for a packaged binary. It is not the directory from which the process was launched. When the path cannot be read, the call throws `DOMException` `OperationError` with `The executable path could not be read.` `execPath` has length 0. Extra arguments are ignored. It does not require a permission. A dedicated worker returns the same path.

`Yuzuko.pid` is this process id. `Yuzuko.ppid` is the parent process id. Both are numbers captured when the realm starts. They are writable data properties.

Assigning one in a realm does not change the other realm or the process. A dedicated worker reports the same process id and the same parent. That parent is the process that started this one.

On Windows, when the parent cannot be read, installing the realm throws `DOMException` `OperationError` with `The parent process could not be read.` On the other targets that read does not throw. Neither property requires a permission.

`Yuzuko.version` is a frozen object. The property on `Yuzuko` is writable. Assigning it in one realm leaves the other realm's object unchanged.

Assigning a field leaves the value unchanged. In strict mode that assignment throws `TypeError`.

The own enumerable names are `yuzuko` and `v8`, in that order. Both values are non-empty strings.

`yuzuko` is this runtime's package version. `v8` is the V8 version this binary was built with. There is no `typescript` field.

Reading `Yuzuko.version` does not require a permission. A dedicated worker receives the same strings.

### Readonly properties and snapshots

A readonly property of a live `Yuzuko` host object is an accessor with a getter and no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. `Reflect.set` returns false and does not throw.

On a prototype the accessor is enumerable and configurable. An own accessor, such as `MenuClickEvent.action`, `DockReopenEvent.hasVisibleWindows`, or an operating-system error `code`, is enumerable and not configurable. The host object itself is not frozen.

A snapshot the host returns is a plain object of data properties, and that object is frozen. Assigning a field of a frozen snapshot leaves the value unchanged. In strict mode that assignment throws `TypeError`. A classic script continues with the field unchanged.

Freezing the snapshot does not freeze a `Date` or a `Uint8Array` stored on it. `Date` methods still change the time. The bytes of a `Uint8Array` stay writable.

An address record returned by `Datagram.addr`, `TcpListener.addr`, `TcpConn.localAddr`, `TcpConn.remoteAddr`, `TlsConn.localAddr`, `TlsConn.remoteAddr`, or `HttpServer.addr` is not frozen, because the same shape is also an input. Assigning `addr`, `localAddr`, or `remoteAddr` itself behaves like any readonly property: strict mode throws `TypeError`.

`Yuzuko.pid`, `Yuzuko.ppid`, and `Yuzuko.noColor` stay writable data properties.

### Memory usage and NO_COLOR

`Yuzuko.memoryUsage()` returns a new frozen plain object of byte counts for this call. Assigning a field leaves the value unchanged. In strict mode that assignment throws `TypeError`. A classic script continues with the field unchanged.

The own enumerable names are `rss`, `heapTotal`, `heapUsed`, and `external`, in that order. Each value is a finite number and is at least 0.

- `rss` is the process resident set size, or 0 when the operating system cannot report it.
- `heapTotal`, `heapUsed`, and `external` are the V8 heap statistics of the isolate that is running the call, so a dedicated worker reports that worker's heap and the same process `rss`.

A later call reads the figures again. Holding a large `ArrayBuffer` increases `heapUsed` or `external`.

`memoryUsage` has length 0. Extra arguments are ignored. Calling it with `new` throws. It does not require a permission.

`Yuzuko.noColor` is a boolean captured when the process starts, before user code runs. It is `true` when `NO_COLOR` is set to a non-empty value at that moment, and `false` when the variable is absent or empty. `FORCE_COLOR` does not change it. `Yuzuko.env.set` and `Yuzuko.env.delete` of `NO_COLOR` do not change a later read.

The property is writable. Assigning it in one realm does not change the other realm or the captured boolean. A dedicated worker receives the same boolean.

Reading it does not require a permission, including env access.

The REPL color policy in CLI still reads the live environment. It is a separate choice.

### Timer referencing

`Yuzuko.refTimer(id)` and `Yuzuko.unrefTimer(id)` take the number returned by `setTimeout` or `setInterval`. Both have length 1. Extra arguments are ignored. Calling either with `new` throws.

The id is converted with ToInt32. A value that does not convert, a non-positive id, or an id that is not a pending timer does nothing and does not throw.

A timer starts referenced. A referenced timer keeps the process alive until it runs or is cleared. `unrefTimer` marks that id so the timer does not keep the process alive.

When every pending timer is unreferenced and nothing else keeps the process alive, the process exits without running those callbacks, including a callback whose delay has already elapsed. The callback still runs when the event loop stays alive for another reason, and the event loop's next wait still includes that deadline. A dedicated worker that has not closed stays up to receive messages, so an unreferenced timer there still runs, and that worker's next wait includes the deadline.

`refTimer` marks the id referenced again. A call during that timer's callback applies to the interval scheduled after the callback returns. `clearTimeout` and `clearInterval` still cancel an unreferenced timer.

Timers that the runtime creates for itself cannot be changed by these functions. A dedicated worker has both functions. Neither requires a permission.

### `AbortSignal.timeout` lifetime

The timer of `AbortSignal.timeout(ms)` keeps the process alive only while the signal, or a signal that `AbortSignal.any` made from it, has an `abort` listener or an `onabort` handler. A pending operation that received the signal, such as `fetch`, keeps the process alive for as long as it runs. A signal that nothing observes and script cannot reach is collected, and never aborts.

### Process exit

`Yuzuko.exit(code)` ends the process with status `code` and does not return. An omitted or `undefined` code is 0. `-0` is 0.

The code is a number primitive from 0 through 255 whose fractional part is 0. A boolean, a string, `null`, a `Number` object, `NaN`, a non-integer, or a number outside that range throws `TypeError` with `The exit code must be an integer from 0 through 255.` and the process stays alive. The function does not apply `ToNumber`.

`exit` has length 0. Extra arguments are ignored.

`try` / `catch` does not observe a call that ends the process, and later statements in that turn do not run. The first call chooses the status. A later call keeps it.

Open windows, trays, playing audio contexts, timers, workers, jobs, and pending promises do not keep the process alive after the call. A call from a dedicated worker ends the whole process, including the main realm, and does not dispatch an error event for that worker.

During `yuzuko test` the run stops with that status and the summary line is not printed. During `yuzuko repl` the session ends with that status and does not print a completion value or an exception stack.

A timer can call `exit` while a terminal, a Windows console, or a Unix pipe is waiting for input. A Windows pipe blocks until the next line, so a timer's `exit` during that read waits until the line arrives.

## Permissions

`Yuzuko.permissions` is installed with `Yuzuko` in every build, on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have it. The object is one policy for the process. A dedicated worker uses the same grants as the main realm.

The names are `read`, `write`, `net`, `env`, `run`, and `ffi`. A process that has not installed a policy allows every check. `yuzuko run` installs a policy before the entry runs. An unspecified name starts as `prompt`.

`yuzuko repl` and `yuzuko test` install a policy, do not ask, and do not read `permissions` from `yuzuko.json`. An unspecified name stays `prompt`, and a missing grant throws `NotCapable`.

Under `yuzuko test`:

- `--allow-*` grants only the values it names.
- `--allow-all` grants every kind.
- `--deny-*` removes grants.
- `--no-prompt` does not change the test policy, because the test run never asks.

A packaged application whose manifest has `permissions` installs that object with prompts off, and an omitted name is denied. A packaged application whose manifest omits `permissions` allows every check.

`yuzuko run --watch` and `yuzuko run --watch-hmr` install the policy once. A restart of the isolate keeps the grants from this process, including a grant stored by a prompt answer.

A denied check throws `Yuzuko.errors.NotCapable`. The value is an `Error`, not a `DOMException`. `name` is `"NotCapable"`. `error instanceof Yuzuko.errors.NotCapable` and `error instanceof Error` are both true.

The thrown value is the constructor captured when the realm started. Replacing `Yuzuko.errors.NotCapable` later does not change it.

The constructor is on the main realm and in a dedicated worker in every build, including a build with no Cargo features and a build without `fs`. An AudioWorklet processor context does not have it. An operating-system `EACCES` on a file stays `Yuzuko.errors.PermissionDenied` when `fs` is enabled.

A path, host, variable, or command is quoted in the message: `Requires read access to "/tmp/note", run again with the --allow-read flag`. An unscoped check has no quote: `Requires env access, run again with the --allow-env flag`. The message has no trailing period.

An IPv6 host is shown in brackets, once. The quoted path, host, variable, or command escapes `\`, `"`, control characters, the bidirectional controls U+061C, U+200E, U+200F, U+202A through U+202E, and U+2066 through U+2069, and the separators U+2028 and U+2029, so a newline, a line separator, a terminal escape, or a right-to-left override in the name cannot redraw the prompt.

When the current directory cannot be read while a path is resolved, the call throws `DOMException` `OperationError` with `The current directory could not be read.`

### Permission query and request methods

`query(descriptor)` and `request(descriptor)` return a promise of `{ state }`. `querySync` and `requestSync` return that object. `state` is `"granted"`, `"denied"`, or `"prompt"`.

The returned object is frozen. Assigning `state` leaves the value unchanged. In strict mode that assignment throws `TypeError`. A classic script continues with the field unchanged.

`revoke(descriptor)` returns a promise of the state after the revoke. `revokeSync(descriptor)` returns that state. Each function has length 1. Calling one with `new` throws.

The promise is fulfilled in the same turn. `request` and `requestSync` can block the calling thread while the prompt waits for a line. `query` and `querySync` do not ask.

### Permission descriptors

A descriptor that is not an object, including `null` and an array, throws `TypeError` with `The permission descriptor must be an object.` `name` must be a string primitive and one of the six names. Another type does not run `ToString`.

A missing or non-string name throws `The permission name must be a string.` An unknown name throws `The permission name is not supported.` The detail field is `path` for `read`, `write`, and `ffi`, `host` for `net`, `variable` for `env`, and `command` for `run`.

An omitted detail asks about the whole kind. A present detail must be a non-empty string primitive.

An empty string or another type throws `The permission path must be a string.`, `The permission host must be a string.`, `The permission variable must be a string.`, or `The permission command must be a string.` A `path` that contains NUL throws `The permission path must not contain NUL.` A `variable` or `command` that contains NUL throws `The permission name must not contain NUL.` A bad descriptor throws before a promise is returned.

A query with no detail is `"granted"` only when that kind is allowed as a whole. A list of paths, hosts, or names leaves the unscoped query at `"prompt"`. A deny of the whole kind is `"denied"`.

A deny of one resource leaves a query of the kind, and a query of a different resource, at `"prompt"` when no broader deny applies.

For `net`, a query of a host with no port is `"granted"` only by allow-all or by a rule that names that host with no port. A rule for one port leaves that query at `"prompt"`. A deny of `example.com:443` does not deny a query of `example.com`.

`revoke` drops grants and follows Deno. A denial stays `"denied"`, whether it is a sticky deny from `--deny-*` or `false` in the config, or a prompt answer.

- `revoke` of a kind, with no detail, drops every grant of that kind.
- `revoke` of one resource drops each listed grant that covers it. Revoking `/a/b` drops a grant of `/a`, and revoking a host with a port drops a grant of that host.
- A narrower grant stays. Revoking `/a` keeps a grant of `/a/b`.
- A grant of the whole kind, such as `--allow-env` or an `a` answer, is not narrowed by revoking one resource.

After `revoke`, a resource that no other grant covers is `"prompt"`, so a later `request` asks again.

On a process that has not installed a policy, `query` and `request` report `"granted"`. `revoke` on that process installs an allow-all policy with prompts off and then applies the revoke.

The prompt is printed to stderr when the policy allows prompts and stdin is a terminal:

```text
┏ ⚠ Yuzuko requests read access to "/tmp/note".
┠─ To allow: run again with --allow-read
┗ Allow? [y/n/a] (y = yes, n = no, a = allow all read)
```

### Prompt answers

- `y` and `yes` grant that resource for this process.
- `a` and `all` grant the whole kind for this process.
- Any other line stores a session deny, so the next request does not ask again.

An unscoped request treats `y` as a grant of the whole kind. A `y` or a session deny for an `env` name that ends in `*`, or for the `net` host `*`, applies to that call only and is not stored, because a stored rule reads that text as a wildcard.

A path grant from `y` stores the requested path and its canonical spelling. It does not store a different file reached by following a symlink and then applying `..`. When that grant does not cover every candidate, the call stays denied.

A `y` or a session deny for a run command that contains `/` or `\` stores the absolute path resolved when the answer is read. `revoke` of such a command resolves it the same way when it is called. That resolution uses the current directory, or the child directory when the check is `spawn` with `cwd`. The stored path is the file the operating system would execute when that file is the requested path or its canonical spelling.

It does not store a different file reached by following a symlink and then applying `..`. A later check uses the stored path and does not join the relative command to a new directory. A bare command stores that bare name.

A prompt answer is read while the policy lock is held, so two requests ask one after another. The prompt does not call back into JavaScript.

Unread input on that terminal is discarded before the line is read, so a keystroke or injected input that arrived before the question does not answer it. A failure to discard that input does not reject the request.

### When prompts are not shown

`--no-prompt`, and a stdin that is not a terminal, make `request` return `"denied"` and leave the stored state at `"prompt"`. `yuzuko repl` and a packaged application do not ask.

### Permission flags

Flags belong before the entry for `yuzuko run`, beside the other test flags for `yuzuko test`, and as the only arguments of `yuzuko repl`. A flag after the `yuzuko run` entry is `Yuzuko.args`. `yuzuko package` rejects these flags.

The flags are `-A`, `--allow-all`, `--allow-read` (`-R`), `--allow-write` (`-W`), `--allow-net` (`-N`), `--allow-env` (`-E`), `--allow-run`, `--allow-ffi`, the matching `--deny-read`, `--deny-write`, `--deny-net`, `--deny-env`, `--deny-run`, and `--deny-ffi`, and `--no-prompt`. There is no `--deny-all` and no short deny flag. `--allow-sys`, `--allow-import`, and a named permission set are unknown flags and the process exits 2.

A value follows `=` and is a comma-separated list. A doubled comma is one comma, so `--allow-read=a,,b,c` is `a,b` and `c`. `--allow-read=,,` is one item whose text is a comma.

An empty `=` exits 2 with `--allow-read requires a value.` An empty item exits 2 with `A permission list contains an empty item.` `-A=foo` and `--no-prompt=` exit 2 with `--allow-all does not take a value.` or `--no-prompt does not take a value.` A bare flag allows or denies the whole kind. A value does not follow the flag as a separate argument.

`--allow-all` allows every kind and does not clear a deny. A later `--deny-*`, and a `false` from the config, still deny. The config is applied first, then allow flags, then `--allow-all`, then deny flags. A relative path on a flag is resolved against the current directory when the flag is parsed and stored absolute. `read`, `write`, and `ffi` values are paths. A `run` value is a path when it contains `/` or `\`, and a command name otherwise. `net` and `env` values stay as written.

### Permissions in yuzuko.json

`yuzuko.json` and `yuzuko.jsonc` accept `permissions`. Unknown keys inside it are errors. Each name is `true`, `false`, or an array of strings.

- `true` allows the kind.
- `false` denies the kind.
- An array allows those values and does not deny the rest.
- An empty array grants nothing.

An omitted name is `prompt` for `yuzuko run` and denied for a packaged application. `{}` is valid. For a packaged application it denies every kind.

A relative path in the file is resolved against the config directory for `yuzuko run`, and against the bundle `app/` directory at a packaged launch. An absolute path stays absolute.

`yuzuko package` and `yuzuko run` reject an invalid `permissions` value, before a bundle is written and before the entry runs. The manifest copies the object when it is present and omits the key when it is absent. An update that rewrites `version` and `entry` leaves `permissions` in place. A manifest whose `permissions` value is present and is not an object fails to launch.

### Path grant matching

A path grant is the normalized absolute path. `.` and `..` are collapsed without reading the file system. The grant covers that path and a descendant. `/tmp/project` covers `/tmp/project/note` and does not cover `/tmp/project2`.

A check resolves the request in operating-system order as well as lexically. The operating system follows a symlink and then applies `..`, including when the final component is missing.

`stat`, `lstat`, and `remove` do not follow a final symlink: the check names that directory entry. A parent symlink is still followed, and `..` still applies after it. The candidates are the lexically normalized path, its canonical spelling, the operating-system path, and that path's canonical spelling.

On Windows a `\\?\` or `\\?\UNC\` prefix is removed before the comparison. On Windows a normal component also drops trailing dots and spaces, and drops the text from the first `:`, before the comparison. `secret.txt.`, `secret.txt `, `secret.txt:hidden`, and `secret.txt::$DATA` compare as `secret.txt`. A drive prefix such as `C:` stays a prefix.

A UNC path whose share is a drive letter followed by `$`, such as `\\localhost\C$\secret.txt`, and a device path such as `\\.\C:\secret.txt` also have the candidate `C:\secret.txt`, because the server can be this machine under any name. A deny of the drive path covers them, and a grant must cover both spellings. Another device path, such as `\\.\HarddiskVolume1\` or `\\?\Volume{...}\`, names no drive, and is denied when the rules would otherwise allow it.

A component that becomes empty keeps its original spelling. Dropping stops at `.` or `..`, and such a component is compared as `.` or `..`. `.. ` and `... ` leave the directory the way `..` does, although Win32 keeps `.. ` as a name, so the check is stricter than the operating system there. The absolute path opened by the operating system keeps the caller's component spelling.

### Case and platform path comparison

An allow rule compares each file name by bytes, on every target, so a grant of `Note.txt` does not cover `note.txt`. On Windows a drive prefix such as `C:` still matches without regard to ASCII case. A deny rule on macOS and Windows also matches a name that differs in Unicode case or in Unicode normalization form, so a deny still covers the spelling a case-insensitive volume would open as that file. On Linux a deny compares bytes.

On macOS a path under `/System/Volumes/Data` that the firmlinks in `/usr/share/firmlinks` join to the root compares as its root spelling, so `/System/Volumes/Data/Users/a` is `/Users/a`. A candidate under `/.vol` names a file by number and is denied when the rules would otherwise allow it.

### Path check decisions

The check denies the call when any candidate matches a deny. It allows the call when every candidate matches an allow. A path below a regular file, such as `note.txt/child`, cannot be named, even where the operating system reports it as missing. `note.txt/..` still leaves the file.

When the operating-system walk cannot name the file, the check does not throw `OperationError`. The lexical candidates still decide a deny or a prompt. A walk that fails after those candidates are all allowed is denied, so the failure cannot skip the operating-system path or reveal whether a component exists.

A `..` that leaves through a symlink is outside a grant of the directory that contains the symlink. The denial names the requested path, not the other file. A grant of `/tmp` does not by itself cover a candidate whose canonical path is `/private/tmp`.

A sticky path deny stores that normalized path and the canonical path the operating system would open, including a final symlink, resolved when the rule is stored. A deny of `/etc` denies `/private/etc` and a descendant such as `/private/etc/passwd`. An allow does not store that canonical path.

A deny of a parent covers a child. A session deny of the same path can be replaced by a later session grant. A sticky deny is kept. A prompt yes stores the requested path and its canonical spelling, and does not store the other file.

### Net rules and host spelling

A net rule is one of these, as in Deno except for `*` and `*:port`:

- a host, or `host:port`.
- `:port` or `*:port`, that port on every host.
- `*`, every host.
- `*.example.com`, which is `example.com` and every name under it.
- an IPv4 block such as `127.0.0.0/8`, with an optional port.

Any other text is an error at startup. An IPv6 host is written `[::1]` or `[::1]:443` and stored without brackets. A checked host drops one surrounding pair of brackets before the comparison, so `[::1]` and `::1` are the same host.

A host with no port matches every port, including `0`. A host with a port matches that port. `*:443` matches every host on that port. Host comparison is case-insensitive.

A host that parses as an IP address has one spelling. A decimal, hexadecimal, or shortened IPv4 form is that address, so `1572395790` is `93.184.219.14`, `0x5db8d70e` is `93.184.215.14`, and `127.1` is `127.0.0.1`. A leading zero that has both a decimal and an octal reading names both addresses. The check is denied when any of those addresses is denied, and it is allowed only when every one of them is allowed.

A rule written in that form is a rule for each address. An IPv6 address uses the canonical text, so `[2001:0db8::1]` and `2001:db8::1` are `2001:db8::1`. An IPv4-mapped IPv6 address is the IPv4 address, so `[::ffff:127.0.0.1]` and `[::ffff:7f00:1]` are `127.0.0.1`. A zone identifier does not parse and stays in the host string.

The first check uses the host string the caller passed. A trailing DNS root dot is removed, so `evil.com.` and `evil.com` are the same host. A Unicode domain and its punycode A-label are the same host. `localhost` and `127.0.0.1` are different grants.

### Resolved address checks

`fetch`, `XMLHttpRequest`, `EventSource`, `WebSocket`, `WebSocketStream`, `WebTransport`, `autoUpdate`, `connectTcp`, `connectTls`, and `Datagram.send` check a resolved address again before the connection when it is loopback, private, link-local, unique-local, site-local (`fec0::/10`), NAT64 (`64:ff9b::/96`), shared (`100.64.0.0/10`), multicast, broadcast, or unspecified. That includes `169.254.169.254` and an IPv4-mapped form of one of those addresses.

A grant of the name does not cover that address. An address outside those ranges needs no grant of its own, and is refused only when a deny names it. `2001:db8::/32` and a public address such as `8.8.8.8` are in that outside set. When the lookup returns more than one address, the connection uses only an address that this check allows.

When every resolved address is denied, `fetch` and a synchronous `XMLHttpRequest` throw `NotCapable`, and an asynchronous `XMLHttpRequest` dispatches `error`. `EventSource` treats that failure as a reconnect. `EventSource` checks the host again before each connection, including a reconnect. A denial does not contact the host and schedules another reconnect.

`WebSocket` and `WebSocketStream` dispatch `error` and a close with code 1006. `WebTransport` rejects `ready` with the denial message. A denied address is not connected.

An HTTP/3 `Alt-Svc` alternative is checked for that alternative's host and port before the connection. A denied alternative is not contacted, and the request uses HTTP/2 or HTTP/1.1 when the origin itself is allowed.

### Network operations that are checked

`listenDatagram`, `listenTcp`, and `listenHttp` check `127.0.0.1` and port `0` when the options are omitted. A present hostname is checked before `localhost` is rewritten to `127.0.0.1`, and a deny of `127.0.0.1` then refuses it. A grant of `localhost` needs no grant of the address. `connectTcp` and `Datagram.send` check the destination. `accept`, `receive`, and a later read or write on a socket that already bound are not checked again.

`fetch`, `XMLHttpRequest`, `EventSource`, `WebSocket`, `WebSocketStream`, and `WebTransport` check `http:`, `https:`, `ws:`, and `wss:` against the URL host and its default port. `blob:` and `data:` are not a net check. `file:` fetch is a read check and stays inside the entry directory.

An `http:` or `https:` `importScripts` URL is a net check and throws `NotCapable` before the fetch. Each redirect that `fetch`, `XMLHttpRequest`, or `importScripts` follows is checked again before the next connection. A denied hop rejects `fetch` and makes a synchronous `XMLHttpRequest.send` throw with `NotCapable`, dispatches `error` on an asynchronous `XMLHttpRequest`, and makes `importScripts` throw `NotCapable`.

`Yuzuko.autoUpdate`'s feed request is a net check. A denial rejects that call with `NotCapable` and `Requires net access, run again with the --allow-net flag`.

### Read checks for module imports

A JavaScript, TypeScript, or WebAssembly evaluation import is not a read check when every resolved form of the file is that kind of module. The forms are the lexical path and, when the file or its parent exists, the canonical path.

- Script forms use `.js`, `.mjs`, `.cjs`, `.ts`, or `.mts`.
- A WebAssembly form uses `.wasm`.
- A `.json` module uses `.json` on every form.
- A `.d.ts` or `.d.mts` form is rejected and is not read.

Any other file, including a script name whose target has another extension, is not read. That import throws `TypeError` with `<path> must be imported with { type: "text" } or { type: "bytes" }`.

An import with type `text`, `bytes`, or `json` of a file in a recorded module graph is not a read check when that file is inside the entry's directory. The entry graph is recorded before the entry evaluates, and again before a hot reload evaluates, by the same walk Packaging uses. A static import that does not resolve is left out, and the files that did resolve stay. A computed specifier does not add a file.

`--deny-read` does not apply to those files, including when a later import of the same file uses a computed specifier. Before a module worker evaluates, that worker's graph is recorded the same way and added to the files already recorded. A hot reload records the entry again and keeps the worker graphs already recorded. A classic worker does not add a graph.

An import of a file outside those graphs requires read and throws `NotCapable`. Each import opens the file once and reads it from that descriptor. The file the descriptor names is checked again without prompting: an evaluation import must still be that kind of module, and a `text`, `bytes`, or `json` import is read without a grant only when the opened file is still one of the recorded files and inside the entry's directory.

A file outside that directory is a read check, including a symlink whose target is outside it. A descriptor that names a different file is a read check, so a symlink changed after the first check does not load another file. `{ type: "json" }` on a file whose extension is not `.json` uses that same check and then parses the file as a script, except a `.wasm` file, which stays a WebAssembly module.

### Read checks for worker scripts

A `file:` worker script and a `file:` `importScripts` load require the same read. The script file is opened once, and the file that descriptor names is checked again without prompting, so a symlink changed after the check does not load another file.

A worker URL whose host is `127.0.0.1`, `localhost`, or `web-platform.test` loads the entry-directory file for that URL path, on any port and scheme other than `file:`, `data:`, and `blob:`, and requires the same read. Each path segment is percent-decoded into one file name. A segment that decodes to `/`, `\`, NUL, or invalid UTF-8, an empty segment, and on Windows a segment with `:`, does not name a file.

Every lexical and canonical candidate must be allowed, so a symlink is denied unless its target is allowed too. `data:` and `blob:` worker scripts are not a read check.

### Env rules

An env rule is a variable name or a name ending in `*`. `AWS_*` matches `AWS_REGION`. `*` matches every name.

On Windows the name comparison is case-insensitive. On the other targets it is case-sensitive.

`get`, `set`, `delete`, and `has` check the name after the name is validated, so an empty name, `=`, or NUL still throws `TypeError`. Environment iteration includes only names granted at iterator creation and never prompts.

Inheriting the environment requires a whole-environment grant without individual denies.

`spawn` checks each name in `options.env`. Creating the child also requires env access for the whole environment when `options.clearEnv` is not `true`, because the child inherits every variable the overlay does not replace. `clearEnv: true` does not require that whole-environment grant. An omitted `env` without `clearEnv: true` is that same whole-environment check.

### Run rule matching

A run rule that contains `/` or `\` matches that normalized path and does not cover a descendant. A rule that is a bare name matches a bare command only. It does not match a command that contains `/` or `\`.

A command that contains no `/` or `\` does not match a path rule, including when `PATH` would find that file. On Windows a bare `git` matches a bare `git.exe`, and the `.exe` suffix is compared case-insensitively.

A bare name grant is the executable that name finds on `PATH` when the policy is installed. On Windows a name with no extension is looked up as that name with `.exe` appended. A relative `PATH` entry is joined to the current directory at that moment.

`spawn` resolves a bare command again with the `PATH` the child will have after `options.env` replaces or removes `PATH`. A relative entry in that `PATH` is joined to the child's directory. The child runs only when that file is the one the grant names, and the operating system receives that absolute path.

A `PATH` that names a different file does not run it. When the child's `PATH` does not name the command, `spawn` throws `NotCapable` and does not ask the operating system to search. `query` of a bare command reports the name rule and does not resolve `PATH`.

A command that contains a separator matches only a path rule for that normalized path. An allow matches the file the operating system would execute. A rule for another path does not match.

That includes the path left after collapsing `..`, a symlink whose target is a different file, and a relative command resolved from a different directory. A rule that names the file that would run does match.

A sticky deny of a path also stores that executed file, resolved when the rule is stored, so a deny of a symlink denies the file it names. An allow of the symlink does not allow that other file. A prompt answer for such a command stores the absolute path resolved when the answer is read, as described above, and a later check uses that stored path. When `options.cwd` is set, a relative command is resolved from that directory, because that is the directory the operating system uses.

### Spawn checks

`spawn` resolves a command that contains `/` or `\` once. The run check and the operating system use that absolute file, so a symlink changed after the check does not change the program. The prompt names that file. The `NotCapable` message names the caller's command, so it does not reveal where a symlink leads.

`spawn` checks read access to `options.cwd` when that directory is set, then the program, then each environment name in `options.env`, then env access for the whole environment unless `options.clearEnv` is `true`. Whether `cwd` exists is checked after those permissions, so a missing grant does not reveal whether the directory exists. A relative `options.cwd` is joined to the current directory before that read check, and the child uses that absolute directory.

The child is created after those checks succeed. The inherited environment and search path are captured together before the checks. The child receives that snapshot with the validated overlay.

When `run` is not granted as a whole, a command that contains `/` or `\` is passed as an absolute path. That path is the file that would run, or, when the file cannot be resolved, the command joined to the current directory or to `options.cwd`. The operating system does not receive the relative command. When `run` is granted as a whole, it receives the caller's command.

### Loader environment variables

When `run` is not granted as a whole, `spawn` rejects the child if the environment it will receive contains a variable whose name begins with `LD_` or `DYLD_`. The prefix comparison ignores ASCII case. An empty value is still present. Setting the variable to `null` in `options.env` removes it.

`clearEnv: true` removes every inherited variable before that check, so a variable present only in the parent environment does not reject the child. A name `options.env` sets is still present, including an empty value. The denial is the unscoped run message. `--allow-run` with no list and `--allow-all` grant `run` as a whole and accept those variables.

### Foreign library checks

`dlopen` checks the library path after the path is validated and before the library is opened. A path that contains `/` or `\` uses the same path rules as `read` and `write`. That path is opened as the absolute path from the check.

On Windows the open uses `LoadLibraryExW` with `LOAD_WITH_ALTERED_SEARCH_PATH`, so a relative name is not resolved through the DLL search order. On Unix the same absolute path is passed to `dlopen`.

A path with no separator is allowed only when `ffi` is granted as a whole, because the system loader searches for that name and does not open a file under the current directory. A directory grant does not cover it. `--allow-ffi` and `--allow-all` do. A query of that string still names the relative path.

### File descriptor checks

File-system calls check before the operating-system call, including before an asynchronous call leaves the realm thread. A relative path is joined to the current directory before that check, without removing `.` or `..`, and the operating system opens that absolute path. A content read or write opens that path once and then uses the file descriptor.

`open`, `readFile`, `readTextFile`, `writeFile`, `writeTextFile`, `truncate`, and `copyFile` check the opened file again, without prompting. `copyFile` checks the source for read and the destination for write. The check uses the path the operating system reports for that descriptor.

When the opened file is not granted, or that path cannot be read, the call throws `NotCapable` naming the requested path and does not read or write the other file. A process that has not installed a policy does not read the descriptor path. Creating a file can leave an empty file when the opened file is then rejected. The contents are not written, and the empty file is not removed.

### Directory entry checks

`stat` and `lstat` require read of the directory entry. A final symlink is not resolved for that check, so the grant covers the link and does not have to cover its target. A parent symlink is still followed, and `..` still applies after it.

`stat` then follows the final symlink and reports the target, including when that target is outside the grant. `lstat` reports the link. Neither call checks a file descriptor again.

`remove` without `recursive` requires write of the directory entry the same way, deletes that entry, and does not follow a final symlink or require write of its target. `remove` with `recursive: true` uses that entry check and is denied when a deny rule names the path or a descendant, so a denied child blocks deletion of the tree. It does not check a file descriptor again.

`readDir`, `chmod`, `chown`, and `utime` follow a final symlink when that is the file the operating system would open. A sandboxed call opens that file or directory first, checks the path the operating system reports for it, and then lists or changes the opened file, so a symlink swapped after the check cannot name another file. On Linux the file is opened with `O_PATH`.

On macOS a file that cannot be opened for reading is changed through its entry in the opened parent directory, and a symlink found there is changed itself. On Windows `readDir` holds the directory open without delete sharing while it lists the final path of that handle.

### Rechecks before directory changes

When a policy is installed, `remove`, `rename`, `mkdir`, `link`, and `symlink` open the parent directory of each entry they change. The real path of that directory joined with the final name is checked again without prompting, as a directory entry: a final symlink is not followed, and for `remove` with `recursive`, and both paths of `rename`, a deny of a descendant refuses the call. That `rename` recheck also requires read of the old path, including a descendant, and read of the new path's entry.

On Unix the change then names the entry through that descriptor with `unlinkat`, `renameat`, `mkdirat`, `linkat`, or `symlinkat`, and a recursive `remove` or `mkdir` opens each directory below it without following a symlink. On Windows the parent is held open without delete sharing and the change names the entry by that handle's final path. A parent replaced by a symlink after the first check therefore does not move the change outside the grant.

### Path checks for readLink, watchFs, and chdir

`readLink` and `watchFs` keep using the path, follow a final symlink when that is the file the operating system would open, and do not check a file descriptor again. A later `chdir` does not choose a different file. `chdir` uses that same absolute path for its read check and for the directory it sets.

### Required access by file operation

`readFile`, `readTextFile`, `stat`, `lstat`, `readDir`, `realPath`, `readLink`, and `watchFs` require `read`.

On Linux and macOS a recursive `watchFs` does not watch a subdirectory that is not readable. On Windows one subtree watch covers the whole tree. An event whose paths are all unreadable is not delivered, and an event drops its unreadable paths.

- `open` requires `read` when `read` is set and `write` when the flags write, append, truncate, or create. An open that sets neither `read` nor any of those flags is not checked.
- `create` requires `read` and `write`.
- `writeFile`, `writeTextFile`, `mkdir`, `remove`, `truncate`, `chmod`, `chown`, and `utime` require `write`.
- `copyFile` requires `read` of the source and `write` of the destination.
- `rename` requires `read` and `write` of both paths.

  `rename` is also denied when a read or write deny rule names a descendant of the old path, or a write deny rule names a descendant of the new path, because the move carries the old path's descendants to the new path.

- `link` requires `read` and `write` of the old path and `write` of the new path, because the new name is the same file.
- `symlink` requires `read` of the path the link will name and `write` of the new path. An absolute target is checked as written. A relative target is joined to the parent of the new path. A Windows junction is checked from the current directory. The stored link text is the caller's string.
- `umask` requires `write` with no path. `makeTempDir` and `makeTempFile` require `write` of `dir`, or of the system temporary directory when `dir` is omitted.

Methods on an open `FsFile` are not checked again. The bundle guard still applies after the permission check.

`chdir` requires `read` of the target after the empty-string case returns. The host denial is `NotCapable` with the read message above. When the operating system denies the change, `chdir` throws `NotAllowedError` with `The directory could not be changed.`

`pickFiles` with `"open"` stores a session read grant for each returned path. `"save"` and `"directory"` store a session read grant and a session write grant. A sticky deny of that path stores nothing. These grants are session grants, so `revoke` of the kind clears them. A file dropped on a window does not store a grant. Reading that `File` does not check read permission. Signals are not checked.

## Execution model

The entry point is an ES module, in JavaScript or TypeScript. Classic scripts are not supported. Module top-level bindings do not leak onto `globalThis`.

```js
const win = new Yuzuko.Window({
  title: "yuzuko",
  width: 1280,
  height: 720,
});
const ctx = win.surface.getContext("2d");
ctx.fillStyle = "#141820";
ctx.fillRect(0, 0, 1280, 720);

win.addEventListener("pointerdown", (e) => {
  ctx.fillRect(e.offsetX, e.offsetY, 4, 4);
});

win.setImeAllowed(true);
win.addEventListener("compositionupdate", (e) => {
  win.setCompositionCaret(24, win.innerHeight - 32, 200, 24);
});

const tools = new Yuzuko.Window({ title: "tools", width: 400, height: 600 });
```

The `fillRect` above is presented on the next turn of the event loop. `requestAnimationFrame` is how a later frame draws again.

### Window surface

`Window` extends `EventTarget`, not `OffscreenCanvas`. `win.surface` is a `Yuzuko.WindowSurface`. It is not an `OffscreenCanvas` and cannot be transferred to a worker. It has the same drawing members as `OffscreenCanvas`: `width`, `height`, `getContext`, `convertToBlob`, and `transferToImageBitmap`.

`transferControlToOffscreen()` returns an `OffscreenCanvas` that presents in that window. Calling it again, or calling it after `getContext`, throws `InvalidStateError`. After it returns, drawing methods on the surface throw `InvalidStateError`. The returned canvas is what a worker receives.

### Window constructor options

The constructor `width` and `height` are the viewport in CSS pixels, `innerWidth` and `innerHeight`, and default to 1280×720 when omitted. `x` and `y` are the frame's initial origin in CSS pixels. When both are omitted the window is centered on the primary monitor, or placed at `0, 0` when that monitor does not exist. If only one of `x` or `y` is set, the other is `0`.

`resizable` defaults to `false` and can be assigned after creation. `decorations` and `active` are creation-only and default to `true`.

`transparent` defaults to `false` and is creation-only. It asks the OS to composite the window's alpha. Unpainted pixels and the area outside the fitted bitmap are clear instead of black.

`visible` defaults to `true`; `false` creates the window hidden. `maximized` defaults to `false`.

`minWidth`, `minHeight`, `maxWidth`, and `maxHeight` limit the viewport. An omitted edge is unset. Setting only one maximum uses 100000 CSS pixels for the other edge when telling the OS.

`resizeTo` and `resizeBy` clamp into those limits. The initial `width` and `height` are clamped the same way.

There is no `reload`.

The constructor `title` is the initial OS title. `WindowSurface.title` reads and writes that title. `Window` has no `title` attribute.

### Window members

| Member | Meaning |
| --- | --- |
| `surface` | The `WindowSurface` drawn inside this window. Its bitmap does not follow later window resizes |
| `resizable` | Whether the OS window can be resized. The default is `false`. Assigning it updates the live window |
| `innerWidth` / `innerHeight` | Viewport size in CSS pixels. The constructor `width` and `height` set this size |
| `outerWidth` / `outerHeight` | Frame size in CSS pixels, including the title bar and borders. A headless window reports the viewport. A closed window reports 0 |
| `devicePixelRatio` | That window's winit scale factor |
| `screen` | The `Screen` for the monitor this window is on. The same object on every read |
| `surface.title` | OS window title. The constructor `title` sets the initial value. The default is `"yuzuko"` |
| `cursor` | `"default"`, `"pointer"`, `"crosshair"`, `"text"`, `"none"`, and the other winit cursor names. Matching is case-insensitive. An unrecognized name is ignored |
| `screenX` / `screenY` | Client origin in CSS pixels. `screenLeft` and `screenTop` are the same values |
| `innerX` / `innerY` | Client origin. Same as `screenX` / `screenY` |
| `outerX` / `outerY` | Frame origin in CSS pixels, including the title bar |
| `visible` | Whether the OS window is shown. The constructor defaults to `true`. `false` creates it hidden until `show()` |
| `alwaysOnTop` | Keep the window above normal windows. The default is `false` |
| `decorations` | Whether the OS window has a title bar and borders. Set only in the constructor. The default is `true` |
| `active` | Whether the window is focused when it opens. Set only in the constructor. The default is `true` |
| `maximized` | Whether the window opens maximized. Not fullscreen. The default is `false` |
| `transparent` | Composite the window's alpha. Set only in the constructor. The default is `false` |
| `minWidth` / `minHeight` | Minimum viewport size in CSS pixels. Unset when omitted |
| `maxWidth` / `maxHeight` | Maximum viewport size in CSS pixels. Unset when omitted |
| `requestAnimationFrame` / `cancelAnimationFrame` | Runs before this window's rendering update, at the refresh rate of the monitor that window is on. A Canvas 2D or `bitmaprenderer` change is presented on the next event-loop turn without this callback. After the window is closed, `requestAnimationFrame` returns `0` and does not queue a callback |
| `resizeTo(width, height)` | Sets the viewport size in CSS pixels, clamped to `minWidth` / `maxWidth` and `minHeight` / `maxHeight`. Does not resize `surface` |
| `resizeBy(x, y)` | Adds CSS pixels to the viewport size, with the same clamp. Does not resize `surface` |
| `moveTo(x, y)` / `moveBy(x, y)` | Move the frame in CSS pixels. Positive `y` is downward |
| `show()` / `hide()` | Show or hide the OS window |
| `focus()` | Focus this window |
| `close()` | Dispatches a cancelable `close` event on this window |
| `alert(message)` | Shows a modal dialog with one accept button. The label starts as OK. The message is `ToString`. Blocks until the user dismisses it |
| `confirm(message)` | Shows a modal dialog with accept and cancel buttons. The labels start as OK and Cancel. Returns `true` for the accept button |
| `prompt(message, defaultValue)` | Shows a modal dialog with a text field and accept and cancel buttons. The labels start as OK and Cancel. Returns the entered string, or `null` when cancelled. An omitted `defaultValue` is `""` |
| `pickFiles(options)` | Shows an open, save, or directory dialog. Resolves absolute paths, or `null` when cancelled |
| `setContextMenu(menu)` | Stores the menu an uncancelled context click shows. `null` clears it. Does not pop a menu |
| `showContextMenu(menu, x, y)` | Shows `menu` at CSS pixels in the client area. Does not replace `setContextMenu` |
| `setImeAllowed(allowed)` | IME for this window. The default is `false` |
| `setCompositionCaret(x, y, width, height)` | IME candidate rectangle, in CSS pixels relative to this window's client origin |
| `requestPointerLock()` / `exitPointerLock()` | Pointer lock for this window |
| `requestFullscreen()` / `exitFullscreen()` | Fullscreen for this window |
| `matchMedia(query)` | A `MediaQueryList` for this window's CSS size, `devicePixelRatio`, and display preferences. A `change` event fires when the result changes |

### Screen object

`Window.screen` is the `Screen` for the monitor that window is on. Reading it returns the same object. `Screen` is on the main global when `window` is enabled. A dedicated worker does not have it.

There is no global `screen` binding. The interface has no constructor. `Screen()` and `new Screen()` throw `TypeError` with `Illegal constructor`.

`width` and `height` are that monitor's size in CSS pixels. `availWidth` and `availHeight` are the area not covered by permanent operating-system interface, also in CSS pixels. Each length is rounded to the nearest integer. A non-finite or non-positive result is 0.

On macOS the available size excludes the menu bar and the Dock. On Windows it is the monitor work area, excluding the taskbar. On Linux the available size equals `width` and `height`.

`colorDepth` and `pixelDepth` are the same number: the bit depth of the video mode that matches the monitor's current resolution and refresh rate, excluding an alpha channel. A reported depth of 32 is returned as 24. When that mode is unknown, both are 24.

A headless window, a closed window, and a window whose monitor cannot be read report 0 for the four lengths and 24 for both depths. Moving the window onto another monitor updates the same object. `orientation` is absent.

### Surface fitting and rendering

`WindowSurface.objectFit` is `"scale-down"` by default. `"none"`, `"contain"`, `"cover"`, and `"fill"` are the other values. Matching is case-insensitive. Any other value is ignored. The surface bitmap is centered in the window. Pixels outside that rectangle are black. `"none"` does not scale. `"contain"` fits the whole bitmap inside. `"cover"` covers the window and may crop. `"fill"` stretches to the window. `"scale-down"` is `"none"` when the bitmap already fits, and `"contain"` otherwise.

`WindowSurface.imageRendering` is `"auto"` by default. `"smooth"`, `"crisp-edges"`, and `"pixelated"` are the other values. Matching is case-insensitive. Any other value is ignored.

- `"auto"` and `"smooth"` sample bilinearly.
- `"crisp-edges"` samples the nearest pixel.
- `"pixelated"` scales to the nearest integer multiple with nearest-neighbor, then samples bilinearly to the final size.

`"optimizeQuality"` is `"smooth"` and `"optimizeSpeed"` is `"pixelated"`. The property does not change a bitmap that is already the size of its fitted rectangle.

### Surface visibility

`WindowSurface.visibilityState` is `"visible"` or `"hidden"`. It is a getter with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. Sloppy-mode code, such as a `Function` body, ignores the assignment.

`innerWidth`, `innerHeight`, `outerWidth`, `outerHeight`, `devicePixelRatio`, `screen`, the screen and frame origins, `visible`, `decorations`, `active`, `transparent`, `maximized`, and the minimum and maximum sizes are the same kind of accessor on `Window`. `resizable`, `alwaysOnTop`, and `cursor` stay writable. On `WindowSurface`, `width`, `height`, `title`, `objectFit`, and `imageRendering` stay writable.

A new surface is `"visible"`. `visibilitychange` fires on the surface when the value changes. It does not bubble and cannot be cancelled.

The state follows whether that OS window is on screen: minimized, hidden, or fully covered is `"hidden"`. Losing focus does not hide the surface. Closing the window sets `"hidden"` and fires `visibilitychange` when the surface was visible. `requestAnimationFrame` keeps running while the surface is hidden.

### Canvas size and coordinates

`new OffscreenCanvas(w, h)` is a buffer with no window.

`width` and `height` on an `OffscreenCanvas`, and the same attributes on a `WindowSurface`, are `[EnforceRange] unsigned long long`. A finite value is truncated toward zero. A non-finite value, or a value outside 0 through `2^53 - 1`, throws `TypeError`.

Assigning either attribute reallocates that bitmap. On a `WindowSurface` the assignment does not change the window's CSS size.

The initial surface bitmap is device pixels: `round(cssWidth * devicePixelRatio)` by `round(cssHeight * devicePixelRatio)`. On a 2x display a 1280×720 window starts with a 2560×1440 surface.

`clientX`, `clientY`, `pageX`, `pageY`, `offsetX`, and `offsetY` are CSS pixels from the window's top-left, with `y` growing downward.

### Window media queries

`matchMedia` understands `screen` and `all`, `not` / `and` / `or`, and comma-separated lists. A condition nested in more than 256 parentheses makes the whole list `not all`.

Width and height use `px`. `min-width` and `max-width` remain, and level 4 ranges such as `(width >= 800px)` and `(200px <= width <= 800px)` work for `width`, `height`, `resolution`, and `device-pixel-ratio`.

`resolution` accepts `dppx`, `x`, `dpi`, and `dpcm`. `1dppx` is `devicePixelRatio`. `device-pixel-ratio` and `-webkit-device-pixel-ratio` are the same value, including the `min-` and `max-` prefixes.

Also recognized: `orientation`, `color-gamut` (`srgb`, `p3`, `rec2020`), `prefers-color-scheme`, `prefers-reduced-motion`, `prefers-contrast`, and `pointer`. An unknown feature or a broken query does not match. `MediaQueryList` and `MediaQueryListEvent` cannot be constructed with `new`.

### Animation frames

There is no global `requestAnimationFrame` on the main global. A frame belongs to a window. A dedicated worker has `requestAnimationFrame` and `cancelAnimationFrame`. A frame there runs the callback, then copies each transferred window canvas into the window that owns it. That window presents the copy on the next turn of the main event loop.

A window's animation frames run at the refresh rate of the monitor that window is on. On macOS that rate is the screen's maximum, so a variable-refresh display runs at its maximum while frames are scheduled. Linux and Windows use the monitor's current mode. The next frame after the window moves uses the new monitor. A rate that cannot be read, a rate below 10 Hz or above 1000 Hz, and a headless window run at 60 Hz.

A visible window starts a frame on a display refresh.

- On macOS that refresh is the window's display link.
- On Windows it is the vertical blank of the monitor that shows most of the window, read on a separate thread from that monitor's DXGI output.
- On Linux under Wayland it is the compositor's frame callback for the window's last present.

Input for that window is dispatched, then the `requestAnimationFrame` callbacks run, then the rendering update submits the frame for the next refresh. The runtime does not arm that next frame at a timestamp. A callback queued during the cycle waits for the next refresh. A refresh that arrives while the cycle is still running does not start another cycle, and a refresh from before the callback was queued does not start it.

If the refresh does not come within one refresh period, the cycle starts then, which keeps a hidden or occluded window animating. A Wayland cycle that presented nothing has no frame callback to wait for, so its successor is due one refresh period later.

There is no document, so there is no style or layout pass. An X11 window, a Windows output that reports no vertical blank, and a headless window have no refresh signal. There the next frame is due one refresh period after the frame that queued it.

Every callback in one frame receives the same timestamp: the time that frame started. That is the refresh that started it, the timer deadline, or the time the fallback started it, and it is never later than `performance.now()` in the callback. On Windows the refresh time is when the vertical-blank wait returned. On macOS and Wayland it is when the event loop received the refresh.

A dedicated worker uses the slowest of the monitor refresh rates among the open windows whose canvas it holds. Each worker follows only the canvases it holds. A window that has not transferred a canvas does not count, and `new OffscreenCanvas` does not count. With no transferred window canvas, the worker runs at 60 Hz. Closing a window, or moving one to another monitor, applies the next time that worker schedules a frame.

### Idle callbacks

`requestIdleCallback(callback)` and `cancelIdleCallback(handle)` are on the main `globalThis`. `IdleDeadline` cannot be constructed with `new`.

An idle period is at most 50ms. It also ends at the next timer or the next window animation frame when that comes first. The period does not start when less than 5ms remains before that timer or frame.

When a positive `timeout` expires, the callback runs even without an idle period: `didTimeout` is true and `timeRemaining()` is 0. A callback scheduled during an idle period runs in a later period, and that later period does not start until the current deadline.

Dedicated workers do not have these functions. A thrown callback is reported on `globalThis`.

### Dialog labels

`Yuzuko.setDialogLabels(labels)` replaces the button labels the runtime draws. It is installed on the main realm when `window` is enabled. A dedicated worker does not have it. The call does not open a dialog, does not require a window, and works in a headless process, including `yuzuko test`.

Omitted `labels`, or `undefined`, changes nothing. `null`, a string, or any other non-object throws `TypeError`.

Each present field must be a string. A number is not converted with `ToString`. An empty string or a string that contains NUL throws `TypeError`.

An omitted field keeps its current label. Unknown properties are ignored.

The fields are read in the order `ok`, `cancel`, `open`, `save`, `select`. A thrown getter stops the call and leaves every label unchanged.

The initial labels are `OK`, `Cancel`, `Open`, `Save`, and `Select`. `ok` is the accept button on alert, confirm, and prompt. `cancel` is the other button on confirm and prompt, and on a Linux file chooser. `open`, `save`, and `select` are the accept buttons on a Linux open, save, and directory chooser. The message and the window title stay the caller's strings. Intl and ICU do not supply these words.

- macOS alert, confirm, and prompt use `ok` and `cancel`.
- The Windows prompt uses them and widens its buttons when a label is longer than the English word.
- Linux alert, confirm, prompt, and the file chooser use the configured labels.

Linux alert and confirm do not use GTK's stock button text. Windows alert and confirm use `MessageBox`, so their buttons stay in the operating-system language and ignore these labels. macOS file dialogs and Windows file and directory dialogs use the system buttons and ignore them too.

- On Linux `_` in a label is shown as itself.
- On the Windows prompt `&` is shown as itself.

### File picker

`pickFiles(options)` returns a promise and the event loop keeps running while the native dialog is open. `alert`, `confirm`, and `prompt` block, as on the web; this does not. Every error below rejects the promise, including the `TypeError` of a bad option. The dialog is not attached to the window. Omitted `options`, or `undefined`, uses the defaults. `null`, a string, or any other non-object throws `TypeError` before the window is checked. A closed window rejects `InvalidStateError`. A headless process, including `yuzuko test` and `YUZUKO_HEADLESS=1`, throws `NotSupportedError`. There is no `pickSaveFile`, no `pickDirectory`, and no File System Access API.

`mode` is `"open"`, `"save"`, or `"directory"`. An omitted `mode` is `"open"`. Any other value throws `TypeError`. `"open"` selects existing files. `"save"` asks for one file name. `"directory"` selects one directory and can create a directory. `multiple` applies only to `"open"`. `filters` applies to `"open"` and `"save"`. `suggestedName` applies only to `"save"`. A field that does not apply throws `TypeError`. Unknown properties are ignored.

`multiple` defaults to `false` and must be a boolean when present.

`filters` is an array of `{ name, extensions }`. `extensions` is an array of extensions without a leading dot. A token that is exactly `*` selects every file. Other extensions in that same filter are ignored, and that filter may sit beside other filters.

An empty `extensions`, a missing `extensions`, or a value that is not an array throws `TypeError`. An extension that is empty or contains `/`, `\`, `.`, NUL, or `*` throws `TypeError`.

`name` and each extension are converted with `ToString`. A `name` that contains NUL throws `TypeError`. An empty or omitted `name` is `All files` when the filter selects every file, and otherwise the extensions joined by `, `.

`suggestedName` is a file name for `"save"`. An empty name, `/`, `\`, or NUL throws `TypeError`. `.` is allowed.

`"open"` with `multiple: false`, `"save"`, and `"directory"` each resolve an array of one path. Cancelling, or accepting an empty selection, resolves `null`.

Each returned path receives a session read grant. `"save"` and `"directory"` also receive a session write grant. A sticky deny of that path stores nothing. The paths are absolute and are not canonicalized.

Linux shows a GTK 3 chooser and does not parent it to the winit window.

Windows and Linux show each filter, including one that selects every file, as its own choice. macOS keeps one allowed-type list: extensions from every filter are united, and there is no separate choice for each `name`. If any filter selects every file, or `filters` is omitted, macOS allows every file.

`"directory"` does not use those filters. macOS uses `NSOpenPanel` and chooses directories only. Linux shows a GTK 3 folder chooser. Windows shows `SHBrowseForFolder`, parented to the window, with `BIF_RETURNONLYFSDIRS`, `BIF_NEWDIALOGSTYLE`, and `BIF_EDITBOX`.

The dialog title is the window title. On Linux the chooser's accept button is `open`, `save`, or `select`, and its cancel button is `cancel`. macOS and Windows file dialogs use the system buttons.

### File drop

A file dragged over a window dispatches `dragenter` and then `dragover` on that window's `WindowSurface`. The events bubble through the `Window`. They are not delivered to `Yuzuko`.

Leaving without a drop dispatches `dragleave` on that same path. Releasing the files dispatches `drop` on that path.

`dragenter`, `dragover`, and `drop` can be cancelled. `dragleave` cannot. None of the four are composed.

`ondragenter`, `ondragover`, `ondragleave`, and `ondrop` are on both the window and the surface. Each drag event carries its own `DataTransfer`.

The drag store's `effectAllowed` is `"all"` and `dropEffect` starts as `"none"`.

`dragenter`, `dragover`, and `dragleave` are protected. `types` lists `"Files"` when the drag contains a file. `items` lists one file item per path.

- `kind` is `"file"` and `type` is that file's media type.
- `files` is an empty `FileList`.
- `getData` returns `""`.
- `getAsFile` returns null.
- `getAsString` does not call its callback.

`drop` is read-only. `files` lists a `File` for each path, in the reported order, and `getAsFile` returns that file.

`setData`, `clearData`, and `items.add`, `remove`, and `clear` do nothing while the store is protected or read-only. `items.add` returns null.

`effectAllowed` ignores assignment unless the store is read/write. `dropEffect` accepts a value in every mode. `setDragImage` is absent.

There is no drag source and no element to hit-test. The whole surface is the drop target.

These host events use coordinates 0. `button` is 0, so `which` is 1. `view` and `relatedTarget` are null.

One hover batch dispatches one `dragenter` and one `dragover`. `preventDefault` does not reject the operating-system drop.

A dropped `File` keeps the path and does not read it until something asks for the bytes. `name` is the file name. `type` comes from the extension, and an unknown extension or a directory is `""`. A directory and a missing path have size 0 and an empty body.

`lastModified` is the modification time in Unix milliseconds, or the current time when that time cannot be read. `webkitRelativePath` is `""`.

Reading a dropped `File`, including `text`, `arrayBuffer`, `bytes`, `stream`, `textStream`, and a `slice`, does not check read permission and does not store a session grant. A later deny of that path leaves those reads allowed. The protected drag events do not read the file.

The paths are absolute and are not canonicalized. A relative path is joined to the process current directory.

Several files in one hover become one `dragenter` and one `dragover`. Several files in one drop become one `drop`. `dragleave` lists the paths from the last hover, in protected mode.

macOS, Windows, and X11 deliver these events. Wayland does not. A headless window, including `yuzuko test`, does not receive an operating-system drop. `Yuzuko.__test.inject` delivers the same events when `YUZUKO_TEST_INPUT=1`.

### Frame order

Canvas 2D drawing, a `bitmaprenderer` update, a bitmap copied from a worker frame, a WebGL or WebGL 2 clear, draw, or blit that writes the default framebuffer, and a change to `objectFit` or `imageRendering` are presented on the next turn of the event loop. That includes drawing at the top level of a script.

The present runs once. It does not repeat until one of those changes again, and it does not queue an animation frame.

A due animation frame still runs first, and drawing done by that callback is included in the same present. WebGPU still updates only in the steps below.

For each window:

1. Dispatch that window's OS events to its `Window`, one at a time, and run a microtask checkpoint after each event.
2. When an animation frame is due, run the `requestAnimationFrame` callbacks already queued on that window. Callbacks queued during those callbacks wait for the next frame.

   A visible window becomes due on the display refresh described above, and that is the start of the cycle. On a window without a refresh signal, if this frame is still running when the next frame's deadline has passed, the next frame runs one refresh period after this frame returns, and the event loop pumps the operating system before it.
3. Run a microtask checkpoint.
4. When that frame ran, or the canvas changed as described above, update that surface.

   - For WebGPU, follow "update the rendering of a WebGPU canvas": expire the current texture and present.
   - For Canvas 2D, rasterize the recorded commands and present.
   - For `bitmaprenderer`, present the transferred bitmap.
   - For WebGL and WebGL 2, present the drawing buffer, then clear it when `preserveDrawingBuffer` is false.

   A later present before anything draws into the cleared buffer, such as an OS redraw or an animation frame that did not draw, shows the frame that was presented, not the cleared buffer.
5. If another animation frame is queued, request a redraw of that window.

A timer that is already due runs before that frame. A task queued on this realm does not.

An `AudioContext` that is playing refills its output on that kind of task, a few milliseconds at a time. The next refill waits while a frame is already due, so the refill cannot skip the window. The refill starts when less than 80 ms of output is buffered, and it fills 100 ms.

When less than 20 ms of output is buffered, that refill runs before other tasks queued on the realm. A due timer and a due animation frame still run first.

When only timers or idle callbacks remain, the event loop sleeps until the next timer or idle deadline.

`getCurrentTexture()` returns the same `GPUTexture` until that surface's rendering update for the frame. The next call after the update returns a new texture.

`close` is cancelable. If `preventDefault()` is not called, only that window is destroyed.

While `close` is being dispatched, and while the `visibilitychange` that follows a close that was not cancelled is being dispatched, the window is still open, so `requestAnimationFrame` queues a callback and returns a positive handle. Destroying the window drops callbacks queued on it, including one queued in those listeners.

After the window is closed, `requestAnimationFrame` returns `0` and does not queue a callback or request a redraw. `0` is never a live handle. `cancelAnimationFrame` does nothing for an unknown handle, including `0`. A callback that is already running can call `close()` and then `requestAnimationFrame`, which returns `0`.

Other windows and outstanding timers or promises remain. When no `Window` or `Tray` is open and the task queue is empty, the process exits with status 0. An uncaught exception and an unhandled rejection exit with status 1. `Yuzuko.exit` ends the process with the status from that call before this idle exit.

An exception is uncaught when no `error` listener prevents it, including one passed to `reportError` and one a `Worker` reports. In `yuzuko run` and a packaged application, the process prints it and exits 1 at once, as in Deno. An `unhandledrejection` listener that prevents the event keeps the process running. The REPL and `--watch` print the error and continue.

A promise microtask runs before the next macrotask. A due timer runs before a completed task queued on the realm, except that after a timer runs, a completed task that is waiting runs before the next timer. A timer scheduled from a timer callback nested more than five deep waits at least 4 ms, and a timer scheduled from the microtask checkpoint after that callback is not nested. Posting a V8 foreground task wakes the event loop.

When the connection to the window system ends, for example because the Wayland compositor or the X server exits, every open `Window` receives `close` as it does when the operating system destroys it. The runtime prints `error: The connection to the window system was lost (status N).` to stderr once, where N is winit's exit status, and stops running the window event loop.

After that, `new Yuzuko.Window()` throws `TypeError` with `The connection to the window system was lost.` Timers, promises, and other work continue.

On Linux, winit loads libxkbcommon-x11 for an X11 connection. When that library cannot be loaded, the runtime connects only to Wayland. When that connection also fails, `new Yuzuko.Window()` throws `TypeError`, and the message says that X11 was not tried because `libxkbcommon-x11.so.0` could not be loaded.

### Headless mode

`YUZUKO_HEADLESS=1` makes `Window` skip OS window creation. The drawing buffer and animation frames (60 Hz) still run on the object. `yuzuko test` creates windows headless. Input injection is `Yuzuko.__test`.

`Yuzuko.__test.collectGarbage()` runs a full collection of the JavaScript and host-object heaps, and `Yuzuko.__test.mediaListCount(window)` returns how many `MediaQueryList`s that window still holds. A window holds a `MediaQueryList` alive only while it has a listener, an `onchange` handler, or a legacy `addListener` callback. A list without one is collected once script drops it.

`Yuzuko.__test.messagePortCount()` returns how many `MessagePort` objects this realm still tracks. A port script has dropped is removed once it has no `message` or `messageerror` listener and no queued message or message error. `Yuzuko.__test.accessibleNodeCount()` returns how many `AccessibleNode` weak handles the realm still holds, and `Yuzuko.__test.accessibleWindowCount()` returns how many window accessibility records are still stored.

`yuzuko test` installs those members only when `YUZUKO_TEST_INPUT=1`. `yuzuko run` and `yuzuko repl` do not install them.

`YUZUKO_PRESENT_READBACK=1` installs `Yuzuko.__test.swapchainPixel` on `yuzuko run` and on `yuzuko test`. It returns the center pixel of that window's latest swapchain present, as RGBA unorm8, or `null` when that present was not copied.

## Input

OS events come from winit 0.30. The mapping below is fixed.

`PointerEvent` is the source of truth. Its target is that window's `WindowSurface`, not `globalThis`. The path is the surface, then the `Window`.

Capturing listeners on the window run first, then listeners on the surface, then bubbling listeners on the window when the event bubbles. `stopPropagation()` skips the rest of that path. `stopImmediatePropagation()` also skips the remaining listeners on the current object. During dispatch, `composedPath()` is `[surface, window]`.

The `pointerId` space is per window.

UI Events then derives `mousemove`, `mousedown`, `mouseup`, `click`, `dblclick`, `auxclick`, and `contextmenu` on that same path. `gotpointercapture` and `lostpointercapture` use it too. A contact whose `pointerType` is `"touch"` also dispatches a `TouchEvent` on that path, between the pointer event and those mouse events. `WheelEvent` is dispatched on the `Window`.

`Window`, `WindowSurface`, `AccessibleNode`, `Tray`, `Yuzuko.dock`, and `Yuzuko` expose event-handler attributes.

- `Window` has `onclose`, `onresize`, `onfocus`, `onblur`, `onmenuclick`, `onkeydown`, `onkeyup`, `onwheel`, `oncompositionstart`, `oncompositionupdate`, `oncompositionend`, `onpointerlockchange`, and `onpointerlockerror`.
- `Window` and `WindowSurface` both have:

  - `ondragenter`
  - `ondragover`
  - `ondragleave`
  - `ondrop`
  - `onpointerdown`
  - `onpointerup`
  - `onpointermove`
  - `onpointerrawupdate`
  - `onpointercancel`
  - `onpointerover`
  - `onpointerout`
  - `onpointerenter`
  - `onpointerleave`
  - `ongotpointercapture`
  - `onlostpointercapture`
  - `ontouchstart`
  - `ontouchmove`
  - `ontouchend`
  - `ontouchcancel`
  - `onmousedown`
  - `onmouseup`
  - `onmousemove`
  - `onmouseover`
  - `onmouseout`
  - `onmouseenter`
  - `onmouseleave`
  - `onclick`
  - `ondblclick`
  - `onauxclick`
  - `oncontextmenu`
- `WindowSurface` also has `onvisibilitychange`, `onbeforeinput`, `oncopy`, `oncut`, and `onpaste`.
- `AccessibleNode` has `onaccessibleclick`, `onaccessiblecontextmenu`, `onaccessibledecrement`, `onaccessiblefocus`, `onaccessibleincrement`, `onaccessiblescrollintoview`, and `onaccessiblesetvalue`.
- `Tray` has `onclick` and `onmenuclick`.
- `Yuzuko.dock` has `onmenuclick` and `onreopen`.
- `Yuzuko` has `onmenuclick` on the main realm. A dedicated worker does not have it.

An attribute starts as `null`. Assigning a function stores it and registers that function as a listener with `capture` false, `once` false, and `passive` false. Assigning a function that is already registered for that event and `capture` false does not add a second listener. A later assignment replaces that listener's callback and keeps its position.

`null`, `undefined`, and any value that is not a function remove that listener and store `null`. The getter returns the stored function, or `null`. `removeEventListener` of the stored function leaves the attribute value unchanged, and the event does not call it until the attribute is assigned again.

The listener receives the event and has `this` set to the current target. A throw is reported the same way as a listener added with `addEventListener`.

The attributes of `Window`, `WindowSurface`, `Tray`, and `AccessibleNode` are on the prototype. `Yuzuko.onmenuclick` and the dock attributes are own properties. A getter or setter whose `this` is not the host object throws `TypeError` with `illegal invocation`.

A `PointerEvent` carries:

- `pointerId`, `pointerType` (`"mouse"`, `"pen"`, `"touch"`), and `isPrimary`
- `clientX` / `clientY`, `screenX` / `screenY`, and `offsetX` / `offsetY` (CSS pixels from that surface's origin). `layerX` / `layerY` are those same `offsetX` / `offsetY` values. There is no stacking context to measure from
- `button` and `buttons`
- `pressure`, `tangentialPressure`, `tiltX`, `tiltY`, `twist`, `width`, and `height`. Missing OS values are 0. A mouse uses `pressure` 0.5 while a button is down and 0 otherwise
- `movementX` / `movementY`, which are relative while the pointer is locked
- `ctrlKey`, `shiftKey`, `altKey`, `metaKey`, and `timeStamp`
- `getCoalescedEvents()` on `pointermove` and `pointerrawupdate`. A `pointermove` returns the moves coalesced into that frame. A `pointerrawupdate` returns one event, and that event's type is `pointerrawupdate`
- `setPointerCapture`, `releasePointerCapture`, and `hasPointerCapture` on that surface's `Window`

### Mouse and UI event constructors

`MouseEvent`, `WheelEvent`, `PointerEvent`, and `DragEvent` constructors take a required type, so each function's `length` is 1. `MouseEvent`, `WheelEvent`, and `DragEvent` floor `screenX`, `screenY`, `clientX`, `clientY`, `pageX`, `pageY`, `offsetX`, `offsetY`, `layerX`, and `layerY`. A `PointerEvent` whose type is `click`, `auxclick`, or `contextmenu` does the same. Any other `PointerEvent` type keeps those coordinates as doubles, except `layerX` and `layerY`, which stay floored.

### Legacy event initializers

`initMouseEvent(type, bubbles, cancelable, view, detail, screenX, screenY, clientX, clientY, ctrlKey, altKey, shiftKey, metaKey, button, relatedTarget)` writes those fields unless the event is already dispatching. The tenth argument is `altKey` and the eleventh is `shiftKey`. Omitted arguments use the legacy defaults: booleans false, coordinates and `detail` and `button` 0, and `view` and `relatedTarget` null.

It does not change `buttons`, `movementX`, `movementY`, or `isTrusted`. `view` must be this realm's global object or null.

`DragEvent`, `PointerEvent`, and `WheelEvent` inherit `initMouseEvent`. It does not change `dataTransfer`, pointer fields, or wheel deltas.

`initUIEvent(type, bubbles, cancelable, view, detail)` writes those fields unless the event is already dispatching. Omitted booleans are false, `view` is null, and `detail` is 0. It does not change `which`, `composed`, or `isTrusted`. `view` must be this realm's global object or null.

`initKeyboardEvent(type, bubbles, cancelable, view, key, location, ctrlKey, altKey, shiftKey, metaKey)` writes those fields unless the event is already dispatching. Omitted booleans are false, `view` is null, `key` is `""`, and `location` is 0, including when an earlier call set them. It does not change `detail`, `code`, `repeat`, `isComposing`, `charCode`, `keyCode`, `which`, or a lock modifier.

`initCompositionEvent(type, bubbles, cancelable, view, data)` writes those fields unless the event is already dispatching. Omitted booleans are false, `view` is null, and `data` is `""`. It does not change `detail`.

`initCustomEvent(type, bubbles, cancelable, detail)` writes those fields unless the event is already dispatching. An omitted `detail`, and an explicit `undefined`, are null. A passed value is stored by identity.

`initEvent`, `initUIEvent`, `initMouseEvent`, `initKeyboardEvent`, `initCompositionEvent`, and `initCustomEvent` convert every argument before they notice that the event is dispatching, so a rejected `view` still throws `TypeError` and leaves the event unchanged. They do not clear `stopPropagation`, `stopImmediatePropagation`, or `defaultPrevented`, and they do not set `isTrusted` to false or `target` to null.

### Legacy event attributes and modifiers

`MouseEvent.x` and `MouseEvent.y` are `clientX` and `clientY`, including the same floor. `MouseEvent.which` is `button + 1` when `button` is not negative, and 0 when it is. `UIEvent.which` comes from `UIEventInit.which` and defaults to 0. `KeyboardEvent.which` stays the field from its own dictionary.

`Event.cancelBubble` is true after `stopPropagation()`. Setting it to true stops propagation for later targets. Setting it to false does nothing.

The end of a dispatch clears the stop flags, so the same event can be dispatched again.

`MouseEventInit`, `KeyboardEventInit`, and `TouchEventInit` accept `modifierAltGraph`, `modifierCapsLock`, `modifierFn`, `modifierFnLock`, `modifierHyper`, `modifierNumLock`, `modifierScrollLock`, `modifierSuper`, `modifierSymbol`, and `modifierSymbolLock`. `getModifierState` on a mouse, pointer, wheel, drag, or keyboard event reports those names. A host event leaves every lock key false.

### DragEvent and WheelEvent construction

`new DragEvent(type)` has `dataTransfer` null. Only a `DataTransfer` the runtime created is accepted. It is stored and returned as that same object, including when its prototype is null. `Symbol.hasInstance` is not consulted. Any other value throws `TypeError` with `The provided value is not of type 'DataTransfer'.` A constructed `DragEvent` does not start a drag session.

An operating-system file drag dispatches the events in File drop. A dedicated worker has neither `DragEvent` nor `DataTransfer`.

`WheelEvent.momentum` is false unless the constructor dictionary sets it. A host `wheel` event is false: the runtime does not synthesize scroll inertia. `DOM_DELTA_PIXEL`, `DOM_DELTA_LINE`, and `DOM_DELTA_PAGE` are 0, 1, and 2 on both the constructor and the prototype. They are enumerable and neither writable nor configurable.

### Touch input

`navigator.maxTouchPoints` is the largest number of simultaneous contacts among connected touch screens. Each access reads that count from the operating system. A trackpad is not a touch screen.

When no touch screen is connected, the value is 0. A touch screen that does not report a maximum counts as 1. Several touch screens contribute the largest count, not the sum.

- On Windows the count is `SM_MAXIMUMTOUCHES` when `SM_DIGITIZER` is ready and reports integrated or external touch, and a non-positive maximum still counts as 1.
- On Linux the count is the `ABS_MT_SLOT` span of a direct evdev touch screen (`INPUT_PROP_DIRECT`, `BTN_TOUCH`, and an X/Y axis).

Opening that event node is not a permission check, and a screen whose slot count cannot be read counts as 1.

On macOS the count is the Contact Count Maximum in the report descriptor of a HID digitizer whose usage is Touch Screen (`0x0D` / `0x04`). Touch Pad (`0x05`) is skipped, and the registry is read without opening the HID device.

The attribute is on the main global only. A dedicated worker does not have it.

A host touch contact remains a `PointerEvent` with `pointerType` `"touch"`, and the same contact also dispatches a trusted `TouchEvent` on that surface, then the `Window`. `touchstart`, `touchmove`, and `touchend` bubble, are composed, and are cancelable. `touchcancel` bubbles, is composed, and is not cancelable.

`view` is this realm's global object and `detail` is 0. `ctrlKey`, `shiftKey`, `altKey`, and `metaKey` follow the pointer.

The order is `pointerdown`, `touchstart`, `mousedown`; then each `pointerrawupdate`, the `pointermove`, one `touchmove`, and `mousemove`; then `pointerup`, `touchend`, `mouseup`, and the click events, then `lostpointercapture` when that pointer was captured. A cancel is `pointercancel`, `touchcancel`, then `lostpointercapture` when captured.

Cancelling `touchstart`, `touchmove`, or `touchend` skips the mouse compatibility events that follow that touch event. The pointer events still run. A mouse or pen pointer does not dispatch a `TouchEvent`.

`touches` and `targetTouches` list the contacts still on that surface, in the order they began. Every contact uses the surface as `Touch.target`, so the two lists contain the same `Touch` objects.

`changedTouches` is the contact that changed. On `touchstart` and `touchmove` that object is the same one as in `touches`. `touchend` and `touchcancel` omit the ended contact from `touches` and `targetTouches` and keep it only in `changedTouches`.

A move for an unknown contact adds it and still dispatches. An end for an unknown contact dispatches with that point only in `changedTouches`.

Coordinates are unrestricted doubles. `clientX`, `clientY`, `screenX`, and `screenY` match the pointer's CSS pixels. `pageX` and `pageY` equal `clientX` and `clientY`.

`force` is the pointer pressure. `radiusX`, `radiusY`, and `rotationAngle` are 0. `altitudeAngle` is `Math.PI / 2`, `azimuthAngle` is 0, and `touchType` is `""`. The runtime does not read a pen angle from the operating system.

`identifier` is that contact's `pointerId`. An operating-system touch uses `2 + (winit id % 1_000_000)`.

### Pointer raw updates, lock, and fullscreen

`pointerrawupdate` is a `PointerEvent` for each pointer move the operating system reports, including while the pointer is locked. It is dispatched on that surface before the `pointermove` for the same samples. It bubbles and is not cancelable.

Its `movementX` and `movementY` are that sample's movement. Several moves that one turn coalesces into a single `pointermove` each dispatch their own `pointerrawupdate`.

An unlocked move comes from winit `WindowEvent::CursorMoved`. While the pointer is locked, a move comes from winit `DeviceEvent::MouseMotion` and `CursorMoved` is not turned into a pointer event.

Pointer lock is `win.requestPointerLock()` and returns a promise. Success dispatches `pointerlockchange` on that window. Failure dispatches `pointerlockerror` on that window. The implementation is winit cursor grab plus hiding the cursor. Lock is per window. `movementX` and `movementY` on the locked move are that motion's delta.

Fullscreen is `win.requestFullscreen()`. Leaving it is `win.exitFullscreen()`.

### Keyboard and IME

`keydown` and `keyup` are `KeyboardEvent`s. The fields are `key`, `code`, `location`, `repeat`, `isComposing`, the four modifiers, and `timeStamp`. `key` comes from the winit logical key. `code` maps the physical key to a UI Events code. The map lives in `yuzuko_window`. An unknown key is `"Unidentified"`. `charCode` and `keyCode` come from the constructor dictionary. A host key event leaves both at 0.

IME does not run while the window's `setImeAllowed` is `false`. The default is `false`. A text field calls `setImeAllowed(true)` and `setCompositionCaret(...)`.

winit `Ime` maps as follows:

| winit | DOM |
| --- | --- |
| `Enabled` | `compositionstart` with `data === ""` |
| `Preedit(text, range)` | `compositionupdate` with `data === text` |
| `Commit(text)` | `compositionend` with `data === text` |
| `Disabled` | `compositionend` when a composition is open |

### Composition events

While the preedit string is non-empty, the corresponding `keydown` and `keyup` have `isComposing === true`. After `compositionend`, one `beforeinput` with `inputType` `"insertText"` and the committed string is dispatched on that surface. `beforeinput` during composition uses `insertCompositionText`.

### Input event constructors

The interfaces `UIEvent`, `FocusEvent`, `MouseEvent`, `WheelEvent`, `DragEvent`, `KeyboardEvent`, `CompositionEvent`, `InputEvent`, `PointerEvent`, `Touch`, `TouchList`, and `TouchEvent` are web standards and live on the main global when `window` is enabled. A dedicated worker does not have them.

`TouchList` has no constructor. `new TouchList()` throws `TypeError` with `Illegal constructor`.

`new Touch(init)` requires `identifier` and `target`. `target` is a host `EventTarget`, including a host subclass. `globalThis` is not accepted. `Symbol.hasInstance` and the instance's prototype are not consulted. An impostor throws `TypeError` with `The provided value is not of type 'EventTarget'.` A missing required member throws `TypeError`.

`clientX`, `clientY`, `screenX`, `screenY`, `pageX`, `pageY`, `radiusX`, `radiusY`, `rotationAngle`, and `force` default to 0. An omitted `altitudeAngle` is `Math.PI / 2`, an omitted `azimuthAngle` is 0, and an omitted `touchType` is `""`.

`new TouchEvent(type)` is not cancelable. `touches`, `targetTouches`, and `changedTouches` default to empty `TouchList` objects.

`TouchList` indices are the `Touch` objects. `item(index)` returns `null` when `index` is past the end. An index cannot be assigned or deleted.

winit and the host OS can disagree with browsers, including a Windows `key` of `"Process"` and `compositionstart` arriving on the other side of `keydown`. Record each observed difference in `docs/deviations.md` with the OS name. The acceptance bar is that the composing string and the committed string are readable from `data`.

If `keydown` calls `preventDefault()`, that key does not produce a normal text input. A `Commit` the OS has already produced is still delivered as `compositionend`.

### Keyboard lock

`navigator.keyboard` is installed with the `window` feature on the main global. It is the same object on every read. `Keyboard` extends `EventTarget`. A dedicated worker does not have `navigator.keyboard`, `Keyboard`, or `KeyboardLayoutMap`. Those names are absent when `window` is off.

`getLayoutMap()` returns a promise of a readonly `KeyboardLayoutMap`. The promise settles in the same turn. There is no secure-context gate and no focused-window requirement. `new KeyboardLayoutMap()` throws `TypeError` with `Illegal constructor`. The map's keys are UI Events `code` values and its values are the unmodified `key` values. `size`, `get`, `has`, `entries`, `keys`, `values`, `forEach`, and `@@iterator` are the readonly maplike operations. `get` of a missing code returns `undefined`.

Named keys keep their UI Events key values. `Enter` and `NumpadEnter` are `"Enter"`. `Space` is `" "`. `AltLeft` and `AltRight` are `"Alt"`. `ControlLeft` and `ControlRight` are `"Control"`. `MetaLeft` and `MetaRight` are `"Meta"`. `ShiftLeft` and `ShiftRight` are `"Shift"`. Arrow, navigation, lock, and function keys `F1` through `F12` use those code names as their values. `ContextMenu`, `Pause`, and `PrintScreen` do the same.

Writing keys are `KeyA` through `KeyZ`, `Digit0` through `Digit9`, `Minus`, `Equal`, `BracketLeft`, `BracketRight`, `Backslash`, `Semicolon`, `Quote`, `Backquote`, `Comma`, `Period`, `Slash`, `IntlBackslash`, `Numpad0` through `Numpad9`, `NumpadDecimal`, `NumpadMultiply`, `NumpadAdd`, `NumpadSubtract`, and `NumpadDivide`. They are read from the current operating-system layout with no modifiers.

A dead key is `"Dead"`. A key that layout does not translate uses the US QWERTY character. If the layout cannot be read, every writing key uses that US map. Codes outside this set are absent.

- macOS reads the keyboard layout input source, not the input-method source, and translates with `UCKeyTranslate`.
- Windows translates with `ToUnicodeEx` for the thread layout.
- Linux compiles the process XKB keymap from empty rule names.

`layoutchange` is a trusted event on `navigator.keyboard`. It does not bubble and cannot be cancelled. `onlayoutchange` is the handler.

The runtime records a layout identity when it polls, and only after `navigator.keyboard` exists. The first recorded identity does not fire. A later poll whose identity differs fires the event.

- macOS identity is that input source's id.
- Windows identity is the thread layout handle.
- Linux identity is the compiled keymap text, read at most once a second.

A desktop layout switch that does not change that text does not fire `layoutchange`. An input-method mode change that leaves the keyboard layout in place does not fire it.

`lock(keyCodes)` reserves UI Events `code` values for the focused window. An omitted argument, `undefined`, or an empty list reserves every key.

Each code is converted with `ToString`. A code is accepted when this runtime can report it from `KeyboardEvent.code`, including `"Unidentified"`. A duplicate is stored once.

A list longer than 1024 codes rejects `TypeError` with `The key code list is too long`. A value that is not iterable rejects `TypeError` with `The key code list is not a sequence`.

The promise settles in the same turn. A later `lock` replaces the reserved codes and does not reject the earlier call with `AbortError`.

Fullscreen is not required. There is no permission prompt. Holding Escape does not show an overlay and does not leave fullscreen.

No focused window rejects `InvalidStateError` with `No window is focused` and leaves the previous reservation. A code this runtime cannot report rejects `InvalidAccessError` with `The key code is not a valid code` and clears the reservation. `unlock()` clears it. Closing the focused window clears it. Losing focus keeps the reservation and drops the operating-system inhibitor until a window of this process is focused again.

Reserved keys still dispatch `keydown` and `keyup` on that window. A headless process records the reservation and does not change operating-system shortcuts.

macOS calls `PushSymbolicHotKeyMode` with `kHIHotKeyModeAllDisabled` while the lock reserves every key (an empty list) or contains `Escape`, `Tab`, `Space`, `MetaLeft`, or `MetaRight`, and only while a window of this process is focused. The mode applies while the process is frontmost. Command-Tab and Command-Option-Escape stay with the system. Without assistive access the call does not change shortcuts. A list that names none of those keys does not change the symbolic hotkey mode.

Windows installs a low-level keyboard hook while a lock is held and a window is focused. The hook swallows a reserved key only when a window of this process is in the foreground, then posts that key to the window. Ctrl+Alt+Delete stays with the system. If the hook cannot be installed, `lock()` still resolves.

Linux calls `XGrabKeyboard` on an X11 window only when the lock reserves every key, and only while that window is focused. A partial list does not grab. Wayland does not grab, so compositor shortcuts stay with the compositor. A failed grab still resolves `lock()`.

### Window focus and resize

Focus changes dispatch `focus` and `blur` as `FocusEvent`s on that `Yuzuko.Window`. They do not bubble or cancel, and `relatedTarget` is null. `WindowSurface` does not receive them. Resize and scale-factor changes dispatch `resize` on the window. Size is read from `innerWidth` and `innerHeight`.

## Gamepad

Yuzuko implements the web Gamepad API. `navigator.getGamepads()` returns the connected gamepads. `gamepadconnected` and `gamepaddisconnected` fire on `globalThis`, which also has `ongamepadconnected` and `ongamepaddisconnected`. These do not live on `Yuzuko`.

Physical devices are read with gilrs while the event loop runs, and an already-connected device is exposed without waiting for a button press.

### Gamepad haptics

`GamepadHapticActuator.effects` is a frozen array listing `"dual-rumble"` when that device can play force feedback, and is otherwise empty. `playEffect("dual-rumble")` drives the low-frequency and high-frequency motors. Magnitudes are in the range [0, 1]. `duration` and `startDelay` are milliseconds, and their sum is capped at 5000.

The playing promise resolves `"complete"` when that time has elapsed. It resolves `"preempted"` when another effect replaces it, when `reset()` stops it, or when the gamepad disconnects. `reset()` resolves `"complete"` while the gamepad is connected.

`effects` also lists `"trigger-rumble"` after `"dual-rumble"` when that device can play it. `playEffect("trigger-rumble")` drives the left and right trigger motors and does not send those magnitudes to the dual-rumble motors. A DualSense lists it when its trigger output can be written.

A parameter that is not a valid effect rejects `TypeError`. A call on a disconnected gamepad rejects `InvalidStateError`.

### Gamepad touch and motion

`hand` is `"left"` or `"right"` for a Joy-Con of that side, and `""` otherwise. `touches` stays empty until a touch report. A DualShock 4 or DualSense contact is normalized to [-1, 1], and `surfaceDimensions` is the surface size in pixels, 1920 by 942 or 1920 by 1080.

`pose` is null until a motion sample, and the same object is returned while that sample exists. Orientation is the device frame. A physical pad reports no position: `hasPosition` is false, and `position` and `linearVelocity` are null.

Angular velocity and linear acceleration come from the gyro and the accelerometer. Angular acceleration appears after a second sample. The scales are 1024 LSB per degree per second and 8192 LSB per g. Calibration is not applied.

Two controllers with the same vendor and product follow device-path order. Motion and touches update on later polls while a window is open.

## Clipboard

`navigator.clipboard` has `writeText`, `readText`, and `write`. `write` accepts every representation `ClipboardItem.supports` accepts. Reads and writes succeed only after a pointer or key press on the focused `Window`. The same calls reject with `NotAllowedError` without that action, and when the window is not focused. There is no permission prompt. `copy`, `cut`, and `paste` are dispatched on that surface.

`write` reads the files of an item and decodes its `image/png` off the realm thread, and updates the clipboard when that finishes. A `write` or `writeText` called before then keeps its own data on the clipboard.

`new ClipboardItem(items)` stores every entry whose key parses as a MIME type. A key that starts with `web ` is a custom format, and the suffix must parse as a MIME type. Parameters are kept.

- A malformed key throws `TypeError` with `The clipboard type is not valid`.
- An empty record throws `TypeError` with `ClipboardItem requires data`.
- The same MIME type and custom flag twice throws `TypeError` with `The clipboard type is already present`.

`types` is a frozen array of those keys. A custom format is `web ` plus the serialized MIME type.

`getType` resolves a `Blob`. A string value is UTF-8 and the blob type is that key, including the `web ` prefix. A `Blob` value keeps its own type.

A missing type rejects `NotFoundError`. A type that does not parse rejects `TypeError`. `ClipboardItem.supports` returns true for `text/plain`, `text/html`, `image/png`, `text/uri-list`, and `image/svg+xml`, and for a `web ` custom format whose suffix is a MIME type without parameters.

`write` stores every representation `ClipboardItem.supports` accepts from the first item, in that order. An item with none of them rejects `NotSupportedError` with `The clipboard type is not supported`.

macOS publishes those representations in one pasteboard update. `image/png` is published when the PNG decodes.

Windows and Linux publish `text/html` together with `text/plain` when the item has no decodable `image/png`, and otherwise publish `text/plain` and then `image/png`. When both are present, the operating-system clipboard ends up holding the image.

`text/uri-list`, `image/svg+xml`, and web custom formats stay in the process cache on Windows and Linux. `read` returns that cache.

`DataTransfer` is on the main global when `window` is enabled. `new DataTransfer()` creates an empty read/write store. `dropEffect` and `effectAllowed` start as `"none"`.

A dedicated worker has no `DataTransfer`. `setDragImage` is absent. `DragEvent` is a separate constructor and does not carry this store unless script passes it.

`DataTransferItem`, `DataTransferItemList`, and `FileList` have no constructor. `new DataTransferItem()`, `new DataTransferItemList()`, and `new FileList()` throw `TypeError` with `Illegal constructor`.

### DataTransfer string data

`types` is a frozen array of the string formats, in list order, then `"Files"` when the list contains a file. `"Files"` is last. The same array is returned until the list changes.

`setData` always changes the list: an existing string format is removed and the new value is appended, so that format moves to the end, and the next `types` read is a new array. `setData` does not remove a file.

`clearData` with no argument removes every string entry and leaves files in place. `clearData(format)` removes that string format. Either call leaves the current `types` array in place when it removes nothing.

`items.clear` removes strings and files. Clearing an empty list does not change `types`. `items.remove` of an index past the end does not change `types`.

`getData`, `setData`, and `clearData` convert `format` with `ToString` and then to ASCII lowercase. `"text"` means `text/plain`. `"url"` means `text/uri-list`.

`getData` of a missing format returns `""`. A protected store's `getData` returns `""` for every format.

`getData("url")` returns the first `text/uri-list` line that is not empty and does not start with `#`. Line breaks are LF and CRLF. When no such line exists, the result is `""`. `getData("text/uri-list")` returns the stored string unchanged.

### DataTransfer items and files

`items` returns the same `DataTransferItemList` for that store. An index is that item. `item` is not a method. Assigning or deleting an index fails.

`[Symbol.iterator]` is the intrinsic `Array.prototype.values`, installed while the realm is pristine, and walks the list live. A later replacement of `Array.prototype[Symbol.iterator]` or `Array.prototype.values` is not used. `length` is the number of entries.

A removed item's `kind` and `type` are `""`, `getAsFile` returns null, and `getAsString` does not call its callback.

`kind` is `"string"` or `"file"`. `getAsString` returns when the callback is null or `undefined`. Any other value that is not a function throws `TypeError` with `DataTransferItem.getAsString requires a function`.

A string item queues a task that calls the callback with the string captured at the call. A throw inside the callback is reported and does not escape the task.

`files` returns a new `FileList` on each read. It is empty while the store is protected.

`FileList` indices are the files. `item` returns null past the end. An index cannot be assigned or deleted. `FileList` is iterable.

- `items.add` with no argument throws `TypeError` with `DataTransferItemList.add requires data`.
- A string without a type throws `TypeError` with `DataTransferItemList.add requires a type`.

Those checks run before the mode check.

`items.add(data, type)` appends a string. The mode is checked before an empty type or a duplicate type can throw. A read-only or protected store returns null and does not throw.

`type` is converted to ASCII lowercase. An empty type throws `SyntaxError` with `The type is empty`. A string type that is already present throws `NotSupportedError` with `The type is already present`.

`items.add(file)` appends that `File`. Several files may share a media type.

`dropEffect` accepts `"none"`, `"copy"`, `"link"`, and `"move"`. `effectAllowed` accepts `"none"`, `"copy"`, `"copyLink"`, `"copyMove"`, `"link"`, `"linkMove"`, `"move"`, `"all"`, and `"uninitialized"`, and only while the store is read/write. Any other string is ignored. On a read-only or protected store, `setData` and `clearData` do nothing.

A host `copy` or `cut` carries a new empty read/write `DataTransfer`. A host `paste` carries a read-only `DataTransfer`.

Its `text/plain` entry is the string `readText` would return when that cache holds text, including `""`. When the cache has no text, `text/plain` is absent and `getData` returns `""`. The paste store does not include `text/html` or `image/png`.

If the host event is cancelled and the store contains `text/plain`, including `""`, that string is published the same way as `writeText`: it replaces the cached text, clears a cached `image/png`, and fires `clipboardchange`. Any other format stays on the `DataTransfer` and is not written to the operating system.

An uncancelled host `copy` or `cut` leaves the clipboard unchanged. There is no selection to copy or delete. A `ClipboardEvent` constructed or dispatched by script does not write the clipboard.

`new ClipboardEvent(type)` has `clipboardData` null. An init value that is not an object is ignored, and `clipboardData` stays null. `null`, a missing `clipboardData`, or `undefined` stores null. Only a `DataTransfer` the runtime created is accepted. It is stored and returned as that same object, including when its prototype is null. `Symbol.hasInstance` is not consulted. Any other value throws `TypeError` with `clipboardData is not a DataTransfer`. A thrown `clipboardData` getter throws that exception.

`ClipboardChangeEvent` is on the main global. `new ClipboardChangeEvent(type, init)` stores `init.types` and `init.changeId`.

`types` defaults to an empty sequence. A present value that is not an array, including a string, throws `TypeError`. Each entry is converted with `ToString`. The getter returns a new frozen array.

`changeId` defaults to `0n`. A present value is converted with `ToBigInt`. A value that does not fit in 128 bits throws `TypeError`.

A user-constructed event keeps the types it was given.

The host event type is `clipboardchange`. It does not bubble and cannot be cancelled. `isTrusted` is true. `types` lists the mandatory types that are present, in the order `text/plain`, `text/html`, `image/png`. Any other type is omitted. An event can list no types. `onclipboardchange` is the handler on `navigator.clipboard`. Assigning a function listens. Assigning any other value, including `null`, clears it.

A successful `write` or `writeText` dispatches the event before the promise resolves when a window is focused. A call that rejects before the pasteboard is updated does not dispatch. Listeners run before `await` continues.

macOS uses the pasteboard `changeCount` as `changeId`. Windows uses `GetClipboardSequenceNumber`. On those systems a later poll sees the same sequence and does not dispatch again. The first observation of the pasteboard is not a change.

A change observed while no window is focused replaces one pending event, and that event is dispatched once after the next `focus` event. `blur` does not dispatch it.

Linux dispatches for `write` and `writeText` only. A cancelled host `copy` or `cut` that publishes `text/plain` dispatches it the same way. A dedicated worker has no `Clipboard`, no `ClipboardChangeEvent`, and no `DataTransfer`.

## Screen Wake Lock

`navigator.wakeLock` is installed with the `window` feature on the main global. It is the same object on every read. A dedicated worker does not have `navigator.wakeLock`, `WakeLock`, or `WakeLockSentinel`. Those names are absent when `window` is off.

`request()` with an omitted type, or with `"screen"`, resolves a `WakeLockSentinel`. Any other value is converted with `ToString`. A result other than `"screen"` rejects `TypeError` with `The wake lock type is invalid`. If that conversion throws, `request()` throws the same exception. `type` is `"screen"`. `released` is false until `release()`. `onrelease` starts as null.

`release()` sets `released` to true, dispatches a trusted `release` event on that sentinel, and then resolves `undefined`. The event does not bubble and cannot be cancelled. `released` is already true while the listeners run. A second `release()` resolves `undefined` and does not dispatch again.

The runtime asks the operating system to keep the display awake while at least one sentinel is unreleased. The first successful `request()` creates the platform assertion. The last `release()` drops it.

- macOS calls `IOPMAssertionCreateWithName` with type `PreventUserIdleDisplaySleep`, level on, and name `Yuzuko`, and drops it with `IOPMAssertionRelease`.
- Windows calls `SetThreadExecutionState` with `ES_CONTINUOUS | ES_DISPLAY_REQUIRED`, and calls it with `ES_CONTINUOUS` when the last sentinel releases.
- Linux spawns `systemd-inhibit --what=idle:sleep --who=Yuzuko --why=screen wake lock --mode=block cat` with its standard input on a pipe from the runtime, and closes that pipe and kills the child when the last sentinel releases.

When the process ends without releasing, including on a crash or `SIGKILL`, the pipe closes, `cat` exits, and `systemd-inhibit` drops the lock. Both programs are the first of `/usr/bin` and `/bin` that has them, not a `PATH` search, and the child starts with an empty environment except `PATH=/usr/bin:/bin`, so neither a `PATH` nor a loader variable set by script reaches it. Without them `request()` rejects as a refused request.

`systemd-inhibit` starts `cat` only after logind grants the lock, so `request()` writes one byte to the pipe and waits until `cat` echoes it. When `systemd-inhibit` exits first, for example because logind is not running, as in a container or WSL without systemd, or when the echo does not arrive within 5 seconds, the lock is refused and that child is killed. That wait is on a background thread, and requests made during it share its result. If the operating system refuses the request, `request()` rejects `NotAllowedError` with `The platform refused the screen wake lock`.

There is no permission prompt and no document. Hiding a window does not release a sentinel. `new WakeLock()` and `new WakeLockSentinel()` throw `TypeError` with `Illegal constructor`.

## Menu bar

`Yuzuko` is an `EventTarget`. `Yuzuko.setMenu(menu)` installs a `Yuzuko.Menu` as the one application menu, with `muda`. A selection delivered through the same input path as pointer and key events dispatches `menuclick` on `Yuzuko` and carries the item's `action` string.

`action` is an own accessor with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. Sloppy-mode code, such as a `Function` body, ignores the assignment. The event is not frozen.

`onmenuclick` is that handler on the main realm. A dedicated worker does not have it.

- macOS has one menu for the app.
- On Windows the same menu is attached to the focused window.
- On Linux the menu is a GTK menu bar in a utility window.

The Linux utility window is placed at the focused window's outer origin when that window reports a screen position. A headless process stores the menu and does not open the utility window. When GTK cannot start, `setMenu` throws `NotSupportedError` with `GTK could not start.`

## Context menu

`setContextMenu(menu)` stores a `Yuzuko.Menu` on that window. The menu may contain top-level actions. `null` clears it and does not show a menu. A value that is not a `Menu` or `null` throws `TypeError` before the window is checked. A closed window rejects `InvalidStateError`. The call works in a headless process. It does not pop a menu.

`showContextMenu(menu, x, y)` shows that menu at `x` and `y` CSS pixels from the client origin. It does not replace the menu stored by `setContextMenu`.

- Non-finite coordinates throw `TypeError` before the window is checked.
- A closed window throws `InvalidStateError`.
- A value that is not a `Menu` throws `TypeError` after the window is checked.
- A headless process throws `NotSupportedError`.

On Linux the popup is a GTK menu, placed at the client point when the window reports a screen position and at the pointer otherwise. When GTK cannot start, the call throws `NotSupportedError` with `GTK could not start.` When the popup has no window, it throws `NotSupportedError` with `This window system has no GTK window to host a context menu.` The popup is synchronous.

A selection dispatches `menuclick` on that window before the method returns. `onmenuclick` is that window's handler. The event is trusted and carries the item's `action` string.

`action` is an own accessor with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. Sloppy-mode code, such as a `Function` body, ignores the assignment. The event is not frozen.

A `contextmenu` event whose default action is allowed shows the menu stored by `setContextMenu` at `clientX` and `clientY` when that menu is stored and the platform can show it. `preventDefault()` leaves that menu hidden. The listener can then call `showContextMenu` with a different menu. A headless process and a window with no stored menu do not throw from that default action.

## Tray and dock

### Tray items

`Yuzuko.Tray` is an `EventTarget`. `new Yuzuko.Tray()` adds a status item. `setIcon(bytes, options)` takes PNG bytes.

A PNG whose header declares more than 16384 pixels on an edge or 100 million pixels in total is rejected like bytes that are not a PNG, before its pixels are decoded. The same limit applies to an `image/png` written to the clipboard. `options.template` asks macOS to draw that icon as a template image.

`setTooltip(text)`, `setMenu(menu)`, and `close()` update the item. `menu` is a `Yuzuko.Menu` and may contain top-level actions.

`bounds` is `{ x, y, width, height }` in CSS pixels, or `null` when the system cannot report the rectangle. A reported rectangle is frozen. Assigning a field leaves the value unchanged.

In strict mode that assignment throws `TypeError`. Sloppy-mode code, such as a `Function` body, ignores the assignment.

`bounds` is a getter with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. Sloppy-mode code, such as a `Function` body, ignores the assignment. The tray is not frozen.

A primary click dispatches `click` on that tray. A menu selection dispatches `menuclick` on that tray with `action`. The handlers are `onclick` and `onmenuclick`.

An open tray keeps the process alive. The constructor throws `NotSupportedError` when no status item can be created.

`Yuzuko.dock` is one `EventTarget` for the process.

- `setBadge(text)` sets the badge, and `null` or `""` clears it.
- `setVisible(false)` hides the app from the macOS Dock and the app switcher.
- `setMenu(menu)` installs the Dock menu.
- `bounce()` requests attention once, and `bounce(true)` requests it until the app is focused.

`menuclick` and `reopen` are dispatched on `Yuzuko.dock`. The handlers are `onmenuclick` and `onreopen`.

`reopen` carries `hasVisibleWindows` as an own accessor with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. Sloppy-mode code, such as a `Function` body, ignores the assignment. The event is not frozen.

A tray or dock change the system cannot make throws `NotSupportedError`. A dedicated worker has no `Tray` and no `dock`. There is no tray panel.

## Images

`createImageBitmap` accepts `Blob`, `ImageData`, `ImageBitmap`, `OffscreenCanvas`, and, with `codec`, `VideoFrame`, including the crop arguments `sx, sy, sw, sh`.

A `Blob` is identified by its signature.

| Format | Decoder |
| --- | --- |
| JPEG | `zune-jpeg`. EXIF orientation comes from `exif` |
| PNG | `png`, including `tRNS`. 8-bit samples stay unorm8. 16-bit samples are stored as float16 |
| WebP | `image-webp`, lossy and lossless, with alpha. Samples stay unorm8 |
| JPEG XL | `jxl-oxide` (pure Rust). Do not link `libjxl`. Sample depth above 8 bits is stored as float16 |
| AVIF | rav1d, profiles 0–2 at 8, 10, and 12 bits, 4:2:0, 4:2:2, 4:4:4, and monochrome. A major brand of `avif` is one still frame from the primary item. A major brand of `avis` may expose that still primary and the `av01` sequence as two tracks. `createImageBitmap` uses the still primary, or the first sequence sample when that item is absent, and does not advance frames. An alpha item on a still `avif` primary is composited into the display image. Any other bit depth is rejected |
| GIF | `gif`. GIF87a and GIF89a. Frames are composited onto the logical screen. A transparent sample leaves the pixel. One frame is still. Two or more frames are animated |
| BMP | In-tree. `BM` with a 40-, 108-, or 124-byte header. 8-bit palette, 24-bit BGR, opaque 32-bit `BI_RGB`, and 32-bit `BI_BITFIELDS`. Bottom-up and top-down. Other compression is rejected |
| SVG | `usvg`, when the runtime is built with `canvas`. A build without `canvas` rejects the blob. The result is a resolution-independent picture |

`createImageBitmap` stores an AVIF display image as unorm8 sRGB. `drawImage`, `createPattern`, and `copyExternalImageToTexture` sample it. `new VideoFrame` from that bitmap copies the samples as `RGBA`. `createImageBitmap` of the `ImageDecoder` frame uses the same image.

An `ImageBitmap` stores a color space and a sample format. The color space is `"srgb"` or `"display-p3"`. The sample format is unorm8 or float16. `ImageBitmap` does not expose those choices as attributes. `premultiplyAlpha` follows `"default"`, `"premultiply"`, and `"none"`. `imageOrientation` accepts `"from-image"` and `"flipY"`. `resizeWidth` / `resizeHeight` use nearest for `"pixelated"` and `"low"`, and triangle for `"medium"` and `"high"`.

`colorSpaceConversion: "none"` and `"default"` both keep an sRGB or Display P3 source in that space, including its sample format. Drawing converts into the destination canvas. A source profile that is neither sRGB nor Display P3 is converted to sRGB with `moxcms` for either setting. Conversion between sRGB and Display P3 uses the CSS Color 4 matrices: linearize, apply the matrix, then encode again. Float samples wider than float16 round to float16. Eight-bit sources stay unorm8.

`createImageBitmap` from an `ImageData` or a 2D canvas copies that object's color space and sample format. Float16 components are the encoded values of the stored color space, not linear-light values, and are not clamped to 0..1. `ImageData` stores alpha unpremultiplied.

`ImageData` is serializable. `structuredClone` copies its pixels, color space, and pixel format, including float16 Display P3, into a new typed array. The clone does not share the source buffer. `ImageData` is not transferable. Listing one in a transfer list throws `DataCloneError`. Transferring its `data` buffer detaches that buffer, and the clone keeps the pixels.

`ImageBitmap` is serializable and transferable. `structuredClone` without a transfer list copies the pixels, or the SVG picture, and leaves the source open. Listing the bitmap in the transfer list of `structuredClone`, `postMessage`, or an owning stream moves that allocation and detaches the source: `width` and `height` are 0, and `close()` has the same effect. If the call throws, the source stays open and keeps its pixels or picture. Cloning or transferring a detached bitmap throws `DataCloneError`.

### SVG recognition and limits

An SVG blob is recognized after the raster signatures. A byte order mark, whitespace, an XML declaration, comments, and a document type declaration may precede the root.

The root's local name is `svg`, compared without regard to case. A namespace, when one is present, is `http://www.w3.org/2000/svg`. UTF-16 and gzip SVG are not recognized.

The file is at most 32 MiB, including nested `data:` payloads. More than 100000 items, 1000000 path segments, 4096 gradient stops, 1024 dash entries, or 64 clips on one item rejects with `InvalidStateError` and the message `The image is too large`.

A missing width and height, or a percentage length, without a positive `viewBox`, rejects with `The source image could not be decoded`. A `viewBox` without width and height uses that box, rounded to at least 1. Absolute width and height resolve to CSS pixels.

`resizeWidth` and `resizeHeight` change the reported size and keep the geometry. `resizeQuality` does not resample an SVG.

`imageOrientation: "flipY"` flips the picture. `"from-image"` does not, because an SVG has no EXIF orientation. `premultiplyAlpha` and `colorSpaceConversion` are accepted and do not change the picture. A rasterized SVG is sRGB unorm8.

### SVG geometry and CSS math

Geometry properties accept CSS math, including `calc()`, `min()`, `max()`, and `clamp()`, and a `calc()` may mix a percentage with a length.

- `x`, `y`, `width`, `height`, `rx`, and `ry` apply to `rect`.
- `cx`, `cy`, and `r` apply to `circle`.
- `cx`, `cy`, `rx`, and `ry` apply to `ellipse`.
- `x`, `y`, `width`, and `height` apply to `image` and `foreignObject`.
- `x` and `y` apply to `svg`.
- `width` and `height` as CSS properties apply to `rect`, `image`, `foreignObject`, and the outermost `svg`.

A nested `svg`, `use`, or `symbol` resolves math on its own `width` and `height` attributes, and a stylesheet or `style` value does not replace those attributes. A `line` element's `x1`, `y1`, `x2`, and `y2` accept the same math and are not CSS properties. `text` and `tspan` `x` and `y` are not these properties.

A presentation attribute takes the same CSS value, and only there is a unitless number read as a user unit. A `style` attribute or a stylesheet rejects a unitless number other than `0`. A presentation attribute that ends in `!important` is ignored.

Percentages and viewport units use the current user space: the nearest `svg` `viewBox` when it is positive, otherwise that `svg` element's width and height. `r` uses the normalized diagonal. `em` and `rem` inside math use the CSS font size, initially `medium` (16px).

A negative `width`, `height`, or `r` is 0. A negative `rx` or `ry` is removed so the other radius still applies. A percentage in the root `width` or `height`, including inside `calc()`, without a positive `viewBox`, rejects the file.

`inline-size`, `letter-spacing`, `word-spacing`, `line-height`, `font-size`, and `stroke-width` accept the same math. A percentage still needs the basis that property already had, and a unitless number remains a length for those text properties. A canvas `filter` length does not accept `calc()`.

A reference that is not empty, a fragment, or a `data:` URL rejects the whole image with `InvalidStateError` and the message `The SVG image references an external resource`. That includes `http:`, `https:`, `file:`, `blob:`, `javascript:`, a protocol-relative URL, and a relative URL, on `href`, `src`, a CSS `url()`, `@import`, or an `xml-stylesheet` processing instruction. An `<a href>` is not a loaded resource.

A `data:` image is drawn, including a nested `data:image/svg+xml` scanned to a depth of 8. A `data:` image that cannot be decoded rejects the file. A `data:` font that cannot be parsed is skipped. The decoder does not open a file.

### SVG text and rasterization

SVG text uses the system fonts and an in-file `data:` `@font-face`. A generic family resolves to the same installed face Canvas uses. `sans-serif`, `serif`, `monospace`, `cursive`, and `fantasy` follow that platform generic, including DejaVu Sans when fontconfig selects it for `sans-serif`. `Yuzuko.svgUseLoadedFonts` adds the realm's loaded faces, as described above.

A `<text>` element whose `inline-size` is a length is auto-wrapped in horizontal writing mode. Its `x` and `y` place the anchor, the first line's alphabetic baseline lies on `y`, `text-anchor` moves that box, and `text-align` and `text-align-last` align lines inside it. `white-space` accepts `normal`, `nowrap`, `pre`, `pre-wrap`, and `pre-line`. `xml:space="preserve"` is `pre` when `white-space` is not set.

That element and its `<tspan>` children also honor `direction`, `letter-spacing`, `word-spacing`, `line-height`, `word-break`, `line-break`, `overflow-wrap`, `font-family`, `font-size`, `font-weight`, `font-style`, `font-stretch`, `font-feature-settings`, and a solid `fill` and `stroke`, including values from a `style` attribute, a presentation attribute, or a stylesheet rule. The glyphs are outlines in the picture. A `<text>` without `inline-size` stays on the SVG 1.1 layout.

Path coordinates stay in local user space, and transforms are stored separately. A plain `source-over` `drawImage` with no filter and no shadow appends those commands, so a larger destination stays sharp. `imageSmoothingEnabled` does not apply to that draw. A filter, a shadow, or another composite operator rasterizes that one draw, preferring the destination's device size and otherwise the bitmap size.

`createPattern`, `ImageBitmapRenderingContext.transferFromImageBitmap`, `new VideoFrame(bitmap)`, and `copyExternalImageToTexture` rasterize at the bitmap size. `getImageData` after `drawImage` uses the canvas replay. `createImageBitmap` of an SVG bitmap keeps the picture and applies the crop, flip, and resize to it. Zero canvas size, or `globalAlpha` of 0 with a plain `source-over` and no shadow, skips the draw.

SVG filter primitives are dropped and their children are drawn. Masks, a non-normal blend mode, `foreignObject`, animation, and scripts are dropped.

- A clip path clips.
- A pattern paint is skipped.
- Group opacity multiplies each shape instead of isolating the group.
- An empty SVG of a resolved size succeeds as a transparent bitmap of that size.

There is no `SVGSVGElement`, and `ImageDecoder` does not decode SVG. `isTypeSupported("image/svg+xml")` stays false.

`createImageBitmap` uses the first frame of an animated image. `ImageDecoder` returns every frame of an animated PNG, WebP, JPEG XL, or GIF and does not advance those frames.

Input that cannot be decoded rejects with `InvalidStateError`.

Decoding does not block the event loop: it runs on a dedicated thread, and the host object is created on the main thread afterward. A decoder panic is caught with `catch_unwind` and becomes `InvalidStateError`.

The limits are 16384 pixels on the longer edge and 100 million pixels in total. Every frame of an animation that `ImageDecoder` reads counts as a full canvas, and the frames of one animation together are limited to 268435456 pixels. Exceeding either rejects with `InvalidStateError`.

## Resource fetching

`fetch` loads `file:`, `blob:`, `data:`, `http:`, and `https:`. A `file:` URL must stay under the entry module's directory. The response keeps one opened file. Before reading any bytes, the runtime checks that descriptor’s path against both the entry directory and read permission. `AbortSignal` cancels the fetch. A blob URL `Range` answers `206` or a network error.

### File-backed bodies

The body of a `file:` response, a `File` from `Yuzuko.file`, and a dropped or pasted `File` stay on disk until something reads them. A `Blob`, `FormData`, `Request`, or `Response` made from such a file does not read it when it is made. The file is read without blocking the event loop.

- `text()`, `arrayBuffer()`, `bytes()`, and the other body methods resolve after the read.
- `stream()` and `body` read at most 65536 bytes each time the stream is pulled.
- `textStream()` of a `Blob` delivers the whole text as one chunk.
- `FileReader` stays `LOADING` until the bytes arrive, then dispatches its events.
- `fetch`, asynchronous `XMLHttpRequest`, and `Cache.put` read the body in the background.
- `WebSocket.send` counts the size in `bufferedAmount` at once and sends the messages in call order.

#### Snapshot state

A file-backed `Blob` records the size and modification time of its file when it is made. A `File` from a path also records which file the path named, and a read opens the path again. The `file:` response instead reads the descriptor it keeps.

A read fails when the file is gone, or when its identity, size, or modification time differs from the record. A rewrite that keeps the size and falls within the resolution of the modification time is not detected. A `Blob` of size 0 reads as empty without opening the file.

#### Read failures

A file that cannot be read rejects the method or errors the stream with `NotReadableError`. `FileReader` dispatches `error` with `NotReadableError`, then `loadend`. `fetch` rejects, and a `WebSocket` whose message cannot be read fails the connection.

- `createImageBitmap` reads the file in the background and rejects `NotReadableError` when it cannot be read.
- A `ClipboardItem` keeps the file unread. `getType` and `write` read it in the background and reject `NotReadableError` when it cannot be read. A `write` or `writeText` called during that read keeps its own data on the clipboard.

`FileReaderSync` and synchronous `XMLHttpRequest` read the file inside the call.

`structuredClone` and `postMessage` do not read the bytes of a `Blob` or `File`. The copy, including one in a dedicated worker, refers to the same bytes and the same snapshot state.

`http:` and `https:` follow redirects. Each hop is checked with the same permission before the next connection, and a denied hop rejects the fetch with `NotCapable`.

A hop to another origin, including `https:` to `http:`, removes `Authorization`, `Cookie`, `Proxy-Authorization`, and `Host` from the request. The next request sends `Host` for the redirect URL. A same-origin hop keeps the caller's headers, including `Host`.

`XMLHttpRequest` and an `http:` or `https:` `importScripts` follow the same rule. A `421` is retried once on a new connection.

### Response bodies and HTTP limits

A response body stream keeps at most about 1048576 bytes queued ahead of its reader. While it is full, the runtime stops reading from the connection until the stream is read or canceled, so HTTP/1.1, HTTP/2, and HTTP/3 flow control holds the server back.

A response body with `Content-Encoding` of `gzip`, `x-gzip`, `deflate`, `br`, or `zstd` is decoded as it arrives, and decoded bytes are not kept after they are delivered. A list of more than eight codings, like a list with an unknown coding, is not decoded, and the header stays on the response. Reading the body fails with `TypeError` when one received piece would decode to more than 134217728 bytes in one coding. It also fails when a `zstd` body, which decodes when it ends, is longer than that before or after decoding.

- A chunk size is read without reserving that much memory.
- On the HTTP/1 path more than 64 interim `1xx` responses before the final one reject the fetch with `TypeError`.
- A response head, including one after an interim `1xx` response, or a chunk trailer section longer than 1048576 bytes, or a chunk-size or trailer line longer than 65536 bytes, rejects the fetch with `TypeError`.
- A response that the HTTP/1 path collects whole rejects with `TypeError` `The response body is too large` when its body would pass 67108864 bytes.

For example, loading an image:

```js
const url = new URL("./hero.jxl", import.meta.url);
const bitmap = await createImageBitmap(await (await fetch(url)).blob());
```

## OffscreenCanvas

`getContext` accepts `"2d"`, `"webgl"`, `"webgl2"`, `"webgpu"`, and `"bitmaprenderer"` when that drawing feature is enabled. A different kind from the one already created returns `null`. An unknown kind throws `TypeError`. An unimplemented drawing method throws `NotSupportedError`. A method that is not listed below is absent.

### Canvas 2D

The GPU rasterizer is vello_gpu and the CPU rasterizer is vello_cpu. Text shaping uses parley and fontique.

When `Yuzuko.canvasRenderer === "gpu"`, the scene runs on the process wgpu device and the result is written to an `Rgba8Unorm` color attachment. When there is no device, or vello_gpu cannot be created on that device, the renderer is `"cpu"` and vello_cpu produces the pixels. The device uses the adapter's limits, so a downlevel adapter is not rejected before that renderer is created. `YUZUKO_SKIP_GPU=1` reports `Yuzuko.canvasRenderer === "cpu"`.

If a wgpu device exists, CPU pixels are uploaded to a texture and presented. If no device exists, they are presented through a CPU framebuffer.

WebGPU does not use this fallback: `requestAdapter()` resolves to `null` when no adapter exists.

Both renderers paint an sRGB unorm8 target. The GPU target is `Rgba8Unorm`. Scene colors are converted to sRGB and packed to 8 bits before the draw. Image brushes are `Rgba8` or `Bgra8`. The pixmap is premultiplied RGBA8. A Display P3 source color can be supplied, and the rasterizer converts it to sRGB while packing, which clips chroma outside sRGB.

A canvas whose bitmap exceeds the image limits, 16384 pixels on the longer edge or 100 million pixels in total, keeps its `width` and `height` but has no pixels. Neither renderer allocates it. `getImageData`, `convertToBlob`, `transferToImageBitmap`, `drawImage` of it, and `createImageBitmap` of it throw or reject with `InvalidStateError`, and the surface presents nothing.

`getContext("2d", { colorSpace, colorType, toneMapping })` selects `"srgb"` or `"display-p3"`, and `"unorm8"` or `"float16"`. The defaults are `"srgb"` and `"unorm8"`.

`toneMapping.mode` is `"standard"` or `"extended"` and defaults to `"standard"`. An omitted `toneMapping` or an omitted `mode` is `"standard"`. A `toneMapping` that is not an object, or a `mode` other than those two strings, throws `TypeError`.

`getContextAttributes()` returns `colorSpace`, `colorType`, and `toneMapping`. The mode is stored and does not change painting. The default context paints the sRGB unorm8 target.

`"srgb-linear"` and `"display-p3-linear"` throw `TypeError` from `getContext` and from `ImageDataSettings`.

A `display-p3` or `float16` context has its own backing store, owned by the runtime rather than by the rasterizer. On the GPU that store is `Rgba8Unorm` interpreted as Display P3, or `Rgba16Float` in the canvas color space. Without a device it is a CPU buffer of the same layout.

`putImageData` and a `drawImage` whose source already matches the destination write that store and keep the samples. An opaque axis-aligned solid `fillRect` on a float16 store is written in that store's color space at float16 precision, so a `color(display-p3 ...)` fill can produce encoded components outside 0..1. Other path fills, strokes, text, and gradients are painted in sRGB unorm8 and then converted into the store, so those paints lose chroma outside sRGB and precision beyond 8 bits.

`fillStyle` and `strokeStyle` accept the existing sRGB forms plus `color(srgb ...)`, `color(srgb-linear ...)`, `color(display-p3 ...)`, `color(xyz ...)`, `color(xyz-d50 ...)`, `color(xyz-d65 ...)`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color-mix()`, and `light-dark()`, with or without alpha.

`light-dark()` takes two colors and uses the first one, because a canvas has no color scheme. The getter returns that color.

`rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, and `color()` also accept relative color syntax. The origin follows `from`, and `color()` then names the destination space. A component may be a number, a percentage, an angle, `none`, `calc()`, or a channel keyword of the destination space. The computed color serializes like any other color in that space.

A color component accepts `calc()` and `none`. The comma form of `rgb()` and `rgba()` does not mix numbers and percentages across the three channels. The comma form of `hsl()` and `hsla()` does not mix them across saturation and lightness. Gradient stops accept the same forms.

`hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color-mix()`, and `color(srgb-linear ...)` are converted to encoded sRGB, and the getter returns `color(srgb ...)`. `color(display-p3 ...)` still round-trips.

`color-mix()` accepts `srgb`, `srgb-linear`, `display-p3`, `lab`, `oklab`, `lch`, `oklch`, `hsl`, `hwb`, `xyz`, `xyz-d50`, and `xyz-d65`. `xyz` is `xyz-d65`. `color()` accepts `xyz`, `xyz-d50`, and `xyz-d65` as well. A mix in those spaces, and `color(xyz ...)`, still serializes as `color(srgb ...)`.

A hue method (`shorter`, `longer`, `increasing`, or `decreasing`) is accepted only in a polar space.

- `lch()` maps `100%` chroma to 150.
- `lab()` maps `100%` of `a` or `b` to 125.
- `oklch()` maps `100%` chroma to 0.4.
- `oklab()` maps `100%` of `a` or `b` to 0.4.

An unrecognized color does not change the current style. A gradient or a pattern is stored as that object. Anything else is read with `ToString`. A `toString` that throws is that exception.

CSS system colors compute to fixed sRGB colors. There is no document and no OS theme. Deprecated CSS2 system colors compute to the CSS Color 4 system color of the same role, so `ThreeDDarkShadow` is `ButtonBorder`.

The colors are `Canvas` `#ffffff`, `CanvasText` `#000000`, `LinkText` `#0000ee`, `VisitedText` `#551a8b`, `ActiveText` `#ff0000`, `ButtonFace` `#efefef`, `ButtonText` `#000000`, `ButtonBorder` `#767676`, `Field` `#ffffff`, `FieldText` `#000000`, `Highlight` and `SelectedItem` `#1967d2`, `HighlightText` and `SelectedItemText` `#ffffff`, `Mark` `#ffff00`, `MarkText` `#000000`, `GrayText` `#6d6d6d`, `AccentColor` `#1a73e8`, and `AccentColorText` `#ffffff`.

`getImageData`, `putImageData`, and `createImageData` take `ImageDataSettings`. `colorSpace` is `"srgb"` or `"display-p3"`. `pixelFormat` is `"rgba-unorm8"`, stored in a `Uint8ClampedArray`, or `"rgba-float16"`, stored in V8's `Float16Array`. A buffer of the other typed-array kind throws `InvalidStateError`.

`getImageData` converts when the requested color space or pixel format differs from the backing store. An omitted `getImageData` `colorSpace`, or a settings object that omits it, returns pixels in the canvas color space.

- An omitted `pixelFormat` is `"rgba-unorm8"`.
- `createImageData(sw, sh)` defaults an omitted color space to `"srgb"` and an omitted pixel format to `"rgba-unorm8"`.
- `createImageData(imageData)` copies that object's color space and pixel format.

`putImageData` converts into the canvas color space in floating point when either side is float16. An 8-bit channel is the encoded 0..1 value times 255. Float16 `ImageData` keeps values outside 0..1.

Present uses an explicit wgpu `SurfaceColorSpace`, never `Auto`. An sRGB unorm8 canvas uses `Srgb`. A Display P3 unorm8 canvas uses `DisplayP3` when the surface capabilities list that pair, and is converted to sRGB for present otherwise. A float16 canvas uses `ExtendedDisplayP3` or `ExtendedSrgb` with `Rgba16Float` only when that pair is advertised. Otherwise present quantizes it to the sRGB unorm8 swapchain. `Auto` on `Rgba16Float` resolves to linear scRGB, which is a different encoding.

Conformance pixel tests always use the CPU renderer so GPU vendors do not perturb the result.

Level A is the following list. Extending past it updates this list and `docs/deviations.md` in the same change.

- State stack: `save`, `restore`, `reset`, `resetTransform`
- Transforms: `scale`, `rotate`, `translate`, `transform`, `setTransform`, `getTransform`
- `globalAlpha`. `globalCompositeOperation` stores `source-over`, `source-in`, `source-out`, `source-atop`, `destination-over`, `destination-in`, `destination-out`, `destination-atop`, `lighter`, `copy`, `xor`, `clear`, and the CSS blend modes. Any other value is ignored. Painting uses the stored operator inside the current clip
- Styles: CSS color strings (described above), linear gradients, radial gradients, conic gradients, and `createPattern` from `ImageBitmap`, `OffscreenCanvas`, or `VideoFrame` with all four repeat modes.

  `null` and `""` repeat on both axes. `CanvasPattern.setTransform` throws `TypeError` when a component and its alias disagree. The pattern is painted with the identity transform.
- Lines: `lineWidth`, `lineCap`, `lineJoin`, `miterLimit`, `setLineDash`, `getLineDash`, `lineDashOffset`. A join adds the triangle on the side furthest from the other segment. `round` adds the arc beyond that triangle, and `miter` adds the miter point when its length divided by half the line width is within `miterLimit`. When the stroke is wider than the corner, the inner offsets are not connected across the outside of the stroke
- Rectangles and paths: `fillRect`, `strokeRect`, `clearRect`, `rect`, `beginPath`, `closePath`, `moveTo`, `lineTo`, `quadraticCurveTo`, `bezierCurveTo`, `arc`, `arcTo`, `ellipse`, `roundRect`, `fill`, `stroke`, `clip`. Fill rules are nonzero and evenodd.

  A negative `roundRect` edge flips that axis and keeps each radius on the corner named before the flip. One negative edge reverses the subpath. Two negative edges restore the positive direction.

  A `roundRect` radius is a number, used for both axes, a `DOMPointInit` whose `x` and `y` are the horizontal and vertical radii and default to 0, or a sequence of one to four of those values in CSS border-radius order. An object with `@@iterator` is that sequence, and an element that is an object, including an array, is a `DOMPointInit`, so `[[25]]` has a zero radius. A primitive is converted with `ToNumber`, so `"10"` is one radius.

  An explicit `undefined` radii argument is 0 and still draws. A non-finite `x`, `y`, `w`, or `h` does not draw and does not validate the radii. Otherwise zero or more than four values throws `RangeError`, a non-finite radius component does not draw, and a negative radius throws `RangeError`
- `Path2D`, `isPointInPath`, `isPointInStroke`
- All three `drawImage` overloads. Sources are `ImageBitmap`, `OffscreenCanvas`, and `VideoFrame`
- `imageSmoothingEnabled` defaults to true. `imageSmoothingQuality` is `"low"`, `"medium"`, or `"high"` and defaults to `"low"`. An unrecognized quality is ignored.

  - `false` selects nearest-neighbor.
  - `"low"` selects bilinear sampling.
  - `"medium"` selects bicubic sampling.
  - `"high"` prefilters a scaled `drawImage` with a separable Lanczos-3 kernel when the draw is not an axis-aligned scale within 2% of 1:1, then samples that bitmap bilinearly.

  That 1:1 case uses bilinear sampling for every quality. A pattern is recorded before its destination size is known, so `"medium"` and `"high"` both sample it bicubically. A layer bitmap stays nearest-neighbor
- `getImageData`, `putImageData`, `createImageData`, including `colorSpace` and `pixelFormat`. `getImageData` may stall on a GPU readback. A rectangle whose width, height, or area exceeds the bitmap limit throws `TypeError` with `ImageData is too large`
- Text: `font`, `lang`, `letterSpacing`, `wordSpacing`, `fontKerning`, `fontStretch`, `fontVariantCaps`, `textRendering`, `textAlign`, `textBaseline`, `direction`, `fillText`, `strokeText`, `measureText`.

  `actualBoundingBoxLeft`, `actualBoundingBoxRight`, `actualBoundingBoxAscent`, and `actualBoundingBoxDescent` are the glyph-outline ink relative to the `textAlign` anchor and the `textBaseline` line. An empty outline, including a space, reports zeros. The font box uses the typographic ascent and descent, shifted onto that baseline. The em box scales that pair so the ascent and descent sum to the font size.

  `hangingBaseline` and `ideographicBaseline` come from the font's BASE table when it places `hang` and `ideo` for the default script. Without that table, hanging is 0.8 times the typographic ascent above the alphabetic baseline and ideographic is the typographic descent below it. A positive baseline distance means `textBaseline` is below that named baseline.

  The shorthand accepts `italic` or `oblique`, `small-caps`, a weight, a `px` or `pt` size, an optional line height, and a family list. The getter omits a weight of 400, a normal style, and the line height.

  `small-caps` is stored and returned. It selects the `smcp` feature when that feature changes the glyphs. Otherwise lowercase letters are shaped at 0.7 of the font size.

  `cursive` and `fantasy` are generics, mapped to the platform cursive and fantasy families. A family is a loaded `FontFace`, a generic (`sans-serif`, `serif`, `monospace`, `cursive`, or `fantasy`), or another family name. A list uses the first family that resolves, in order.

  A size that names only an unregistered family is stored and shaped as `sans-serif`. A value that does not parse is ignored.

  CJK glyphs must draw. `lang` is a BCP 47 tag, `""`, or `"inherit"` (the default) and is part of the canvas state. It selects localized glyphs when the text is shaped.

  `direction` is `"ltr"`, `"rtl"`, or `"inherit"` and defaults to `"inherit"`. An unrecognized value is ignored. There is no document, so `"inherit"` is shaped left to right.

  `letterSpacing` and `wordSpacing` are CSS lengths and default to `"0px"`. A length keeps its numeric spelling and a lowercased unit of `px`, `em`, `ex`, `ch`, `ic`, `in`, `cm`, or `mm`. Any other value is ignored.

  - `1em` and `1ic` are the current font size.
  - `1ex` and `1ch` are half of that size.
  - Absolute units use 96px per inch.

  Letter spacing is added after every character, including a trailing gap. Word spacing is added after each U+0020. Those gaps are added in double precision on top of the unspaced advance.

  U+0009, U+000A, U+000C, and U+000D become U+0020 and are not collapsed. U+000B is left unchanged. U+0000 is dropped before shaping.

  `fontKerning` is `"auto"`, `"normal"`, or `"none"` and defaults to `"auto"`. `"none"` disables the kern feature.

  `fontStretch` is one of the nine CSS stretch keywords and defaults to `"normal"`. A `font` value that names a stretch keyword, or `normal`, sets it. Another `font` value leaves it unchanged.

  `fontVariantCaps` is `"normal"`, `"small-caps"`, `"all-small-caps"`, `"petite-caps"`, `"all-petite-caps"`, `"unicase"`, or `"titling-caps"` and defaults to `"normal"`. Those keywords select `smcp`, `c2sc`, `pcap`, `c2pc`, `unic`, and `titl`.

  `textRendering` is `"auto"`, `"optimizeSpeed"`, `"optimizeLegibility"`, or `"geometricPrecision"` and defaults to `"auto"`. It is stored and does not change the paint. An unrecognized value is ignored. The comparison is case-sensitive.

  Assigning `font` does not reset these attributes. `reset` restores the defaults.

  `getSelectionRects`, `getActualBoundingBox`, `getTextClusters`, `getIndexFromOffset`, `fillTextCluster`, `strokeTextCluster`, `TextCluster`, and `ShapedText` are absent while [WebKit's canvas text-shaping proposal](https://github.com/WebKit/explainers/pull/137) is open
- Layers: `beginLayer()` and `endLayer()`. `beginLayer` takes an optional dictionary `{ filter }`. Draws between the calls are one group. The explainer is [Layers](https://github.com/fserb/canvas2D/blob/master/spec/layers.md)

`filter` is a CSS filter string, default `"none"`. A value that parses as `none` or a `<filter-value-list>` is stored, and the getter returns that assigned string. `none` is case-insensitive. `""`, `inherit`, `initial`, `unset`, `revert`, `revert-layer`, `null`, and `undefined` do not parse, so the current filter stays.

A filter length does not accept `calc()`. A color inside `drop-shadow()` accepts the same colors as `fillStyle`, including `calc()` in a component.

HTML removed the `CanvasFilter` class in August 2022 ([whatwg/html#7874](https://github.com/whatwg/html/pull/7874)) for lack of multi-implementer agreement, and this runtime does not provide it. `ctx.filter` remains a CSS filter string.

`beginLayer({ filter })` uses the same CSS syntax. `null`, `undefined`, and `""` omit the argument. Any other unparsable value, including a filter dictionary, throws `TypeError` and does not open a layer. The dictionary throws because that interface is not in the specification.

#### Canvas layers

- `beginLayer` and `endLayer` share a stack with `save` and `restore`.
- `restore` throws `InvalidStateError` when the top entry is a layer.
- `endLayer` throws `InvalidStateError` when the top entry is a save or the stack is empty.
- `reset` discards open layers, and a later `endLayer` throws.

An open layer is not rasterized. `endLayer` composites it.

While a layer is open, reading or replacing that canvas bitmap throws or rejects `InvalidStateError`. `getImageData`, `putImageData`, `createPattern` of that canvas, `drawImage` of that canvas, and `transferToImageBitmap` throw. `convertToBlob` and `createImageBitmap` of that canvas reject.

Entering a layer sets `globalAlpha` to `1`, `globalCompositeOperation` to `"source-over"`, `shadowBlur`, `shadowOffsetX`, and `shadowOffsetY` to `0`, `shadowColor` to transparent black, `filter` to `"none"`, and the clip list to empty. The saved `globalAlpha` and clips then apply to that bitmap.

The current transform continues inside the layer and is restored on `endLayer`. `setTransform` and `resetTransform` replace the matrix until the layer ends.

The current path is not saved. A parent `translate` therefore moves draws inside the layer, and a clip around the layer clips the bitmap rather than surviving `endLayer` as a context clip.

#### Canvas filters and shadows

`ctx.filter` and a layer `filter` are applied when the drawing is composited. The functions are `blur`, `brightness`, `contrast`, `drop-shadow`, `grayscale`, `hue-rotate`, `invert`, `opacity`, `saturate`, `sepia`, and `url()`. They run left to right on the shape's premultiplied sRGB unorm8 ink, before the composite operator. Lengths are canvas pixels and are not scaled by the current transform.

There is no SVG filter for `url()` to reference, so that function clears the ink and later functions in the list do not run. When a filter is set, the canvas shadow is included in that bitmap and the result is composited once. A filtered drawing is rasterized on the CPU.

A shadow is painted when `shadowColor` has nonzero alpha and `shadowBlur` or either offset is nonzero. Offsets and blur are canvas pixels and are not affected by the current transform. The blur is a Gaussian whose σ is `shadowBlur` / 2. A filter `blur()` uses its length as σ.

σ at most 128 uses that kernel. A larger finite σ, up to 4096, is blurred on a downsampled plane whose reduced σ is at most 128 and then sampled back, so the blur keeps growing. The shadow layer still extends 384 canvas pixels, the radius of σ = 128, and samples outside that window are clipped. A filter blur has no extra margin, so the downsample covers the bitmap.

The shadow is composited with the current operator inside the clip, then the shape is composited the same way. A shape outside the canvas still casts a shadow into it.

- `clearRect` and `putImageData` do not use the operator or the shadow.
- A non-finite blur or offset is ignored, and a negative blur is ignored.
- An unparsable shadow color is ignored.

A recognized `globalCompositeOperation` is stored and used inside the clip. `lighter` is additive. A recorded command list that uses an operator other than `source-over`, or a shadow, is rasterized on the CPU. A plain `source-over` list with no shadow and no filter draws on both the GPU and CPU renderers.

#### Gradients and fonts

`createConicGradient(startAngle, x, y)` paints one clockwise turn in canvas space. Offset 0 is `startAngle` radians from the positive x-axis, and offset 1 is that same ray. A non-finite argument throws `TypeError`.

- A gradient with no color stops does not paint.
- A linear gradient whose endpoints are the same point does not paint.
- `addColorStop` throws `TypeError` when `offset` is not finite, `IndexSizeError` when `offset` is outside 0 through 1, and `SyntaxError` when `color` does not parse.

Named fonts are resolved by `FontFace`. CSS `@font-face` is not implemented.

#### Canvas image encoding

`convertToBlob` captures the drawing when it is called, so later drawing does not change the file. The bitmap is rasterized, read back from the GPU, and encoded while the event loop keeps running. `createImageBitmap` of a canvas does the same, and `createImageBitmap` crops, resizes, and converts pixels on a background thread. On the GPU renderer, a float16 or Display P3 2D canvas is replayed with the CPU renderer for these two calls, so its antialiasing can differ from `getImageData`.

`convertToBlob` produces `image/png`, `image/jpeg`, `image/webp`, and `image/jxl`. A Display P3 canvas PNG stores the unorm8 samples and a `cICP` chunk with primaries 12, transfer 13, matrix 0, and full range. JPEG, WebP, and JPEG XL store sRGB.

JPEG XL uses a pure-Rust modular encoder and does not link `libjxl`. `quality` 1 is lossless. A lower `quality` is near-lossless on the color channels, and alpha stays exact. Fully transparent pixels are stored with RGB cleared.

#### Wide-gamut pixel behavior

- `putImageData` of a float16 Display P3 `ImageData` round-trips through `getImageData` within one float16 ulp.
- An opaque solid `fillRect` on a float16 canvas converts into the canvas color space in floating point, as `putImageData` does.
- A plain `source-over` `drawImage` of a float16 or Display P3 bitmap onto a float16 canvas, with no clip, filter, or shadow and an integer translation at scale 1, converts into the canvas color space in floating point, as `putImageData` does.
- A Display P3 bitmap drawn the same way onto a Display P3 unorm8 canvas keeps the stored samples.
- Any other path painted with `color(display-p3 ...)` is compared after the sRGB unorm8 conversion, not as a wide-gamut round trip.

### WebGPU

WebGPU is implemented on wgpu. The process has one default adapter. Canvas 2D uses the same `wgpu::Device`. Each `Window` has its own swapchain.

`copyExternalImageToTexture` copies an `ImageBitmap`, an `ImageData`, an `OffscreenCanvas`, or a `VideoFrame`. The destination is a color-renderable unorm or float format:

- `r8unorm`
- `rg8unorm`
- `rgba8unorm`
- `rgba8unorm-srgb`
- `bgra8unorm`
- `bgra8unorm-srgb`
- `r16float`
- `rg16float`
- `rgba16float`
- `r32float`
- `rg32float`
- `rgba32float`
- `rgb10a2unorm`

With `texture-formats-tier1` that list also includes `r16unorm`, `rg16unorm`, and `rgba16unorm`. With `rg11b10ufloat-renderable` it includes `rg11b10ufloat`.

An integer, snorm, compressed, or depth format records a validation error. An invalid texture, a destroyed texture, a texture from another device, a sample count other than 1, a mip level past the texture, or a usage without both `COPY_DST` and `RENDER_ATTACHMENT` records a validation error.

An `OffscreenCanvas` source with no context throws `OperationError`, and a detached source canvas throws `InvalidStateError`.

Matching unorm8 bytes upload directly. Any other format, a float16 source, a color-space change, or a sub-rectangle is converted on the CPU. The copy converts from the source color space into the destination `colorSpace`, `"srgb"` or `"display-p3"`. A float16 source is quantized to the destination texture format.

A source `origin` plus `copySize` past the source, including a depth greater than 1, throws `OperationError` before any pixel is read. `flipY` mirrors the rows inside that rectangle. A destination rectangle past that mip is a validation error on the device.

`premultipliedAlpha` true stores premultiplied texels, and false stores straight texels.

A device is used from the thread that created it, except that pipelines may compile on the host pool. The process device stays on the thread that presents windows. A dedicated worker's WebGL context and `navigator.gpu` each create a device on that worker's thread. `YUZUKO_SKIP_GPU=1` makes `requestAdapter` resolve `null`.

The WebGPU surface is:

- `navigator.gpu.requestAdapter`, `requestDevice`, and `getPreferredCanvasFormat`
- `GPUCanvasContext.configure`, `getCurrentTexture`, and `unconfigure`.
- Shader modules, render pipelines, compute pipelines, command encoders, render passes, and compute passes
- Render bundle encoders, `finish`, and `executeBundles`
- Buffers, textures, samplers, bind groups, bind group layouts, query sets, `queue.writeBuffer`, `queue.writeTexture`, and `queue.submit`
- `copyBufferToBuffer`, `copyTextureToBuffer`, `copyTextureToTexture`, `clearBuffer`, `resolveQuerySet`, and indexed and indirect draws (`setIndexBuffer`, `drawIndexed`, `drawIndirect`, `drawIndexedIndirect`, `dispatchWorkgroupsIndirect`)
- Depth and stencil attachments, occlusion queries, and timestamp queries when `timestamp-query` is enabled
- `copyExternalImageToTexture`
- `pushErrorScope` / `popErrorScope` for `"validation"`, `"out-of-memory"`, and `"internal"`. A validation failure reported through `popErrorScope` is a `GPUValidationError`. An empty stack rejects `OperationError`. A lost device still pops one scope, and the promise resolves `null`. `destroy` releases that device's scopes from the shared wgpu stack, so a later error on another device is uncaptured
- `GPUDevice.lost` and `destroy`. `device.lost` resolves from `destroy`. After `destroy`, a factory such as `createBuffer`, `createTexture`, or `createView` returns an object. `finish`, `end`, `submit`, `writeBuffer`, and `copyExternalImageToTexture` return. `createComputePipelineAsync` and `createRenderPipelineAsync` resolve. Those calls do not throw `InvalidStateError`
- Adapter limits and features published in specification vocabulary
- Unimplemented methods throw `NotSupportedError`

#### Canvas configuration and copies

`alphaMode` accepts `"opaque"` and `"premultiplied"`. `"opaque"` presents with output alpha 1. `"premultiplied"` blits the stored texels.

`colorSpace` `"display-p3"` uses `SurfaceColorSpace::DisplayP3` on `Bgra8Unorm` or `Rgba8Unorm` when the surface lists that pair, and is converted to sRGB for present otherwise.

`convertToBlob`, `transferToImageBitmap`, `createImageBitmap`, and `drawImage` of a WebGPU canvas copy the current texture in the canvas color space. `"opaque"` sets that copy's alpha to 1 and keeps the stored color. `"premultiplied"` unpremultiplies. `rgba16float` is quantized to unorm8.

An unconfigured context copies transparent black.

A zero width or height, or an edge greater than `maxTextureDimension2D`, makes `configure` record a validation error and leave the configuration unchanged, and the copy throws or rejects `InvalidStateError`. A copy whose bitmap exceeds the image limits does the same.

`GPUCanvasContext.getConfiguration` returns the stored configuration, or `null` before `configure` and after `unconfigure`. An omitted `toneMapping` or `toneMapping.mode` `"standard"` stays `"standard"`. `toneMapping.mode` `"extended"` throws `NotSupportedError`.

#### GPU buffers

`createBuffer` accepts a size of 0. A size above the device's reported `maxBufferSize` is a validation error.

`copyBufferToBuffer` takes the five-argument form and the `(source, destination, size)` shorthand. An omitted size copies through the end of the source.

`GPUBuffer.mapState` is `"pending"` after `mapAsync` returns until that promise settles, `"mapped"` while `mapAsync` or `mappedAtCreation` holds a mapping, and `"unmapped"` otherwise. `queue.writeBuffer` of a buffer whose `mapState` is `"pending"` or `"mapped"` records a validation error and does not write. `queue.submit` of a command buffer that copies such a buffer records a validation error and does not submit that buffer.

`usage` is the `createBuffer` usage and stays after `destroy`.

#### Texture creation and reported limits

`GPUTexture` reports the requested `depthOrArrayLayers`, `dimension`, and `mipLevelCount`. A valid `createTexture` allocates that shape. A color texture with `COPY_DST`, and a 2D color render attachment, is filled with zero.

`sampleCount` and `usage` are the creation values and stay after `destroy`. A canvas texture's `usage` also includes `TEXTURE_BINDING`, `COPY_SRC`, and `RENDER_ATTACHMENT`.

On a device with `core-features-and-limits`, `maxStorageBuffersInVertexStage`, `maxStorageBuffersInFragmentStage`, `maxStorageTexturesInVertexStage`, and `maxStorageTexturesInFragmentStage` equal the matching per-shader-stage limits. A compatibility device without that feature keeps the compatibility defaults for those four, and each per-shader-stage limit is at least the greater of itself and the two stage limits.

#### Queue writes and buffer clears

`GPUQueue.writeTexture` writes bytes into the requested mip, origin, aspect, and extent. `offset`, `bytesPerRow`, `rowsPerImage`, `mipLevel`, `origin`, and `aspect` are applied. An omitted `bytesPerRow` or `rowsPerImage` leaves that layout field unset.

A destroyed texture, an invalid texture, or a texture from another device records a validation error. A lost device returns without writing.

`GPUCommandEncoder.clearBuffer` zeroes a buffer range. `offset` defaults to 0, and an omitted `size` clears through the end of the buffer.

- A buffer from another device or an invalid buffer invalidates the encoder.
- A destroyed buffer records the error at `submit`.
- A range or usage wgpu rejects is a validation error.

#### Render pass state

`GPURenderPassEncoder.setBlendConstant` records a `GPUColor`. Each render pass starts at transparent black, and a later pass does not inherit that constant.

A `GPUColor` sequence has four finite components. A dictionary requires finite `r`, `g`, `b`, and `a`. Any other value throws `TypeError`.

A color attachment `clearValue` accepts that same sequence or dictionary. An omitted `clearValue` is transparent black.

`setStencilReference` records the stencil reference, including for draws inside a render bundle executed later in the pass. After the pass has ended, both commands record a validation error and return. Calling `end` again records a validation error and returns.

#### Shader compilation info and samplers

`GPUShaderModule.getCompilationInfo` resolves a `GPUCompilationInfo`. `messages` is a frozen array of `GPUCompilationMessage`. Each message has `message`, `type` (`"error"`, `"warning"`, or `"info"`), and `offset`, `length`, `lineNum`, and `linePos` in UTF-16 code units. A message with no location uses 0 for those four.

`GPUShaderModuleDescriptor.compilationHints` require an `entryPoint` on each hint, and `layout` is a `GPUPipelineLayout` or `"auto"`. The hints do not change compilation.

`GPUSamplerDescriptor.compare` selects the comparison function. Omitted or `null` leaves the sampler without one. An unknown name throws `TypeError`.

`createSampler` applies `addressModeU`, `addressModeV`, `addressModeW`, `magFilter`, `minFilter`, `mipmapFilter`, `lodMinClamp`, `lodMaxClamp`, `maxAnisotropy`, and `compare`. A non-finite LOD clamp or `maxAnisotropy`, or a LOD clamp outside the finite `f32` range, throws `TypeError`. `maxAnisotropy` is a clamped unsigned short.

A negative LOD clamp, a `lodMaxClamp` below `lodMinClamp`, or `maxAnisotropy` below 1 is a validation error, and the sampler is still returned. Anisotropy above 1 requires linear min, mag, and mipmap filters, and it cannot be combined with `compare`. A value that is not an object throws `TypeError`.

#### Texture views and vertex formats

`createTexture` stores `viewFormats`. `createView` applies `format`, `dimension`, `aspect`, `baseMipLevel`, `mipLevelCount`, `baseArrayLayer`, `arrayLayerCount`, and `usage`. A `swizzle` other than `"rgba"` throws `NotSupportedError`. Dimension, mip levels, and array layers are validated against the requested descriptor, including a cube or cube array that is not square.

A view of an allocated texture uses the requested dimension, mip range, and layer range. A view of the 1×1 stand-in that does not fit that texture is replaced by a default 2D view.

An omitted `usage`, or a `usage` of 0, inherits the texture usage. An incompatible view, a usage the view format does not allow, a usage that is not a subset of the texture usage, or a non-zero usage other than the texture usage when the texture includes `TRANSIENT_ATTACHMENT`, is a validation error, and the view is still returned.

Every `GPUVertexFormat` is accepted except `"snorm10-10-10-2"`, which throws `NotSupportedError`.

#### Bind group layouts

A bind group layout entry is one binding: a buffer (`"uniform"`, `"storage"`, or `"read-only-storage"`, with `hasDynamicOffset` and `minBindingSize`), a sampler (`"filtering"`, `"non-filtering"`, or `"comparison"`), a sampled texture (`sampleType`, `viewDimension`, and `multisampled`), or a storage texture.

Storage texture `access` is `"write-only"`, `"read-only"`, `"read-write"`, or `"atomic"`. An access the format does not allow, including `"atomic"` when the device has no image atomics, is a validation error.

An entry that specifies no binding type, or more than one, is a validation error. The layout is still returned, with no entries.

`externalTexture` is a layout entry when the process device supports wgpu external textures. `importExternalTexture` copies a `VideoFrame` into an RGBA external texture. A fragment shader samples it with `textureSampleBaseClampToEdge`. A closed frame throws `InvalidStateError`.

There is no `HTMLVideoElement`. Without that support, the binding and the import throw `NotSupportedError`.

`setBindGroup` applies dynamic offsets. A null bind group with a non-empty offset list throws `TypeError`. Dynamic offsets are a sequence, or a `Uint32Array` with a start and a length.

A WebGPU sequence argument or member accepts any iterable. An array of `GPUExtent3D` has one to three integers, and an array of `GPUOrigin3D` has at most three. Another length throws `TypeError`. `submit` converts the whole sequence before it consumes a command buffer.

#### Pipeline validation

- A render pipeline with no fragment state and no depth-stencil state is a validation error, and the pipeline is still returned.
- A render or compute pipeline the device rejects is still returned, and the call records a validation error.
- A `writeMask` bit outside red, green, blue, and alpha is a validation error, and the pipeline is still returned.
- A fragment output with fewer components than its color target, a scalar type that does not match that target's sample type, or a color blend factor of `src-alpha`, `one-minus-src-alpha`, `src-alpha-saturated`, `src1-alpha`, or `one-minus-src1-alpha` when that output is not a four-component vector, is a validation error, and the pipeline is still returned.
- A color target with no fragment output is a validation error unless its `writeMask` is 0.
- A depth texture sampled with a filtering sampler is a validation error, and the pipeline is still returned.

A vertex output and a fragment input at the same location must have the same scalar type and the same number of components. A mismatch is a validation error, and the pipeline is still returned. `createRenderPipelineAsync` rejects `GPUPipelineError` for each of the render pipeline errors above.

Workgroup variables statically used by a compute entry point, each rounded up to 16 bytes, must fit in `maxComputeWorkgroupStorageSize`. An override-expression array length uses that pipeline constant. A larger total is a validation error, and the pipeline is still returned.

Sampled textures visible to one shader stage must fit in `maxSampledTexturesPerShaderStage`, both in a bind group layout, across a pipeline layout, and among the textures an entry point statically uses. Uniform buffers follow the same rule with `maxUniformBuffersPerShaderStage`. A larger number is a validation error. The layout or pipeline is still returned. `createRenderPipelineAsync` and `createComputePipelineAsync` reject `GPUPipelineError` for that number.

A WGSL binding whose group index is greater than or equal to `maxBindGroups` does not make `createShaderModule` invalid. A pipeline entry point that statically uses that binding records a validation error, and the pipeline is still returned. The async call rejects `GPUPipelineError`. `createComputePipelineAsync` also rejects `GPUPipelineError` for a depth texture sampled with a filtering sampler and for too much workgroup storage.

#### Render pipeline state

A render pipeline accepts `cullMode`, `frontFace`, `stripIndexFormat`, `writeMask`, a blend state, and a depth-stencil state for `depth16unorm`, `depth24plus`, `depth24plus-stencil8`, `depth32float`, `stencil8`, and `depth32float-stencil8` when that feature is enabled. Without `depth32float-stencil8`, that format throws `NotSupportedError`.

- `depthBias` outside the signed 32-bit range throws `TypeError`.
- A non-finite `depthBiasSlopeScale` or `depthBiasClamp`, or a magnitude outside the finite `f32` range, throws `TypeError`.
- `unclippedDepth: true` requires `depth-clip-control` and otherwise throws `NotSupportedError`.

`alphaToCoverageEnabled` requires a sample count of 4, a fragment stage, and a blendable first color target that has alpha. With `alphaToCoverageEnabled`, a fragment `sample_mask` output is a validation error, and the pipeline is still returned. An undefined fragment color target is an empty slot. A `src1` blend factor throws `NotSupportedError` without `dual-source-blending`.

A multisample `count` other than 1 or 4 is a validation error, and the pipeline is still returned. `createRenderPipelineAsync` rejects `GPUPipelineError` for that count.

#### Render pass attachments

A color attachment may set `resolveTarget` to a single-sample view of the same format. A color attachment, its `resolveTarget`, or a depth-stencil attachment records a validation error at `queue.submit` when its texture is destroyed, including when `destroy` runs after `finish`. The command encoder stays valid. `createView` of a destroyed texture does not record an error.

A render pass keeps a null color attachment in its slot and can draw with only a depth attachment. An undefined color attachment is an empty slot. A pass with no color attachment and no depth attachment is a validation error, and `beginRenderPass` still returns the pass.

`depthSlice` on a color attachment selects one slice of a 3D view. A slice on a view that is not 3D, a missing slice on a 3D view, or a slice past that mip level's depth is a validation error.

An invalid color view or `resolveTarget` is a validation error at `finish`. A timestamp write whose query set is not `timestamp` or is not valid, an occlusion query set that is not `occlusion`, a timestamp index that is missing, repeated, or past the query count, and an own `depthClearValue` of `undefined` when `depthLoadOp` is `"clear"`, are validation errors at `finish`. An omitted `depthClearValue` is `0`.

#### Viewports, debug groups, and render bundles

`setViewport` and `setScissorRect` on a render pass restrict rasterization. A non-finite viewport argument throws `TypeError`. A viewport outside the allowed range invalidates the render pass, and `finish()` generates the validation error.

`pushDebugGroup`, `popDebugGroup`, and `insertDebugMarker` are on the command encoder, the render pass, and the compute pass. An empty `popDebugGroup` is a validation error. wgpu reports it when `finish()` encodes the command buffer, including a pop recorded on a render or compute pass.

A render bundle encoder records `pushDebugGroup`, `popDebugGroup`, and `insertDebugMarker`. An empty `popDebugGroup`, or `finish` while a group is still open, is a validation error.

`createRenderBundleEncoder` records a validation error when there is no color or depth format, when a color format is not color-renderable, when `depthStencilFormat` is not a depth or stencil format, when the color list is longer than `maxColorAttachments`, or when the color attachment bytes per sample exceed `maxColorAttachmentBytesPerSample`. The encoder is still returned.

On a render bundle encoder, `setViewport` and `setScissorRect` throw `NotSupportedError`. After `finish`, bundle commands record a validation error and return. Calling `finish` again throws `InvalidStateError`.

#### Command encoder and pass state errors

A command on a finished command encoder records a validation error and returns. `beginRenderPass` and `beginComputePass` still return the pass.

Beginning either while a pass is already open invalidates the encoder and returns a pass that does not replace the open one. Ending that returned pass records a validation error. A command on an ended render pass or compute pass records a validation error and returns.

Calling `finish` again, calling `end` again, or calling `finish` while a pass is open records a validation error and returns. `finish` while a pass is open, and a second `finish`, each return an invalid command buffer. Submitting that buffer records a validation error.

- A command encoder method while a pass is open invalidates the encoder, and `finish` reports that error.
- `endOcclusionQuery` with no query open invalidates the pass, and `finish` reports that error.
- `beginOcclusionQuery` while a query is open invalidates the pass and returns.
- `end` while a query is open invalidates the encoder, and `finish` reports that error.

`beginOcclusionQuery` with no occlusion query set, or with a query set that is not a valid occlusion query, invalidates the pass and returns. `finish` reports that error.

`finish` of a bundle the device rejects returns the bundle and records a validation error. On a render bundle encoder, a non-finite `setViewport` argument throws `TypeError` before `NotSupportedError`.

#### Asynchronous pipeline creation and submitted work

`createComputePipelineAsync` and `createRenderPipelineAsync` read and check the descriptor in the call, compile on the host pool, and settle their promise on the calling thread. A pipeline validation error rejects `GPUPipelineError` with reason `"validation"`.

`GPUQueue.onSubmittedWorkDone` returns a promise that resolves `undefined` after the submitted work has run. A lost device resolves `undefined`.

`mapAsync` and `onSubmittedWorkDone` do not block the calling thread. That thread polls the GPU about every millisecond while one of these promises is pending, and the promises settle in the order of the calls. A call that fails validation rejects in a later task and does not wait for earlier ones.

#### Encoder copies

`GPUCommandEncoder.copyBufferToTexture` copies a buffer into a texture, and `copyTextureToBuffer` copies a texture into a buffer. Both take `bytesPerRow`, `rowsPerImage`, `mipLevel`, `origin`, and `aspect`.

- An invalid texture or buffer, or one from another device, invalidates the encoder.
- A destroyed texture or buffer records the error at `submit`.
- An invalid copy is a validation error.

`copyTextureToTexture` copies a 3D extent from one texture to another. `mipLevel`, `origin`, and `aspect` are applied.

An invalid texture, or one from another device, invalidates the encoder. A destroyed texture records the error at `submit`. Discarding a finished command buffer without submitting it does not keep a later invalid copy from recording a validation error.

#### Texture descriptor validation

`createTexture` records a validation error for a zero size, a zero `mipLevelCount`, a zero `usage`, a usage the format does not allow, a size past the device limit, a mip count the size cannot hold, a `sampleCount` other than 1 or 4, `sampleCount` 4 on a format that cannot be multisampled, a 1D usage that includes `RENDER_ATTACHMENT`, a `TRANSIENT_ATTACHMENT` that is not 2D or whose `mipLevelCount` or `depthOrArrayLayers` is not 1, a dimension the format cannot use, or a format whose feature is not enabled. `GPUTextureUsage.TRANSIENT_ATTACHMENT` is `0x20` and is passed to the texture.

A spec-valid request allocates the requested dimension, mip count, and depth or array layers. An invalid descriptor records a validation error and the GPU resource is a 1×1 `rgba8unorm` stand-in with `COPY_SRC`, `COPY_DST`, `TEXTURE_BINDING`, and `RENDER_ATTACHMENT`. A texture whose estimated size is above 2 GiB records an out-of-memory error and returns that stand-in. Getters report the requested `width`, `height`, `depthOrArrayLayers`, `dimension`, and `mipLevelCount` in every case.

#### Device features

The process device enables every WebGPU feature the adapter supports, and wgpu external textures when the adapter supports that feature. A dedicated worker does not use that device. `navigator.gpu` there creates a device on the worker's thread with this same selection.

The WebGPU feature names that device can list are `depth-clip-control`, `depth32float-stencil8`, `texture-compression-bc`, `texture-compression-bc-sliced-3d`, `texture-compression-etc2`, `texture-compression-astc`, `texture-compression-astc-sliced-3d`, `timestamp-query`, `indirect-first-instance`, `shader-f16`, `rg11b10ufloat-renderable`, `bgra8unorm-storage`, `float32-filterable`, `float32-blendable`, `dual-source-blending`, `clip-distances`, `primitive-index`, `immediates`, and `subgroups`.

`subgroups` is included when the adapter supports subgroup operations. A device that lists it accepts `enable subgroups;` in WGSL, and it accepts `subgroupBarrier` when the adapter also supports subgroup barriers. An adapter that supports subgroup operations without subgroup barriers still lists `subgroups`, and a shader that calls `subgroupBarrier` fails pipeline creation.

wgpu's 16-bit normalized formats are enabled when the adapter supports them and `rg11b10ufloat-renderable` is enabled, and that pair is advertised as `texture-formats-tier1`. Requesting `texture-formats-tier1` also enables `rg11b10ufloat-renderable` on that device. When the adapter supports `timestamp-query`, the device also enables wgpu timestamp writes inside command encoders and inside render and compute passes when the adapter has those capabilities.

Device creation tries that whole set. When that request fails, device creation starts from the timestamp features alone, or from no optional features if that also fails, then adds each remaining feature the device accepts. A rejected feature stays off.

Those WebGPU features are visible without listing them in `requiredFeatures`. `GPUAdapter.features` and `GPUAdapter.limits` are the shared device's features and limits. Reading `GPUAdapter.features`, `GPUAdapter.limits`, `GPUAdapter.info`, `GPUDevice.features`, `GPUDevice.limits`, `GPUDevice.adapterInfo`, `GPUDevice.queue`, or `navigator.gpu.wgslLanguageFeatures` returns the same object every time. The attributes of `GPUSupportedLimits` are getters on its prototype.

#### Device limits

`GPUAdapter.limits`, and a core-defaulting `GPUDevice` created without `requiredLimits`, publish the WebGPU core defaults when the shared device supports them, and a worse shared-device limit when it does not. The shared device requests the adapter's color-attachment byte cost when that cost is higher than 32, so `GPUAdapter.limits.maxColorAttachmentBytesPerSample` is that cost. A device created without `requiredLimits` still reports 32 when the adapter supports at least 32.

Color attachments whose bytes per sample exceed the device's reported limit are a validation error. `finish` reports it for a render pass. `createRenderPipeline` still returns the pipeline, and `createRenderPipelineAsync` rejects `GPUPipelineError`.

`maxBindGroupsPlusVertexBuffers` is the shared device's wgpu limit. An own property of `requiredLimits` raises a limit when the value is better than that default and the shared device supports it. A property inherited from `GPUSupportedLimits` is not a request.

`core-features-and-limits` is present on a core-defaulting adapter, and on every device created from it, when the shared device meets those defaults, without listing it in `requiredFeatures`. A compatibility-defaulting adapter lists it in that same case. A device created from that adapter does not have it unless `requiredFeatures` names it.

#### Device requests

`requestDevice` accepts any iterable as `requiredFeatures`. `GPUError` is an illegal constructor, and `GPUValidationError`, `GPUOutOfMemoryError`, and `GPUInternalError` inherit from it. wgpu external textures and the inside-encoder and inside-pass timestamp capabilities are not WebGPU feature names.

- `requestDevice` rejects a feature the shared device does not have with `TypeError`.
- A `requiredLimits` entry outside `GPUSize64` rejects `TypeError`.
- An unknown limit name, a limit better than the adapter, or an alignment limit that is not a power of two below 2^32 rejects `OperationError`.

A successful `requestDevice` consumes that adapter. A later call rejects `OperationError`, including after `destroy`. A call that rejects leaves the adapter usable. An own property whose value is `undefined` is not a request. `requestDevice` stores `defaultQueue.label` on that device's queue.

#### Query sets

Creating a `"timestamp"` query set without `timestamp-query` throws `NotSupportedError`. Occlusion queries do not need a feature. A query set count of 0 is valid. A count above 4096 is a validation error, and the set is still returned.

`GPUQuerySet.destroy` releases the query set. A later `writeTimestamp` of that set is a validation error. `resolveQuerySet` of a destroyed query set, or of a destroyed destination, leaves `finish` valid and `queue.submit` records a validation error. `resolveQuerySet` of an invalid query set invalidates the encoder.

#### Cross-device and bind group usage errors

A shader module or pipeline layout from another device records a validation error on `createRenderPipeline` and `createComputePipeline`, and the pipeline is still returned. The async call rejects `GPUPipelineError`.

`setPipeline` of a pipeline from another device, an indirect draw or dispatch of a buffer from another device, `resolveQuerySet` of a query set or destination from another device, `executeBundles` of a bundle from another device, `writeTimestamp` of a query set from another device, a pass begun with a query set from another device, a color attachment, its resolve target, or a depth-stencil attachment from another device, and `setBindGroup` of a bind group from another device invalidate the encoder. `createBindGroup` records a validation error when its layout or a resource is from another device, and the group is still returned.

In one render pass, `setBindGroup` of two groups whose texture views overlap in mip level and array layer is a validation error at `finish` when the bindings are not both read-only and are not the same storage access. Read-only means a sampled texture or a read-only storage texture. A render bundle contributes those bindings when the pass executes it.

A compute pass checks the groups at `dispatchWorkgroups` and `dispatchWorkgroupsIndirect`, using the group currently set at each index. Overlapping views are a validation error when either binding is a writable storage texture, including two bindings with the same access.

`beginRenderPass` still returns the pass when a depth or stencil load or store operation does not match that aspect's read-only flag, when the operation names an aspect the format does not have, or when a transient attachment uses any load and store pair other than clear and discard. `finish` reports that validation error.

#### Timestamp writes and WGSL language features

`writeTimestamp` is on the command encoder, the render pass, and the compute pass. Without `timestamp-query`, or without the matching inside-encoder or inside-pass capability, it throws `NotSupportedError` with `timestamp-query is not enabled`. A query set that is not a timestamp set throws `TypeError`.

`navigator.gpu.wgslLanguageFeatures` contains `readonly_and_readwrite_storage_textures`, `packed_4x8_integer_dot_product`, and `pointer_composite_access`.

#### Adapter feature levels

- `requestAdapter` with `featureLevel` `"core"`, or with no `featureLevel`, returns the process adapter as a core-defaulting adapter.
- `"compatibility"` returns a compatibility-defaulting adapter on that same process device when every shared-device limit is at least the compatibility default, and resolves `null` when one is worse.
- Any other string rejects `TypeError`.

`GPUAdapterInfo` is an illegal constructor. `adapter.info` and `device.adapterInfo` are different objects of that interface, and each access returns the same object.

`GPUAdapter.info` and `GPUDevice.adapterInfo` report `vendor` and `device` as lowercase hexadecimal ids, or `""` when the id is 0. `architecture` is `""`. `description` is the adapter name.

`subgroupMinSize` and `subgroupMaxSize` come from the adapter. `isFallbackAdapter` is false. A subgroup size of 0 reads as `undefined`.

`xrCompatible: true` resolves `null`.

A device created from a compatibility-defaulting adapter starts from the compatibility defaults. An own `requiredLimits` property can raise a limit to the adapter limit. Its features are only the requested names the shared device supports. Such a device includes `core-features-and-limits` only when it is requested and the shared device meets the core defaults. Optional features such as `timestamp-query` are not added automatically.

#### Compatibility mode restrictions

On a compatibility-defaulting device without `core-features-and-limits`, `createTexture` records a validation error for `bgra8unorm-srgb`, for a `viewFormats` entry other than the texture format, for `rg32float`, `rg32sint`, or `rg32uint` used with `STORAGE_BINDING`, and for a `textureBindingViewDimension` of `cube-array`, a dimension incompatible with the texture, `"2d"` when `depthOrArrayLayers` is not 1, or `"cube"` when `depthOrArrayLayers` is not 6.

An omitted binding dimension is `"1d"`, `"3d"`, `"2d"` for one array layer, or `"2d-array"` otherwise. `GPUTexture.textureBindingViewDimension` is that value, and it is `undefined` when the device has `core-features-and-limits`.

`createView` of `cube-array` records a validation error. A view with another dimension is returned, and `createBindGroup` records the validation error.

`createRenderPipeline` records a validation error when `depthBiasClamp` is not 0 or when the non-null color targets differ in blend state or `writeMask`. `createTexture`, `createView`, and `createRenderPipeline` still return the texture, view, or pipeline. Sizes are checked against that device's reported limits. Shader compatibility rules are not enforced.

#### Immediate data and pipeline constants

A programmable stage `constants` record sets pipeline-overridable constants for that stage.

`GPUPipelineLayoutDescriptor.immediateSize` defaults to 0. `immediates` is advertised when the shared device was created with it.

`maxImmediateSize` defaults to 0. An own `requiredLimits.maxImmediateSize` can raise it to the adapter limit when the value is a multiple of 4. A size that is not a multiple of 4, above that limit, or used without the feature is a validation error.

`setImmediates` records immediate data on a render pass, a compute pass, and a render bundle encoder.

#### Draw limits and draw validation

`GPURenderPassDescriptor.maxDrawCount` defaults to 50000000. `draw`, `drawIndexed`, `drawIndirect`, and `drawIndexedIndirect` each count as one draw. `executeBundles` adds the draws recorded in each bundle. Passing `maxDrawCount` records a validation error when the pass ends.

A bundle whose `depthReadOnly` is false while the pass depth is read-only, or whose `stencilReadOnly` is false while the pass stencil is read-only, invalidates the pass. `finish` reports that error. The descriptor flags are compared even when the format has only one of those aspects.

`draw` records a validation error when a used vertex-step or instance-step binding is smaller than `(strideCount - 1) * arrayStride + lastStride`. `drawIndexed` checks instance-step bindings only. Indirect draws do not check those sizes.

Every draw records a validation error when a used vertex slot is unset. `drawIndexed` with `indexCount` 0 and `firstIndex` 0 is valid on an empty index buffer. A range past that buffer records a validation error at `finish`. A non-null `setVertexBuffer` with size 0 is an empty binding.

For draw errors, `end` and `finish` record a validation error and do not throw. An invalid render bundle is not executed. `finish` of an invalid command encoder records the error and drops the recording, so the shared device does not keep an unsubmitted command buffer.

#### GPU buffer mapping

`GPUBuffer.mapAsync` maps an offset and a size inside the buffer. The offset is a multiple of 8. The size is a multiple of 4, including 0, and an omitted size is the rest of the buffer.

`GPUMapMode.READ` requires `MAP_READ`. `GPUMapMode.WRITE` requires `MAP_WRITE`. A mode other than `READ` or `WRITE`, an alignment or range failure, a usage failure, a destroyed buffer, or an invalid buffer is a validation error. The promise rejects `OperationError` on a later turn, and `mapState` is `"pending"` until then.

A call while `mapState` is `"mapped"` or `"pending"` rejects `OperationError` on the calling stack and leaves `mapState` unchanged. A lost device rejects `AbortError` on a later turn and does not record a validation error. `unmap` or `destroy` while `mapState` is `"pending"` rejects that promise with `AbortError` and leaves the buffer `"unmapped"`.

The buffer stays mapped until `unmap` or `destroy`. `getMappedRange` returns an `ArrayBuffer` copied from that mapping.

The offset is measured from the start of the buffer, it is a multiple of 8, and it falls inside the mapping. The size is a multiple of 4. An omitted size is the rest of the buffer, and that range must lie inside the mapping. A call whose range overlaps one already returned throws `OperationError`.

`unmap` and `destroy` detach every `ArrayBuffer` from that mapping. `GPUDevice.destroy` detaches mappings that belong to that device. A mapped `ArrayBuffer` cannot be transferred, and `postMessage` throws `TypeError`. `createBuffer` with `mappedAtCreation` and a size above 4 GiB throws `RangeError`.

`unmap` copies a write-only mapping's bytes back into the buffer. `destroy` detaches the views and drops the mapping without writing the bytes back.

#### Cross-device and submission errors

A `GPUBuffer`, `GPUShaderModule`, `GPUBindGroupLayout`, `GPUPipelineLayout`, or `GPUCommandBuffer` used with a different `GPUDevice` records a validation error. `copyBufferToBuffer` with an invalid buffer or a buffer from another device invalidates the encoder. A destroyed buffer records the error at `submit` unless the other buffer is invalid.

`queue.submit` records a validation error when a command buffer was already submitted, is listed twice, was finished from an invalid encoder, or belongs to another device, and every buffer in that call becomes invalid.

#### Uncaptured GPU errors

`GPUDevice` is an `EventTarget`. An error that no error scope captures is queued and then dispatched as a trusted, non-bubbling `uncapturederror` event. The event is a `GPUUncapturedErrorEvent`, and `error` is a `GPUValidationError`, a `GPUOutOfMemoryError`, or a `GPUInternalError`. `onuncapturederror` is that handler.

Every live JavaScript device on that thread receives the event. Devices on one thread share that thread's wgpu device, and a dedicated worker's device is separate from the process device. An out-of-range copy can dispatch one event when the command encoder validates it and another when `queue.submit` validates it.

#### GPU texture formats

Accepted texture formats are `bgra8unorm`, `rgba8unorm`, `bgra8unorm-srgb`, `rgba8unorm-srgb`, `r8unorm`, `r8snorm`, `rg8unorm`, `rg8snorm`, `rgba8snorm`, `rgb10a2uint`, `rgb10a2unorm`, `rg11b10ufloat`, `rgb9e5ufloat`, `rgba16float`, `r16float`, `rg16float`, `r32float`, `rg32float`, `rgba32float`, `r8uint`, `r8sint`, `r16uint`, `r16sint`, `r32uint`, `r32sint`, `rg8uint`, `rg8sint`, `rg16uint`, `rg16sint`, `rg32uint`, `rg32sint`, `rgba8uint`, `rgba8sint`, `rgba16uint`, `rgba16sint`, `rgba32uint`, `rgba32sint`, and the depth and stencil formats above.

A `depth32float-stencil8` texture format without that feature throws `NotSupportedError`. A texture format name not listed here throws `TypeError`.

Names for `texture-compression-bc`, `texture-compression-etc2`, `texture-compression-astc`, and `texture-formats-tier1` (`r16unorm`, `r16snorm`, `rg16unorm`, `rg16snorm`, `rgba16unorm`, and `rgba16snorm`) are accepted. Without the feature, creation records a validation error.

With `texture-formats-tier1`, `r16unorm`, `r16snorm`, `rg16unorm`, `rg16snorm`, `rgba16unorm`, `rgba16snorm`, `r8snorm`, `rg8snorm`, `rgba8snorm`, and `rg11b10ufloat` accept `RENDER_ATTACHMENT` and `TRANSIENT_ATTACHMENT`, multisampling, and blending. `r8snorm`, `rg8snorm`, `rgba8snorm`, and `rg11b10ufloat` also accept resolve. `r8unorm`, `r8snorm`, `r8uint`, `r8sint`, `rg8unorm`, `rg8snorm`, `rg8uint`, `rg8sint`, `r16uint`, `r16sint`, `r16float`, `rg16uint`, `rg16sint`, `rg16float`, `rgb10a2uint`, `rgb10a2unorm`, and `rg11b10ufloat` accept read-only and write-only storage.

The allocation keeps only the usages and sample count wgpu's WebGPU table allows, so a render pass that attaches a stripped usage records a validation error. A bind group layout or a pipeline whose read-only or write-only storage format is outside that table records a validation error. The format and the shader are not rewritten. `read-write` storage that the format does not allow is a validation error.

### WebGL

#### WebGL context creation

Feature: `webgl`. It enables `window`. `getContext("webgl")` returns a `WebGLRenderingContext`. `getContext("webgl2")` returns a `WebGL2RenderingContext`.

Both are host objects on `OffscreenCanvas`, including in a dedicated worker, and on `Yuzuko.WindowSurface`. The two constructors do not inherit from each other. `new WebGLRenderingContext()` and `new WebGL2RenderingContext()` throw `TypeError`.

The same kind returns the same object. A different kind returns `null`. With the feature off, both strings return `null`.

#### WebGL drawing buffer and presentation

All contexts on a thread share one wgpu device, created when the first context is requested there. On the thread that owns the process device, that device is the one Canvas 2D and WebGPU share, so the drawing buffer can be copied onto the window. A dedicated worker, and a thread that cannot use the process device, keeps a separate device. If that device cannot be created, `getContext` returns `null` and does not install a context.

The drawing buffer is readable with `readPixels`. `PACK_ALIGNMENT` inserts padding after every row except the last, and on WebGL 2 `PACK_ROW_LENGTH`, `PACK_SKIP_ROWS`, and `PACK_SKIP_PIXELS` place the rows, for a view and for a pixel pack buffer. A read whose `PACK_SKIP_PIXELS` plus width passes `PACK_ROW_LENGTH`, or the width when that is 0, is `INVALID_OPERATION`. The WebGL 2 `dstOffset` argument is in elements of the view, and one past the view is `INVALID_VALUE`. A rectangle that extends outside the read framebuffer writes the texels inside it and leaves the other destination bytes unchanged. That read does not record an error.

A context on a window surface, or on the `OffscreenCanvas` returned by `transferControlToOffscreen`, is presented on that window. `preserveDrawingBuffer` false clears the drawing buffer after that present. Color becomes transparent black, or opaque black when `alpha` is false, and depth and stencil return to their defaults. `readPixels` in the same turn, before the present, still sees the drawn texels. The present samples the default framebuffer. Row 0 of `readPixels` is the bottom of the window.

An `OffscreenCanvas` that is not shown on a window is not presented and is not cleared.

An error on the shared device that no WebGL error scope captures is dropped until a `GPUDevice` exists, and after that it is dispatched as that device's `uncapturederror`.

The drawing buffer is at most 4096 on a side, and at most the device texture limit when that is smaller. A larger canvas still returns a context. `drawingBufferWidth` and `drawingBufferHeight` are the allocated size. A canvas width or height of 0 is allocated as 1, and `drawingBufferWidth` and `drawingBufferHeight` report that size.

A `viewport` width or height above `MAX_VIEWPORT_DIMS` is clamped to that limit. A negative width or height records `INVALID_VALUE`. A framebuffer object with an attachment of zero width or height is `FRAMEBUFFER_INCOMPLETE_ATTACHMENT`, and `clear` or a draw of it records `INVALID_FRAMEBUFFER_OPERATION`. State setters update CPU state until `clear` or a draw.

`finish` waits for the GPU. `flush` submits the recorded draws and returns, except that a program which flushes many draws still waits when it is two batches ahead of the GPU.

#### WebGL context attributes

`getContext` reads `WebGLContextAttributes` before it chooses the kind, so a throwing getter propagates and does not create a context.

`alpha` defaults to true. `alpha: false` makes a clear of the drawing buffer store alpha 1, and `readPixels` of that buffer reports 255.

A framebuffer object keeps the alpha of its clear and of a color attachment that has an alpha channel. An attachment whose format has no alpha channel, including `RGB`, `RGB8`, and `RGB565`, stores alpha 1. A clear of that attachment ignores the alpha of the clear color, and a draw does not change the stored alpha.

- `depth` defaults to true.
- `stencil` defaults to false.
- `premultipliedAlpha` defaults to true.
- `preserveDrawingBuffer` defaults to false and is stored.

`failIfMajorPerformanceCaveat: true` returns `null` when the canvas has no context yet. `antialias` is observed and is always stored and reported false. `desynchronized` and `xrCompatible` are observed and reported false. `powerPreference` is read with `ToString` and reported as `"default"`.

A non-object options value other than `null` or `undefined` throws `TypeError`. `getContextAttributes()` returns that dictionary, or `null` when the context is lost.

#### WebGL methods and framebuffer copies

WebGL 1 entry points are `drawingBufferWidth`, `drawingBufferHeight`, `drawingBufferFormat`, `drawingBufferStorage`, `drawingBufferToneMapping`, `canvas`, `getContextAttributes`, `getError`, `isContextLost`, `isEnabled`, `enable`, `disable`, `viewport`, `scissor`, `clearColor`, `clearDepth`, `clearStencil`, `clear`, `colorMask`, `finish`, `flush`, buffer objects (`createBuffer`, `bindBuffer`, `bufferData`, `bufferSubData`, `deleteBuffer`, `isBuffer`), shaders and programs (`createShader`, `shaderSource`, `compileShader`, `getShaderParameter`, `getShaderInfoLog`, `deleteShader`, `isShader`, `createProgram`, `attachShader`, `bindAttribLocation`, `linkProgram`, `useProgram`, `deleteProgram`, `isProgram`, `getProgramParameter`, `getProgramInfoLog`, `getAttribLocation`, `getUniformLocation`, `getActiveAttrib`, `getActiveUniform`, `getAttachedShaders`), `uniform1f` through `uniform4f`, `uniform1i` through `uniform4i`, `uniform1fv` through `uniform4fv`, `uniform1iv` through `uniform4iv`, `uniformMatrix2fv`, `uniformMatrix3fv`, `uniformMatrix4fv`, `vertexAttribPointer`, `vertexAttrib4f`, `enableVertexAttribArray`, `disableVertexAttribArray`, `drawArrays`, `drawElements`, textures (`createTexture`, `bindTexture`, `deleteTexture`, `isTexture`, `activeTexture`, `texParameteri`, `pixelStorei`, `texImage2D`, `texSubImage2D`, `compressedTexImage2D`, `compressedTexSubImage2D`, `generateMipmap`), blend (`blendFunc`, `blendFuncSeparate`, `blendEquation`, `blendEquationSeparate`, `blendColor`), `depthFunc`, `depthMask`, `cullFace`, `frontFace`, `lineWidth`, framebuffers and renderbuffers (`createFramebuffer`, `bindFramebuffer`, `deleteFramebuffer`, `isFramebuffer`, `framebufferTexture2D`, `framebufferRenderbuffer`, `checkFramebufferStatus`, `createRenderbuffer`, `bindRenderbuffer`, `deleteRenderbuffer`, `isRenderbuffer`, `renderbufferStorage`), `readPixels`, `getParameter`, `getExtension`, and `getSupportedExtensions`.

Also present are `depthRange`, `getBufferParameter`, `getFramebufferAttachmentParameter`, `getRenderbufferParameter`, `getShaderPrecisionFormat`, `getShaderSource`, `getTexParameter`, `getUniform`, `hint`, `polygonOffset`, `sampleCoverage`, `texParameterf`, `validateProgram`, `detachShader`, `getVertexAttrib`, `getVertexAttribOffset`, `vertexAttrib1f`, `vertexAttrib2f`, `vertexAttrib3f`, and `vertexAttrib1fv` through `vertexAttrib4fv`.

`copyTexImage2D` and `copyTexSubImage2D` copy an RGBA8 rectangle of the read framebuffer into an unsigned-byte color texture. The rectangle lies inside the framebuffer. A half-float, float, depth, or compressed destination is `INVALID_OPERATION`.

An unsized `RGBA` or `RGB` `copyTexImage2D` records the source effective sized format: `RGBA4`, `RGB5_A1`, and `SRGB8_ALPHA8` stay for `RGBA`, and `RGB565` and `SRGB8` stay for `RGB`. Any other unsized `RGBA` records `RGBA8`, and any other unsized `RGB` records `RGB8`. A later sized `copyTexImage2D` whose internal format differs from that record is `INVALID_OPERATION`.

WebGL 2 `copyTexSubImage3D` copies that rectangle into one slice.

`stencilFunc`, `stencilFuncSeparate`, `stencilMask`, `stencilMaskSeparate`, `stencilOp`, and `stencilOpSeparate` update the stencil test. Front and back compare and operations are separate. The reference and the read and write masks are one value, and when both faces are rasterized that value is the front face's.

#### WebGL color spaces and drawing buffer format

`drawingBufferColorSpace` and `unpackColorSpace` are `"srgb"` or `"display-p3"`. Changing the drawing-buffer space clears its color to transparent black.

An unsigned-byte upload converts from `unpackColorSpace` into the drawing-buffer space when `UNPACK_COLORSPACE_CONVERSION_WEBGL` is `BROWSER_DEFAULT_WEBGL`. An sRGB texture stores sRGB. `NONE` leaves those bytes unchanged.

`drawingBufferToneMapping()` returns a new object whose `mode` is `"standard"` or `"extended"`. A call with no argument, or with `undefined`, returns the stored mode. An object argument stores `mode`, and a missing `mode` stores `"standard"`.

`"extended"` does not change rasterization or `readPixels`. A non-object argument, and a `mode` other than those two strings, throws `TypeError` and leaves the stored mode.

`drawingBufferFormat` is `RGBA8` (`0x8058`) when `alpha` is true and `RGB8` (`0x8051`) when `alpha` is false. The drawing buffer stays RGBA8 either way. `RGBA8` (`0x8058`) is a constant on both contexts.

`drawingBufferStorage(RGBA8, width, height)` resizes the canvas and the drawing buffer the same way as setting the canvas width and height.

- A call on a context created with `alpha: false` is `INVALID_OPERATION`.
- Any other sized format, including `SRGB8_ALPHA8` and `RGBA16F`, is `INVALID_ENUM`.
- A width or height above 4096 is `INVALID_VALUE`.

#### Texture uploads from images and canvases

`texImage2D` and `texSubImage2D` accept an `OffscreenCanvas`, a `Yuzuko.WindowSurface`, an `ImageData`, an `ImageBitmap`, or a `VideoFrame`. The bitmap is unpremultiplied, the top row is first, and a float16 bitmap is quantized to unsigned byte. A premultiplied `ImageBitmap` and a WebGL drawing buffer whose `premultipliedAlpha` is true are unpremultiplied before that unpack.

When `UNPACK_COLORSPACE_CONVERSION_WEBGL` is `BROWSER_DEFAULT_WEBGL`, those texels convert into `unpackColorSpace` and then follow the unsigned-byte unpack path, including `UNPACK_FLIP_Y_WEBGL`, `UNPACK_PREMULTIPLY_ALPHA_WEBGL`, `UNPACK_SKIP_PIXELS`, and `UNPACK_SKIP_ROWS`. `UNPACK_ALIGNMENT` and `UNPACK_ROW_LENGTH` are ignored. `LUMINANCE` uses the red channel, and `LUMINANCE_ALPHA` uses red and alpha.

The six-argument `texImage2D` and the seven-argument `texSubImage2D` use the bitmap size. The overloads that take `width` and `height` upload that sub-rectangle.

- A detached canvas throws `InvalidStateError`.
- A canvas with an open layer throws `InvalidStateError`.
- A type other than `UNSIGNED_BYTE`, or a format other than `RGBA`, `RGB`, `ALPHA`, `LUMINANCE`, or `LUMINANCE_ALPHA`, records `INVALID_OPERATION`.

A canvas whose context is WebGL or WebGL 2 uploads that drawing buffer and does not present it. `drawImage`, `createImageBitmap`, `convertToBlob`, and `transferToImageBitmap` copy that same buffer, straight alpha with the top row first, and do not clear it.

A detached `ImageBitmap`, a closed `VideoFrame`, and an `ImageData` whose data is detached throw `InvalidStateError`. `null` records `INVALID_VALUE`. Any other value throws `TypeError` and does not read a getter on that value.

`texImage3D` and `texSubImage3D` upload those same sources as one image. A call with too few arguments throws `TypeError`. The pixel overload takes `UNSIGNED_BYTE` with `RGBA`, `RGB`, `ALPHA`, `LUMINANCE`, or `LUMINANCE_ALPHA`, and the sized formats `RGBA8`, `RGB8`, `RGBA4`, `RGB5_A1`, and `RGB565`. Those uploads expand to RGBA8.

#### Sized, sRGB, and float texture formats

On WebGL 2, `texImage2D` and `texImage3D` accept `R8_SNORM` with `RED` and `BYTE`, `RG8_SNORM` with `RG` and `BYTE`, `RGB8_SNORM` with `RGB` and `BYTE`, and `RGBA8_SNORM` with `RGBA` and `BYTE`. `texStorage2D` and `texStorage3D` accept those four internal formats. Those images are not color-renderable.

On WebGL 2, `texImage2D` and `texImage3D` accept `RGB9_E5` with `RGB` and `UNSIGNED_INT_5_9_9_9_REV`. `texStorage2D` and `texStorage3D` accept that internal format. The image is not color-renderable, `generateMipmap` records `INVALID_OPERATION`, and `WEBGL_render_shared_exponent` stays disabled.

- `EXT_sRGB` adds `SRGB_EXT`, `SRGB8`, `SRGB_ALPHA_EXT`, and `SRGB8_ALPHA8`, stored as sRGB and sampled as linear.
- `OES_texture_half_float` adds `HALF_FLOAT_OES` for those unsized formats and for `RGBA16F` and `RGB16F`, stored as RGBA16F.
- `OES_texture_float` adds `FLOAT` the same way, stored as RGBA32F, when the device can filter 32-bit float.

On WebGL 2, sRGB, `HALF_FLOAT`, and half-float linear filtering are core. WebGL 1 `HALF_FLOAT` is `INVALID_ENUM`. WebGL 2 `HALF_FLOAT_OES` is `INVALID_ENUM`. 32-bit float is core only when that device can filter it, and `getExtension("OES_texture_float")` still returns null.

A one-level 32-bit float texture stays incomplete while min or mag filtering is linear until `OES_texture_float_linear` is enabled. Half-float linear filtering is that extension on WebGL 1 and is core on WebGL 2. `readPixels` of a half-float or 32-bit float color buffer with `UNSIGNED_BYTE` is `INVALID_OPERATION`. An `RGB10_A2` buffer reads with `RGBA` and `UNSIGNED_BYTE`.

Rendering to `RGBA16F` requires `EXT_color_buffer_half_float` on WebGL 1 and is core on WebGL 2. Rendering to `RGBA32F` requires `EXT_color_buffer_float`, or on WebGL 1 `WEBGL_color_buffer_float`. Blending an `RGBA32F` target requires `EXT_float_blend` and a device that can blend 32-bit float.

#### Compressed and depth textures

`compressedTexImage2D` and `compressedTexSubImage2D` accept BC formats when `texture-compression-bc` is enabled, ETC2 and ETC1 when `texture-compression-etc2` is enabled, and ASTC when `texture-compression-astc` is enabled, and only after the matching extension is enabled. `COMPRESSED_TEXTURE_FORMATS` lists those enabled formats and is empty before an extension is enabled. A format whose extension or device feature is off is `INVALID_ENUM`.

The byte length must be the block count of that format. Those formats are not color-renderable, and `generateMipmap` on one is `INVALID_OPERATION`. A pixel-unpack buffer offset is `INVALID_OPERATION`.

`WEBGL_depth_texture` on WebGL 1, and the core depth formats on WebGL 2, sample as RGBA16F `(d, d, d, 1)` and attach `depth32float`, or `depth32float-stencil8` when that feature is enabled. `DEPTH_COMPONENT16` accepts `UNSIGNED_SHORT` or `UNSIGNED_INT`.

On WebGL 2, `texParameteri` of `TEXTURE_COMPARE_MODE` accepts `NONE` or `COMPARE_REF_TO_TEXTURE`, and `TEXTURE_COMPARE_FUNC` accepts a depth compare function. The defaults are `NONE` and `LEQUAL`. WebGL 1 records `INVALID_ENUM` for both names. `generateMipmap` on a depth texture is `INVALID_OPERATION`.

On WebGL 2, `texImage*` and `texStorage*` store a depth internal format, including `DEPTH32F_STENCIL8`, on `TEXTURE_2D`, `TEXTURE_CUBE_MAP`, and `TEXTURE_2D_ARRAY`, and `TEXTURE_3D` is `INVALID_OPERATION`.

A pixel `ArrayBufferView` whose element type is not the one WebGL names for `type` is `INVALID_OPERATION`, so `FLOAT_32_UNSIGNED_INT_24_8_REV` takes only `null`. `texStorage*` replaces the images of a mutable texture, and a sized depth format accepts each type its row lists in `texSubImage*`. On WebGL 1, a depth texture is `TEXTURE_2D` only.

`texStorage2D` of an enabled compressed format allocates that image. `texStorage3D` of an enabled compressed format allocates that image when the device can store it. `TEXTURE_3D` of BPTC or RGTC needs `TEXTURE_COMPRESSION_BC_SLICED_3D`, and `TEXTURE_3D` of ASTC needs `TEXTURE_COMPRESSION_ASTC_SLICED_3D`. Without that feature the call is `INVALID_OPERATION`.

S3TC and ETC2 have no 3D image. `compressedTexImage3D` and `compressedTexSubImage3D` upload `TEXTURE_3D` and `TEXTURE_2D_ARRAY`. A 2D-array image does not need the sliced-3D feature.

#### Color formats and integer textures

On WebGL 2, `texImage2D`, `texImage3D`, `texStorage2D`, and `texStorage3D` accept every sized color format of OpenGL ES 3.0 table 3.2 with its transfer format and each type of its row, including the packed types and the integer formats. The packed unsized pairs `RGB` with `UNSIGNED_SHORT_5_6_5`, and `RGBA` with `UNSIGNED_SHORT_4_4_4_4` or `UNSIGNED_SHORT_5_5_5_1`, are accepted on both versions. A channel the format lacks reads as 0, and a missing alpha reads as 1.

An integer image is complete only while its min filter is `NEAREST` or `NEAREST_MIPMAP_NEAREST` and its mag filter is `NEAREST`, and `generateMipmap` on one is `INVALID_OPERATION`. An integer sampler reads the texel nearest the coordinate, including on a cube, from the level `NEAREST_MIPMAP_NEAREST` chooses: `textureLod` names the level of detail, and a fragment shader's `texture` derives it from the coordinate plus any bias. That level of detail is clamped to `TEXTURE_MIN_LOD` and `TEXTURE_MAX_LOD`, and the coordinate follows `TEXTURE_WRAP_S`, `TEXTURE_WRAP_T`, and `TEXTURE_WRAP_R`, from the bound sampler object when there is one.

`texSubImage2D` and `texSubImage3D` accept any type of a sized image's row, and otherwise record `INVALID_OPERATION` when the format and type are known and do not match the stored image.

`EXT_texture_filter_anisotropic` stores the float that was set, clamped to the range from 1 through 16, when the device can filter anisotropically. The sampler rounds that float to an integer and uses it only when the min filter is `LINEAR_MIPMAP_LINEAR` and the mag filter is `LINEAR`.

#### Mipmaps, levels of detail, and completeness

`UNPACK_FLIP_Y_WEBGL`, `UNPACK_ALIGNMENT`, and on WebGL 2 `UNPACK_ROW_LENGTH`, `UNPACK_SKIP_ROWS`, and `UNPACK_SKIP_PIXELS` apply. Uploaded rows are padded to 256 bytes. The default min filter is `NEAREST_MIPMAP_LINEAR`, so a one-level texture is incomplete until `generateMipmap` or a non-mipmap min filter.

`generateMipmap` is a CPU box filter. It replaces the base level through the 1×1 level or `TEXTURE_MAX_LEVEL` and leaves the other levels in place. An empty base image is `INVALID_OPERATION`, and on WebGL 2 so is a 32-bit float image while `OES_texture_float_linear` is not enabled. `NEAREST` and `LINEAR` sample only the base level.

On WebGL 2, `texParameteri` and `texParameterf` store `TEXTURE_BASE_LEVEL` and `TEXTURE_MAX_LEVEL`, and a negative level is `INVALID_VALUE`. They also store `TEXTURE_MIN_LOD` and `TEXTURE_MAX_LOD` as floats, which a bound sampler object replaces. WebGL 1 records `INVALID_ENUM` for those names.

Sampling, completeness, `texelFetch`, and `textureSize` start at the base level and stop at the max level, and an immutable texture clamps both to its levels. `getTexParameter` returns those four values, and `TEXTURE_IMMUTABLE_FORMAT` and `TEXTURE_IMMUTABLE_LEVELS` report `texStorage*`.

A texture level of a mutable texture attaches only between the base level and the last level a mipmapped sampler reads, and a level other than the base needs a mipmap-complete texture; otherwise the framebuffer is `FRAMEBUFFER_INCOMPLETE_ATTACHMENT`. A draw is a feedback loop only when the program samples an attached level of a complete texture.

`texImage*` of a mutable color texture may change its format. A non-power-of-two WebGL 1 texture rejects `generateMipmap` with `INVALID_OPERATION`. `texStorage2D` marks the texture immutable and zeroes the levels. A later `texImage2D` on it is `INVALID_OPERATION`.

#### GLSL rewriting and draw buffer macros

A GLSL ES 1.00 shader is rewritten (`attribute`, `varying`, `texture2D`, `textureCube`, `gl_FragColor`, `gl_FragData`, and a missing version directive) and compiled as desktop GLSL 450. `gl_FragData` indices 0 through 3 write those draw buffers. A non-constant index writes draw buffers 0 through 3. Assigning both `gl_FragColor` and `gl_FragData` fails to compile.

`invariant gl_FragColor`, `invariant gl_FragData`, `invariant gl_Position`, and `invariant gl_PointSize` compile and do not write an output.

On WebGL 2, and on WebGL 1 after `WEBGL_draw_buffers` is enabled, `GL_EXT_draw_buffers` is defined as 1 and `gl_MaxDrawBuffers` is `MAX_DRAW_BUFFERS`. Until then the macro is not defined, `gl_MaxDrawBuffers` is 1, and `#extension GL_EXT_draw_buffers : enable` or `require` fails to compile. A program keeps the value from the compile that linked it.

A WebGL 2 shader is GLSL ES 3.00 (`in`, `out`, `texture`, and `#version 300 es`) rewritten to that same desktop GLSL.

#### GLSL preprocessor

Object-like and function-like macros are expanded in the shader body. An undefined name in `#if` or `#elif` fails to compile. `#ifdef`, `#ifndef`, and `defined` accept a name that is not defined.

`#if` and `#elif` expand macros, including function-like macros, and evaluate the GLSL ES preprocessor operators on decimal, octal, and hexadecimal integers. A skipped operand of `&&` or `||` is not evaluated, so an undefined name or a division by zero there does not fail. A division by zero that is evaluated, or a malformed condition, fails to compile. A macro is expanded once, so a macro whose replacement names itself keeps that name.

A directive name may touch the next token, so `#if(1)` compiles. A `$` or a double quote fails to compile, including on a directive. Either character compiles in a comment or in a preprocessor branch that is not taken. An empty macro does not glue the tokens on either side.

`GL_ES` and `GL_FRAGMENT_PRECISION_HIGH` are defined. An unread fragment input is removed when the vertex shader does not write it.

#### Uniform structs and blocks

A `struct` uniform is one member of the loose-uniform block, and each of its fields is a separate active uniform. A sampler field of a uniform struct is an active uniform. Its name is the uniform, a dot, and the field. An array of that struct puts the element index before the dot, and an array field puts the element index after the field.

A function may take the struct. A `mat2`, `mat3x2`, or `mat4x2` field of a struct can be constructed, copied, and read by column. A `bool` or boolean vector field in that struct is stored as an `int` or an integer vector, and a read compares it with zero.

A uniform whose type is an unnamed struct compiles and links. A struct uniform followed by a scalar or a vector still compiles.

A named uniform-block member is an active uniform, and `getUniformLocation` returns null for that name. A `struct` is emitted before that block. A second `struct` with the same name in one scope fails to compile. A nested scope may reuse the name.

#### GLSL declarations and packing limits

The offset of `textureOffset`, `textureProjOffset`, `textureLodOffset`, `textureProjLodOffset`, `textureGradOffset`, `textureProjGradOffset`, or `texelFetchOffset` must be a constant expression. Each component is an integer from -8 through 7. That range is `MIN_PROGRAM_TEXEL_OFFSET` and `MAX_PROGRAM_TEXEL_OFFSET`. A component outside it fails to compile.

On GLSL ES 1.00, an integer literal does not initialize a `float`, a vector, or a matrix. A `const` declaration without an initializer fails to compile. A `const` parameter still compiles.

A function prototype may omit a parameter name. A function definition may not.

A `struct` that declares no name still compiles. A varying matrix compiles. A varying array of matrices compiles and links.

A link fails when the varyings use more vectors than `MAX_VARYING_VECTORS` under the packing rules of GLSL ES 1.00. `MAX_VARYING_VECTORS` is 8 on WebGL 1 and 15 on WebGL 2, where `MAX_VARYING_COMPONENTS` and `MAX_FRAGMENT_INPUT_COMPONENTS` are 60 and `MAX_VERTEX_OUTPUT_COMPONENTS` is 64. Varyings that fit those vectors draw even when they need more separate locations than the device has.

A link fails when the uniforms of one stage use more than 256 vectors under those rules. That limit is `MAX_VERTEX_UNIFORM_VECTORS` and `MAX_FRAGMENT_UNIFORM_VECTORS`. One array that does not fit still compiles, and the link fails. Separate uniforms that do not fit fail to compile.

A chain of `+`, `-`, `*`, `/`, or `%` associates to the left. An expression with more than 256 of those operators fails to compile. A shader fails to compile when brackets, unbraced `if`, `else`, `for`, `while`, or `do` statements, assignments and `?` in one statement, and runs of prefix operators nest more than 256 levels deep. A preprocessor directive is measured on its own line, and macro expansion counts.

A swizzle of an indexed matrix column can be assigned, including with `++` and `--`. A dynamic index of a vector swizzle assigns the selected component. A dynamic index of a vector or a matrix component assigns that component, including with `++` and `--`, and the index expression runs once. An array size in a comma-separated declaration applies only to the name it follows.

- An `attribute` or a `varying` with an initializer fails to compile.
- In GLSL ES 1.00, empty brackets fail to compile.
- An array of arrays fails to compile.
- An `attribute` is a float, a vector, or a matrix, and it is not an array.

#### Version directives and initializers

A second `#version` fails to compile. A `#version` directive that is not the first token fails to compile.

`#version 300 es` must be on the first line. Spaces or tabs may precede it on that line. A newline or a comment before it fails to compile.

A `#version` other than 100 fails to compile. WebGL 2 also accepts `#version 300 es`. `__VERSION__` is 100 in a GLSL ES 1.00 shader and 300 in a GLSL ES 3.00 shader.

A `const` initializer cannot read a non-constant variable or call a user function. In GLSL ES 1.00, a global initializer may read a uniform, another global, or a built-in constant, and it may call a built-in function other than a texture lookup. It fails to compile when it calls a texture function or a user function, reads an attribute, a varying, or another built-in variable, or writes a global.

In GLSL ES 3.00, a global initializer is a constant expression. It fails to compile when it reads a uniform or a global that is not `const`, or calls a user function. In that language, `gl_MaxVertexAttribs` is `MAX_VERTEX_ATTRIBS`, `gl_MaxVertexUniformVectors` and `gl_MaxFragmentUniformVectors` are 256, `gl_MaxVertexOutputVectors` is 16, `gl_MaxFragmentInputVectors` is 15, and `gl_MaxTextureImageUnits`, `gl_MaxVertexTextureImageUnits`, and `gl_MaxCombinedTextureImageUnits` are those texture-unit limits. GLSL ES 1.00 has `gl_MaxVaryingVectors`, which is 8, in place of the output and input vector counts.

In GLSL ES 1.00, an operator or a ternary does not convert `int` to `float`. A skipped operand of `&&` or `||` does not run. `^^` runs both operands. In GLSL ES 3.00, a comma expression is not a constant, so it cannot initialize a `const` or size an array.

#### GLSL type and constructor rules

A GLSL ES 1.00 shader does not link with a GLSL ES 3.00 shader. A uniform block with `packed` or `shared` layout fails to compile. `std140` compiles.

- A ternary or a sequence fails to compile when an operand is an array or a struct that contains an array.
- Unary plus on a struct fails to compile.

A vector constructor fails to compile when an argument is not consumed. Extra components in the argument that fills the vector are discarded.

A `vec2`, `vec3`, or `vec4` constructor of one boolean uniform, `true`, or `false` converts that value to a float and splats it. An `int` constructor of one boolean is 1 when that boolean is true and 0 when it is false. GLSL ES 1.00 does not convert an int to a float. An int and a float cannot share an operator, a function or struct argument, an assignment, or the two branches of a ternary.

A `mat2` constructor of one `vec4` fills its two columns from that vector. A matrix constructor with more than one argument takes components from the left. Extra components of the argument that fills the matrix are ignored. An argument after the matrix is full fails to compile, and so does a constructor that supplies fewer components than the matrix holds.

Overloaded functions whose parameters are different struct types compile, including when those structs have the same fields. A preprocessor branch inside the `struct` is resolved where the `struct` was declared, so a field guarded by a macro defined earlier in the shader stays.

#### Matrix and array uniforms

A loose `mat2`, `mat3x2`, or `mat4x2` uniform is stored as that many `vec4` columns. `uniformMatrix2fv`, `uniformMatrix3x2fv`, and `uniformMatrix4x2fv` write those columns.

A `uniformMatrix` call writes whole matrices starting at the location's array element. A length that is not a multiple of the matrix is `INVALID_VALUE`. More matrices than remain in the array is `INVALID_OPERATION`. `uniformMatrix2x3fv`, `uniformMatrix2x4fv`, `uniformMatrix3x4fv`, and `uniformMatrix4x3fv` write the other rectangular matrix uniforms.

A loose array of a scalar or a two-component vector stores each element in its own `vec4` slot. The active uniform keeps the declared type, and `uniform1fv` or `uniform2fv` writes those elements.

An array reports one past the largest integer literal index that is used. Any other index keeps the declared size. That prefix is what counts toward the uniform-vector limit. `getUniformLocation` returns null at or past the reported size.

A declared length of one is still an array: `getActiveUniform` reports `name[0]`, and `getUniformLocation` accepts `name` and `name[0]`. A sampler that is not an array accepts only `name`.

#### Built-ins and vertex IDs

`modf` and `matrixCompMult` are compiled as helpers with the same results. `packHalf2x16` and `unpackHalf2x16` compile. A WebGL 2 shader also rewrites `textureSize`, `texelFetch`, `texelFetchOffset`, `textureOffset`, `textureLodOffset`, `textureGradOffset`, `textureProjOffset`, `textureProjLodOffset`, and `textureProjGradOffset`. Those names require GLSL ES 3.00.

A bias argument on `texture`, `textureOffset`, `textureProj`, or `textureProjOffset` is a compile error in a vertex shader. In a fragment shader that bias is clamped to the range from -16 through 16.

`gl_VertexID` and `gl_InstanceID` stay `int`. `gl_VertexID` is the element index for `drawElements` and `first + i` for `drawArrays`.

A vertex shader that uses either name counts it in `ACTIVE_ATTRIBUTES`. `getActiveAttrib` reports that name with size 1 and type `INT`, after the shader's other attributes. `getAttribLocation` returns -1. The vertex id uses one attribute location, and a program whose locations then pass `MAX_VERTEX_ATTRIBS` fails to link.

A sampler array is one uniform, and a texture call indexes it with a constant expression, which in GLSL ES 1.00 may use a loop index.

A shader reads `gl_DepthRange` as the values `depthRange` sets at the draw; `getActiveUniform` reports each field it reads, `gl_DepthRange.near`, `gl_DepthRange.far`, and `gl_DepthRange.diff`, and `getUniformLocation` returns `null` for them.

A `sampler2DShadow`, `samplerCubeShadow`, `sampler2DArrayShadow`, `isampler2D`, `isamplerCube`, `isampler3D`, `isampler2DArray`, `usampler2D`, `usamplerCube`, `usampler3D`, or `usampler2DArray` uniform links, and `getActiveUniform` reports that type.

#### Compilation, linking, and shader objects

`compileShader` and `linkProgram` store the naga result. `shaderSource` replaces the source `getShaderSource` returns and leaves the last successful compile, its info log, and its translated source in place. `linkProgram` uses that compile. `getTranslatedShaderSource` returns that translated source. For `getTranslatedShaderSource`, `null`, or a value that is not a `WebGLShader`, throws `TypeError`. A shader from another context records `INVALID_OPERATION` and returns null. A deleted shader returns null and records `INVALID_VALUE`.

`useProgram` of a program that failed to link records `INVALID_OPERATION` and leaves the installed program in place. Deleting the installed program leaves it installed until `useProgram` selects another.

Deleting a shader that is still attached leaves it available until every attachment is gone. `DELETE_STATUS` is true after `deleteShader` or `deleteProgram`, including while that object is still in use. `compileShader` on a deleted shader and `linkProgram` on a deleted program record `INVALID_VALUE`.

A rejected shader has compile status false and a non-empty info log.

Attribute locations, varying locations, and fragment output locations are separate.

A WebGL 2 fragment shader with more than one user-defined output must give every output an explicit location. One output, including an array, may omit the location. That output starts at location 0.

`bindAttribLocation` does not move a varying.

#### Vertex input and feedback loop validation

- `vertexAttribPointer` records `INVALID_VALUE` when its byte offset is negative or does not fit in a signed 32-bit integer.
- A draw records `INVALID_OPERATION` when an enabled vertex attribute has no buffer, including an attribute the current program does not read.

An enabled attribute the program does not read is not range-checked.

`drawElements` takes a `GLintptr` byte offset. A negative offset is `INVALID_VALUE`. An offset that is not a multiple of the index type, or that would read past the element buffer, is `INVALID_OPERATION`, including an offset above 2^31-1. A count or instance count of 0 does not read indices, and it is `INVALID_OPERATION` when no element buffer is bound.

A draw records `INVALID_OPERATION` and writes nothing when a complete texture attached to the draw framebuffer is bound to a texture unit the current program samples. An incomplete texture is not a feedback loop.

A draw also records `INVALID_OPERATION` when a sampler reads a complete texture of another kind: a float sampler reads a float, normalized, or depth texture whose compare mode is `NONE`, an integer sampler an integer texture of its signedness, and a shadow sampler a depth texture whose compare mode is `COMPARE_REF_TO_TEXTURE`. A sampler object bound to the unit supplies the compare mode in place of the texture. A depth or stencil attachment counts, including when that test or its mask is off, and so does a color attachment that `drawBuffers` does not write.

`copyTexImage2D`, `copyTexSubImage2D`, and `copyTexSubImage3D` record `INVALID_OPERATION` when the destination image is the read color attachment. A different level, layer, or texture is copied.

#### Clip space and draw buffers

A primitive whose WebGL clip Z is `-1` or `1` is kept. Clip Z is remapped into wgpu's `[0, 1]` range. Clip Y is negated so window y 0 and texture coordinate v 0 are the first texel row.

`gl_FragCoord.w` is 1 divided by the clip w of `gl_Position` before that adjustment. The front face is swapped, so a counter-clockwise triangle stays front.

On a WebGL 1 context, `COLOR_ATTACHMENT1` and above are `INVALID_ENUM` until `WEBGL_draw_buffers` is enabled. With that extension, color attachments of different formats make the framebuffer `FRAMEBUFFER_UNSUPPORTED`. On WebGL 2 each color attachment keeps its own format, so a draw can write a normalized, a float, and an integer buffer together. `drawBuffers` stays absent on a WebGL 1 context.

The extension method is `drawBuffersWEBGL`. On the default framebuffer it accepts one value, `BACK` or `NONE`, and any other list is `INVALID_OPERATION`.

`getParameter` of `DRAW_BUFFER0_WEBGL` through `DRAW_BUFFER15_WEBGL` returns that draw buffer when the extension is enabled, and is `INVALID_ENUM` before that. WebGL 2 `getParameter` of `DRAW_BUFFER0` through `DRAW_BUFFER15` returns the same values. Buffer 0 of the default framebuffer starts as `BACK`. An index with no stored buffer is `NONE`.

The same image on two color attachments makes the framebuffer `FRAMEBUFFER_UNSUPPORTED`. Different faces of one cube map are different images.

#### Framebuffer attachments and clears

`framebufferTexture2D` attaches one cube-map face. Deleting a texture or a renderbuffer detaches it from the framebuffers that are bound. An attachment on any other framebuffer stays, `isTexture` or `isRenderbuffer` is false, and a second delete leaves that attachment in place. Binding the deleted name records `INVALID_OPERATION`.

On WebGL 1, `FRAMEBUFFER_ATTACHMENT_OBJECT_NAME` records `INVALID_ENUM` when the attachment type is `NONE`. WebGL 2 returns null.

A clear writes every draw buffer that is not `NONE`. `readPixels` of the default framebuffer still reads its color buffer when draw buffer 0 is `NONE`.

A draw records `INVALID_OPERATION` and writes nothing when an active draw buffer is not `NONE` and the fragment shader does not write it. A color mask that turns off every channel skips that check, and so does `RASTERIZER_DISCARD`. A fragment shader that enables `GL_EXT_draw_buffers` and writes only `gl_FragColor` writes every draw buffer.

A complete framebuffer with only a depth attachment accepts `clear` and `drawArrays`. `readPixels` of that framebuffer records `INVALID_OPERATION`. `clear` of only `COLOR_BUFFER_BIT` records `NO_ERROR`.

#### Shader extensions

`dFdx`, `dFdy`, and `fwidth` compile in a WebGL 1 fragment shader only when `OES_standard_derivatives` is enabled and the shader contains `#extension GL_OES_standard_derivatives : enable` or `require`. `GL_OES_standard_derivatives` is defined as 1 for the whole shader when that extension is enabled.

`texture2DLodEXT`, `texture2DProjLodEXT`, `textureCubeLodEXT`, `texture2DGradEXT`, `texture2DProjGradEXT`, and `textureCubeGradEXT` need `EXT_shader_texture_lod` the same way. `GL_EXT_shader_texture_lod` is defined as 1 for the whole shader when that extension is enabled.

`gl_FragDepthEXT` needs `EXT_frag_depth`. `GL_EXT_frag_depth` is defined as 1 for the whole shader when that extension is enabled.

In a GLSL ES 3.00 shader, `sampler2D` and `samplerCube` have a default precision. Any other sampler type needs a precision qualifier on the declaration, or a `precision` statement for that type that is still in scope, and otherwise fails to compile. Those names, and `dFdx`, `dFdy`, `fwidth`, and `gl_FragDepth`, do not fail compilation when they occur only inside a preprocessor branch that is not taken.

Vertex `texture2DLod`, `textureCubeLod`, and `texture2DProjLod` stay legal. A vertex `texture2D`, `textureCube`, `texture3D`, `texture2DProj`, or `textureCubeProj` samples at LOD 0. A fragment `texture2DLod` without the `EXT` suffix does not. A vertex shader rejects those derivative, fragment-lod, and frag-depth names.

`#version 300 es` is a compile error on WebGL 1. On WebGL 2 `OES_standard_derivatives`, `EXT_shader_texture_lod`, and `EXT_frag_depth` are already enabled, and a `#version 300 es` fragment shader has `dFdx`, `dFdy`, `fwidth`, `textureLod`, `textureGrad`, `textureProjLod`, `textureProjGrad`, `textureSize`, `texelFetch`, `texelFetchOffset`, `textureOffset`, `textureLodOffset`, `textureGradOffset`, `textureProjOffset`, `textureProjLodOffset`, `textureProjGradOffset`, and `gl_FragDepth` without a directive. `textureSize`, `texelFetch`, `textureLod`, `textureGrad`, and the offset forms are also legal in a vertex shader.

`#extension` `warn` does not enable a feature, and `disable` turns it off. `GL_EXT_draw_buffers` follows the rule in GLSL rewriting and draw buffer macros.

`require` of a name other than `GL_OES_standard_derivatives`, `GL_EXT_shader_texture_lod`, `GL_EXT_frag_depth`, and `GL_EXT_draw_buffers` fails to compile. `enable`, `warn`, and `disable` of an unknown name are ignored. A `#extension` directive that does not name a behavior after a colon fails to compile.

`gl_FragDepth` updates the depth test only when that pass has a depth buffer. A draw with no depth buffer still runs.

#### Identifier and precision rules

An identifier may contain two consecutive underscores. In a fragment shader, `attribute` does not declare a shader input, and the program still links.

- An identifier that starts with `webgl_` or `_webgl_` fails to compile.
- An identifier that starts with `_yzk_` fails to compile, unless it occurs only in a preprocessor branch that is not taken.
- A declared identifier that starts with `gl_` fails to compile.

A `varying`, `in`, or `out` struct fails to compile. A struct definition nested inside another struct fails to compile. In GLSL ES 1.00, a structure nested more than four levels deep fails to compile.

A precision qualifier on a numeric literal fails to compile. A default precision statement applies to `int`, `float`, or a sampler type. A boolean cannot have a precision qualifier.

A fragment declaration of a float, a floating-point vector, or a matrix fails to compile when it has no precision qualifier and no default float precision is in scope. A fragment shader that does not declare one still compiles. A vertex shader may omit that precision.

A uniform declared in both shaders fails to link when its precision differs, including each member of a struct uniform or a uniform block. With no precision qualifier, a vertex float, int, or uint is highp, a fragment int or uint is mediump, and sampler2D and samplerCube are lowp. A fragment float uses the default float precision in scope. A uniform declared in only one shader still links.

#### Invariance and linking

A varying declared in both GLSL ES 1.00 shaders fails to link when it is invariant in one shader and not the other. A separate `invariant` qualifier after the varying declaration marks that varying.

- `invariant gl_FragCoord` fails to link unless the vertex shader has `invariant gl_Position`.
- `invariant gl_PointCoord` fails to link unless the vertex shader has `invariant gl_PointSize`.
- `invariant gl_Position` links with a fragment shader that does not qualify `gl_FragCoord`, and `invariant gl_PointSize` links with a fragment shader that does not qualify `gl_PointCoord`.
- `invariant gl_FrontFacing` fails to compile.
- An `invariant` name before that name is declared fails to compile.

`#pragma STDGL invariant(all)` makes each following vertex output invariant, including `gl_Position` and `gl_PointSize`. A fragment input stays variant under that pragma. In GLSL ES 3.00 a fragment shader fails to compile when it uses `invariant` or `#pragma STDGL invariant(all)`. A GLSL ES 3.00 vertex output may be invariant while the fragment input is not.

A varying declared in both shaders fails to link when its type or its array size differs.

#### GLSL loops, scoping, and literals

In GLSL ES 1.00, a `while` loop and a `do` loop fail to compile. A `for` loop whose condition is not a constant expression fails to compile.

The variable declared by a `for` initializer stays in scope for the loop body. Declaring that name again in the body fails to compile. A nested block may declare it.

A function parameter stays in scope for the function body. Declaring that name again in the body fails to compile. A nested block may declare it.

A function that calls itself, directly or through another function, fails to compile. In GLSL ES 1.00, a global `in` or `out` qualifier fails to compile. A variable declared as the statement of an `if` or an `else` is scoped to that statement.

A float literal that does not fit in f32 overflows to infinity. A unary minus keeps the sign, and adding or subtracting a finite value keeps that infinity.

A constructor call in a `for` loop condition compiles, including a precision qualifier and an array or `struct` type. A unary minus of a `uint` or an unsigned vector wraps modulo 2^32. A bitwise `|`, `&`, or `^` applies a scalar integer to each component of an integer vector.

#### WebGL 2 methods

WebGL 2 also has `createVertexArray`, `bindVertexArray`, `deleteVertexArray`, `isVertexArray`, `drawArraysInstanced`, `drawElementsInstanced`, `vertexAttribDivisor`, `vertexAttribI4i`, `vertexAttribI4iv`, `vertexAttribI4ui`, `vertexAttribI4uiv`, `getUniformBlockIndex`, `uniformBlockBinding`, `bindBufferBase`, `bindBufferRange`, `texStorage2D`, `texStorage3D`, `texImage3D`, `texSubImage3D`, `copyTexSubImage3D`, `drawBuffers`, `readBuffer`, `renderbufferStorageMultisample`, `blitFramebuffer`, `copyBufferSubData`, `getBufferSubData`, `framebufferTextureLayer`, `invalidateFramebuffer`, `invalidateSubFramebuffer`, `getInternalformatParameter`, `drawRangeElements`, `uniform1ui` through `uniform4ui`, `uniform1uiv` through `uniform4uiv`, `uniformMatrix2x3fv`, `uniformMatrix2x4fv`, `uniformMatrix3x2fv`, `uniformMatrix3x4fv`, `uniformMatrix4x2fv`, `uniformMatrix4x3fv`, `getIndexedParameter`, `getUniformIndices`, `getActiveUniformBlockName`, `getActiveUniformBlockParameter`, `getActiveUniforms`, and `vertexAttribIPointer`, `createSampler`, `bindSampler`, `deleteSampler`, `isSampler`, `samplerParameteri`, `samplerParameterf`, `getSamplerParameter`, `fenceSync`, `clientWaitSync`, `waitSync`, `deleteSync`, `isSync`, `getSyncParameter`, `clearBufferfv`, `clearBufferiv`, `clearBufferuiv`, `clearBufferfi`, and `getFragDataLocation`, `createQuery`, `deleteQuery`, `isQuery`, `beginQuery`, `endQuery`, `getQuery`, `getQueryParameter`, `createTransformFeedback`, `deleteTransformFeedback`, `isTransformFeedback`, `bindTransformFeedback`, `beginTransformFeedback`, `endTransformFeedback`, `pauseTransformFeedback`, `resumeTransformFeedback`, `transformFeedbackVaryings`, `getTransformFeedbackVarying`, `compressedTexImage3D`, and `compressedTexSubImage3D`. Those names are absent on a WebGL 1 context.

#### Buffer copies

`copyBufferSubData` and `getBufferSubData` use the bound `ARRAY_BUFFER`, `ELEMENT_ARRAY_BUFFER`, `UNIFORM_BUFFER`, `TRANSFORM_FEEDBACK_BUFFER`, `COPY_READ_BUFFER`, or `COPY_WRITE_BUFFER`. Any other target is `INVALID_ENUM`. `getBufferSubData` records `INVALID_VALUE` when the byte range extends past the buffer.

An element-array buffer cannot be copied directly to or from another target. A copy binding reads or writes that buffer and does not change the target it was first bound to. `getParameter` of `COPY_READ_BUFFER_BINDING` or `COPY_WRITE_BUFFER_BINDING` returns that buffer, or null when the binding is empty.

#### WebGL 2 framebuffers and renderbuffers

`framebufferTextureLayer` attaches one layer of a 2D-array texture, including a depth layer, or one color slice of a 3D texture. A depth cube face and a depth 2D-array layer are depth attachments.

On WebGL 2, depth and stencil attachments that are different images make the framebuffer `FRAMEBUFFER_UNSUPPORTED`, and `getFramebufferAttachmentParameter` of `DEPTH_STENCIL_ATTACHMENT` reports the object when both points attach the same one. On WebGL 1, `DEPTH_ATTACHMENT`, `STENCIL_ATTACHMENT`, and `DEPTH_STENCIL_ATTACHMENT` are three points: more than one with an image is `FRAMEBUFFER_UNSUPPORTED`, removing one restores the other, and a `DEPTH_STENCIL` renderbuffer is complete only at `DEPTH_STENCIL_ATTACHMENT`. A depth point without depth bits, or a stencil point without stencil bits, is `FRAMEBUFFER_INCOMPLETE_ATTACHMENT`.

On WebGL 2, `getFramebufferAttachmentParameter` reports `FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING`, `FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE`, and the component sizes of the attached image's internal format, and of the drawing buffer as RGBA8 or RGB8 with 24 depth and 8 stencil bits; a point without an image records `INVALID_OPERATION` for every name but `FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE` and `FRAMEBUFFER_ATTACHMENT_OBJECT_NAME`, and on the default framebuffer an attachment other than `BACK`, `DEPTH`, or `STENCIL` is `INVALID_ENUM`. On WebGL 1 `COLOR_ENCODING` needs `EXT_sRGB` and `COMPONENT_TYPE` a color-buffer float extension.

`RED_BITS` through `STENCIL_BITS` report the bound draw framebuffer's first color attachment and its depth and stencil attachments. `framebufferTexture2D` of a level above 12, log2 of `MAX_TEXTURE_SIZE`, is `INVALID_VALUE`.

A new depth or stencil renderbuffer holds depth 1.0 and stencil 0. `readPixels` of an empty rectangle still records `INVALID_FRAMEBUFFER_OPERATION` for an incomplete read framebuffer. Texture 0 detaches the attachment and ignores the level and the layer.

On WebGL 2, `framebufferTexture2D`, `framebufferTextureLayer`, and `framebufferRenderbuffer` accept `READ_FRAMEBUFFER` and attach to the read framebuffer. `FRAMEBUFFER` attaches to the draw framebuffer.

`invalidateFramebuffer` and `invalidateSubFramebuffer` check the target and the attachments and leave the texels unchanged.

`getInternalformatParameter` with target `RENDERBUFFER` and pname `SAMPLES` returns an `Int32Array` of the sample counts among 4, 3, 2, and 1 that the device supports for that format. `DEPTH_STENCIL` returns an empty array. Any other target or pname is `INVALID_ENUM`, and the call returns null.

On WebGL 2, `RGB8` is color-renderable. `renderbufferStorage` and `renderbufferStorageMultisample` store it as RGBA8 with no alpha plane, and `getRenderbufferParameter` of `RENDERBUFFER_ALPHA_SIZE` is 0. WebGL 1 records `INVALID_ENUM`.

`drawRangeElements` records `INVALID_VALUE` when `end` is less than `start` and otherwise draws as `drawElements`. It does not scan the indices against `start` and `end`.

`readBuffer` on a framebuffer accepts `NONE` and `COLOR_ATTACHMENTi` for `i` below `MAX_COLOR_ATTACHMENTS`. A later color-attachment enum is `INVALID_OPERATION`. `readPixels` reads that buffer, including when draw buffer 0 is `NONE`.

#### Unsigned uniforms and uniform queries

`uniform1ui` through `uniform4ui`, and `uniform1uiv` through `uniform4uiv`, write an unsigned uniform.

`getIndexedParameter` reads one of the 24 uniform-buffer slots: the bound buffer, the start offset, or the size. An unbound slot has a null buffer and a start and size of 0. `bindBufferBase` reports the size as the remaining bytes after the offset. An index of 24 or more is `INVALID_VALUE`, and the call returns null.

`getIndexedParameter` also reads the four transform-feedback buffer slots the same way. An index of 4 or more on the transform-feedback pnames is `INVALID_VALUE`. The offset, and the size unless it is -1, are multiples of 4.

`getUniformIndices` returns a `Uint32Array`. A name that is not an active uniform is `INVALID_INDEX`. A uniform-block member is an active uniform, and `getUniformLocation` of that name stays null.

`getActiveUniformBlockName` returns the block name. An index past the blocks is `INVALID_VALUE`, and the call returns null. `getActiveUniformBlockParameter` returns the binding, the data size, the active-uniform count, the active-uniform indices, and whether the vertex or fragment stage references the block. The name length pname is `INVALID_ENUM`.

`getActiveUniforms` returns the type, the size, the block index, the offset, the array stride, the matrix stride, and row-major. A uniform that is not a block member has block index, offset, and strides of -1. The name length pname is `INVALID_ENUM`. An index that is not an active uniform is `INVALID_VALUE`, and the call returns null.

#### Integer attributes and buffer clears

`vertexAttribIPointer` stores an integer fetch for `BYTE`, `UNSIGNED_BYTE`, `SHORT`, `UNSIGNED_SHORT`, `INT`, or `UNSIGNED_INT`. Any other type is `INVALID_ENUM`. A negative byte offset, or one that does not fit in a signed 32-bit integer, is `INVALID_VALUE`.

An `int`, `ivec*`, `uint`, or `uvec*` shader input reads those components as integers. `VERTEX_ATTRIB_ARRAY_INTEGER` reports that fetch on WebGL 2 and is `INVALID_ENUM` on WebGL 1.

`clearBufferfv` clears a color draw buffer with four floats or the depth buffer with one float. `clearBufferiv` and `clearBufferuiv` clear stencil with one integer, or a color draw buffer of a signed or unsigned integer format with four integers. A color clear of another format with those forms, `clearBufferfv` of an integer color buffer, and `clear` with `COLOR_BUFFER_BIT` while a color buffer has an integer format record `INVALID_OPERATION`.

Color attachments are unorm, float, or on WebGL 2 an integer format other than the `RGB` integer formats. An integer color target is not blended. An integer renderbuffer has no multisampled storage: `renderbufferStorageMultisample` with a positive sample count records `INVALID_OPERATION`, and `getInternalformatParameter` reports no sample counts.

`readPixels` of an integer color buffer takes `RGBA_INTEGER` with `INT` and an `Int32Array` for a signed format, or `UNSIGNED_INT` and a `Uint32Array` for an unsigned one, and `IMPLEMENTATION_COLOR_READ_FORMAT` and `IMPLEMENTATION_COLOR_READ_TYPE` report that pair. A channel the format lacks reads as 0, and a missing alpha reads as 1.

`clearBufferfi` clears depth and stencil. A color `drawbuffer` outside `0 .. MAX_COLOR_ATTACHMENTS` is `INVALID_VALUE`. On the default framebuffer only draw buffer 0 is `BACK`; any other color draw buffer is a no-op.

A `NONE` draw buffer is a no-op. Depth, stencil, and `clearBufferfi` require draw buffer 0. The color mask, the depth mask, the front stencil write mask, and the scissor apply.

For the `clearBuffer*` methods, `alpha: false` stores 1 in the drawing buffer's alpha, a non-finite float is `INVALID_VALUE`, and `srcOffset` selects the first value.

`getFragDataLocation` returns the location of a user-defined fragment output. A missing name returns -1. For `getFragDataLocation`, `name` and `name[0]` are the first element. `name[i]` is that location plus `i` when `i` is inside the array, and an index past the array returns -1. A name that starts with `gl_` returns -1 and records no error.

#### Pixel pack buffers

A WebGL 2 context binds `PIXEL_PACK_BUFFER`. While one is bound, `readPixels` takes a byte offset into it, returns without waiting for the GPU, and records `INVALID_OPERATION` for a view. The bytes are in the buffer when the buffer is next read or changed, and a draw, `getBufferSubData`, or a buffer upload that comes first waits for them.

#### Sync objects, samplers, and queries

Drawing commands are submitted before `fenceSync` returns. The sync is `SIGNALED` once control has returned to the event loop and the GPU has finished those commands: until then `clientWaitSync` with a timeout of 0 returns `TIMEOUT_EXPIRED`, and afterwards it returns `ALREADY_SIGNALED`. `MAX_CLIENT_WAIT_TIMEOUT_WEBGL` is 0, so a positive timeout records `INVALID_OPERATION` and returns `WAIT_FAILED`. `waitSync` returns without waiting, and its timeout must be `TIMEOUT_IGNORED`.

`samplerParameteri`, `samplerParameterf`, and `getSamplerParameter` accept a sampler before `bindSampler`. `isSampler` is true from `createSampler` until `deleteSampler`. A bound sampler replaces the texture's min filter, mag filter, and wrap for that draw, including completeness.

`beginQuery` and `endQuery` accept `ANY_SAMPLES_PASSED`, `ANY_SAMPLES_PASSED_CONSERVATIVE`, and `TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN`. Both occlusion targets may be active together. A draw that rasterizes records one occlusion sample count and combines it into every active occlusion query. `QUERY_RESULT` of an occlusion query is 1 when that count is greater than zero and 0 otherwise. The conservative target uses the same count.

`QUERY_RESULT_AVAILABLE` of an ended query stays false until control returns to the event loop, and an occlusion query also stays unavailable until the GPU has finished its draws. A draw, `endQuery`, and `QUERY_RESULT_AVAILABLE` do not wait for the GPU. `QUERY_RESULT` can be read as soon as `endQuery` returns, and a read before the result is available waits. `QUERY_RESULT` while the query is active is `INVALID_OPERATION`.

`TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN` counts primitives the active transform feedback captured, and stays 0 when transform feedback is not capturing. `getQuery` with `CURRENT_QUERY` returns the active query, or null.

#### Transform feedback

`createTransformFeedback` creates a transform feedback object. The default object is bound at context creation. `getParameter(TRANSFORM_FEEDBACK_BINDING)` returns null while that default is bound.

Deleting the bound object binds the default again. `bindTransformFeedback` with null binds that default. Binding another object while transform feedback is active is `INVALID_OPERATION`.

`transformFeedbackVaryings` records the names before `linkProgram`. `INTERLEAVED_ATTRIBS` and `SEPARATE_ATTRIBS` are the buffer modes. `gl_SkipComponents1` through `gl_SkipComponents4` and `gl_NextBuffer` are legal only for `INTERLEAVED_ATTRIBS`. A link fails when the component count passes `MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS` (64), `MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS` (4), or `MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS` (16).

`beginTransformFeedback` accepts `POINTS`, `LINES`, or `TRIANGLES`, and the draw mode must match that primitive. The same buffer at two transform-feedback binding points, including a point with no shader output, makes `beginTransformFeedback` record `INVALID_OPERATION` and capture nothing. Capture runs the linked vertex shader, before the clip-space adjustment, and writes storage buffers.

`RASTERIZER_DISCARD` skips rasterization and still captures.

A paused transform feedback does not capture. `resumeTransformFeedback` requires the program recorded at `beginTransformFeedback`. Changing the program, linking it, or changing its varyings while transform feedback is active and not paused is `INVALID_OPERATION`. A buffer bound to the active object cannot be updated or read.

A capture whose generated compute shader fails to compile records `INVALID_OPERATION` on the draw and does not rasterize. Overflow drops whole primitives and is not an error. `getTransformFeedbackVarying` returns one linked varying.

#### Instancing and uniform buffers

`vertexAttribDivisor` stores any divisor. An instanced draw reads element `floor(instance / divisor)`.

`vertexAttribI4i`, `vertexAttribI4iv`, `vertexAttribI4ui`, and `vertexAttribI4uiv` store the current attribute as signed or unsigned integers and leave `VERTEX_ATTRIB_ARRAY_TYPE` unchanged. `getVertexAttrib` of `CURRENT_VERTEX_ATTRIB` returns a `Float32Array`, an `Int32Array`, or a `Uint32Array` by the call that set the value.

On WebGL 2, a draw records `INVALID_OPERATION` when an input the vertex shader reads is float, signed, or unsigned and its enabled pointer, or its generic value when the array is disabled, is another of those types. An input that appears only in its declaration is not checked. One instance is one primitive.

`bindBufferBase` and `bindBufferRange` bind the buffer a uniform block reads. They also bind that buffer to the generic `UNIFORM_BUFFER` point, and a null buffer unbinds it. `bindBuffer` of `UNIFORM_BUFFER` changes only that generic point.

The offset must be a multiple of `UNIFORM_BUFFER_OFFSET_ALIGNMENT`, which is at least 256. The size does not have to be a multiple of that alignment. A draw records `INVALID_OPERATION` when an active uniform block's binding has no buffer, or when the bound range, or the buffer past its offset, is smaller than the block's data size.

A 3D or array slice sampled after `texImage3D` or `texStorage3D` returns the uploaded texels.

#### Multisampling and blits

`renderbufferStorageMultisample` stores a color, depth, or stencil renderbuffer. `MAX_SAMPLES` is 4.

A sample count from 1 to 4 allocates 4 samples and `RENDERBUFFER_SAMPLES` reports 4. A count of 0 matches `renderbufferStorage` and reports 0. `DEPTH_STENCIL` with a count above 0 records `INVALID_OPERATION`.

`blitFramebuffer` copies or resolves color from the read framebuffer to the draw framebuffer. A single-sample rectangle that extends outside a buffer is clipped. For RGBA8 and sRGB8 color images, different sizes scale and a reversed edge flips. With other formats, such a blit records `INVALID_OPERATION`. A width or height that does not fit in a signed 32-bit integer records `INVALID_VALUE`.

A multisampled color attachment resolves onto a single-sample attachment only when both rectangles cover that attachment and have the same size. `SAMPLE_BUFFERS` and `SAMPLES` follow the draw framebuffer. The default framebuffer stays single-sample, so both are 0. `readPixels` of a multisampled attachment records `INVALID_OPERATION`.

#### WebGL 2 parameter limits

- On WebGL 2, `getParameter` of `MAX_TEXTURE_LOD_BIAS` is 16.
- `MAX_UNIFORM_BUFFER_BINDINGS` is 24.

`MAX_VERTEX_UNIFORM_BLOCKS` and `MAX_FRAGMENT_UNIFORM_BLOCKS` are 12, or two fewer than the device's uniform buffers per stage when that is smaller, and `MAX_COMBINED_UNIFORM_BLOCKS` is twice that. A program whose vertex or fragment stage reads more blocks than that fails to link, and `uniformBlockBinding` of a binding of 24 or more is `INVALID_VALUE`.

`MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS` and `MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS` are 1024 plus a quarter of `MAX_UNIFORM_BLOCK_SIZE` for each block. `MAX_ELEMENTS_INDICES` and `MAX_ELEMENTS_VERTICES` are 2147483647, and `MAX_SERVER_WAIT_TIMEOUT` is 0. WebGL 1 records `INVALID_ENUM` for these names.

#### WebGL extension lists

On a WebGL 1 context, `getSupportedExtensions` returns:

- `ANGLE_instanced_arrays`
- `EXT_blend_minmax`
- `EXT_color_buffer_float`
- `EXT_color_buffer_half_float`
- `EXT_frag_depth`
- `EXT_sRGB`
- `EXT_shader_texture_lod`
- `KHR_parallel_shader_compile`
- `OES_element_index_uint`
- `OES_fbo_render_mipmap`
- `OES_standard_derivatives`
- `OES_texture_half_float`
- `OES_texture_half_float_linear`
- `OES_vertex_array_object`
- `WEBGL_color_buffer_float`
- `WEBGL_debug_renderer_info`
- `WEBGL_debug_shaders`
- `WEBGL_depth_texture`
- `WEBGL_draw_buffers`
- `WEBGL_lose_context`
- `WEBGL_multi_draw`

It also returns `OES_texture_float` and `OES_texture_float_linear` when the device can filter 32-bit float, `EXT_float_blend` when the device can blend it, `WEBGL_compressed_texture_s3tc`, `WEBGL_compressed_texture_s3tc_srgb`, `EXT_texture_compression_rgtc`, and `EXT_texture_compression_bptc` when the device has `texture-compression-bc`, `WEBGL_compressed_texture_etc` and `WEBGL_compressed_texture_etc1` when it has `texture-compression-etc2`, `WEBGL_compressed_texture_astc` when it has `texture-compression-astc`, and `EXT_texture_filter_anisotropic` when anisotropic filtering is available. The list is `null` when the context is lost.

`getExtension` returns the same object for a repeated name and enables that extension. An unknown name returns `null`, and so does any name on a lost context.

A WebGL 1 context reaches vertex arrays, instanced drawing, unsigned-int element indices, min and max blend equations, and extra draw buffers through `getExtension`.

A WebGL 1 `framebufferTexture2D` level other than 0 is `INVALID_VALUE` until `OES_fbo_render_mipmap` is enabled. `FRAGMENT_SHADER_DERIVATIVE_HINT_OES` is `INVALID_ENUM` until `OES_standard_derivatives` is enabled. The stored hint does not change derivative quality. A shader compiled before the extension was enabled stays uncompiled until `compileShader` runs again.

On WebGL 2, `getSupportedExtensions` returns `EXT_color_buffer_float`, `KHR_parallel_shader_compile`, `WEBGL_debug_renderer_info`, `WEBGL_debug_shaders`, `WEBGL_lose_context`, and `WEBGL_multi_draw`, plus `OES_texture_float_linear` when the device can filter 32-bit float, `EXT_float_blend` when it can blend it, and the same compressed-texture and anisotropic names when the device has that feature.

On WebGL 2, `getExtension` of `ANGLE_instanced_arrays`, `EXT_blend_minmax`, `EXT_color_buffer_half_float`, `EXT_frag_depth`, `EXT_sRGB`, `EXT_shader_texture_lod`, `OES_element_index_uint`, `OES_fbo_render_mipmap`, `OES_standard_derivatives`, `OES_texture_float`, `OES_texture_half_float`, `OES_texture_half_float_linear`, `OES_vertex_array_object`, `WEBGL_color_buffer_float`, `WEBGL_depth_texture`, or `WEBGL_draw_buffers` returns `null` and does not change state. Those features work without the call, except 32-bit float upload, which works only when the device can filter it.

#### WebGL extension behavior

- `WEBGL_debug_shaders` returns the desktop GLSL 450 source from the last successful compile.
- `compileShader` and `linkProgram` return before the compiler has finished, with or without the extension. A call that reads a result, such as `getShaderParameter(COMPILE_STATUS)` or `useProgram`, waits for it, and `linkProgram` of the program in use waits.
- `COMPLETION_STATUS_KHR` is false until the compiler has finished, and reading it does not wait. The first draw with a program can still compile its pipeline.
- `WEBGL_multi_draw` repeats the matching draw.
- `MAX_TEXTURE_MAX_ANISOTROPY_EXT` is 16 when that extension is enabled.

`WEBGL_lose_context` dispatches `webglcontextlost` on the canvas on the calling stack. The event is a trusted `WebGLContextEvent` with `statusMessage` `""`, and `webglcontextlost` is cancelable. Unless the listener cancels that event, `webglcontextrestored` follows on the same stack. That event is a trusted `WebGLContextEvent` with `statusMessage` `""` and is not cancelable.

`new WebGLContextEvent(type, init)` is untrusted. An omitted `statusMessage`, or an init of `null` or `undefined`, stores `""`. A value that is not an object throws `TypeError`.

`UNMASKED_VENDOR_WEBGL` and `UNMASKED_RENDERER_WEBGL` are `INVALID_ENUM` until `WEBGL_debug_renderer_info` is enabled. `VENDOR` stays `"Yuzuko"` and `RENDERER` stays `"WebGL on wgpu"`.

#### WebGL state queries and limits

- `hint` and sample coverage are stored.
- `depthRange` maps normalized device z into window depth on a draw.
- A clear writes the clear depth and does not use that range.

`lineWidth` records `INVALID_VALUE` when the width is not finite or is not greater than 0, and the stored width stays unchanged.

`polygonOffset` changes the depth of a filled triangle when `POLYGON_OFFSET_FILL` is enabled. A line or a point is drawn without that offset. Units are truncated toward zero to a signed 32-bit integer, and a magnitude outside that range saturates.

- `getRenderbufferParameter` reports the GPU storage sizes.
- `getUniform` of an integer uniform returns that stored number.
- `getParameter` reports the limits and bindings this implementation stores.
- `MAX_VERTEX_ATTRIBS` is at most 8.

`MAX_TEXTURE_IMAGE_UNITS` and `MAX_VERTEX_TEXTURE_IMAGE_UNITS` follow the device's per-stage sampled-texture and sampler limits, and are at most 32. `MAX_COMBINED_TEXTURE_IMAGE_UNITS` is twice that stage limit, and at most 32. The WebGL device raises those two wgpu limits to the adapter when the adapter allows it. The process device requests those counts up to 32, and keeps its previous counts when that request cannot be created.

Units are `TEXTURE0` through `TEXTURE31`. `activeTexture` outside the combined range records `INVALID_ENUM`. A sampler uniform below 0 or at least `MAX_COMBINED_TEXTURE_IMAGE_UNITS` records `INVALID_VALUE`.

A draw binds only the sampler uniforms the linked shaders reference. A linked program that uses more samplers than those limits fails the link.

- `MAX_COLOR_ATTACHMENTS` and `MAX_DRAW_BUFFERS` are the device's color-attachment limit and at most 4.
- A device that offers two attachments reports 2.
- A texture edge above 4096 is `INVALID_VALUE`.

A 3D texture's width, height, and depth follow `MAX_3D_TEXTURE_SIZE`, which is 256. A 2D array's layers follow `MAX_ARRAY_TEXTURE_LAYERS`, which is 256, at every mip level. Width, height, and a 3D depth cannot exceed that maximum shifted right by the mip level. `texStorage2D` and `texStorage3D` reject a level count above `floor(log2(max dimension)) + 1`.

- The viewport maximum is 4096.
- Resizing the canvas reallocates the drawing buffer and leaves the viewport and the scissor box unchanged.
- `bufferData` rejects a size above 256MB.

#### WebGL buffers, context loss, and input safety

On a WebGL 2 context, `bufferData` and `bufferSubData` take `srcOffset` and `length` in elements of an `ArrayBufferView`. A missing or zero `length` reads through the end of the view. An offset past the view, or a length past the end, records `INVALID_VALUE`. An `ArrayBuffer` ignores those arguments, and a WebGL 1 context ignores them.

A lost context reports `CONTEXT_LOST_WEBGL` from `getError` once. After `restoreContext`, an object created before the loss is not an object of the restored context. `isProgram` of that program is false, and `getUniformLocation` returns null and records `INVALID_OPERATION`. A program deleted after the restore still makes `getUniformLocation` record `INVALID_VALUE`.

`blendFunc` and `blendFuncSeparate` accept `SRC_ALPHA_SATURATE` as a source factor. As a destination factor it records `INVALID_ENUM` and leaves the blend factors unchanged.

User shader text and pixel bytes do not panic the process.

The WebGL object interfaces are:

- `WebGLObject`
- `WebGLBuffer`
- `WebGLTexture`
- `WebGLProgram`
- `WebGLShader`
- `WebGLFramebuffer`
- `WebGLRenderbuffer`
- `WebGLQuery`
- `WebGLSampler`
- `WebGLSync`
- `WebGLTransformFeedback`
- `WebGLUniformLocation`
- `WebGLVertexArrayObject`
- `WebGLVertexArrayObjectOES`
- `WebGLShaderPrecisionFormat`
- `WebGLActiveInfo`

Each is an illegal constructor. `WebGLBuffer`, `WebGLTexture`, `WebGLProgram`, `WebGLShader`, `WebGLFramebuffer`, `WebGLRenderbuffer`, `WebGLVertexArrayObject`, `WebGLQuery`, `WebGLSampler`, `WebGLSync`, and `WebGLTransformFeedback` inherit `WebGLObject`.

`WebGLObject.label` is a `USVString` and defaults to `""`. An unpaired surrogate is replaced with U+FFFD.

- `WebGLUniformLocation`, `WebGLVertexArrayObjectOES`, `WebGLActiveInfo`, and `WebGLShaderPrecisionFormat` do not inherit `WebGLObject`.
- `WebGLActiveInfo` has `name`, `size`, and `type`.
- `WebGLShaderPrecisionFormat` has `rangeMin`, `rangeMax`, and `precision`.

`createQuery` and `createTransformFeedback` create `WebGLQuery` and `WebGLTransformFeedback`. The default transform feedback object cannot be deleted. `createSampler` and `fenceSync` create `WebGLSampler` and `WebGLSync`.

## FontFace

#### FontFace sources

`FontFace` lives on `globalThis`. There is no `document`, so the `FontFaceSet` is `Yuzuko.fonts`, not `globalThis.fonts`. A dedicated worker exposes `self.fonts` and `globalThis.fonts` as that worker's set.

A source is an `ArrayBuffer` or a string. A string that contains `url(` or `local(` is a CSS `src` list, tried in order. Each item is `url()` with an optional `format()` and an optional `tech()`, or `local()`.

`format()` keeps the source when it is omitted or when any keyword is `woff2`, `woff`, `truetype`, or `opentype`, compared without regard to case. The same keyword with a `-variations` suffix counts as that format. Any other keyword skips that source and does not fetch it. `tech()` is parsed and does not select or reject a source.

`url()` loads through the `fetch` captured when the realm started. Replacing `globalThis.fetch` does not change that load. A build without the `fetch` feature has no `fetch`, and a URL source fails. A string with neither `url(` nor `local(`, and with no space, tab, newline, or comma, is one URL.

`load()` reads, decompresses, and checks each source on a background thread, including a `local()` source and the system font scan it needs. The face stays `"loading"` until that finishes.

`unicodeRange` serializes with uppercase hex digits, and a wildcard range as its interval. Assigning a value that is not a list of ranges throws `SyntaxError`.

#### Font formats and local matching

Formats are TTF, OTF, WOFF, and WOFF2. A WOFF2 file may use the `glyf`, `loca`, and `hmtx` transforms. A WOFF or WOFF2 file whose tables declare more than 134217728 bytes in total is rejected before decompression, and a table that inflates past its declared length is rejected without inflating the rest. A WOFF2 file is also rejected when its tables declare more than 100 times its own size, or when it is not padded to a 4-byte boundary after the compressed data, as the reference decoder does.

`local()` reads an installed font whose PostScript name, full name, family name, or typographic family name matches, compared without regard to case. A PostScript or full-name match selects that face. A family match uses the face closest in stretch, then style, then weight.

`variant` defaults to `"normal"`. Assignment parses the CSS `font-variant` keywords, stores that serialization, and throws `SyntaxError` when the value does not parse, including a function such as `stylistic()`. The stored value does not change matching or shaping.

#### Font load failures

- A miss, a failed fetch, or bytes that are not a font tries the next item.
- When the last item returns bytes that are not a font, the load fails with `SyntaxError`.
- Otherwise, when the list is exhausted, the load fails with `NetworkError`.
- The constructor accepts an unparsable `src` list, and `load()` then fails with `SyntaxError`.

#### FontFaceSet methods

- A family that has finished `load()` and is in `Yuzuko.fonts` can be named from the Canvas 2D `font` property.
- `add` returns the set.
- `forEach`, `keys`, `values`, `entries`, and `@@iterator` walk the faces in insertion order.

`check(font, text)` reports whether that CSS `font` shorthand can draw `text` without waiting for a face in this set. `text` defaults to a single space. An unparsable shorthand, including a CSS-wide keyword, throws `SyntaxError`.

`load(font, text)` returns a promise for the matching faces and starts a load that has not finished. An unparsable shorthand rejects `SyntaxError`. `ready` fulfills with the set while `status` is `"loaded"`, and a new promise is created when a load starts. The set dispatches `loading` when a load starts, then `loadingdone` and, when a face fails, `loadingerror`.

The generic families, such as `serif` and `monospace`, still draw. A `font` value that names only an unregistered family is stored and shaped as `sans-serif`.

CSS `@font-face` is not implemented.

`queryLocalFonts()` is on `globalThis` in the main realm and in a dedicated worker. It resolves to the installed fonts this runtime can read, sorted by PostScript name. Each entry is a `FontData` with `postscriptName`, `fullName`, `family`, and `style`. There is no permission prompt. The system fonts are scanned once for the process, on a background thread, by the first `local()` load or `queryLocalFonts()` call.

Those strings prefer the `en-US` name, then `en`, then the first localization. `family` is name ID 1, or name ID 16 when that is missing. `style` is name ID 2, or name ID 17 when that is missing, then `Regular`. A missing full name uses the family, or the family and style when the style is not `Regular`.

A face with no valid PostScript name is omitted. A valid name is 1 to 63 characters from U+0021 through U+007E, excluding `[](){}<>/%`. `blob()` reads that font file on a background thread and resolves to a `Blob` of it with an empty type.

The `postscriptNames` option of `queryLocalFonts()` keeps only exact PostScript name matches. An empty list resolves to an empty array. A `null` or `undefined` options argument counts as omitted. Any other non-object argument, or a `postscriptNames` value that is not an array, throws `TypeError`.

## Web Audio

#### Audio decoding

`AudioContext` and `OfflineAudioContext` live on `globalThis`. `decodeAudioData` turns WAV, FLAC, MP3, Ogg Vorbis, and Ogg Opus into an `AudioBuffer` through pure-Rust decoders. Ogg Opus is decoded at 48000 Hz, which is the Opus playback rate, and the channel count comes from `OpusHead`. The decoded buffer keeps the file's sample rate.

A file whose channel count is outside 1 through 32, whose sample rate is outside 3000 through 768000 Hz, or whose audio exceeds 20000000 frames per channel or 160000000 samples in total rejects with `EncodingError`. Decoding stops at that limit, so a small compressed file that describes more audio does not allocate it. A build without the `audio` feature has no `AudioContext` and no `decodeAudioData`.

An `AudioBufferSourceNode` plays that buffer. `GainNode`, `OscillatorNode`, and `ConstantSourceNode` run in the same graph into an `AudioDestinationNode`.

#### Offline audio rendering

`OfflineAudioContext.startRendering(numberOfFrames)` commits that many frames, rounded up to the render quantum and then trimmed so the slices of a finite `length` add up to that length. Omitting `numberOfFrames` commits the remaining length, or one quantum when `length` is null. A call that would pass an already-committed finite length rejects `InvalidStateError`. Rendering runs on queued tasks on the realm's thread. One task renders for about 8 ms and then queues the next, so timers, events, and `AudioWorklet` messages are delivered during a long render, and a change to the graph made then applies to the quanta that follow.

When `length` is not null, each finished slice dispatches a trusted, non-bubbling `complete` event and resolves the promise with the same `AudioBuffer`. The event is an `OfflineAudioCompletionEvent`, `renderedBuffer` is that buffer, and `oncomplete` is the handler. After the slice that reaches `length` resolves, the context closes.

`suspend` rounds the time up to a render quantum boundary and pauses the next quantum of an active render at that frame, including when the previous slice ended on that frame. `currentTime` is that frame. A `currentTime` that names a frame multiplies by the sample rate to at least that frame, so rounding the product down gives the frame. `resume` continues the same slice, and its promise resolves before the slice finishes.

- `close()` closes the context.
- A second `close()` rejects `InvalidStateError`.
- `close()` rejects an unresolved render with `AbortError` and an unreached `suspend` with `InvalidStateError`, and it does not dispatch `complete`.

A buffer through gain `0.5` renders at half amplitude. `OfflineAudioContext` keeps the rendered buffer as the signal and does not open an output device.

#### Realtime audio clock

A realtime `AudioContext` keeps `currentTime` at 0 until a source starts or an `AudioWorkletNode` is created, and then until its output is open. If the node is created while the context is `"suspended"`, the clock is armed and `resume` starts rendering. Once a source has started, a `"running"` context renders on the isolate thread until `suspend` or `close`. A source started while suspended renders after `resume`.

While the output device is open, a playback turn renders quanta until the 100 ms buffer is full, yielding so other tasks can run. The timer fallback still renders one quantum per turn.

`currentTime` increases with elapsed time while the context is running, including between those turns, and it does not step by the playback buffer. `suspend` and `close` park it on the rendered sample position, which is the worklet clock. `resume` continues from that position.

Rendering continues after every source has ended. A context that has started playback keeps the process alive until `suspend` or `close`.

#### Audio output device playback

The first playback turn opens the output device named by a string `sinkId`, including the default device when `sinkId` is `""`, and fills a 100 ms playback buffer. Later turns keep that buffer filled, including while the REPL waits for the next key. When `sinkId` is `{ type: "none" }`, that turn does not open a device. The device callback only copies that buffer.

The device is opened on its own thread. The graph does not render and `currentTime` does not advance until it is open, so the event loop keeps running and no audio is lost. `outputLatency` is 100 ms while the device is open. The context requests `f32` stereo at its `sampleRate` when the device accepts that configuration. A different device rate or channel count is reached by linear resampling on the isolate thread. A non-`f32` device is converted in the callback.

- When the device cannot be opened, a timer advances one quantum at a time and `outputLatency` is 0.
- `suspend` pauses the device and the clock.
- `resume` continues them.
- `close` stops the device before it returns.
- `baseLatency` stays `renderQuantumSize / sampleRate`.

`renderSizeHint` on `AudioContextOptions` and `OfflineAudioContextOptions` is `"default"`, `"hardware"`, or an integer. `BaseAudioContext.renderQuantumSize` is that block length for the life of the context, and `AudioWorkletGlobalScope.renderQuantumSize` is the same value.

- Omitted and `"default"` are 128.
- An integer from 1 through floor(6 × sampleRate), including 1 and a non-power of two, is that exact length.
- Any other integer throws `NotSupportedError`.

`baseLatency` is larger when the hint is 4096 than when it is 128. An `AudioWorklet` `process` uses that same length, so a hint of 256 makes `process` see length 256.

Offline `"hardware"` is 128. Realtime `"hardware"` is the default output device's current buffer size in frames when the OS reports one inside 1 through floor(6 × sampleRate), and 128 when it does not. That size is already visible at construction.

- macOS reads Core Audio `kAudioDevicePropertyBufferFrameSize` and does not open a playback stream.
- Windows reads the shared-mode WASAPI default period and the mix-format sample rate, and does not initialize or start the client.
- Linux reads the period size of a temporary ALSA PCM named `default` and drops that PCM without starting it.

A missing device, a driver error, or a size outside that range stays 128. `baseLatency` is `renderQuantumSize / sampleRate`. The three-argument `OfflineAudioContext` constructor uses 128.

#### AudioWorklet module loading

`AudioWorklet.addModule` loads the processor script with the `fetch` captured when the realm started, and evaluates it as a module script. Replacing `globalThis.fetch` does not change that load. A static import uses that same `fetch`. The module resource name is that URL, and `import.meta.url` is that URL.

A static `import` whose specifier is an absolute URL or starts with `./`, `../`, or `/` is resolved against the importing module and loaded with that same `fetch`. A bare specifier fails. The fetched source is compiled as JavaScript.

A module, including a dependency, that contains top-level `await` rejects `addModule` with `SyntaxError` and is not evaluated. Dynamic `import()`, `import.defer()`, and `import.source()` reject with `TypeError` and are not loaded.

A top-level binding stays in the module scope, and top-level `this` is `undefined`. The same URL in that context resolves without running the module again, including a module already evaluated as a dependency. A second `addModule` of a URL whose load has not settled waits for that load.

The worklet graph is separate from the application module map, so `--watch-hmr` does not re-evaluate it. A build without the `fetch` feature rejects `AbortError`.

#### AudioWorklet processor registration

`registerProcessor` defines the processor. That function and the `AudioWorkletProcessor` constructor close over `TypeError`, `Object.defineProperty`, and the host functions installed in the worklet realm, so a processor script that replaces those globals does not change construction or registration. The constructor argument must be a constructor, so an arrow function or any other non-constructor throws `TypeError`.

`parameterDescriptors` is any iterable of descriptor objects. A non-iterable value throws `TypeError` during `registerProcessor`. An empty name, a duplicate name, or a default outside `minValue` and `maxValue` throws `NotSupportedError`. A duplicate processor name throws `NotSupportedError`.

#### AudioWorklet processing

An `AudioWorkletNode` calls `process` once per quantum while its active-source flag is set or an input is connected to a node that is still playing. The flag starts set. Returning `false` clears only that flag.

`inputs`, each input bus, `outputs`, and each output bus are frozen. The `Float32Array` channels are not frozen, and their `ArrayBuffer`s can be transferred. Each channel has length `renderQuantumSize`.

When `outputChannelCount` is omitted, each output uses the first input's channel count, or 1 when that input has no channels. An explicit `outputChannelCount` is kept, and each output is a separate bus.

The processor constructor receives `numberOfInputs` and `numberOfOutputs`, and it receives `outputChannelCount`, `parameterData`, and a structured clone of `processorOptions` only when the caller supplied them. A `SharedArrayBuffer` in that clone throws `DataCloneError` from `new AudioWorkletNode`. A value the worklet realm cannot deserialize, including a `Blob`, dispatches `processorerror` and does not call the processor constructor.

A throw from the constructor or from `process`, or a `process` that is missing or not callable, dispatches `processorerror` once, and later quanta are silent. `onprocessorerror` is that handler. The event is an `ErrorEvent` whose type is `processorerror`.

`parameters` iterates `[name, AudioParam]` pairs in descriptor order. The node port and the processor port exchange the same structured-clone values, including a transferred `AudioData` or `VideoFrame`, a `WebAssembly.Module`, and a `SharedArrayBuffer`.

The worklet global does not define `AudioData`, `VideoFrame`, or `Blob`, but methods on a received object still run. An exception from the processor port's `onmessage` handler does not dispatch `processorerror` and is not reported on the main realm.

#### AudioWorklet global scope

`currentFrame`, `currentTime`, `sampleRate`, and `renderQuantumSize` are visible in the worklet. The worklet global has `Event`, `WorkletPerformance`, and a replaceable `performance` attribute. `new Event(type).timeStamp` is `performance.now()`.

That attribute is an own accessor of the worklet global: enumerable, configurable, with a getter and a setter. The getter returns one `WorkletPerformance` object. Assigning `performance` replaces the attribute with a writable, enumerable, configurable data property.

`now()` uses the same clock as `performance.now()` on the main realm. The interface's prototype parent is `Object.prototype`. `timeOrigin` and `toJSON` are absent. `new WorkletPerformance()` throws `TypeError`.

`Performance` is absent in that realm. `WorkletPerformance` is absent on the main realm and in a dedicated worker.

#### AudioParam automation

A `parameterDescriptors` entry is an `AudioParam`, and `process` receives that parameter's block. Setting `AudioParam.value` sets the intrinsic value and inserts `setValueAtTime` at `currentTime`. `setValueAtTime`, `linearRampToValueAtTime`, `exponentialRampToValueAtTime`, `setTargetAtTime`, `setValueCurveAtTime`, `cancelScheduledValues`, and `cancelAndHoldAtTime` schedule that timeline. Events scheduled for the same time stay in call order.

When several events share a time, a ramp that ends there approaches the first of them, and the value at that time is that of the last. A ramp with no earlier event inserts `setValueAtTime` of the current value at `currentTime`. A time before `currentTime` is clamped to `currentTime`.

- An exponential ramp whose target rounds to 0 throws `RangeError`.
- When the start value is 0 or the two values have opposite signs, the ramp holds the start value until the end time and then takes the target.
- `setTargetAtTime` allows a `timeConstant` of 0, which jumps to the target.

A curve that overlaps an event, and an event placed inside a curve, throw `NotSupportedError`. Assigning `value` while `currentTime` is inside a curve, including at the curve's start, throws `NotSupportedError`.

`cancelScheduledValues` also removes a curve that is still running. `cancelAndHoldAtTime` holds the value at that time. A curve or `setTargetAtTime` that starts at the hold time is removed first, so the hold is the value it would have replaced.

For every scheduling method:

- A non-finite time throws `TypeError`.
- A negative time throws `RangeError`.

#### AudioParam connections and value blocks

`AudioNode.connect` to an `AudioParam` returns `undefined`. The parameter receives the samples of the output that `connect` names, with its channels summed into one. `disconnect` with an output index removes only connections from that output, and an input index removes only that input. An out-of-range output or input throws `IndexSizeError` before the connection is checked.

A k-rate parameter holds the value at the start of the quantum. An a-rate parameter has one value per sample.

Each rendered value, after a connected input is added, is clamped to the nominal range and then narrowed to a single-precision float. Assigning `value` schedules that finite number, including a number outside the nominal range. A linear ramp multiplies its value change in that precision.

When every a-rate sample in the quantum is equal, the block passed to `process` has length 1. Otherwise its length is `renderQuantumSize`. `AudioParam` `value`, `defaultValue`, `minValue`, and `maxValue` are single-precision floats.

#### AudioContext sinkId

`AudioContext` `sinkId` is an output-device name or `{ type: "none" }`. `""` is the default device and does not require a device to exist. Any other string is a host output-device name. `{ type: "none" }` does not open an output device, and each read of `sinkId` returns a new object whose `type` is `"none"`.

- An unknown name throws `NotFoundError` when the context is constructed.
- A `type` other than `"none"` throws `TypeError` from the constructor.

- `setSinkId` returns a promise. A device name is looked up off the realm thread, and `sinkId` changes when the promise resolves.
- A call that finishes after a later one has selected a sink resolves and keeps the later sink.
- `setSinkId("")` selects the default device.
- `setSinkId({ type: "none" })` selects no device, and the same call again resolves.
- An unknown device string rejects `NotFoundError` and leaves the previous sink.
- `{ type: "something_else" }` rejects `TypeError`.
- After `close()`, `setSinkId` rejects `InvalidStateError`.

A context that has already opened a device keeps that device; `setSinkId` changes the sink a later open uses. There is no `mediaDevices.enumerateDevices`.

#### Audio output device listing

`Yuzuko.audioOutputDevices()` is installed with the `audio` feature on the main global and in a dedicated worker, and it is absent from an `AudioWorklet` processor realm. It returns a promise for a new frozen array of host output-device names. `push` and other mutations throw `TypeError`.

Each name can be passed to `sinkId` or `setSinkId`. `""` is not included. An empty name from the host is omitted, and a repeated name is listed once. The default output device is listed by its own name even when the host enumeration leaves it out, as ALSA does with its `default` PCM.

The devices are listed off the realm thread. A failure to list them rejects with `NotSupportedError` with `The audio outputs could not be listed`.

#### Processing, listener, and panner nodes

`DelayNode`, `BiquadFilterNode`, `IIRFilterNode`, `WaveShaperNode`, `StereoPannerNode`, `PannerNode`, `ConvolverNode`, `DynamicsCompressorNode`, `AnalyserNode`, `ChannelMergerNode`, and `ChannelSplitterNode` run in that graph. A cycle that does not contain a `DelayNode` outputs silence.

A `DelayNode` in a cycle delays by at least one render quantum, and that quantum's output comes from samples already in the delay line. The output channel count is the channel count of the delayed input. History that has not been written is one silent channel.

`BaseAudioContext.listener` is the `AudioListener` a `PannerNode` spatializes against. `panningModel` `"equalpower"` uses equal-power gains. `"HRTF"` downmixes to mono, applies the distance and cone gain, and writes stereo with an azimuth-dependent delay on the far ear and a lower far-ear gain. It reads the panner and listener positions and orientations once per render quantum.

With `"HRTF"`, a one-sample click from a source on one side of the listener peaks on different frames in the two output channels. The delay carries across render quanta.

Assigning an unrecognized `panningModel` or `distanceModel` leaves the previous value. The same string in a constructor dictionary throws `TypeError`.

`AudioDestinationNode.numberOfOutputs` is 1. Connecting an output of the destination throws `IndexSizeError`.

A linear `distanceModel` clamps `rolloffFactor` to 0 through 1 when it computes the distance gain. The attribute keeps the assigned value.

- `PannerNode.setPosition`, `PannerNode.setOrientation`, `AudioListener.setPosition`, and `AudioListener.setOrientation` throw `TypeError` when a coordinate is not a finite single-precision float.
- `coneOuterGain` outside 0 through 1 throws `InvalidStateError`.
- Assigning an unrecognized `channelCountMode` leaves the previous value.
- The same string in a constructor dictionary throws `TypeError`.

Assigning an unrecognized `BiquadFilterNode` `type` leaves the previous value. Assigning an unrecognized `WaveShaperNode` `oversample` leaves the previous value. The same strings in a constructor dictionary throw `TypeError`.

Speaker layouts of 1, 2, 4, and 6 channels use the specification mix. Any other count uses discrete mixing. `AudioNode.context` is the owning `BaseAudioContext`.

#### Audio source buffers and channel counts

`AudioBufferSourceNode.buffer` accepts one non-null `AudioBuffer`. The getter returns that object. A later non-null assignment throws `InvalidStateError`, and `null` clears the attribute.

`start()` acquires the samples then. A null buffer acquires nothing and dispatches `ended` during `start()`. A source that reaches its stop time, its duration, or the end of its buffer dispatches `ended` as a zero-delay task. The first non-null assignment is still accepted after `start()` and acquires those samples.

While any frame of a quantum is playing, an `AudioBufferSourceNode` keeps the buffer's channel count. While no frame is playing, that source, an `OscillatorNode`, and a `ConstantSourceNode` output no channels.

A `ChannelMergerNode` outputs one channel for each input while any input is actively processing, and outputs no channels when none are. A `ConvolverNode` outputs the convolution's channel count while an input is actively processing and for the length of its impulse response after that input stops, then outputs no channels. An `AudioWorklet` input uses that count, so no channels is an empty array. A node that mixes an input treats no channels as one silent channel.

An `AudioBufferSourceNode`'s `playbackRate` and `detune` are k-rate. Setting either `automationRate` to `"a-rate"` throws `InvalidStateError`.

#### PeriodicWave and IIR filters

`PeriodicWave` throws `IndexSizeError` when both `real` and `imag` are present and their lengths differ, or when fewer than two coefficients remain. An omitted `real` or `imag` is a zero sequence of the other length. `createPeriodicWave` requires both sequences and throws `IndexSizeError` on the same length checks.

`IIRFilterNode` and `createIIRFilter` throw `TypeError` when a coefficient list is missing. A coefficient list is any Web IDL sequence, including a `Float64Array`. Every coefficient is divided by the first feedback coefficient in double precision. The normalized coefficients and the delay line stay double precision, and each output sample is a single-precision float.

#### Buffer source scheduling

`AudioBufferSourceNode.start(when, offset, duration)` schedules that buffer. An omitted `when` is `currentTime`.

On a realtime context, a `when` later than `currentTime` stays on that clock, so slices scheduled while the render head is paused still meet. While rendering lags and `when` is at or before `currentTime`, the time is measured from the rendered sample position, so a start at `currentTime` plays on the sample being rendered. `stop` uses the same clock.

- `offset` and `duration` are seconds.
- An omitted `offset` is 0.
- An omitted `duration` plays through the end of the buffer.
- `duration` is seconds of buffer content.

Each rendered frame advances the playhead by `playbackRate` times `2^(detune/1200)`, divided by the context sample rate, in seconds of buffer content. A negative playback rate plays toward the start. An offset past the buffer duration starts at that duration, and a negative rate then renders one silent frame before the last sample.

`loopStart` below 0 is 0. `loopEnd` of 0 plays through the end of the buffer. A negative `loopEnd`, or a `loopStart` at or after a positive `loopEnd`, loops the whole buffer.

A negative rate that starts before `loopStart` starts at `loopStart`. Playback that starts after the loop does not wrap until the playhead is inside it. While the loop is active, the sample after the loop's last sample is the sample at `loopStart`.

A `start` or `stop` time is the next sample at or after that time. A value that differs from a whole sample by only a rounding error stays on that sample.

The first buffer sample includes the fractional delay after the requested time, scaled by the playback rate, and that delay counts toward `duration`. Past the last sample, the next value continues the slope of the last two samples. A negative `when`, `offset`, or `duration` throws `RangeError`.

#### Output timestamps and playback statistics

`AudioContext.getOutputTimestamp()` returns a new object whose `contextTime` is `currentTime` and whose `performanceTime` is `performance.now()`. It does not subtract `outputLatency` and it does not open a device.

`AudioContext.playbackStats` is one `AudioPlaybackStats` object for that context. `totalDuration` is the time spent `"running"`, from construction, including when no source is playing and when a timer advances playback. It stays 0 for the first second. After a read, `playbackStats` keeps the same numbers until the task ends, including across a synchronous wait, and the next task can observe a newer value once another second has passed.

`underrunDuration` is silence the output device played because its buffer was empty, and it does not exceed `totalDuration`. `underrunEvents` is the number of continuous runs of that silence. Both stay 0 while a timer advances playback.

`minimumLatency`, `maximumLatency`, and `averageLatency` summarize `outputLatency` since construction or the last `resetLatency()`. `resetLatency()` sets those three to the current `outputLatency` before it returns and leaves the durations unchanged. `toJSON()` returns a new object with those six numbers. `new AudioPlaybackStats()` throws `TypeError`.

#### Audio surface interfaces

`AudioParamMap.forEach` calls the callback for each parameter in descriptor order. The third argument is the map. A throw from the callback propagates.

`AudioBuffer`, `PeriodicWave`, `AudioParam`, `AudioParamMap`, `AudioNode`, `AudioScheduledSourceNode`, `AudioDestinationNode`, `GainNode`, `AudioBufferSourceNode`, `OscillatorNode`, `ConstantSourceNode`, `AudioWorklet`, `AudioWorkletNode`, `AudioListener`, and the processing nodes listed under Processing, listener, and panner nodes are part of this surface. `BaseAudioContext` is not constructable.

#### MediaStream and MediaStream audio nodes

`MediaStream` and `MediaStreamTrack` are on `globalThis` when the runtime is built with `audio`.

- `new MediaStream()` creates an empty stream.
- `new MediaStream(stream)` clones each track onto a new id and the same samples.
- `new MediaStream(tracks)` uses those tracks.

`getAudioTracks`, `getTracks`, and `getTrackById` return the same track object for a given track. `getVideoTracks` is empty. `active` is true while any track is `"live"`.

`MediaStreamAudioDestinationNode` has one input and no outputs. `stream` has one audio track. The input is mixed with `channelCount` from 1 through 32, `channelCountMode` `"explicit"`, and `channelInterpretation` `"speakers"`. `channelCountMode` `"max"` throws `NotSupportedError`.

`MediaStreamAudioSourceNode` has no inputs and one output. It reads the audio track whose `id` sorts first. A stream with no audio track throws `InvalidStateError` from the factory and the constructor.

`removeTrack` leaves that read in place. `enabled` false or `stop()` makes later quanta silent. Samples are written at the destination context's sample rate and linearly resampled when the source context's rate differs.

`createMediaStreamDestination` and `createMediaStreamSource` are on `BaseAudioContext`. There is no `getUserMedia` and no `MediaStreamTrackAudioSourceNode`. `new MediaStreamTrack()` throws `TypeError`. `MediaElementAudioSourceNode` and `ScriptProcessorNode` stay absent.

## WebCodecs

A game draws video onto a canvas. There is no `HTMLVideoElement` and no media element. `Yuzuko.demux` reads a progressive or fragmented MP4 file, or a WebM or Matroska file, into H.264, AV1, VP9, AAC, Opus, and Vorbis chunks. The runtime does not advance frames by itself.

`VideoDecoder`, `EncodedVideoChunk`, and `VideoFrame` live on `globalThis`. A game, or a JS demuxer, supplies the chunks. `drawImage` and `createImageBitmap` accept a `VideoFrame`. `copyExternalImageToTexture` copies a `VideoFrame`.

`VideoFrame.close()` releases the frame. A later draw after `close()` fails.

`colorSpace` returns a new `VideoColorSpace` each time. sRGB is primaries `bt709`, transfer `iec61966-2-1`, matrix `rgb`, and `fullRange` true. Display P3 uses primaries `smpte432` with that transfer, matrix, and range. `new VideoColorSpace(init)` accepts the WebCodecs color enum strings and defaults a missing member to null.

`new VideoFrame()` or `new AudioData()` with a missing or invalid argument throws `TypeError`.

`new VideoFrame(data, init)` copies that buffer and then detaches each `ArrayBuffer` in `init.transfer`. An omitted `transfer` detaches nothing.

- A value that is not an array throws `TypeError`.
- An entry that is not an `ArrayBuffer` throws `TypeError`.
- The same `ArrayBuffer` listed twice, a buffer that is already detached, or a buffer that cannot be detached throws `DataCloneError` and detaches nothing.

A thrown constructor detaches nothing.

#### Demuxer input

`Yuzuko.demux(data)` reads a progressive or fragmented MP4 file, or a WebM or Matroska file. It is installed with the `codec` feature on the main global and in a dedicated worker, and it is absent from an `AudioWorklet` processor realm. `data` is a `BufferSource`, including a `SharedArrayBuffer` and a `DataView`.

When the runtime is built with `fs`, `data` may also be a branded `Yuzuko.FsFile`. Recognition uses that brand. `Symbol.hasInstance`, the prototype, and the file's methods are not consulted.

A regular file is read from offset 0, and the caller's position stays where it was. The demuxer keeps its own descriptor, so `close` on the original does not close it.

On Windows that descriptor is a new open of the same file, because a duplicated handle shares the file pointer. The new open requests only read access the original handle already has. A handle opened without read access throws `PermissionDenied`.

Fast Start MP4, a file whose `moov` precedes the first `mdat` or `moof`, and WebM or Matroska are indexed by ranged reads. Those sample bytes stay in the file until `seek` or a `read` pull copies that one sample. A later write to the file can change a sample that has not been copied.

An MP4 whose first `mdat` or `moof` precedes `moov`, and a descriptor that is not a regular file, is copied entirely and then behaves as a buffer. A non-regular file is read from the current position through the end. A build without `fs` does not accept `FsFile`. The same rules apply on the main realm and in a dedicated worker.

#### Demuxer methods

`demux` returns a promise for a `Yuzuko.Demuxer`. The call copies the buffer, or duplicates the descriptor of the file. The container, a pipe, and a file that is copied entirely are then read on the host pool, so the event loop keeps running. An error rejects the promise, including the `TypeError` of a bad argument. `new Yuzuko.Demuxer()` throws `TypeError` with `Illegal constructor`. The constructor is not on `globalThis`.

A file whose first four bytes are the EBML header is read as WebM. Any other bytes are read as MP4. A failed WebM parse is not read again as MP4.

`getDecoderConfig(type)`, `seek(type, time)`, and `read(type, start, end)` take `type` `"video"` or `"audio"` after `ToString`. Any other string throws `TypeError` with `The media type is not video or audio`. A thrown `toString` propagates. A missing track throws `EncodingError` with `The file has no video track` or `The file has no audio track`.

The demuxer exposes the first supported track of each type. A later track of the same type is omitted.

`getDecoderConfig` returns a new plain object and does not copy a sample. `description` is a new `Uint8Array` on each call, so changing it does not change the file or a later call. A video object has `codec`, `description`, `codedWidth`, and `codedHeight`. An audio object has `codec`, `description`, `sampleRate`, and `numberOfChannels`.

#### Demuxer seeking and reading

`seek` and `read` take times in seconds. A time is converted with `ToNumber` and rounded to microseconds by `(seconds * 1_000_000).round()`. Chunk timestamps stay microseconds.

- A non-finite time throws `TypeError` with `The time is not a finite number`.
- A negative time throws `RangeError` with `The time is negative`.
- A microsecond value that does not fit in a 64-bit integer throws `RangeError` with `The time is out of range`.
- A thrown `valueOf` propagates.

An omitted `start`, or `undefined`, is 0. An omitted `end`, `undefined`, or a value that rounds to 0 microseconds, including `null`, reads through the last sample. A sample whose timestamp is greater than or equal to `end` is excluded. When that bound is before the start index, the stream is empty.

Video `seek`, and the start of a video `read`, use the key sample at or before that time. A time before the first sample stays on the first sample. A time past the last sample uses the last sample, and a video time then walks back to a key sample. Audio uses the sample at or before the time and does not walk to a key sample.

`seek` on a track with no samples throws `EncodingError` with `The track has no samples`. `read` on that track returns an empty stream that closes on the first pull. `getDecoderConfig` on an empty track still returns the configuration.

`seek` returns a new chunk. Two reads return distinct chunks. `read` returns a `ReadableStream` constructed with `highWaterMark` 0, so the stream copies one sample when the consumer reads it and does not pull while it is constructed. Samples that have not been read stay in that buffer copy, or in the file when the demuxer indexed it by ranged reads.

A buffer input is copied, so a later change to that buffer does not change a chunk.

#### MP4 demuxing

An MP4 file contributes its first `avc1`, `avc3`, or `av01` track and its first `mp4a` track. Any other track is omitted. Opus and Vorbis in MP4 are omitted.

`codec` for an H.264 track is the four-character code, a dot, and the three `avcC` profile bytes in uppercase hexadecimal, such as `avc1.42E01E`. `description` is that `avcC` record.

`codec` for an AV1 track is the short form from `av1C`, such as `av01.0.00M.08`. `description` is that `av1C` record. A 10-bit or 4:4:4 `av1C` is returned, and `configure` accepts it.

Chunk data stays as it is stored, including length-prefixed H.264 NAL units and AV1 OBU sequences.

A sample listed in `stss` has `type` `"key"`. A track with no `stss` marks every sample `"key"`. An empty `stss` marks none of them `"key"`.

An audio track's `codec` is `mp4a.`, the `esds` object type indication in lowercase hexadecimal, a dot, and the audio object type, such as `mp4a.40.2`. `description` is the `AudioSpecificConfig`. `sampleRate` and `numberOfChannels` come from that config when it names them, and otherwise from the sample entry.

A channel configuration of 0 uses the sample entry count, which may be 0. A `wave` box may contain `esds`.

Every audio chunk has `type` `"key"`. `timestamp` and `duration` are microseconds on the media timeline. Each value is `ticks * 1_000_000 / timescale`, truncated toward 0, so durations may not sum to the next timestamp.

Composition offsets apply to video timestamps. One edit-list entry with a non-negative media time and a media rate of 1 is subtracted from those timestamps, so a timestamp may be negative. Any other edit list is left unused.

#### Fragmented MP4

Sample tables in `moov` come first. Each `moof` then appends its runs, in file order, including a `moof` that precedes `moov`. A run joins the track with the same `tkhd` id. Any other id is skipped.

A `moof` with no `moov` is a file with no movie. An empty sample table stays empty until a fragment appends a run. A table that declares samples and gives them no offsets stays invalid when a `moof` is present.

The base of a run is the `tfhd` base-data offset when that field is present. Otherwise it is the first byte of the `moof` when default-base-is-moof is set, and otherwise the byte after the previous run in that `moof`. A `trun` data offset is a signed 32-bit addition, or zero when the field is absent.

`tfdt`, when present, sets the decode time of the following samples. A video sample is a key unless its flags mark it non-sync or depending on another sample. An audio sample is always a key.

#### WebM and Matroska demuxing

A WebM or Matroska file has `DocType` `webm` or `matroska`, exact and case-sensitive. It contributes the first `V_VP9` or `V_AV1` track and the first `A_OPUS` or `A_VORBIS` track. VP8 and H.264 in Matroska are skipped, so a later supported track of that type is used. A `V_VP9` track placed before `V_AV1` is the video track.

`V_VP9` `CodecPrivate` is WebM feature metadata. Each field is an id byte, a length byte, and that many value bytes. Id 1 is the profile, 2 is the level, 3 is the bit depth, and 4 is the chroma subsampling.

`00` and `01` are 4:2:0, `02` is 4:2:2, and `03` is 4:4:4. An unknown id is skipped.

A truncated field, a known id whose length is not 1, or a repeated known id fails the file. An empty `CodecPrivate` uses profile 0, level 10, bit depth 8, and chroma 0. A present field replaces that default.

The level must be one `vp09` accepts. The profile, bit depth, and chroma must agree, or the file fails.

`codec` is `vp09` with those four two-digit fields, such as `vp09.00.10.08.00`. `description` is an 8-byte `vpcC`: profile, level, the packed bit-depth and chroma byte, colour primaries 1, transfer 1, matrix 1, and an initialization-data size of 0. The range bit in that byte is 0.

When `CodecPrivate` is empty and the track has a key sample, the first 1024 bytes of the first key sample are parsed as a VP9 uncompressed header. A keyframe header replaces the profile, bit depth, and chroma. The level stays 10.

A header that does not parse, or that names a combination this runtime rejects, keeps the defaults. A present `CodecPrivate` is not replaced by the header.

`V_AV1` `CodecPrivate` is an `av1C` and starts with `0x81`. `codec` comes from that record.

Opus `codec` is `opus`. Vorbis `codec` is `vorbis`.

Only unlaced `SimpleBlock` and `BlockGroup` samples are read. Lacing fails the whole file, including a block on a track that is not kept. A `SimpleBlock` keyframe is flag bit 7. A `BlockGroup` keyframe is the absence of `ReferenceBlock`; flag bit 7 on its `Block` is ignored.

`TimestampScale` is a child of `Info`. The first value wins. The default is 1,000,000 nanoseconds, and 0 is invalid. A timestamp in microseconds is `ticks * scale / 1000`, truncated toward 0.

A missing block duration is the gap to the next sample. The last sample repeats the previous gap, or 0 when it is the only sample. An explicit duration of 0 is kept.

Opus without `SamplingFrequency` uses 48000 Hz. Any other audio track without one uses 8000 Hz. A present rate is finite, greater than 0, rounded, and fits in a 32-bit integer. Channels default to 1 and are from 1 to 255.

- Video width and height are required and greater than 0.
- An AV1, Opus, or Vorbis track with a missing private record fails the file.
- The wrong track type on a supported codec fails the file.
- Duplicate track numbers are invalid, including a number on a codec that is not kept.

An unknown element size is allowed on `Segment`, which is read through the end of the buffer, and on `Cluster`. Cluster ranges are recorded while the segment is walked and parsed after that walk, so `TimestampScale` and `Tracks` apply when they follow a cluster. Each track is limited to 2,000,000 samples, including a supported track that is not kept.

There is no presentation clock and no frame is decoded. The caller passes a chunk from `read` or `seek` to `VideoDecoder` or `AudioDecoder`.

#### Demuxer errors

`demux` rejects with each error here. A method of the demuxer throws it.

Input errors:

- A value that is not a `BufferSource`, and not a branded `FsFile` when `fs` is enabled, is a `TypeError` with `The media data is not a BufferSource`.
- A detached buffer is a `TypeError` with `The media data is detached`.
- An empty buffer or an empty file is an `EncodingError` with `The media data is empty`.
- A closed file is `BadResource` with `The file is closed.` A directory is `IsADirectory` with `The path is a directory.` A failure while building the demuxer, or while copying a sample into its chunk, is an `EncodingError` with `The media samples could not be returned`.

MP4 errors:

- An MP4 file with no `moov` throws `EncodingError` with `The MP4 file has no movie`.
- A movie with no H.264, AV1, or AAC track throws `EncodingError` with `The MP4 file has no H.264, AV1, or AAC track`.
- A sample past the end of the file throws `EncodingError` with `The MP4 sample is outside the file`.
- Samples whose sizes add up to more than the file, across every track, throw `EncodingError` with `The MP4 samples are larger than the file`.
- A panic in the MP4 parser is caught and throws `InvalidStateError` with `The MP4 parser panicked`.

- More than one sample entry used by one track throws `EncodingError` with `The MP4 track changes sample entries`.
- An encrypted sample entry throws `EncodingError` with `Encrypted MP4 is not supported`.
- An H.264 entry without `avcC` throws `EncodingError` with `The H.264 track has no avcC`.
- An AV1 entry without `av1C` throws `EncodingError` with `The AV1 track has no av1C`.
- An AAC entry without an `AudioSpecificConfig` throws `EncodingError` with `The AAC track has no AudioSpecificConfig`.
- More than 2,000,000 samples in one track throws `EncodingError` with `The MP4 track has too many samples`.
- Any other malformed MP4 box throws `EncodingError` with `The MP4 file is not a valid container`.

WebM errors:

- A WebM file with no VP9, AV1, Opus, or Vorbis track throws `EncodingError` with `The WebM file has no VP9, AV1, Opus, or Vorbis track`.
- An AV1 track without `av1C` throws `EncodingError` with `The WebM AV1 track has no av1C`.
- An Opus track without `CodecPrivate` throws `EncodingError` with `The WebM Opus track has no CodecPrivate`.
- A Vorbis track without `CodecPrivate` throws `EncodingError` with `The WebM Vorbis track has no CodecPrivate`.
- Lacing throws `EncodingError` with `Laced WebM blocks are not supported`.
- More than 2,000,000 samples in one track throws `EncodingError` with `The WebM track has too many samples`.
- A panic in the WebM parser is caught and throws `InvalidStateError` with `The WebM parser panicked`.
- Any other malformed WebM file throws `EncodingError` with `The WebM file is not a valid container`.

#### VideoFrame construction

`new VideoFrame(image, init)` copies an `ImageBitmap`, an `OffscreenCanvas`, or another `VideoFrame`. `new VideoFrame(buffer, init)` copies a buffer whose `format` is `RGBA`, `BGRA`, `RGBX`, `BGRX`, `I420`, `I420A`, `I422`, `I444`, `NV12`, `I420P10`, `I420P12`, `I422P10`, `I422P12`, `I444P10`, or `I444P12`. 10-bit and 12-bit samples are little-endian, and the low bits are significant.

`timestamp` is required unless the source is a `VideoFrame`. `duration`, `alpha` (`keep` or `discard`), `visibleRect`, and a `displayWidth` / `displayHeight` pair are stored.

A buffer constructor keeps the visible rectangle and places it at the origin, so the coded size becomes that rectangle. An image or canvas keeps its coded size. Copying a `VideoFrame` keeps the coded planes. When display size is omitted, it scales from the source display size and the new visible rectangle.

`I422A`, `I444A`, and the 10-bit and 12-bit alpha formats throw `NotSupportedError`.

#### VideoFrame copying and color conversion

`allocationSize` returns the byte size of a `copyTo`. `copyTo` returns a promise of plane layouts and writes sample bytes into the destination, leaving bytes outside each sample row untouched. The frame is converted on a background thread, and the destination is written when the promise resolves, so a destination that is detached by then rejects `TypeError`. A call on a value that is not the frame, or with no destination, rejects `TypeError`.

An RGB `format` in the copy options converts samples into `colorSpace`, which defaults to `srgb`. A YUV frame reaches RGB through its own `colorSpace`: matrix `bt470bg` or `smpte170m` uses BT.601, `rgb` reads the Y plane as G, the U plane as B, and the V plane as R, and any other matrix, including null, uses BT.709. `fullRange` true is full range, and false or null is limited range.

`copyTo`, `drawImage`, and `createImageBitmap` use that same conversion, so a decoded frame copies the pixels it draws. `display-p3` uses the same sRGB and Display P3 matrices as canvas. `colorSpace` is ignored when `format` is omitted or is not an RGB format.

`metadata()` returns a new object. No VideoFrame Metadata Registry member is recorded, so the object is empty, including after `close()`. A `metadata` member of `VideoFrameInit` or `VideoFrameBufferInit` is not stored.

#### VideoFrame lifetime

`clone` returns an independent frame. `close()` may be called more than once.

After `close()`, `format` is null, `codedWidth`, `codedHeight`, `displayWidth`, and `displayHeight` are 0, `visibleRect` and `codedRect` are null, and every `colorSpace` member is null. `timestamp` and `duration` stay. `clone`, `allocationSize`, `copyTo`, `drawImage`, and `createImageBitmap` then throw `InvalidStateError`.

#### VideoFrame rotation and flip

`rotation` is clockwise degrees. The exact value is reduced modulo 360, then rounded to the nearest multiple of 90. A tie rounds toward positive infinity, so the stored value is 0, 90, 180, or 270.

Magnitudes past `2^53` use that exact residue. A non-finite value throws `TypeError`.

`flip` mirrors horizontally after that rotation. `visibleRect` stays in coded pixels. `copyTo` returns those coded samples.

When `displayWidth` and `displayHeight` are omitted, a source rotation of 90 or 270 is removed so the display size lines up with the visible rectangle, that size is scaled by the new visible rectangle over the source visible rectangle, and a composed rotation of 90 or 270 swaps it again. A buffer or an image has no source rotation, so the scale starts from the visible size.

Copying a `VideoFrame` composes the new rotation and flip with the source. `drawImage`, `createImageBitmap`, and `copyExternalImageToTexture` sample the oriented visible pixels at that oriented size. An explicit display size does not scale the draw further.

#### AudioData

`AudioDecoder`, `EncodedAudioChunk`, and `AudioData` live on `globalThis`. `new AudioData(init)` stores `u8`, `s16`, `s32`, or `f32` samples, interleaved or planar.

When `transfer` contains the `ArrayBuffer` that `data` views, the samples keep that backing store and the length is the bytes the frames need. Otherwise the samples are copied.

`new AudioData` then detaches the `ArrayBuffer`s in `transfer`, with the same rules as `new VideoFrame(data, init)`.

Samples copied from `AudioData` fill an `AudioBuffer` that an `AudioContext` can play.

- `sampleRate` must be greater than 0.
- `numberOfFrames` and `numberOfChannels` must be greater than 0, at most 16,777,216 frames and 32 channels.
- `data` must cover every sample.

`timestamp` is a microsecond `long long` and may be negative. `duration` is `numberOfFrames / sampleRate * 1_000_000`, truncated toward 0.

`allocationSize` and `copyTo` take `planeIndex`, and optional `frameOffset`, `frameCount`, and `format`. An interleaved destination requires `planeIndex` 0 and writes every channel. A planar destination writes one channel.

`copyTo` converts among those eight formats. A same-format copy keeps the stored bytes.

- `frameOffset` past the end, or a `frameCount` that passes the end, throws `RangeError`.
- A destination shorter than `allocationSize` throws `RangeError`.

`clone` returns an independent copy. `close()` may be called more than once.

After `close()`, `format` is null, `sampleRate`, `numberOfFrames`, `numberOfChannels`, and `duration` are 0, and `timestamp` stays. `clone`, `allocationSize`, and `copyTo` then throw `InvalidStateError`.

#### Supported codecs

The video codecs are H.264 (`avc1` and `avc3`), AV1 (`av01`), and VP9 (`vp09`). The audio codecs are AAC (`mp4a`), Opus (`opus`), and Vorbis (`vorbis`). Opus, Vorbis, H.264, AV1, and VP9 work on every target triple, not only through a macOS decoder. AAC uses that triple's platform decoder and is not decoded on Linux.

#### H.264 hardware decoder

H.264 uses only that triple's platform hardware decoder: VideoToolbox on Darwin with `kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder`, the Media Foundation H.264 transform decoding through DXVA on a Direct3D 11 device on Windows, and VA-API on Linux. The Linux decoder submits picture and slice buffers with `vaBeginPicture`, `vaRenderPicture`, and `vaEndPicture`, then maps the surface. The Windows decoder requires a device that offers the `H264_VLD_NOFGT` decoder profile, feeds the transform an Annex B stream, and accepts only output samples that are DXGI surfaces, so a software fallback inside the transform fails the decode.

There is no software H.264 decoder and no software fallback when that decoder is missing or rejects the config. `hardwareAcceleration: "prefer-software"` does not select a software H.264 decoder.

#### AV1 hardware decoder

AV1 (`av01`) uses the platform hardware decoder when `hardwareAcceleration` is `"no-preference"` or `"prefer-hardware"` and that decoder accepts the configuration.

On Darwin that is VideoToolbox with `kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder`, when `VTIsHardwareDecodeSupported` reports `av01` and `CMVideoFormatDescriptionCreate` accepts codec type `av01` with the `av1C` record under `SampleDescriptionExtensionAtoms`.

On Windows that is the Media Foundation AV1 transform when a Direct3D 11 device offers the `AV1_VLD_PROFILE0` decoder profile and the transform is D3D11-aware. The same profile covers 8-bit and 10-bit 4:2:0. A 10-bit output may be P010, and otherwise NV12, and the picture stays unorm8 sRGB. The Windows input is the OBU temporal unit, the sequence header is the `av1C` config OBUs, and every output sample must be a DXGI surface, so a software fallback inside the transform fails the decode.

A missing decoder, a rejected session, an omitted or empty `description`, or a missing coded size selects rav1d for that configuration. `"prefer-software"` selects rav1d even when the hardware decoder is present. A frame the selected decoder rejects fails that `decode` and does not switch decoders.

Linux uses VA-API when `VAProfileAV1Profile0` is present. That profile covers 8-bit and 10-bit 4:2:0. A 10-bit stream uses `VA_RT_FORMAT_YUV420_10` and is read back from P010 into the same unorm8 sRGB picture.

The runtime parses the sequence and frame headers and submits `VADecPictureParameterBufferAV1`, one `VASliceParameterBufferAV1` per tile, and the tile payload through the same `vaBeginPicture`, `vaRenderPicture`, and `vaEndPicture` calls, then maps the surface. A missing library, a missing profile, a rejected config, an omitted or empty description, or a missing coded size selects rav1d. A submitted frame that the driver or the parser rejects fails that decode.

Eight reference slots are kept. Film grain uses a separate display surface when `apply_grain` is set, and `show_existing_frame` redisplays the reconstruction. The hardware parser rejects superres and a non-zero scalability layer. rav1d still decodes those pictures.

#### AV1 configuration and output

`configure` accepts an `av01` string whose profile is 0, 1, or 2 and whose bit depth is 8, 10, or 12, including monochrome, 4:2:2, and 4:4:4. A bare `av01` is profile 0, 8-bit, 4:2:0.

An omitted or empty `description` is a raw OBU sequence. A present `description` is an `av1C`, and its config OBUs are fed before the first chunk. An `av1C` whose profile is 0, 1, or 2 and whose bit depth is 8, 10, or 12 is accepted.

Hardware decode is profile 0 at 8-bit or 10-bit 4:2:0, not monochrome, when that session opens. A 10-bit bitstream still produces an unorm8 sRGB picture.

12-bit, 4:2:2, 4:4:4, monochrome, and a rejected session use rav1d, including when `hardwareAcceleration` is `"prefer-hardware"`. Film grain is applied.

A rav1d picture keeps its planes.

- 4:2:0 and monochrome are `I420`, `I420P10`, or `I420P12`.
- 4:2:2 is `I422`, `I422P10`, or `I422P12`.
- 4:4:4 is `I444`, `I444P10`, or `I444P12`.
- Monochrome is stored as 4:2:0.

Neutral chroma is 128 at 8-bit and `(1 << bitDepth) / 2` at 10-bit and 12-bit, little-endian, with the low bits significant. A picture whose bit depth is not 8, 10, or 12 fails `decode` with `EncodingError`.

The sequence header color is stored on the frame. Matrix 0 is `rgb` and does not fail the decode. `drawImage` converts the planes to unorm8 sRGB.

Matrices 5 and 6 use BT.601. Identity reads the Y plane as G, the U plane as B, and the V plane as R, after range expansion. Any other matrix, including unspecified, is converted as BT.709.

Full range and limited range follow the sequence header. A hardware picture stays unorm8 sRGB.

#### VP9 configuration

VP9 (`vp09`) uses rusty_vp9, or the platform hardware decoder for profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0 when that session opens. `configure` accepts profiles 0–3 when the bit depth and chroma subsampling match the profile.

- Profile 0 is 8-bit 4:2:0.
- Profile 1 is 8-bit 4:2:2 or 4:4:4.
- Profile 2 is 10-bit or 12-bit 4:2:0.
- Profile 3 is 10-bit or 12-bit 4:2:2 or 4:4:4.

The level is one of 10, 11, 20, 21, 30, 31, 40, 41, 50, 51, 52, 60, 61, and 62. The string is `vp09`, a dot, a two-digit profile, a two-digit level, and a two-digit bit depth of `08`, `10`, or `12`. An optional two-digit chroma subsampling may follow: `00` or `01` is 4:2:0, `02` is 4:2:2, and `03` is 4:4:4. When chroma is omitted, the bitstream selects it and the bit depth still has to match the profile.

When any of colour primaries, transfer, matrix, or the full-range flag is present, all four are present. Each is two decimal digits, and the full-range flag is `00` or `01`. A bare `vp09`, `vp9`, a different case, a space, a truncated string, profile 99, and a profile that disagrees with the bit depth or chroma are not accepted.

An omitted or empty `description` is a raw VP9 frame. A present `description` is a `vpcC`: profile, level, a packed bit-depth, chroma, and range byte, colour primaries, transfer, matrix, and a big-endian initialization-data size, then that many bytes.

The length is exactly 8 plus that size. Profile and bit depth must match the codec string. When the string includes chroma, it must name the same subsampling as the record, and `00` and `01` both mean 4:2:0.

The level may differ. Chroma values 4–7 are rejected. The record is not prepended to a chunk.

#### VP9 hardware decoder

Hardware decode is profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0, and requires a non-zero coded size. `hardwareAcceleration: "prefer-software"` selects rusty_vp9. `"no-preference"` and `"prefer-hardware"` use the platform decoder when it accepts that configuration, and rusty_vp9 when the open fails.

On Darwin, `VTRegisterSupplementalVideoDecoderIfAvailable` registers `vp09` when that symbol is present, which is macOS 11 and later. The decoder is then VideoToolbox with `kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder`, used when `VTIsHardwareDecodeSupported` reports `vp09` and `CMVideoFormatDescriptionCreate` accepts codec type `vp09`.

The `vpcC` atom is a version-1 box around the configuration record. An omitted description is a record built from the codec string: its profile, level, bit depth, and chroma, defaulting an omitted chroma to 4:2:0, with BT.709, limited range, and no initialization data. A present description is that record.

On Windows that is the Media Foundation VP9 transform when a Direct3D 11 device offers `VP9_VLD_PROFILE0` or `VP9_VLD_10BIT_PROFILE2` and the transform is D3D11-aware. The sequence header is the `vpcC`, each sample is one raw frame, and every output sample must be a DXGI surface. A 10-bit output may be P010, and otherwise NV12. The picture stays unorm8 sRGB.

On Linux that is VA-API `VAProfileVP9Profile0` for 8-bit 4:2:0, or `VAProfileVP9Profile2` with `VA_RT_FORMAT_YUV420_10` and a P010 readback for 10-bit 4:2:0. The runtime parses the uncompressed header and submits `VADecPictureParameterBufferVP9` and `VASliceParameterBufferVP9`.

A missing library or profile selects rusty_vp9. The header parser is unit-tested. VP9 hardware decode was not executed on a VA-API device.

A frame the selected decoder rejects fails that `decode` and does not switch decoders. 12-bit, 4:2:2, 4:4:4, and a rejected session stay on rusty_vp9, including when `hardwareAcceleration` is `"prefer-hardware"`. A hardware picture stays unorm8 sRGB, including a 10-bit bitstream.

#### Decoded picture color

On Windows and Linux, a VP9 or AV1 hardware picture converts with the matrix and range the bitstream signals, by the same rule as the software picture. A VP9 key or intra-only frame sets them and a later inter frame keeps them. An AV1 sequence header, in the `av1C` config OBUs or in a temporal unit, sets them. Before either, the conversion is limited-range BT.709.

An H.264 hardware picture on Windows and Linux converts as limited-range BT.601.

A rusty_vp9 picture is `I420`, `I420P10`, `I420P12`, `I422`, `I422P10`, `I422P12`, `I444`, `I444P10`, or `I444P12`. 10-bit and 12-bit samples are little-endian, and the low bits are significant. `drawImage` converts the planes to unorm8 sRGB.

BT.601 and SMPTE 170 use BT.601. RGB uses identity after range expansion: the V plane is R, the Y plane is G, and the U plane is B. Any other colour space, including unspecified, SMPTE 240, and BT.2020, is converted as BT.709.

A key frame or an intra-only frame sets the colour space and range, and RGB is full range. A later inter frame keeps them. Before the first of those frames the conversion is limited-range BT.709 and the colour fields are null.

#### H.264 configuration

A structurally valid `avcC` that the hardware decoder rejects does not throw from `configure`. The decoder closes, and `error` receives `NotSupportedError`. No frame is produced.

An omitted or empty `description` is an Annex B byte stream. `configure` accepts it and leaves the decoder configured without opening the hardware decoder, including when that platform has no H.264 decoder. The hardware session opens when `decode` processes an access unit that contains both an SPS and a PPS. When the platform has no H.264 decoder, that `decode` fails with `EncodingError`.

A present `description` is a length-prefixed `avcC` and is not scanned for start codes. On Darwin, an MBAFF interlaced `avcC` closes the decoder and `error` receives `NotSupportedError`. The hardware decoder rejects the decompression session, and the message includes VideoToolbox status -12911.

A dotted H.264 codec string is `avc1` or `avc3`, a dot, and six hexadecimal digits.

The first byte is a known profile: Baseline (`0x42`), Main (`0x4D`), Extended (`0x58`), High (`0x64`), High 10 (`0x6E`), High 4:2:2 (`0x7A`), or High 4:4:4 Predictive (`0xF4`). The third byte is a real `level_idc`: 9, 10, 11, 12, 13, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52, 60, 61, or 62. The constraint byte is not a reason to reject the string.

A bare `avc1` or `avc3` is accepted. `avc1.FF000b` and `avc1.4D401D` are not.

#### AAC decoding

AAC uses the platform decoder. There is no AAC decoder linked into the runtime.

On Darwin that decoder is AudioToolbox `AudioConverter`, using `kAudioFormatMPEG4AAC` for AAC-LC and MPEG-2 AAC-LC, `kAudioFormatMPEG4AAC_HE` for HE-AAC, and `kAudioFormatMPEG4AAC_HE_V2` for HE-AAC v2. On Windows it is the Media Foundation AAC transform. That transform holds one frame, so the `AudioData` of a chunk is output after the next chunk, or by `flush`, and it keeps the `timestamp` of its own chunk.

Linux has no platform AAC decoder. On Darwin and Windows the accepted strings are `mp4a`, `mp4a.40.2`, `mp4a.40.02`, `mp4a.40.5`, `mp4a.40.05`, `mp4a.40.29`, and `mp4a.67`. `mp4a.FF.9` is not.

`isConfigSupported` does not open the decoder. It resolves `supported` true for an accepted string on Darwin and Windows, and false for every AAC string on Linux.

An omitted or empty AAC `description` is ADTS. The first frame header supplies the AudioSpecificConfig, and each chunk's ADTS header is removed before the frame is decoded. A present `description` is an AudioSpecificConfig, and the chunks are raw frames.

A missing decoder, or a description it rejects, does not throw from `configure`. The decoder closes and `error` receives `NotSupportedError`.

#### Opus decoding

Opus is a portable decoder. The codec string is exactly `opus`. `isConfigSupported` accepts any positive `sampleRate` and `numberOfChannels`. One or two channels configure successfully.

An omitted `description` is a raw Opus packet and discards no samples. A present `description` is an OpusHead.

The OpusHead pre-skip drops that many samples at 48000 Hz from the start of the stream. While the chunk timestamp is negative, that discarded duration is added to the timestamp. A timestamp that is already greater than or equal to 0 stays unchanged.

Output `sampleRate` is 48000 even when `config.sampleRate` is not. More than two channels does not configure. `error` receives `NotSupportedError`, including when `description` is absent, shorter than an OpusHead, or a valid multichannel OpusHead.

#### Vorbis decoding

Vorbis is a portable decoder. The codec string is exactly `vorbis`. `isConfigSupported` accepts any positive `sampleRate` and `numberOfChannels` and does not require `description`. `vorbis.123` is not accepted.

`configure` requires `description` to hold the three headers: identification (`0x01`), comment (`0x03`), and setup (`0x05`). Three layouts are accepted, and the first that yields those headers wins.

- Xiph extradata, as in Matroska `CodecPrivate`: the byte 2, which is the packet count minus one, the Xiph-laced sizes of the first two headers, then the three headers.
- A count of lace bytes, then those lace values. They size every header except the last, or all three.
- Each header behind its big-endian 16-bit length.

A lace of 255 continues a size. The identification header's sample rate and channel count replace `config.sampleRate` and `config.numberOfChannels`.

An omitted, empty, or malformed `description` does not throw from `configure`. The decoder closes and `error` receives `NotSupportedError`.

One chunk is one Vorbis audio packet. Output is planar `f32`, each sample divided by 32768. The first packet after `configure` or `flush` primes the overlap window and produces no `AudioData`. The next packet that produces samples uses that priming packet's timestamp.

A negative priming timestamp increases by half of the short block, rounded to microseconds. Later packets copy their chunk timestamp. `flush` clears the overlap window.

A packet that does not decode reports `EncodingError` and closes the decoder. An empty packet produces no `AudioData`.

`decodeAudioData` still decodes an Ogg Vorbis file on its own path.

#### Codec configuration and support checks

`vp8`, `flac`, `mp3`, and every other codec string are not supported.

An unsupported configuration does not throw from `configure`. When the codec string or the configuration is one the runtime never accepts, the decoder's `state` becomes `"closed"` before `configure` returns, and `error` is called with `NotSupportedError` as a microtask. A configuration that only opening the codec can reject leaves the `state` `"configured"` until a later task, which closes the decoder and calls `error` with `NotSupportedError`. Either way a `flush` called in the same turn as `configure` rejects with that error.

An empty codec, a missing required member, a detached `description`, or a zero `codedWidth`, `codedHeight`, `displayAspectWidth`, `displayAspectHeight`, `sampleRate`, or `numberOfChannels` throws `TypeError` from `configure`.

`VideoDecoder.isConfigSupported` and `AudioDecoder.isConfigSupported` resolve `{ supported, config }` without opening a decoder and without producing a frame or samples.

`supported` is true for a bare `avc1` or `avc3`, a dotted H.264 string with a known profile and level, an `av01` string at profile 0, 1, or 2 and bit depth 8, 10, or 12, a `vp09` string at profile 0–3 whose bit depth and chroma match that profile, an accepted AAC string on Darwin and Windows, `opus`, and `vorbis`. An AAC string on Linux resolves `supported` false.

It is false for any other codec string, including `avc1.FF000b`, `avc1.4D401D`, `vp9`, `vp09.99.99.08`, `mp4a.FF.9`, and `vorbis.123`.

An `av01` string or `av1C`, and a `vp09` string or `vpcC`, that `configure` would reject resolves `supported` false. Opus with more than two channels still resolves `supported` true.

`VideoDecoderConfig.rotation` is an unsigned short and must be 0, 90, 180, or 270. Any other number throws `TypeError` from `configure` and rejects `TypeError` from `isConfigSupported`. The default is 0. `flip` defaults to false.

Each decoded frame uses that rotation and flip, and a rotation of 90 or 270 swaps its `displayWidth` and `displayHeight`.

The returned video `config` copies `codec`, `description` as a new buffer, the dimensions, `hardwareAcceleration`, `rotation`, `flip`, and `colorSpace`. An omitted `colorSpace` member is null. A member the runtime does not recognize is left out. A missing or invalid config, and a call with too few arguments, rejects `TypeError`.

`hardwareAcceleration` does not change `supported`. `"prefer-software"` does not select a software H.264 decoder. For AV1 it selects rav1d. For VP9 it selects rusty_vp9.

#### VideoDecoder queue and flush

`VideoDecoder.decode` enqueues the chunk and returns before the hardware decoder runs. `VideoDecoder` is an `EventTarget`. `decodeQueueSize` is the number of enqueued chunks.

It decreases when a chunk is taken for decoding, and that decrease dispatches a trusted `dequeue` event. The event does not bubble and is not cancelable. `ondequeue` is the handler for that event. `reset`, `close`, and `configure` that drop a non-empty queue set the size to 0 and dispatch one event.

A key chunk is required after construction, `configure`, `reset`, and `flush`. `flush` sets that requirement synchronously, before its promise settles. Chunks already queued stay queued.

`decode` of a delta chunk then throws `DataError` and leaves the decoder configured. The check uses the chunk's `type` and does not inspect the bitstream.

Each configured decoder has its own thread, which opens the codec, decodes, and flushes, so the event loop keeps running. Queued chunks start in a microtask, and are decoded one at a time in order. `reset`, `close`, and `configure` do not wait for the chunk being decoded, and drop its result.

On macOS a `VideoDecoder` that VideoToolbox decodes has no thread of its own, because VideoToolbox runs its own. Opening, decoding, and flushing run on the realm's thread, which waits for them, and their results still arrive in a later task. A decoder that rav1d or rusty_vp9 decodes has its own thread, as on the other targets.

`output` is called as each picture is produced, in a later task than the `decode` that queued its chunk. A sample the hardware decoder rejects closes the decoder, calls `error` with `EncodingError`, and rejects an in-flight `flush` with that same error.

`flush` returns a promise that settles after the queued chunks have been processed. When the decoder is not configured, including when it is closed, `flush` does not throw: the promise rejects `InvalidStateError`. `reset` and `close` reject an in-flight `flush` with `AbortError`, drop queued chunks, and set `decodeQueueSize` to 0. `configure` does that same reset before opening the new configuration.

#### AudioDecoder queue and flush

`AudioDecoder` is an `EventTarget`. `decode` enqueues the chunk and returns before the decoder runs. `decodeQueueSize` is the number of enqueued chunks.

It decreases when a chunk is taken for decoding, and that decrease dispatches a trusted `dequeue` event. The event does not bubble and is not cancelable. `ondequeue` is the handler for that event. `reset` and `close` that drop a non-empty queue set the size to 0 and dispatch one event.

`configure` on a configured decoder keeps the queue. The chunks and flushes queued before it finish with the previous configuration, including any audio that decoder still holds, and then the new configuration opens. `reset` and `close` drop a configuration that is still waiting. An unsupported codec in a waiting configuration closes the decoder when its turn comes, and `error` receives `NotSupportedError`.

`configure`, `decode`, and `flush` use the decoder's own thread as `VideoDecoder` does. `output` and `error` run in a later task than the `decode` that queued the chunk.

`flush` returns a promise that settles after the queued chunks have been processed. When the decoder is not configured, including when it is closed by `close()`, `flush` rejects `InvalidStateError` and does not throw. `reset` and `close` reject an in-flight `flush` with `AbortError`. `AudioDecoder` does not throw `DataError`.

#### ImageDecoder input

`ImageDecoder` lives on `globalThis`. `type` is an image MIME type. `data` is a `BufferSource` or a `ReadableStream` of `BufferSource` chunks.

A stream is the host brand of `ReadableStream`. `Symbol.hasInstance` and the instance's prototype are not consulted. An impostor throws `TypeError` with `data is not a BufferSource or ReadableStream`.

`transfer` is an array of `ArrayBuffer`s. An omitted `transfer` detaches nothing. The constructor copies `data` and then detaches each listed buffer, so `decode()` uses those copied bytes.

- An empty `BufferSource` throws `TypeError` and detaches nothing.
- A value that is not an array throws `TypeError`.
- An entry that is not an `ArrayBuffer` throws `TypeError`.
- The same `ArrayBuffer` listed twice, a buffer that is already detached, or a buffer that cannot be detached throws `DataCloneError` and detaches nothing.

#### ImageDecoder types and tracks

`isTypeSupported` resolves `true` for `image/png`, `image/jpeg`, `image/webp`, `image/jxl`, `image/avif`, `image/gif`, and `image/bmp`. Parameters after the type are ignored. Any other type resolves `false`.

- A call with too few arguments rejects `TypeError`.
- Getting `completed` or `tracks.ready`, or calling `decode`, on a value that is not that object rejects `TypeError`.

The constructor still returns a decoder for an unsupported type. `completed`, `tracks.ready`, and `decode()` then reject `NotSupportedError`.

A supported still image has one track, `frameCount` 1, `animated` false, and `repetitionCount` 0.

#### Animated image decoding

An animated PNG, WebP, or JPEG XL has `animated` true, `frameCount` set to the number of frames, and `repetitionCount` set to the extra plays after the first. A file play count of 0 means forever, so `repetitionCount` is `Infinity`. One play is `0`.

A GIF with one frame is still: `animated` is false, `repetitionCount` is 0, and `duration` is null. Two or more GIF frames are animated. A delay below 2 centiseconds is 100000 microseconds. Any longer delay is that many centiseconds times 10000 microseconds.

A Netscape loop count of 0, and a file with no loop block, set `repetitionCount` to `Infinity`. A Netscape loop count of `n` greater than 0 sets `repetitionCount` to `n - 1`.

Each frame is the logical screen after that frame's rectangle is composited. A transparent sample leaves the pixel.

- Disposal `keep` and `any` leave the screen.
- Disposal `background` clears that rectangle to transparent.
- Disposal `previous` restores the screen from before the frame.

A BMP file is one still frame.

`decode()` resolves `{ image, complete }` with a `VideoFrame`. `decode({ frameIndex })` returns that frame. `timestamp` is the sum of the earlier durations and `duration` is that frame's delay, both in microseconds. A still frame has `timestamp` 0 and `duration` null.

A `frameIndex` past the last frame rejects `RangeError`. `createImageBitmap` uses the first frame. The runtime does not advance frames.

#### AVIF tracks and timing

A major brand of `avif` is one still track from the primary item: `frameCount` is 1, `animated` is false, `repetitionCount` is 0, and `duration` is null.

A major brand of `avis` exposes that still primary as track 0 and the progressive `av01` sequence as track 1 when both decode. A file with only the sequence has that one track.

The sequence `frameCount` is the sample count. Two or more samples set `animated` true, and one sample stays still.

Frame `duration` is the sample delta times 1000000 divided by the media timescale, truncated toward 0, and `timestamp` is the sum of the earlier durations. `four-colors-flip.avif` is 128 ticks at timescale 12800, which is 10000 microseconds per frame.

A repeating edit list uses the ISO/IEC 23008-12 count. A count that does not fit in a 32-bit signed integer, and a multi-frame sequence with no edit list, is `Infinity`. A one-frame sequence and a non-repeating edit list are 0.

A fragmented image sequence is not read. The sequence is decoded by rav1d on one thread, in sample-table order, and not by the video hardware decoder. `createImageBitmap` uses the still primary, or the first sequence sample when that item is absent, and does not walk the sequence.

#### AVIF color and alpha

The color item is profiles 0–2 at 8, 10, or 12 bits, including 4:2:0, 4:2:2, 4:4:4, and monochrome.

`decode()` returns a YUV `VideoFrame` in the same formats as an AV1 picture: `I420`, `I422`, and `I444` at 8, 10, and 12 bits. Monochrome is stored as 4:2:0 with neutral chroma, 128 at 8 bits and `(1 << bitDepth) / 2` otherwise. 10-bit and 12-bit samples are little-endian, and the low bits are significant.

An `nclx` colour property on the primary item replaces the sequence header color. When that property is absent, the sequence header color is stored. `drawImage`, `createPattern`, `createImageBitmap`, and `copyExternalImageToTexture` use that unorm8 sRGB image.

- Matrices 5 and 6 use BT.601.
- Identity reads the Y plane as G, the U plane as B, and the V plane as R, after range expansion.
- Any other matrix, including an unspecified matrix, uses BT.709.
- Full and limited range follow the header.

PQ and HLG transfers are not applied.

An alpha item on a still `avif` primary is composited into that display image, and the frame format stays the color format. A separate alpha track on an `avis` sequence is not composited. A premultiplied alpha item stays premultiplied.

Any other bit depth is rejected. `desiredWidth` or `desiredHeight` scales that display image, and the returned frame is then RGBA. Rotation, clean aperture, and ICC are not applied.

#### ImageDecoder track selection and options

Deselecting the track makes `decode()` reject `InvalidStateError`. Selecting another track rejects a pending `decode()` with `InvalidStateError` and the message `The selected track changed`. `close()` rejects a pending `decode()` with `InvalidStateError`. `reset()` rejects one with `AbortError`.

Decoding uses the same pure-Rust decoders as `createImageBitmap`, on a background thread, and a panic becomes `EncodingError`. `colorSpaceConversion` `"default"` and `"none"` both keep an sRGB or Display P3 source.

`desiredWidth` and `desiredHeight` scale every frame, on the decoding thread. One of them preserves aspect ratio.

`preferAnimation` true selects the first animated track. False or omitted selects the first track that is not animated. A file with one track keeps that track.

A zero desired dimension throws `TypeError`. A truncated buffer that cannot be decoded rejects `completed` and `tracks.ready` with `EncodingError`.

#### Encoded chunks and cloning

`VideoEncoder` and `AudioEncoder` are absent.

`structuredClone` of a `VideoFrame` or an `AudioData` copies the pixels or samples and leaves the source open. Listing it in the transfer list of `postMessage` or `structuredClone` moves that allocation and closes the source. A throw leaves the source open.

`EncodedVideoChunk` and `EncodedAudioChunk` keep an optional `duration`. An omitted `duration` is null. A present value, including `null`, is `[EnforceRange] unsigned long long`: it is converted with `ToNumber`, truncated toward 0, and a result outside 0 through `2^53 - 1` throws `TypeError`. `timestamp` on those chunks is `[EnforceRange] long long` over `±(2^53 - 1)`.

`copyTo` copies the bytes into the destination. A destination that is detached or shorter than `byteLength` throws `TypeError`.

`new EncodedVideoChunk(init)` and `new EncodedAudioChunk(init)` keep the backing store when `transfer` contains the `ArrayBuffer` that `data` views, and copy `data` otherwise. They then detach `init.transfer` with the same rules as `new VideoFrame(data, init)`. The chunks clone, including `duration`, and are not transferable.

A closed frame or audio data throws `DataCloneError`. A dedicated worker can receive a `VideoFrame`, an `AudioData`, or an encoded chunk.

## Workers

#### Worker construction and global scope

Dedicated workers only. `new Worker(url)` and `new Worker(url, { type: "module" })`.

`new Worker(moduleSource)` takes a JavaScript `ModuleSource` from `import source` and infers `{ type: "module" }`. `{ type: "classic" }` with a `ModuleSource` throws `TypeError`.

The worker global is a dedicated-worker scope: `self === globalThis`. It has the WinterTC subset already on the main global, plus `onmessage`, `onmessageerror`, `importScripts`, `navigator`, `location`, `close`, `onerror`, `btoa`, `atob`, the timer functions, `requestAnimationFrame`, `cancelAnimationFrame`, and `FileReaderSync`.

#### Worker messaging

The worker's `postMessage` posts to its owner. Omitting the message throws `TypeError` with `Not enough arguments`. An explicit `undefined` sends `undefined`.

A `null` or `undefined` entry in the transfer list throws `TypeError` with `The transfer list cannot contain null or undefined` and detaches nothing. `ports` on the delivered `message` event lists the `MessagePort` objects from that transfer list, in list order, including a port the value does not refer to. A port created to carry a transferred stream is not in that array.

A delivered clone dispatches `message` on the worker global, and the owner's `Worker` receives `message` for a clone the worker posts.

When a posted value cannot be deserialized, the receiver dispatches `messageerror` instead and does not dispatch `error`. `data` is null. The event is a trusted `MessageEvent`. It does not bubble and is not cancelable.

`onmessage`, `onmessageerror`, and `onerror` on the worker global are own event-handler attributes. A function is stored and registered as a bubbling listener. `null`, `undefined`, and any value that is not a function store `null`. `onoffline` and `ononline` are own data properties and stay `null`.

On the `Worker` object, `onmessage`, `onmessageerror`, and `onerror` are event-handler attributes. A sender-side clone failure throws `DataCloneError` and does not dispatch `messageerror`.

A `WebAssembly.Module` is copied by `structuredClone` and by `postMessage`, including a post to another agent. The receiver gets a new module compiled from the same bytes. The sender does not throw. Listing the module in a transfer list throws `DataCloneError`.

A `MessagePort` whose peer is in another agent deserializes in that agent. A failure dispatches `messageerror` on that port.

`onmessageerror` does not start the port. `onmessage` does. A same-agent port clones in the sender and dispatches `message`.

#### Worker scope members

The worker has no `Yuzuko.Window`, no `Yuzuko.setDialogLabels`, no `Yuzuko.AccessibleNode`, no `Yuzuko.ComputedAccessibleNode`, no `Yuzuko.appVersion`, no `Yuzuko.autoUpdate`, no `document`, and no `SharedWorker`. It also has no `UIEvent`, `FocusEvent`, `MouseEvent`, `WheelEvent`, `DragEvent`, `KeyboardEvent`, `CompositionEvent`, `InputEvent`, `PointerEvent`, `Touch`, `TouchList`, or `TouchEvent`.

The worker has `Yuzuko.build`. Its `navigator` has `appCodeName` `"Mozilla"`, `appName` `"Netscape"`, `appVersion` `"5.0"`, `product` `"Gecko"`, and `onLine` `true`. `userAgent`, `platform`, and `hardwareConcurrency` are read-only.

Each `location` member is read-only.

A classic worker script and `importScripts` run. The application entry stays an ES module.

A worker may start another dedicated worker.

#### Worker errors and termination

- A runtime exception during evaluation is reported to the owner and the worker keeps running.
- A failure to parse the worker script is reported to the owner and stops further tasks.
- `terminate()` stops further tasks.

`postMessage` after `terminate()` still runs structured clone and detaches the transfer list, then drops the message. A value that cannot be cloned still throws `DataCloneError`.

`postMessage` carries values that `structuredClone` can carry, including a `WebAssembly.Module`, a transferred `ArrayBuffer`, `MessagePort`, `OffscreenCanvas`, `ImageBitmap`, `AudioData`, `VideoFrame`, `ReadableStream`, `WritableStream`, or `TransformStream`, and a cloned `ImageData`, `EncodedAudioChunk`, or `EncodedVideoChunk`. The worker keeps running while the owner is busy.

#### Worker script URLs

The constructor resolves the script URL against the entry URL. An empty string is that entry URL. `undefined` is the relative URL `undefined`. Omitting the argument throws `TypeError`.

A string that does not parse throws `SyntaxError`. A classic worker script, a `data:` payload, and an `importScripts` body are UTF-8, and an invalid byte is U+FFFD.

#### Worker script errors

A script that fails to parse dispatches a cancelable `error` event that is an `Event`. An exception while the script runs dispatches an `ErrorEvent`. An exception in a later task dispatches `error` on the worker. When that event is not canceled, the owner receives an `ErrorEvent` whose `message` is the exception message, with the exception name before it when that name is not `Error`.

`importScripts` throws `SyntaxError` when a script fails to parse, after the earlier scripts of that call have run. A value thrown while an imported script runs propagates from `importScripts`. The owner's error filename for an `importScripts` failure is the URL of the script that failed, including a script loaded by a nested `importScripts`.

A rejected module evaluation promise is reported the same way as a classic runtime exception, and the worker keeps running. A script URL that does not parse throws `SyntaxError` from `importScripts`.

#### Worker script loading and permissions

`new Worker` loads `file:` under the entry directory, `data:` including a `;base64` payload, `blob:`, and `http:` or `https:` URLs whose host is `127.0.0.1`, `localhost`, or `web-platform.test`, which map to files under the entry directory. A `file:` worker script requires read access.

Before a module worker evaluates, its module graph is recorded and added to the graphs already recorded for the entry. A text, bytes, or json import of a file in a recorded graph is not a read check when that file is inside the entry's directory, including a file imported only from that worker. A file outside that directory is a read check, including a symlink whose target is outside it. A classic worker does not add a graph.

A worker URL whose host is `127.0.0.1`, `localhost`, or `web-platform.test` is the entry-directory file for that URL path, on any port, and requires the same read. A symlink is denied unless every lexical and canonical candidate is allowed.

A missing grant does not run the script, and the owner's error event message is `NotCapable: Requires read access to "<path>", run again with the --allow-read flag`. The constructor does not throw that exception.

`importScripts` loads `file:`, `data:`, and `blob:` the same way. A `data:` or `blob:` script whose MIME type is not JavaScript throws `NetworkError`. A `file:` `importScripts` load requires the same read and throws `NotCapable`. `data:` and `blob:` scripts are not a read check.

An `http:` or `https:` `importScripts` argument is fetched, and each redirect is checked again before the next connection. A denied hop throws `NotCapable`.

A body longer than 67108864 bytes throws `NetworkError` with `The response body is too large.` Its `Content-Type` must be a JavaScript MIME type, ignoring parameters and ASCII case:

- `application/ecmascript`
- `application/javascript`
- `application/x-ecmascript`
- `application/x-javascript`
- `text/ecmascript`
- `text/javascript`
- `text/javascript1.0`
- `text/javascript1.1`
- `text/javascript1.2`
- `text/javascript1.3`
- `text/javascript1.4`
- `text/javascript1.5`
- `text/jscript`
- `text/livescript`
- `text/x-ecmascript`
- `text/x-javascript`

Any other type fails with `NetworkError`.

A `blob:` URL created on one thread can be loaded on another. Parsing the URL captures the blob bytes. `importScripts` parses every argument before it runs any of those scripts, so `revokeObjectURL` inside an earlier script does not fail a later URL of that call. A revoked URL that was not captured fails with `NetworkError`.

#### Worker close and FileReaderSync

`close()` finishes the script that called it, discards tasks already queued on that worker, and then stops further tasks. A `postMessage` in the script that called `close()` still reaches the owner.

`terminate()` aborts the worker, including the running script, and drops `postMessage` data from that worker that the owner has not delivered yet. Aborting the running script does not report an exception to the owner.

`FileReaderSync` is on that worker and is absent from the main global. `readAsText`, `readAsBinaryString`, `readAsDataURL`, and `readAsArrayBuffer` read a `Blob` before the call returns, using the same bytes as `FileReader`.

`readAsBinaryString` returns one code unit per byte. An empty blob with no type reads as `data:application/octet-stream;base64,`. A value that is not a `Blob` throws `TypeError`.

#### Worker fonts, geometry, and canvas

On the worker global, `self.fonts` and `globalThis.fonts` are the same `FontFaceSet`. `queryLocalFonts` and `FontData` are on that global. A face that finishes `load()` there is usable from that set. On the main global, `globalThis.fonts` stays absent and `Yuzuko.fonts` remains the main `FontFaceSet`. `queryLocalFonts` and `FontData` are on the main global as well. A face added to one set is not visible in the other.

`DOMPoint`, `DOMPointReadOnly`, `DOMRect`, `DOMRectReadOnly`, `DOMQuad`, `DOMRectList`, `DOMMatrix`, and `DOMMatrixReadOnly` are in every build. In a worker, `DOMMatrix` and `DOMMatrixReadOnly` do not expose the Window stringifier or the CSS-string constructor. There, `String(new DOMMatrix())` is `"[object DOMMatrix]"`. `String(new DOMMatrixReadOnly())` is `"[object DOMMatrixReadOnly]"`. In a worker, `new DOMMatrix("matrix(1, 0, 0, 1, 0, 0)")` and `new DOMMatrix("")` throw `TypeError`, and `setMatrixValue` is absent.

On the main global, `String(new DOMMatrix())` stays `"matrix(1, 0, 0, 1, 0, 0)"`. `WebKitCSSMatrix` stays absent in both realms.

An `OffscreenCanvas` transferred with `postMessage` arrives usable in the dedicated worker. A `"2d"` context can draw, and the sender's canvas is detached.

A `Yuzuko.Window` and a `Yuzuko.WindowSurface` cannot be transferred. Transferring a `Yuzuko.Window` throws `DataCloneError`. They stay usable on the main thread.

`WindowSurface.transferControlToOffscreen()` returns the `OffscreenCanvas` a worker draws. A worker `requestAnimationFrame` callback then copies that canvas into the window that owns it.

A dedicated worker's `navigator.gpu` creates its device on that worker's thread and does not use the process device. A WebGPU device can be used only on the thread that created it. Using or transferring it from the other side fails.

A transferred `ImageBitmap`, `AudioData`, or `VideoFrame` arrives usable, and the sender is detached or closed.

Shared workers, service workers, and worklets other than `AudioWorklet` stay out of scope.

## WinterTC

The baseline is the common API index at <https://min-common-api.proposal.wintertc.org/>. `globalThis` is a WinterTC execution realm, not a `Window` interface. As WinterTC allows, added global properties do not have to be `readonly`.

The realm includes:

- `Event`, `EventTarget`, `CustomEvent`, `ErrorEvent`, `PromiseRejectionEvent`, `DOMException`
- `atob`, `btoa`, `setTimeout`, `clearTimeout`, `setInterval`, `clearInterval`, `queueMicrotask`, `reportError`, `structuredClone`, `postMessage`, `performance`, `self`, `crossOriginIsolated`, `onerror`, `onunhandledrejection`, `onrejectionhandled`, `navigator.userAgent`, `navigator.language`, `navigator.languages`, `navigator.hardwareConcurrency`, and `console` `log` / `info` / `warn` / `error` / `debug` / `trace` / `assert` / `time` / `timeLog` / `timeEnd` / `timeStamp` / `count` / `countReset` / `group` / `groupCollapsed` / `groupEnd` / `dir`
- `AbortController`, `AbortSignal`
- `DOMPoint`, `DOMPointReadOnly`, `DOMRect`, `DOMRectReadOnly`, `DOMQuad`, `DOMRectList`, `DOMMatrix`, and `DOMMatrixReadOnly`. Shared `DOMMatrix` methods are inherited from `DOMMatrixReadOnly`. `WebKitCSSMatrix` is absent
- `TextEncoder`, `TextDecoder`, `URL`, `URLSearchParams`, `Blob`, `File`
- V8's built-in `WebAssembly`, including `compileStreaming`, `instantiateStreaming`, `Suspending`, `promising`, and `SuspendError`. Direct `.wasm` imports and `import source` of `.wasm`. `import source` of JavaScript or TypeScript. A deferred `.wasm` import instantiates on the first observation of its namespace
- `fetch`, `Headers`, `Request`, and `Response` for `file:`, `blob:`, `data:`, `http:`, and `https:`, when the runtime is built with the `fetch` feature
- `createImageBitmap`, `ImageBitmap`, `ImageData`, when the runtime is built with the `image` feature
- `OffscreenCanvas`, when the runtime is built with the `window` feature. `CanvasRenderingContext2D`, `ImageBitmapRenderingContext`, and `Path2D`, when it is built with the `canvas` feature
- WebGPU and `navigator.gpu`, when the runtime is built with the `webgpu` feature
- The streams interfaces, including byte-stream readers, `ReadableStream.from`, owning streams that transfer `ArrayBuffer`, `MessagePort`, `ImageBitmap`, `AudioData`, and `VideoFrame`, transferable `ReadableStream`, `WritableStream`, and `TransformStream`, `TextEncoderStream`, and `TextDecoderStream`
- `FormData`, `CompressionStream`, `DecompressionStream`. A written chunk is fed to the codec 1024 bytes at a time, and the output is enqueued as chunks of at most 65536 bytes. The codec does not keep output it has already enqueued. One Brotli write stops after 128 MiB of output and the stream errors.
- `URLPattern`
- `Crypto`, `CryptoKey`, `SubtleCrypto`, and `crypto`.

  - Digests are SHA-1, SHA-256, SHA-384, SHA-512, SHA3-256, SHA3-384, SHA3-512, SHAKE128, SHAKE256, cSHAKE128, cSHAKE256, TurboSHAKE128, TurboSHAKE256, KT128, and KT256.
  - Signatures are HMAC, KMAC128, KMAC256, RSASSA-PKCS1-v1_5, RSA-PSS, ECDSA, Ed25519, Ed448, ML-DSA-44, ML-DSA-65, ML-DSA-87, and SLH-DSA-SHA2-128f.
  - Encryption and wrapping are RSA-OAEP, AES-GCM, AES-CBC, AES-CTR, AES-KW, AES-OCB, and ChaCha20-Poly1305.
  - Derivation is HKDF, PBKDF2, Argon2d, Argon2i, Argon2id, ECDH, X25519, and X448.
  - Encapsulation is ML-KEM-512, ML-KEM-768, ML-KEM-1024, MLKEM768-P256, MLKEM768-X25519, and MLKEM1024-P384.

  `SubtleCrypto.supports` reports whether an operation is implemented. `getPublicKey` derives a public key from a private key.

  A `subtle` method reads its arguments and copies their bytes in the call. The host pool computes Argon2, PBKDF2 past 1000 block iterations, RSA, ML-DSA, ML-KEM, and SLH-DSA key generation, SLH-DSA signatures, every RSA signature, verification, encryption, and decryption (including the RSA-OAEP step of `wrapKey` and `unwrapKey`), and any digest, signature, verification, or AES or ChaCha20-Poly1305 encryption of more than 65536 bytes. The other work runs in the call.
- `MessageChannel`, `MessagePort`, `MessageEvent`. `MessagePort.postMessage` delivers a `MessageEvent` whose `ports` lists the `MessagePort`s in the transfer list, in that list's order. In the same realm each is the sender's object, as for `postMessage` on the main global. In another agent each is that agent's port, still entangled.
- `caches`, when the runtime is built with the `fetch` feature
- ECMA-402 `Intl`, as specified under Internationalization

#### HTTPS records and HTTP/3

`fetch` for `http:` and `https:` follows redirects, retries a `421` once on a new connection, cancels with `AbortSignal`, and answers a blob URL `Range` with `206` or a network error.

`https:` queries a DNS HTTPS record on port 443, or a DNS SVCB record named `_port._https.host` on another port. An alias is followed for at most five lookups. A service record that offers ALPN `h3` is used when its target host and port are granted. Address hints on the record are additional dial targets.

The client uses the lowest-priority service record whose mandatory keys it implements. `alpn`, `no-default-alpn`, `port`, `ipv4hint`, `ipv6hint`, and `ech` are implemented. `ech` is offered when rustls accepts that ECHConfigList, on the HTTP/3 handshake and on the TCP handshake that uses the record. An `ech` value rustls rejects is ignored.

A record that lists a rejected or unimplemented key in `mandatory` is not used. Any other service parameter is ignored unless `mandatory` lists it.

A failed QUIC connect or HTTP/3 handshake tries the next permitted address. An earlier address that does not finish the connect and the handshake within 3 seconds counts as a failure. The last address is not on that timer.

Requests reuse one QUIC connection for that server name, address, certificate trust, and ECH configuration. `fetch` and `WebTransport` share it. A closed connection is replaced.

A record that offers `h2` or `http/1.1` is the TCP target: the client connects to that host, port, and permitted addresses, with that record's ALPN, while the TLS server name and `:authority` stay the URL host. A record that offers only `h3` leaves TCP on the URL host and port.

A usable record is kept in process memory until its DNS TTL, and for at most 24 hours. It is not written to disk. A response with no usable record is remembered for that record's TTL, or for 60 seconds when the response has no such record. A resolver failure is not remembered.

A connect failure, or response headers that do not arrive within 10 seconds, suppresses HTTP/3 for the cached record until it expires, and the request continues on HTTP/2 or HTTP/1.1. The TCP target of that record stays in use.

A later `Alt-Svc` `h3` advertisement is kept in process memory and is used for that origin while it remains cached. It is not written to disk. The advertised host and port are a net check. A denied target is not contacted, and the request continues on HTTP/2 or HTTP/1.1 negotiated by ALPN `h2` and `http/1.1`.

`http:` stays HTTP/1.1.

#### Cache storage

`caches` keeps response bodies in memory for this realm and drops them when the realm closes. `put` stores one GET `http` or `https` response for each URL, and a later `put` of that URL replaces the entry. `match` and `matchAll` compare that URL.

- `ignoreSearch` drops the query.
- `ignoreMethod` matches a request whose method is not GET.
- `ignoreVary` does not change the match.
- `Vary: *` rejects.
- Any other `Vary` value is stored and does not select a variant.
- Status 206 rejects.

`add` and `addAll` fetch, reject a response that is not ok, and store nothing from that call when any request fails. A URL that is not `http` or `https` is rejected before the fetch.

A cached request does not keep the caller's `AbortSignal`.

Each `match` builds a new `Response` with its own body. The response that was stored stays readable.

#### Blob and File

`File.webkitRelativePath` is `""`. There is no directory picker.

A `Blob` or `File` constructed in script, and a `slice()`, stores `type` as the supplied string in ASCII lowercase when every character is U+0020 through U+007E. Any character outside that range makes `type` `""`. `slice` converts its content type with `ToString`, so `null` becomes `"null"`.

A blob read from a `Request` or `Response` stores the serialized MIME type of its `Content-Type`. `structuredClone` copies that stored `type`.

`text()` decodes the bytes as UTF-8, replaces an invalid sequence with U+FFFD, and omits one leading UTF-8 byte order mark. A later mark stays in the string.

`Blob.textStream()` returns a `ReadableStream` of UTF-8 strings and ignores the blob type's charset.

#### XMLHttpRequest open

`XMLHttpRequest`, installed with `fetch`, exposes `open`, `setRequestHeader`, `send`, `abort`, `overrideMimeType`, `getResponseHeader`, `getAllResponseHeaders`, `status`, `statusText`, `response`, `responseType`, `responseText`, `readyState`, and `timeout`. `UNSENT`, `OPENED`, `HEADERS_RECEIVED`, `LOADING`, and `DONE` are 0, 1, 2, 3, and 4 on the constructor and the prototype. `readyState` is `UNSENT` until `open`.

`open(method, url)` is `open(method, url, true, null, null)`. `open` parses the URL. An invalid method or URL throws `SyntaxError`. `CONNECT`, `TRACE`, and `TRACK` throw `SecurityError`.

An omitted `async` argument is true. An explicit `undefined` is false.

A non-null `username` or `password` is written onto the URL when that URL has a host. `file:` and `data:` do not take them. An empty password is not stored. A URL that includes credentials sends `Authorization: Basic` unless the author already set `Authorization`.

`open` sets `readyState` to `OPENED` and, when it was not already `OPENED`, dispatches `readystatechange` synchronously.

#### XMLHttpRequest send

`send(body)` accepts `null`, a string, a `Blob`, a `BufferSource`, `FormData`, or `URLSearchParams`. There is no `Document`. `GET` and `HEAD` ignore `body`.

- A string is UTF-8 and uses `text/plain;charset=UTF-8`.
- `URLSearchParams` uses `application/x-www-form-urlencoded;charset=UTF-8`.
- A `Blob` uses its type.
- `FormData` is `multipart/form-data`.

Those types are written only when the author did not set `Content-Type`. A string or `URLSearchParams` whose author `Content-Type` names a charset other than UTF-8 is rewritten to UTF-8. Any other platform object throws `TypeError` and does not send.

`send` loads `http:`, `https:`, `data:`, and `blob:`. A `data:` response is that URL's payload. The request body is not echoed.

An asynchronous `send` collects the response before returning. `readyState` stays `OPENED`, and `status`, `statusText`, headers, and `responseText` stay empty, until one queued task settles the request. That task sets `readyState` to `DONE`, dispatches `readystatechange`, then `loadstart`, then `progress` when the body length is not 0, then `load`, `error`, or `timeout`, then `loadend`.

`open(..., false)` finishes inside `send`. It does not dispatch `loadstart` or `progress`. A load sets `readyState` to `DONE` and dispatches `readystatechange`, `load`, and `loadend` before `send` returns.

- A network error throws `NetworkError`.
- A timeout throws `TimeoutError`.
- Neither dispatches an event.

There is no `Window` and no document, so a synchronous request does not throw `InvalidAccessError`.

#### XMLHttpRequest events

The request is an `EventTarget`. `onloadstart`, `onprogress`, `onload`, `onerror`, `onloadend`, `onabort`, `ontimeout`, and `onreadystatechange` are event handler attributes, so a listener and the attribute both run.

`loadstart` for an asynchronous request is in that queued task, so a listener assigned after `send()` returns still runs. A synchronous `send` runs its listeners before it returns. `loadstart` reports `loaded` 0 and the same `total` and `lengthComputable` as the terminal event.

`progress`, `load`, and `loadend` for a successful asynchronous body share that terminal event's counts. An empty asynchronous body skips `progress`. An asynchronous error or a timeout discovered while the body is collected skips `progress`, and its `loadstart` and `loadend` use zero counts.

#### XMLHttpRequest abort and timeout

An asynchronous `send` loads on a thread of its own, so timers, events, and other requests keep running. A synchronous `send` blocks the calling thread. Both wait for the whole body, and only `timeout` and `abort` bound that wait. A redirect that the permissions deny throws `NotCapable` from a synchronous `send` and dispatches `error` for an asynchronous one. A body that fails after the headers dispatches `error`, with `status` 0 and an empty response.

`abort()` while `readyState` is `OPENED` and `send` has been called dispatches `readystatechange`, `abort`, and `loadend`, then sets `readyState` to `UNSENT` with no further `readystatechange`. That call does not dispatch `loadstart`, and the queued task does not run.

- `abort()` before `send`, or in `UNSENT`, does nothing.
- `abort()` in `DONE` sets `UNSENT` and clears the response without an event.

`timeout` is a number of milliseconds and starts at 0. 0 does not time out. A non-zero value is measured from the start of `send`. When collecting the body takes longer, the queued task dispatches `timeout` instead of `load` or `error`.

Assigning a non-zero `timeout` after `send` returns, while that task has not run and the elapsed time already exceeds the new value, dispatches `readystatechange`, `timeout`, and `loadend` immediately and leaves `readyState` at `DONE`. That assignment does not dispatch `loadstart`. A fetch that finishes inside the timeout still loads when the task runs later.

The request does not enter `HEADERS_RECEIVED` or `LOADING`. Calling `open` again before the task drops that task and does not dispatch `abort`.

#### XMLHttpRequest response data

`readystatechange` is a trusted `Event`. `loadstart`, `progress`, `load`, `error`, `abort`, `timeout`, and `loadend` are trusted `ProgressEvent`s. None of them bubble or are cancelable.

`target` is the request. `currentTarget` is the request while a listener runs.

A load sets `loaded` and `total` to the body length, and `lengthComputable` is true only when that length is not 0. An error leaves `loaded`, `total`, and `lengthComputable` at their zero values.

`responseText` is empty until the response is done. The charset comes from the response `Content-Type`. A `charset` parameter on the MIME type passed to `overrideMimeType` replaces it, and `open` does not clear that override. A label that does not name an encoding, and a missing charset, decode as UTF-8.

`responseType` is `""`, `"arraybuffer"`, `"blob"`, `"json"`, or `"text"`. Any other value, including `"document"`, is ignored, and assigning one of these once the request is done throws `InvalidStateError`. `responseText` throws `InvalidStateError` unless the type is `""` or `"text"`.

For the other types `response` is `null` until a load is done, and after a failure. Each read returns the same object. A `"blob"` takes the response MIME type or the override, and `text/xml` when there is none. A `"json"` body is decoded as UTF-8 and reads as `null` when it does not parse.

The replacement encoding stays in force when the label maps to it. A leading UTF-8, UTF-16LE, or UTF-16BE byte order mark selects that encoding and is omitted from the text. `overrideMimeType` throws `InvalidStateError` once the response is done.

### Runtime notes

`fetch`, `fs`, `socket`, `udp`, `tcp`, `http`, `signal`, `child`, `ffi`, `window`, `accessibility`, `image`, `canvas`, `webgpu`, `webgl`, `audio`, `codec`, and `otel` are the Cargo features in Build features, and the default build enables every one.

`yuzuko package` copies the executable that invoked it, so the packaged game has the features of that build. A game that loads bytes with `fetch`, including a `file:` URL under the entry directory, keeps the `fetch` feature.

Dedicated workers are available. WinterTC does not require them.

The Annex B accessor `Object.prototype.__proto__` is deleted before user code runs. The main realm, a dedicated worker, and an `AudioWorklet` processor realm each do this.

An object literal `{ __proto__: null }` still sets [[Prototype]]. `Object.getPrototypeOf` and `Object.setPrototypeOf` still get and set it.

Reading or assigning `obj.__proto__` uses an own property when one exists, and an assignment creates one. `Object.assign` of `JSON.parse('{"__proto__": null}')` leaves [[Prototype]] unchanged.

There is no flag that restores the accessor.

Streams, URLPattern, and compression algorithms may be implemented in embedded JavaScript when the tests pass. `EventTarget`, the event classes, `DOMException`, `AbortController`, `URL`, `URLSearchParams`, `Blob`, and `File` are `#[op]` classes. `URL.prototype.toString`, `String`, and `toJSON` return `href`.

Windows, canvases, WebGPU, decoding, sockets, timers, URL parsing, encoding, Blob bytes, and the crypto boundary are Rust.

`ReadableStream.pipeTo` accepts `options.signal` only for the `AbortSignal` host brand. `Symbol.hasInstance` and the instance's prototype are not consulted. An impostor rejects with `TypeError` `The signal is not an AbortSignal`.

A `URLPattern` input is a host `URL` only for that brand. `Symbol.toStringTag` is not consulted.

### Structured clone types

`structuredClone` covers the WinterTC built-ins in this runtime, plus `ArrayBuffer`, typed arrays, `Map`, `Set`, `Date`, `RegExp`, and `Error`. It also copies `Blob`, `File`, `DOMException`, `DOMPoint`, `DOMPointReadOnly`, `DOMRect`, `DOMRectReadOnly`, `DOMQuad`, `DOMMatrix`, `DOMMatrixReadOnly`, `CryptoKey`, `ImageData`, `ImageBitmap`, `AudioData`, `VideoFrame`, `EncodedAudioChunk`, `EncodedVideoChunk`, and `WebAssembly.Module`. A copy leaves the source usable.

A throw while serializing a transfer leaves that `MessagePort` entangled and that `OffscreenCanvas` attached. A `WebAssembly.Module` is a new module compiled from the same bytes, including when `postMessage` delivers it to another agent. Listing one in the transfer list throws `DataCloneError` with `The value cannot be transferred`.

### Transferred objects

The `transfer` option moves an `ArrayBuffer`, a `MessagePort`, an `OffscreenCanvas`, an `ImageBitmap`, an `AudioData`, a `VideoFrame`, a `ReadableStream`, a `WritableStream`, or a `TransformStream`. A moved `ArrayBuffer` is a new object over the source allocation. `byteLength`, `resizable`, and `maxByteLength` stay, and a view keeps its byte offset and length. `structuredClone`, `postMessage`, and an owning stream `enqueue` use that move, including a post to another agent.

An `ArrayBuffer` view in the transfer list, including a typed array and a `DataView`, throws `DataCloneError` with `The value cannot be transferred` and detaches nothing. A throw leaves every listed `ArrayBuffer` attached.

A transferred `ImageBitmap` moves its pixels and is detached. A transferred `AudioData` or `VideoFrame` moves its samples or planes and is closed. A clone that does not transfer copies those bytes. A throw leaves the source open.

A closed source behaves as described under WebCodecs.

An `EncodedAudioChunk` or an `EncodedVideoChunk` is cloned and is not transferable. A closed or detached source throws `DataCloneError`. An unsupported host object throws `DataCloneError`.

A `SharedArrayBuffer`, including a growable buffer and a view of one, throws `DataCloneError` with `The SharedArrayBuffer could not be cloned.` `crossOriginIsolated` is `false` in every realm. There is no document, COOP, or COEP policy, so `structuredClone` does not share the buffer.

### Stream transfer

A stream recorded for transfer in that clone, including either side of a recorded transform, throws `DataCloneError` if it is transferred again. A throw leaves the stream unlocked, including a stream already visited in the value, and its queued chunks stay readable. The destination is a new stream. Chunks, errors, cancel, and abort cross with structured clone, and the transfer counts one extra chunk of backpressure.

A transferred readable or writable is locked, and a transferred transform locks both sides.

- A locked stream throws `DataCloneError`.
- A stream left out of the transfer list throws `DataCloneError`.
- A transferred byte stream arrives as a default stream.

A `MessagePort`, an `OffscreenCanvas`, a `ReadableStream`, a `WritableStream`, or a `TransformStream` that is listed for transfer but not reachable from the value stays usable. An `ImageBitmap`, `AudioData`, or `VideoFrame` in that position is still detached. A `null` or `undefined` entry in the transfer list of `postMessage`, `structuredClone`, or an owning stream `enqueue` throws `TypeError` with `The transfer list cannot contain null or undefined` and detaches nothing.

### Main-realm postMessage

`postMessage` on the main global posts to that same realm. A dedicated worker keeps the owner-bound `postMessage` above and does not use this one.

`postMessage(message, targetOrigin, transfer)` reads `targetOrigin` as a string and `transfer` as the transfer list. `postMessage(message, options)` reads `options.targetOrigin`, which defaults to `"/"`, and `options.transfer`. One argument uses that default. `"/"` is the entry origin.

`"*"` and `"/"` clone and queue a task. A string that is neither `"/"` nor `"*"` and does not parse as a URL throws `SyntaxError` before the value is cloned. A parsed origin that is not the entry URL's origin still clones the value, but the message is not delivered.

A reachable listed transferable is neutered when that serialization succeeds. An uncloneable value throws `DataCloneError` and leaves a listed `MessagePort` entangled and a listed `OffscreenCanvas` attached. The task is not queued, so `message` does not fire. An unreachable stream stays usable.

The clone uses the same transfer path as `structuredClone`. The dispatch is queued as a zero-delay timer. Microtasks from the clone run first. The event runs before a `setTimeout` scheduled after `postMessage` returns.

### The posted message event

That task dispatches a trusted `message` event on `globalThis`. The event does not bubble and is not cancelable.

- `data` is the clone.
- `origin` is the serialized entry origin, or `"null"` when the entry URL is missing or opaque.
- `lastEventId` is `""`.
- `source` is null.

`ports` is a frozen array of the `MessagePort` objects in the transfer list, in that list's order. A port the message does not refer to is that same object and stays open. A port created to carry a transferred stream is not in that array.

The main global has no `onmessage` or `onmessageerror` attribute. Listeners use `addEventListener`. A `MessagePort`, an `OffscreenCanvas`, a `ReadableStream`, a `WritableStream`, or a `TransformStream` that is listed but not reachable stays usable.

### initMessageEvent

`initMessageEvent(type, bubbles, cancelable, data, origin, lastEventId, source, ports)` writes those fields unless the event is already dispatching. Omitted booleans are false. An omitted `data`, and an explicit `undefined`, are null.

A constructed event whose `data` was omitted still has `data` `undefined`. `origin` and `lastEventId` are `""`. `source` is null. `ports` is a new frozen array.

`source` must be a `MessagePort`, null, or the main realm's global. `window` and `self` are that global.

- A dedicated worker's global throws `TypeError`.
- There is no `ServiceWorker`.
- Any other value throws `TypeError`.

`ports` is a sequence of `MessagePort` objects and may be any iterable. `null`, or an element that is not a `MessagePort`, throws `TypeError`. `data` is stored by identity. The call does not change `isTrusted`, and it does not clear `stopPropagation`, `stopImmediatePropagation`, `defaultPrevented`, or `target`.

Each `initMessageEvent` call replaces `ports` with a new frozen array. Another read of `ports` returns that same array until the next call.

A constructed event and a posted message still have `source` null. `MessageEventInit` does not accept `source`.

## Internationalization

ECMA-402 `Intl` uses the full ICU locale data linked into this V8 build, the same data Deno ships with rusty_v8. Locales beyond English resolve from that data. `Collator`, `DateTimeFormat`, `DisplayNames`, `DurationFormat`, `ListFormat`, `Locale`, `NumberFormat`, `PluralRules`, `RelativeTimeFormat`, and `Segmenter` are present on `Intl`. The main realm, a dedicated worker, and an `AudioWorklet` processor realm each have this object.

- `Intl.DateTimeFormat.supportedLocalesOf` accepts `ja`, `zh-Hans`, `ar`, `th`, and `hi`.
- `Intl.NumberFormat("ja-JP", { style: "currency", currency: "JPY" })` formats `1234` as `￥1,234`.
- `Intl.PluralRules("ar")` selects `zero`, `two`, and `few` for `0`, `2`, and `3`.
- `Intl.Segmenter("ja", { granularity: "word" })` splits `東京都庁` into `東京` and `都庁`.
- `Intl.Collator("sv")` orders `ä` after `z`.
- `Intl.supportedValuesOf("calendar")` includes `japanese` and `islamic`.
- `Intl.DisplayNames(["zh-Hans"], { type: "region" })` names `JP` as `日本`.

The default locale and time zone are the host values ICU reports for the process. Every realm shares them. A `Date` and an `Intl.DateTimeFormat` that omit `timeZone` use that zone.

`Intl.v8BreakIterator` is absent. Breaks go through `Intl.Segmenter`.

Dialog button labels are not taken from `Intl` or ICU. The application sets them with `Yuzuko.setDialogLabels`.

## Server messages

### EventSource

`EventSource` lives on `globalThis`, including in a dedicated worker. It is installed with the `fetch` feature and is absent from a build without it.

`EventSource` reads an `http:` or `https:` `text/event-stream` response and dispatches `MessageEvent`s. The stream is decoded as UTF-8 with U+FFFD for an invalid sequence. A line or the data of one event longer than 16777216 bytes closes the source without a reconnect.

The default reconnection time is 3000ms. `retry` replaces it. Each connection, including a reconnect, checks the net permission again. A denial does not open a socket and the client schedules another reconnect.

`close()` stops the stream. `withCredentials` is stored on the object.

### WebSocket

`WebSocket` lives on `globalThis`, including in a dedicated worker, when the `socket` feature is enabled.

`new WebSocket(url)` opens a `ws:` or `wss:` connection. The second argument is a protocol string, a sequence of protocol strings, or a `WebSocketInit` dictionary `{ protocols, targetAddressSpace }`.

`targetAddressSpace` is `"loopback"`, `"local"`, or `"public"`. The connection fails unless the connected address is in that space. Any other value, including the legacy alias `"private"`, throws `TypeError`. A further argument is ignored.

- `send` accepts a string, a `BufferSource`, or a `Blob`.
- `binaryType` is `"blob"` or `"arraybuffer"`.
- `close(code, reason)` uses code 1000 or a code from 3000 through 4999.
- `extensions` stays `""`.

The handshake fails unless the `101` response has `Upgrade: websocket`, a `Connection` header with the `upgrade` token, and a matching `Sec-WebSocket-Accept`, and a response that selects an extension fails because none is offered. A reserved opcode, a fragmented control frame, a control frame longer than 125 bytes, and a close code other than 1000–1003, 1007–1014, or 3000–4999 fail the connection, as RFC 6455 requires. `WebSocketStream` applies the same rules.

### WebSocketStream

`new WebSocketStream(url, options)` opens the same kind of connection. `options.protocols` is a sequence of protocol strings. `options.signal` aborts the handshake.

`opened` resolves to `{ readable, writable, protocol, extensions }`. Text messages are strings and binary messages are `Uint8Array` values. `closed` resolves to `{ closeCode, reason }` after a clean close and rejects with `WebSocketError` after an unclean close. `close({ closeCode, reason })` sends that close.

A readable `pull` reads one message, and further socket reads wait, which applies receive backpressure.

### WebTransport

`WebTransport` is on `globalThis` in the main realm and in a dedicated worker.

`new WebTransport(url, options)` opens an `https` session. It reuses the HTTP/3 connection for that server name, address, certificate trust, and ECH configuration, including a connection `fetch` opened, and opens one when none is live. A later `fetch` reuses that connection.

`serverCertificateHashes` does not reuse a connection that trusted webpki roots, and webpki does not reuse a hash-only connection. The congestion control is the one used when the connection was opened.

`ready` resolves when the handshake finishes. `reliability` is `"pending"` until then, then `"supports-unreliable"` or `"reliable-only"`. `closed` resolves `{ closeCode, reason }` after a clean close and rejects with `WebTransportError` after an unclean close. A failed handshake rejects both `ready` and `closed`, and those rejections are marked handled.

#### WebTransport datagrams

`datagrams` is `{ readable, writable }`. With `datagramsReadableType` omitted, `readable` is a default readable stream whose high-water mark is 0. Each chunk is one datagram as a `Uint8Array`, and `getReader({ mode: "byob" })` throws `TypeError`.

`datagramsReadableType: "bytes"` makes `readable` a readable byte stream whose high-water mark is 0. One read returns one datagram.

- A BYOB view shorter than that datagram rejects the read with `RangeError`.
- A view whose element size is not 1, including a `DataView`, rejects the read with `TypeError`.
- An empty datagram in that mode rejects the read with `TypeError`.

Any other string throws `TypeError` from the constructor.

#### WebTransport streams

`createBidirectionalStream()` resolves `{ readable, writable }`. That `readable`, and each value read from `incomingUnidirectionalStreams`, is a readable byte stream, so a short BYOB view keeps the unread bytes for the next read. `createUnidirectionalStream()` resolves a `WritableStream`. `incomingBidirectionalStreams` and `incomingUnidirectionalStreams` are default readable streams of those values.

`close({ closeCode, reason })` closes the session. `congestionControl` is `"default"`, `"throughput"`, or `"low-latency"`.

## Virtual accessibility nodes

The `accessibility` feature installs `Yuzuko.AccessibleNode` and `Yuzuko.ComputedAccessibleNode` on the main realm, `attachAccessibleRoot()` and `accessibleRoot` on `Yuzuko.WindowSurface`, and `getComputedAccessibleNode()` on `Yuzuko.Window`. An `AudioWorklet` processor realm does not have them. A dedicated worker does not have `Yuzuko.AccessibleNode` or `Yuzuko.ComputedAccessibleNode`.

With the feature off, the names are absent. Neither constructor is on `globalThis`. A bare `AccessibleNode` or `ComputedAccessibleNode` reference throws `ReferenceError`.

The feature enables `window`. There is no permission prompt.

This is the Accessibility Object Model Phase 3 virtual accessibility node draft. The explainer hangs that tree from a canvas: `attachAccessibleRoot()`, then `accessibleRoot.appendChild(new AccessibleNode())`. There is no document and no canvas element, so those members are on `WindowSurface`.

`parent`, `firstChild`, `lastChild`, `previousSibling`, and `nextSibling` read the authored `AccessibleNode` tree. Each is a getter with no setter. In strict mode, assigning one throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged.

The computed properties of `ComputedAccessibleNode` are the same kind of accessor. `accessibleRoot` is too. Reading it still throws `InvalidStateError` when the window is closed.

The published tree is read through `ComputedAccessibleNode`.

`new Yuzuko.AccessibleNode()` creates a node. It is an `EventTarget`.

`attachAccessibleRoot()` has length 0. It returns one new root and does not accept an existing node. A second call throws `InvalidStateError` with `An accessible root is already attached.` `accessibleRoot` returns that root, or `null` before one is attached. Children of the root are added with `appendChild`.

After the window's `close()`, both `attachAccessibleRoot()` and `accessibleRoot` throw `InvalidStateError` with `The window is closed.` The closed check runs before the already-attached check. Closing keeps the stored root. Further platform updates stop. Tree edits on the nodes still succeed.

Collecting an `AccessibleNode` removes it from the author tree. A closed window keeps its record while the accessible root is alive. After the root is collected, the window stays closed and the record is dropped.

Calling `attachAccessibleRoot()` or `accessibleRoot` on a value that is not a `WindowSurface` throws `TypeError` with `illegal invocation`.

`appendChild(node)`, `insertBefore(node, child)`, `replaceChild(node, child)`, and `removeChild(node)` accept only `AccessibleNode` values. Any other value throws `TypeError` with `The node must be an AccessibleNode.` `insertBefore` has length 1. `null` or `undefined` for `child` appends.

`insertBefore(node, node)` keeps that node in place when it is already a child, and throws `NotFoundError` with `The node is not a child.` when it is not. Moving a node detaches it from its previous parent first. A cycle throws `HierarchyRequestError` with `The node is an ancestor.` Appending a node onto itself is that ancestor error.

The accessible root cannot be moved, which is checked before the ancestor check, and throws `HierarchyRequestError` with `The accessible root cannot be moved.` `removeChild` and `replaceChild` of a node that is not a child throw `NotFoundError` with `The node is not a child.` `replaceChild` returns the removed child. When `node` and `child` are the same child, it returns that child and does not change the tree.

A missing required argument throws `TypeError` with `Not enough arguments`.

The authored properties are `role`, `name`, `description`, `roleDescription`, `valueText`, `checked`, `pressed`, `disabled`, `expanded`, `hidden`, `selected`, `busy`, `modal`, `required`, `readOnly`, `multiselectable`, `multiline`, `valueNow`, `valueMin`, `valueMax`, `colCount`, `rowCount`, `colIndex`, `colSpan`, `rowIndex`, `rowSpan`, `level`, `setSize`, `posInSet`, `live`, `orientation`, `focusable`, `offsetLeft`, `offsetTop`, `offsetWidth`, `offsetHeight`, and `offsetParent`.

Omitted ARIA members are absent. There is no `label` property. `name` is the accessible name.

`role`, `name`, `description`, `roleDescription`, and `valueText` use `ToString`. `null` or `undefined` clears the property, and the getter then returns `null`. An explicit empty string is stored and the getter returns `""`.

`checked` and `pressed` are `"true"`, `"false"`, or `"mixed"`, or `null`. A boolean uses `ToString`, so `true` becomes `"true"`. Any other token throws `TypeError` with `The value is not a valid token.` `disabled`, `expanded`, `hidden`, `selected`, `busy`, `modal`, `required`, `readOnly`, `multiselectable`, and `multiline` are booleans or `null`.

`null` and `undefined` clear them. Any other value uses the ordinary boolean conversion. `focusable` defaults to `false` and is not nullable.

`valueNow`, `valueMin`, and `valueMax` are finite numbers or `null`. A non-finite number throws `TypeError` with `The value must be a finite number.` `colCount`, `rowCount`, `colIndex`, `colSpan`, `rowIndex`, `rowSpan`, `level`, `setSize`, and `posInSet` are IDL `long` values or `null`. `null` and `undefined` are checked before `ToInt32`, because `null` would become `0`.

`live` is `"off"`, `"polite"`, or `"assertive"`, or `null`. `orientation` is `"horizontal"` or `"vertical"`, or `null`. Any other token throws `TypeError` with `The value is not a valid token.`

`offsetLeft`, `offsetTop`, `offsetWidth`, and `offsetHeight` are CSS pixel lengths. The getter returns `null` or a string such as `"30px"`.

The setter accepts `null`, `undefined`, a finite number, or a string primitive that is a bare number or a `px` length. The `px` suffix is case-insensitive. Ends are trimmed. `"30 px"` is rejected because of the internal space.

Exponents and other units, including `"30em"`, throw `TypeError` with `The offset must be a CSS pixel length.` A string object or any other object throws that error. A non-finite number throws that error.

`offsetParent` is `null` or a strict ancestor `AccessibleNode`. Any other value throws `TypeError` with `The offset parent must be an AccessibleNode.` A node that is not a strict ancestor, including the node itself, throws `HierarchyRequestError` with `The offset parent is not an ancestor.`

When `offsetParent` is unset, `offsetLeft` and `offsetTop` are relative to the parent. When it is set, they are relative to that ancestor and are not accumulated through the parents in between. The author root's parent is not a JavaScript node, so its offsets are relative to the window and `parent` is `null`. A missing width or height is a zero-size rectangle. A non-finite length is published as 0. A non-finite or non-positive window scale is published as 1.

`focus()` moves accessible focus only. It does not move operating-system focus and it does not dispatch `focus`, `blur`, or `accessiblefocus`. A node that is not `focusable` throws `InvalidStateError` with `The node is not focusable.` A node that is not connected to a root throws `InvalidStateError` with `The node is not connected.` A connected node whose window is closed throws `InvalidStateError` with `The window is closed.` Those checks run in that order.

Assistive-technology actions are events. They bubble through the authored parent chain and are not cancelable. They do not bubble to the window. `dispatchEvent` stays single-target.

The events are `accessibleclick`, `accessiblecontextmenu`, `accessibledecrement`, `accessiblefocus`, `accessibleincrement`, `accessiblescrollintoview`, and `accessiblesetvalue`. The handlers are `onaccessibleclick`, `onaccessiblecontextmenu`, `onaccessibledecrement`, `onaccessiblefocus`, `onaccessibleincrement`, `onaccessiblescrollintoview`, and `onaccessiblesetvalue`.

`accessiblesetvalue` is a `CustomEvent` whose `detail` is the requested finite number, or `null` when the request has no number. The event does not change `valueNow` or `valueText`.

Delivering these events reveals that an assistive technology is in use. There is no permission prompt.

`Yuzuko.__test.inject`, when `accessibility` is enabled, accepts a record `{ kind: "accessible", type, node, value }`. `type` is `click`, `contextmenu`, `decrement`, `focus`, `increment`, `scrollintoview`, or `setvalue`. `node` is an `AccessibleNode`. `value` is the number for `setvalue`.

An unknown `type` throws `TypeError` with `The value is not a valid token.` When `accessibility` is off, that `kind` throws `TypeError` with `unknown inject kind accessible`. The call dispatches the event before it returns.

The platform tree is an AccessKit tree updated through `accesskit_winit`. The AccessKit root is a synthetic window node. It is not a JavaScript `AccessibleNode`.

Its role is `window`, its name is the window title, and its bounds are the client area in physical pixels. The author root is its only child. Before a root is attached, activation still publishes that window node.

The toolkit name is `Yuzuko`. Every update is a full tree.

Focus is the focused virtual node when that node is in the published tree, and the window node otherwise. Removing a focused node, or a focused descendant, clears that focus. Moving a node does not.

Recognized `role` tokens are:

- `alert`
- `alertdialog`
- `application`
- `article`
- `banner`
- `blockquote`
- `button`
- `caption`
- `cell`
- `checkbox`
- `code`
- `columnheader`
- `combobox`
- `complementary`
- `contentinfo`
- `definition`
- `dialog`
- `directory`
- `document`
- `emphasis`
- `feed`
- `figure`
- `form`
- `generic`
- `grid`
- `gridcell`
- `group`
- `heading`
- `image`
- `img`
- `link`
- `list`
- `listbox`
- `listitem`
- `log`
- `main`
- `marquee`
- `math`
- `menu`
- `menubar`
- `menuitem`
- `menuitemcheckbox`
- `menuitemradio`
- `meter`
- `navigation`
- `none`
- `note`
- `option`
- `paragraph`
- `presentation`
- `progressbar`
- `radio`
- `radiogroup`
- `region`
- `row`
- `rowgroup`
- `rowheader`
- `scrollbar`
- `search`
- `searchbox`
- `separator`
- `slider`
- `spinbutton`
- `status`
- `strong`
- `switch`
- `tab`
- `table`
- `tablist`
- `tabpanel`
- `term`
- `textbox`
- `time`
- `timer`
- `toolbar`
- `tooltip`
- `tree`
- `treegrid`
- `treeitem`
- `window`

The match is case-sensitive after `ToString`. `generic`, `none`, `presentation`, an omitted role, and `""` publish a generic container. The getter returns `null` when `role` was cleared and `""` when it was set to an empty string.

- `directory` publishes a list.
- `image` and `img` publish an image.
- `option` publishes a list-box option.
- `progressbar` publishes a progress indicator.
- `radio` publishes a radio button.
- `scrollbar` publishes a scroll bar.
- `searchbox` publishes a search input.
- `separator` publishes a splitter.
- `textbox` publishes a text input, or a multiline text input when `multiline` is true.

An unknown token publishes an unknown role. The author role `window` is distinct from the synthetic window root.

`name` is published as the AccessKit label. `valueText` is the AccessKit value. `valueNow`, `valueMin`, and `valueMax` are the numeric value and its range. Both `valueText` and `valueNow` may be set.

`checked` and `pressed` share one toggled state. `checkbox`, `radio`, `menuitemcheckbox`, `menuitemradio`, `switch`, and `option` publish `checked`. `button` publishes `pressed`. Any other role publishes `checked` when it is set, and otherwise `pressed`.

`hidden`, `disabled`, `busy`, `modal`, `required`, `readOnly`, and `multiselectable` are published only when true. `false` and `null` omit the flag. `expanded` and `selected` are published when set, including `false`.

AccessKit `row_index`, `column_index`, `level`, and `position_in_set` are zero-based. The authored `rowIndex`, `colIndex`, `level`, and `posInSet` are the ARIA one-based numbers. A value of 1 or more is published as that value minus 1. A value of 0 is published as 0. A negative value is stored and omitted. `colSpan`, `rowSpan`, `colCount`, `rowCount`, and `setSize` are published when they are 0 or greater. A negative count is stored and omitted. `setSize` is published on the node that sets it, not on its container.

Actions come from the role, not from whether a listener is present.

- `click` is enabled for `button`, `link`, `checkbox`, `radio`, `tab`, `menuitem`, `menuitemcheckbox`, `menuitemradio`, `switch`, `option`, and `treeitem`.
- `increment`, `decrement`, and `setValue` are enabled for `slider`, `scrollbar`, and `spinbutton`.
- `setValue` is also enabled for `textbox` and `searchbox`.
- `focus` is enabled when `focusable` is true.
- `expand` and `collapse` are enabled when `expanded` is set, including `false`.
- `showContextMenu` and `scrollIntoView` are enabled on every node.

On macOS the adapter is `accesskit_macos`. On Windows it is UI Automation through `accesskit_windows`. On Linux it is AT-SPI through `accesskit_unix`, using that crate's default `async-io` executor. A window is created invisible, the adapter is attached, and then the requested visibility is applied. A headless process, including `yuzuko test`, builds the same tree and does not create an adapter.

## Computed accessibility tree

`Yuzuko.ComputedAccessibleNode` is the Phase 4 computed accessibility tree for one published node. `new Yuzuko.ComputedAccessibleNode()` throws `TypeError` with `Illegal constructor`. It is not an `EventTarget`. There is no element, so `Yuzuko.Window.getComputedAccessibleNode(node)` takes an `AccessibleNode`. It has length 1.

A missing argument throws `TypeError` with `Not enough arguments`. A value that is not an `AccessibleNode` throws `TypeError` with `The node must be an AccessibleNode.` Calling it on a value that is not a `Window` throws `TypeError` with `illegal invocation`. Those checks throw. They do not reject the promise. After the window's `close()`, the call throws `InvalidStateError` with `The window is closed.` before it returns a promise. The closed check runs after the argument checks.

The returned promise settles on a queued task. The snapshot is the published tree at that task, so a write made after the call and before the task is included.

A node that is not in this window's published tree resolves `null`. That includes a detached node and a node whose root is on another window.

The same published node resolves the same `ComputedAccessibleNode` while that object is reachable. If the window closes before the task runs, the promise rejects with `InvalidStateError` and `The window is closed.`

`ensureUpToDate()` has length 0. It returns a promise that resolves `undefined` after replacing that window's snapshot.

Calling it on a value that is not a `ComputedAccessibleNode` rejects `TypeError` with `illegal invocation`. A closed window rejects `InvalidStateError` with `The window is closed.` A node that has left the tree keeps its object.

After the next snapshot, its string and boolean properties are `null`, `focusable` is `false`, and its links are `null`. Property reads keep the previous snapshot until `ensureUpToDate()` or another `getComputedAccessibleNode()` for that window replaces it.

The synthetic window node is in the snapshot. It is not an `AccessibleNode`. Its `role` is `"window"`, its `name` is the window title, including `""`, and its offsets are the viewport in CSS pixels at `0`, `0`. Its `parent` and `offsetParent` are `null`. The author root's computed `parent` is that window node. Before a root is attached, the window node has no children.

`role` is the published token, not the authored string. `generic`, `none`, `presentation`, an omitted role, and `""` are `"generic"`. `img` is `"image"`. `directory` is `"list"`. An unknown token is `"unknown"`. `textbox` stays `"textbox"`. `multiline` is `true` only when that text box is published as a multiline text input, and `null` otherwise. `name`, `description`, `roleDescription`, and `valueText` are the published strings, or `null` when omitted. An empty string stays `""`.

`checked` and `pressed` are the one published toggled state, `"true"`, `"false"`, or `"mixed"`. `checkbox`, `radio`, `menuitemcheckbox`, `menuitemradio`, `switch`, and `option` publish `checked`. `button` publishes `pressed`. Any other role publishes `checked` when it is set, and otherwise `pressed`. The other of the pair is `null`.

- `hidden`, `disabled`, `busy`, `modal`, `required`, `readOnly`, and `multiselectable` are `true` when published and `null` otherwise, so `false` reads as `null`.
- `expanded` and `selected` are the published boolean, including `false`, or `null` when unset.
- `focusable` is the published boolean and defaults to `false`.
- `valueNow`, `valueMin`, and `valueMax` are the published numbers or `null`.

`rowIndex`, `colIndex`, `level`, and `posInSet` are the published zero-based values. A value of 1 or more is that value minus 1. A value of 0 stays 0. A negative value is `null`.

`colSpan`, `rowSpan`, `colCount`, `rowCount`, and `setSize` are the published values when they are 0 or greater. A negative count is `null`.

`live` and `orientation` are the published tokens or `null`.

`offsetLeft`, `offsetTop`, `offsetWidth`, and `offsetHeight` are CSS pixel strings of the resolved local offset, such as `"0px"`. A missing or non-finite length is `"0px"`. They are not physical pixels and they are not accumulated through parents.

`offsetParent` is the computed node of the authored offset parent when that node is a strict ancestor in the published tree, and `null` otherwise.

`parent`, `firstChild`, `lastChild`, `previousSibling`, and `nextSibling` walk the published tree. There is no `children` list. `atomic`, `autocomplete`, `keyShortcuts`, `placeholder`, and `label` are absent.

## File system

The `fs` feature installs file-system functions on `Yuzuko` in the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent.

Each call checks Permissions before the operating-system call. A process with no policy may read and write any path the operating-system user can use. A packaged application can read its bundle and cannot modify it. `yuzuko run`, `yuzuko repl`, and `yuzuko test` record no bundle root, so the project tree can be written when the permission allows it.

`file:` fetch stays limited to the entry directory and does not depend on `fs`.

### Path arguments

A path string is a file-system path. A relative path is joined to the process current directory before the permission check, without removing `.` or `..`, and that absolute path is what the operating system opens. A later `chdir` does not retarget the call.

`Yuzuko.cwd` reads that directory and `Yuzuko.chdir` replaces it. The path does not use the entry directory or the directory of `import.meta.url`.

- An empty string is the current directory.
- A path component that is not UTF-8 is returned with U+FFFD for those bytes.
- An unpaired surrogate in a JavaScript string becomes U+FFFD.

A `URL` object must be `file:`. The object is recognized by the host brand of `URL`. `Symbol.hasInstance` and the instance's prototype are not consulted.

Its `href` is the getter captured from `URL.prototype` when the realm is installed. A replaced accessor and an own `href` are not read. A string that looks like `file://...` is a path, not a URL.

For a packaged app, the process current directory is the directory from which the user launched the app. `Yuzuko.chdir` may name a directory inside the bundle and does not modify the bundle. A write through a `file:` URL under `import.meta.url` is inside the bundle and fails. A save file is an absolute path outside the bundle.

A synchronous call blocks the calling thread, including the main event loop. An asynchronous call runs the operating-system call on the process-wide host pool and settles the promise on that realm's event loop. A bad argument throws `TypeError` before the call. An operating-system failure rejects the promise, or throws from the synchronous form.

### File-system functions

The functions are `open`, `create`, `readFile`, `readTextFile`, `writeFile`, `writeTextFile`, `mkdir`, `remove`, `rename`, `stat`, `lstat`, `readDir`, `copyFile`, `realPath`, `truncate`, `makeTempDir`, `makeTempFile`, `chmod`, `chown`, `link`, `symlink`, `readLink`, and `utime`. Each of those has a synchronous twin whose name ends in `Sync`. `umask` is synchronous and has no twin. `watchFs` returns an `FsWatcher` immediately.

`create` and `createSync` take only a path and open it for read and write, with create and truncate, as in Deno. They require both `read` and `write`.

`readDir` returns an array of `{ name, isFile, isDirectory, isSymlink }`. The array and each entry are frozen. The array is not sorted and is not an iterator. Directory entry types do not follow a symlink.

### FsFile methods

`Yuzuko.FsFile` has no public constructor. `new Yuzuko.FsFile()` throws.

`read` and `readSync` take an `ArrayBufferView`, including a `DataView`, and return the number of bytes read, or `null` at the end of the file. A zero-length view returns `0` and does not change the view. Bytes past the read are left as they were. A bare `ArrayBuffer` throws `TypeError` with `The buffer must be a Uint8Array.` `write` and `writeSync` take a buffer source and return the count from one write, which can be short.

- `seek` and `seekSync` take an offset and a whence and return the new position.
- `stat` and `statSync` describe the open descriptor.
- `truncate` and `truncateSync` default the length to 0.
- `sync` and `syncSync` flush the file and its metadata.
- `syncData` and `syncDataSync` flush the file data.

`lock`, `tryLock`, `unlock`, `utime`, `isTerminal`, `setRaw`, `readable`, and `writable` are also on `FsFile`.

`close` releases the descriptor. A second close throws `BadResource` with `The file is closed.` When `Symbol.dispose` exists, it closes a file that is still open and does nothing otherwise, as in Deno. When `Symbol.asyncDispose` exists, it returns a promise for the same. Dropping the last handle closes the descriptor.

`close` waits for an in-flight lock or terminal change on that file, then restores a terminal mode saved by `setRaw`. A blocked `read`, `write`, or `seek` does not keep `close` waiting.

#### Seek

`Yuzuko.SeekMode` is the object `{ Start: 0, Current: 1, End: 2 }`.

Whence must be exactly 0, 1, or 2. Any other value, including a non-finite one, throws `whence must be 0, 1, or 2.` The offset must be a finite integer.

A non-finite offset throws `The seek offset must be a finite number.` A non-integer throws `The seek offset must be an integer.` A negative offset from the start throws `A seek from the start cannot be negative.` Current and end allow a negative offset. The returned position is a number and can be above 2^53.

### Files as File objects

`Yuzuko.file(path)` and `Yuzuko.fileSync(path)` return a `File` for a regular file without reading it. They are installed with `fs` on the main realm and in a dedicated worker. `path` is a string or a `file:` URL, as for `open`.

- `name` is the last component of the path.
- `type` comes from the extension, and is `""` when the extension is not recognized.
- `size` and `lastModified` are the values when the `File` is made.

The call requires `read` permission, and later reads of the `File` are not checked again. A relative path is resolved when the call is made, so `chdir` does not change which file is read. The `File` holds no open descriptor.

A missing path throws `NotFound`, a directory throws `IsADirectory`, and any other path that is not a regular file throws `NotSupported`. A later read follows File-backed bodies.

### Standard stream handles

`Yuzuko.stdin`, `Yuzuko.stdout`, and `Yuzuko.stderr` are `FsFile` values for the process standard streams. They are installed with `fs` on the main realm and in a dedicated worker, and they are absent when `fs` is off.

Each is a duplicate of the process descriptor. On Unix the duplicate is created with `FD_CLOEXEC`. On Windows the duplicate is not inheritable.

`close` closes that duplicate and does not close the process standard stream. A second `close` throws `BadResource` with `The file is closed.` The runtime does not call `setRaw` on them. `setRaw`, `isTerminal`, `readable`, and `writable` behave as they do on any other `FsFile`.

A write to `stdout` or `stderr` emits bytes from the process. A read of `stdin` returns bytes fed to the process, or `null` at the end of the stream. The duplicate shares the file offset with the process stream, so a read in one realm advances the next read in every realm.

These handles are not checked against a path grant. They do not replace the terminal the permission prompt or the REPL reads.

### File-system errors

File-system failures use the classes on `Yuzuko.errors`. The thrown value is an instance of the constructor installed at startup. Replacing a property later does not change the thrown object.

`NotFound`, `AlreadyExists`, `PermissionDenied`, `IsADirectory`, `NotADirectory`, `Interrupted`, `InvalidData`, `ConnectionRefused`, `ConnectionReset`, `ConnectionAborted`, `NotConnected`, `AddrInUse`, `AddrNotAvailable`, `BrokenPipe`, `TimedOut`, `WriteZero`, `UnexpectedEof`, `WouldBlock`, and `NetworkUnreachable` are thrown for that operating-system kind. The message is the operating-system text.

- An operating-system invalid argument, `InvalidInput`, throws `TypeError`.
- A symbolic-link loop throws `FilesystemLoop`, including Unix `ELOOP` and Windows error 1921, and also when the kind's debug name is `FilesystemLoop`.
- A closed file throws `BadResource`.
- An unsupported operation, a seek on a file that cannot seek, a read-only file system, a busy resource, `DirectoryNotEmpty`, and any other operating-system failure throw a plain `Error` whose message is the operating-system text.

When Deno would set `code` on that operating-system error, the thrown value has `code` set to that errno name. A failure that is not an operating-system error keeps the class named for that call. That includes `NotSupported` for a packaged bundle, for `chown` on Windows, and for `setRaw` on a file that is not a terminal.

### Permissions and ownership

`chmod` and `chmodSync` set the mode to an integer from 0 through 262143. The process umask does not change that result. The operating system may store fewer bits. On macOS the stored mode is 16 bits. The call follows the final symlink. On Windows only the owner write bit is used: when `0o200` is clear the file becomes read-only, and when it is set the read-only attribute is cleared. The other bits are ignored.

`chown` and `chownSync` take a user id and a group id. `null` leaves that id unchanged. `undefined` throws `TypeError`.

Each number is a finite integer from 0 through 4294967295. A non-integer throws `The user id must be an integer or null.` or `The group id must be an integer or null.` The call follows the final symlink.

On Windows both forms throw `NotSupported` with `Changing the owner is not supported on Windows.` after the arguments are checked and before the file system is touched, including when the path does not exist.

`umask` returns the previous mask. An omitted argument leaves the mask unchanged. On Unix an omitted mask is read by setting the mask to 0 and restoring it, and another thread can observe that window. A supplied mask is an integer from 0 through 262143. On Windows the result is always 0 and a mask in that range is ignored. A bad mask still throws `TypeError`. `umask` does not use a path and does not consult the bundle root.

### Links

`link` and `linkSync` create a hard link. The final component of neither path is followed. Both paths are bundle mutations of the directory entry.

`symlink` and `symlinkSync` store `oldPath` as the link text. A string is stored as that string, and a file URL is stored as its file-system path. The target does not have to exist, and `oldPath` is not resolved against the bundle. Only `newPath` is created.

The permission check for a relative target joins it to the parent of `newPath`. The stored text stays the caller's string. A Windows junction's relative target is joined to the current directory once, before the permission check, and the reparse text is that checked path, so a later `chdir` does not change it. On Unix a `"junction"` type creates a symbolic link, so its relative target is checked from the parent of `newPath` like any other.

`options.type` is `"file"`, `"dir"`, or `"junction"`. Omitted means `"file"`. Any other value throws `The link type must be "file", "dir", or "junction".` Unix ignores the type. Windows creates that kind of link.

A junction is a mount-point reparse point. Creating a symlink can throw `PermissionDenied` on Windows when the process is not allowed to create one.

`readLink` and `readLinkSync` return the stored text without canonicalizing it. A NUL in that text becomes U+FFFD. A path that is not a symlink throws the operating-system error. Reading a link does not modify the bundle.

### Times, locks, and terminal mode

`utime` and `utimeSync`, and `FsFile.utime` and `FsFile.utimeSync`, set the access time and the modification time. Each time is a `Date` or a finite number of seconds since the Unix epoch, and a fractional second is kept.

A string, boolean, `null`, or `undefined` throws `The time must be a Date or a finite number.` before number conversion, so the string `"1700000000"` is rejected. Another object uses `ToNumber`. A non-finite result throws that same message. A time the operating system cannot store throws `The time is out of range.` Those checks throw before the call.

The path form follows the final symlink. `FsFile.utime` uses the open descriptor. When a bundle root is set, a descriptor whose path cannot be resolved is rejected.

`lock` and `lockSync` take an optional exclusive flag. An omitted or `undefined` flag is a shared lock. A present value uses `ToBoolean`, so `null` is shared. A conversion that throws rejects or throws `The lock mode could not be read.` The lock is advisory and covers the whole file.

The asynchronous form waits on a background thread, and the other methods of the file do not wait with it. A `close` during that wait does not wait either; the `lock` rejects once the operating system grants the lock, which is then released. `tryLock` and `tryLockSync` return a boolean and do not wait.

A closed file throws `BadResource` with `The file is closed.` On Unix the lock is per process, so a second lock in the same process succeeds. On Windows a lock is per handle. Unlocking a file that is not locked succeeds on Unix. On Windows that unlock throws a plain `Error`.

An interrupted wait inside the lock is retried. The lock is not a bundle check.

`isTerminal` returns a boolean. A descriptor that is not a terminal returns `false` and does not throw.

`setRaw(mode, options)` is synchronous. `mode` uses `ToBoolean`, and a conversion that throws is rethrown. `options.cbreak` defaults to false. `null` or `undefined` options use that default.

The first `setRaw(true)` saves the terminal mode. A later `setRaw(true)` starts from that saved mode and does not replace it. `setRaw(false)` restores it. `setRaw(false)` with nothing saved does nothing, including on a file that is not a terminal.

`setRaw(true)` on a file that is not a terminal throws `NotSupported` with `The file is not a terminal.` `cbreak` keeps signal characters. The call is not a bundle check.

### FsFile readable and writable streams

`readable` and `writable` are getters with no setter. In strict mode, assigning either throws `TypeError` and leaves the stream unchanged. A classic script continues with the stream unchanged. Each returns the same stream for that file.

Calling the getter on a value that is not an `FsFile` throws `TypeError` with `illegal invocation`. The check calls the captured `Object.prototype.isPrototypeOf` on the `FsFile` prototype captured when the realm was installed, so replacing or deleting `globalThis.Yuzuko`, or installing `Symbol.hasInstance`, does not change it. The stream constructors, `Uint8Array`, `ArrayBuffer`, `SharedArrayBuffer`, `TypeError`, `ArrayBuffer.isView`, and the controller methods are captured at the same time. Replacing those globals does not change the stream or the chunk conversion.

`readable` is a default readable stream. A pull reads at most 16384 bytes into a new buffer.

- `null` closes the stream and the file.
- A read of 0 enqueues nothing.
- Any other count enqueues that prefix.
- A rejected read errors the stream and closes the file.

Cancelling the stream closes the file.

`writable` accepts a view, an `ArrayBuffer`, or a `SharedArrayBuffer`. Anything else errors the stream with `Data must be a BufferSource.` A short write is repeated until the chunk is consumed. A write that returns 0 errors the stream with `The write wrote no bytes.` An empty chunk resolves without writing. Closing, aborting, or erroring the writable stream closes the file.

Both streams use the file's current position and the file's one descriptor, so what closes the file through one stream closes it for the other. A file a stream has closed reports `BadResource` from `close`, as after any close. This matches Deno.

The `readable` of `Yuzuko.stdin` is the exception and leaves standard input open, as in Deno.

### File watching

`watchFs(paths, options)` returns a `Yuzuko.FsWatcher`. There is no public constructor. `paths` is a string, a file URL, or an array of those. An empty array throws `At least one path is required.` A value that is none of those throws `The paths must be a string, a file URL, or an array.` A bad element uses the path error.

Each path must already exist, and that check follows a symlink. Watching is a read, so a path inside the bundle is allowed.

`options.recursive` defaults to true. `null` or `undefined` options use that default. `{ recursive: null }` is not recursive.

The watcher is an async iterator. `[Symbol.asyncIterator]()` returns the watcher, and calling it on another object throws `TypeError` with `illegal invocation`.

`next` resolves `{ value, done }`. `value` is `{ kind, paths, flag }`. The event and `paths` are frozen. The iterator result `{ value, done }` is not.

`kind` is `"access"`, `"create"`, `"modify"`, `"remove"`, `"rename"`, `"any"`, or `"other"`. `paths` are absolute path strings. `flag` is `"rescan"` when the watcher lost events, and it is omitted otherwise. A NUL in a reported path becomes U+FFFD.

One action can produce several events.

`close` stops the watcher. A second `close` throws `BadResource` with `The watcher is closed.` `return` stops the watcher and resolves `{ done: true }` even when it is already closed, and it does not consume a queued event. After the watcher is closed, `next` returns queued events and then `{ done: true }`. An open watcher keeps the process alive until `close` or `return`.

#### Watch behavior by operating system

On macOS the watch is a kqueue vnode watch. A directory event names that directory, not the child that changed. On Linux the watch is inotify and names the child.

On Windows the watch is one `ReadDirectoryChangesW` handle per path, recursive through the subtree when `recursive` is true. The watcher holds no handle inside the tree, so a directory in it can still be renamed. On Windows, more than 60 paths throws `NotSupported` with `Too many watch paths.` before the paths are checked. A file is watched through its parent, and only that file's events are reported. A file with no parent throws `NotSupported` with `The path has no parent directory.`

On Linux and macOS, a recursive watch that would add more than 4096 directories reports one `{ kind: "any", flag: "rescan", paths: [] }` and stops adding watches. An operating system other than Linux, macOS, and Windows throws `NotSupported` with `watchFs is not supported on this operating system.` before the paths are checked.

An option named `signal` is ignored. Unknown option fields are ignored.

### File open options

Omitted `open` options, and `null` or `undefined`, mean `{ read: true }`. On an options object, `read`, `write`, `append`, `truncate`, `create`, and `createNew` default to false, so `{ write: true }` does not read, as in Deno. A missing property keeps the default. A present property uses `ToBoolean`, so `{ read: null }` does not read.

`truncate` without `write` or `append` throws `truncate requires write access.` `create` or `createNew` without `write` or `append` throws `create requires write or append access.` `read`, `write`, and `append` all false throws `The file must be opened for reading or writing.` `append` together with `truncate` throws `append and truncate cannot both be set.` When both `create` and `createNew` are set, `createNew` is used.

`mode` is an integer from 0 through 262143. On Unix it is applied to the new file or directory and the process umask still applies. On Windows `mode` is ignored.

Opening a directory is allowed. A later read of that descriptor is operating-system dependent.

`writeFile` and `writeTextFile` create the file and truncate it unless `append` is set. `append` does not truncate. `create` defaults to true. Parent directories are not created.

`writeFile` data is a buffer source, not a string (`Data must be a BufferSource.`). `writeTextFile` requires a string (`Text must be a string.`) and writes UTF-8. A buffer longer than 2147483647 bytes throws `The buffer is too large.` A detached buffer throws `The buffer is detached.` `readFile` has no size limit.

A directory throws `IsADirectory` with `The path is a directory.` A symlink to a directory does too. `readTextFile` of bytes that are not UTF-8 throws `InvalidData` with `The file is not valid UTF-8.`

### Directory and entry operations

`mkdir` takes `{ recursive, mode }`. It resolves `.`, `..`, and symlinks, then creates that path, so a `..` that leaves the bundle does not create a directory inside the bundle on the way. Non-recursive creation of an existing directory throws `AlreadyExists`. Recursive creation succeeds when the resolved path is already a directory, and throws `AlreadyExists` when that path exists and is not a directory.

`remove` without `recursive` deletes a file, an empty directory, or a symlink, and does not follow that symlink. `recursive: true` deletes a directory tree. A symlink is still deleted as a file. A directory that is not empty throws a plain `Error`. For `remove`, `recursive: true` is denied when a descendant is denied.

`rename` moves the old path to the new path.

`copyFile` overwrites the destination after the opened file is checked, and returns undefined.

When the opened source and destination are the same file, including two hard links, the call leaves that file unchanged. `truncate` on a path requires the file to exist and changes that file only after the opened file is checked.

`stat` follows a final symlink and reports the target. Its read check names the link, so the target does not need its own grant. `lstat` names and reports the link. `remove` without `recursive` deletes the entry and does not follow a final symlink.

`realPath` returns the canonical path when that path is granted. When it is not, the call throws `NotCapable` naming the requested path and does not return the other path.

`FileInfo` is a frozen plain object: `isFile`, `isDirectory`, `isSymlink`, `size`, `mtime`, `atime`, `birthtime`, `mode`, `dev`, `ino`, `nlink`, `uid`, `gid`, `blksize`, `blocks`, `isBlockDevice`, `isCharDevice`, `isFifo`, and `isSocket`. Times are `Date` objects, or `null` when the time is missing or before the Unix epoch. Freezing the record does not freeze those dates, so `Date` methods still change the time. On Windows the identity fields are 0 and the device-type flags are false.

`makeTempDir` and `makeTempFile` take `{ dir, prefix, suffix }`. On Unix, creation requests mode `0700` for a temporary directory and `0600` for a temporary file, subject to the process umask. The default directory is the operating-system temporary directory. That directory is read once, before the write check, and the file or directory is created there, so a later change to `TMPDIR` does not move it.

An omitted prefix or suffix is empty. A prefix or suffix that is not a string throws `The prefix must be a string.` or `The suffix must be a string.` One that contains `/`, `\`, or NUL throws `The prefix must not contain a path separator or NUL.` or the same sentence for the suffix. Those checks throw before the call.

The name is the prefix, the time in hexadecimal, `-`, the process id, `-`, a counter in hexadecimal, and the suffix. A name that already exists is tried again, up to 64 times, and then throws `AlreadyExists` with `Could not create a unique temporary path.` The returned path is absolute, with parent symlinks resolved.

#### Argument errors

- A path that is not a string or a `file:` URL throws `The path must be a string or a file URL.`
- Another URL scheme throws `The URL scheme must be file.`
- An unusable URL throws `The URL is invalid.`
- A `file:` URL that is not a path throws `The file URL is invalid.`
- Options that are not an object, `null`, or `undefined` throw `Options must be an object.`
- A getter that throws, or a field that cannot be read, throws `The options could not be read.`
- `mode` outside 0 through 262143 throws `mode must be an integer from 0 through 262143.`
- A length that is not a finite integer of at least 0 throws `The length must be an integer that is at least 0.`
- A panic in the background call rejects or throws `The file operation failed.`

### Application bundle protection

A packaged launch records the bundle root before the entry runs. On macOS the root is the `.app` bundle. On Windows and Linux it is the directory that contains the executable and `yuzuko.bundle.json`.

A mutation whose resolved path is that directory, or a path inside it, throws `NotSupported` with `Cannot modify the application bundle.` A content write checks that guard again on the opened descriptor before it truncates or writes. When that descriptor is inside the bundle, or its path cannot be read, the call throws the same `NotSupported` and does not change the file. On macOS that comparison maps a `/System/Volumes/Data` spelling through the firmlinks in `/usr/share/firmlinks`, the same way a permission check does, so `/System/Volumes/Data/Users/a` and `/Users/a` are one directory.

`open` for write, `writeFile`, `writeTextFile`, `truncate`, `chmod`, `chown`, `utime`, and a `copyFile` destination follow the final symlink, so a symlink outside the bundle that points inside it is rejected. `remove`, `rename`, `link`, `mkdir`, `symlink`'s new path, and a temporary path keep the directory entry: deleting a symlink that lives outside the bundle is allowed when the symlink points into the bundle. The text stored in a symbolic link is not a bundle check.

`FsFile.utime` rejects a descriptor inside the bundle when a bundle root is set. `autoUpdate` writes `Updates/` from Rust and is not subject to this guard.

## Datagrams

The `udp` feature installs `Yuzuko.listenDatagram` and `Yuzuko.Datagram` on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent.

`listenDatagram`, `send`, `connect`, and `joinMulticast` check the net permission in Permissions. A process with no policy may send and receive datagrams on any address the operating-system user can use.

The names are not on `globalThis`. `listenDatagram` is not a constructor. `Yuzuko.Datagram` has no public constructor. `new Yuzuko.Datagram()` throws `TypeError` with `Illegal constructor`.

Calling `send`, `connect`, `disconnect`, `setBroadcast`, `joinMulticast`, `leaveMulticast`, `receive`, or `close`, or reading `addr`, on a value that is not a `Datagram` throws `TypeError` with `illegal invocation`.

### listenDatagram options

`listenDatagram(options)` binds a UDP socket and returns the `Datagram`. It has length 0.

An omitted argument, `null`, or `undefined` binds `127.0.0.1` and port `0`. `options` otherwise must be an object. Anything else throws `TypeError` with `Options must be an object.` Unknown fields are ignored.

`reusePort` may be omitted, `null`, `undefined`, or `false`. The boolean primitive `true` creates the socket and sets `SO_REUSEPORT` before `bind` on macOS and Linux, and an IPv6 address is still IPv6-only. Any other value throws `TypeError` with `reusePort must be a boolean.` On Windows, `true` throws `Yuzuko.errors.NotSupported` with `Windows cannot reuse a listening port.` before a socket is created.

An IPv6 address is bound IPv6-only, so `::` does not accept an IPv4 connection. On macOS and Linux that is `IPV6_V6ONLY` set before `bind`. On Windows the operating-system default is IPv6-only.

`hostname` defaults to `"127.0.0.1"` when it is omitted or `undefined`. A present value is converted with `ToString`. `localhost` is ASCII case-insensitive and means `127.0.0.1`. Any other value must be an IP address, without surrounding brackets. A DNS name, an empty string, or a bracketed address throws `TypeError` with `The hostname must be an IP address or "localhost".` There is no DNS lookup.

`port` defaults to `0` when it is omitted or `undefined`. A present value is converted with `ToNumber` and must be an integer from 0 through 65535. `-0` is 0. Any other result throws `TypeError` with `The port must be an integer from 0 through 65535.` If `ToString` or `ToNumber` throws, or a getter throws, `listenDatagram` throws that exception. When the options cannot be read for any other reason, it throws `TypeError` with `The options could not be read.` Port `0` asks the operating system for an ephemeral port.

The call binds before it returns and blocks the caller for that bind. A failure whose kind is listed in Socket errors throws that class. Any other failure throws `Error` with `The socket could not bind.` The messages do not include operating-system text.

`addr` returns a new plain object on each read. The object is not frozen. `addr` is a getter with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. `hostname` is the bound IP address, so a `localhost` bind reports `127.0.0.1`. `port` is the bound port and is not `0` after an ephemeral bind. Those values do not change.

### Sending datagrams

`send(data, addr)` has length 1. Fewer arguments throw `TypeError` with `Not enough arguments.` `data` is a `BufferSource`: an `ArrayBuffer`, a `SharedArrayBuffer`, or a view, including a view with a byte offset. A string or any other value throws `TypeError` with `The data must be a BufferSource.` A detached buffer throws `The buffer is detached.` A buffer longer than 65507 bytes throws `The datagram is too large.` Those checks throw before a promise is returned.

An omitted `addr`, or `undefined`, sends to the connected peer. When the socket is not connected, that call throws `Yuzuko.errors.NotConnected` with `The socket is not connected.` before a promise is returned. A closed socket still rejects `BadResource` before that check.

#### Datagram destination addresses

A present `addr`, including `null`, must be an object. `null` or any other value throws `TypeError` with `The address must be an object.` A failure while reading it throws `TypeError` with `The address could not be read.` The exact ASCII case-insensitive name `localhost` means `127.0.0.1` and is not a DNS lookup.

An IP address, without surrounding brackets, is that address. A decimal, hexadecimal, or shortened IPv4 form is that address and is not a DNS lookup. A leading zero that has both a decimal and an octal reading is still a DNS name. The net check denies it when either reading is denied and allows it only when both readings are allowed.

Any other non-empty name is a DNS name. The lookup uses the trimmed text, including its case and a trailing DNS root dot. An empty string or a bracketed address throws `TypeError` with `The hostname must be an IP address or "localhost".`

The address's `port` uses `ToNumber` and must be an integer from 1 through 65535. An omitted `port` throws. Any other result throws `TypeError` with `The port must be an integer from 1 through 65535.` The net check uses the host string before the lookup. A name denial throws `Yuzuko.errors.NotCapable` before a promise is returned.

An IP literal whose address family differs from the bound socket throws `TypeError` with `The address family does not match the socket.` before a promise is returned.

#### Datagram send results

The call then returns a promise and sends on a background thread. A DNS name is resolved there. A restricted address is checked again. The send uses the first allowed address whose family matches the bound socket. When none of the allowed addresses match that family, the promise rejects `TypeError` with `The address family does not match the socket.` When every resolved address is denied, the promise rejects `Yuzuko.errors.NotCapable`.

A name that cannot be resolved rejects `Error` with `The host could not be resolved.` A lookup that the operating system reports as timed out is that resolve failure, not `TimedOut`. The promise resolves to the number of bytes the operating system accepted. An empty datagram resolves `0`.

A closed socket rejects `BadResource` with `The socket is closed.` A failure whose kind is listed in Socket errors rejects that class. Any other operating-system failure rejects `Error` with `The datagram could not be sent.` A panic in the background call rejects that same message. The messages do not include operating-system text.

### Receiving datagrams

`receive()` has length 0. It returns a promise for the next datagram and does not block the realm thread. The result is a frozen plain object `{ data, hostname, port }`.

Assigning a field leaves the value unchanged. In strict mode that assignment throws `TypeError`. A classic script continues with the field unchanged. `data` stays a writable `Uint8Array`.

`data` is a new `Uint8Array` of the payload the operating system delivered, at most 65536 bytes. `hostname` and `port` are the source address. `hostname` has no brackets.

At most one `receive` waits on a socket. A second call rejects `Busy` with `A receive is already waiting.` A closed socket rejects `BadResource` with `The socket is closed.` `close` while a receive is waiting rejects that same message.

A receive that the operating system reports as a connection reset keeps waiting, because UDP has no connection. An operating-system failure whose kind is listed in Socket errors rejects that class. Any other operating-system failure rejects `Error` with `The datagram could not be received.` A panic in the background call rejects that same message.

### Closing and connecting datagram sockets

`close()` has length 0. It drops the socket. A second `close` throws `BadResource` with `The socket is closed.` Dropping the last handle also closes the socket.

An open socket does not keep the process alive. A waiting `send` or `receive` does, until that promise settles. When the runtime cannot create that promise, `send`, `connect`, and `receive` throw `TypeError` with `The socket operation failed.`

`connect(addr)` has length 1. `addr` uses the same destination rules as a `send` that passes an address. The promise resolves `undefined` after the operating system stores that default peer. It is not a handshake. A failure whose kind is listed in Socket errors rejects that class. Any other failure rejects `Error` with `The socket could not be connected.`

`disconnect()` has length 0. It clears the default peer. On macOS and Linux, `EAFNOSUPPORT`, `EINVAL`, and `ENOTCONN` still count as success. On Windows, `WSAEAFNOSUPPORT`, `WSAEINVAL`, and `WSAENOTCONN` still count as success. Any other failure throws `Error` with `The socket could not be disconnected.`

#### Broadcast and multicast

`setBroadcast(enabled)` has length 1. `enabled` must be a boolean primitive. The call does not use `ToBoolean`. Any other value throws `TypeError` with `enabled must be a boolean.` `true` sets `SO_BROADCAST` and `false` clears it. A failure throws `Error` with `The broadcast option could not be set.`

`joinMulticast(address, networkInterface)` and `leaveMulticast(address, networkInterface)` each have length 1. `address` must be a string primitive that parses as a multicast IP address. The call does not use `ToString`. Any other value throws `TypeError` with `The address must be a multicast address.` An address family that differs from the bound socket throws `TypeError` with `The address family does not match the socket.` An omitted `networkInterface`, `null`, or `undefined` uses `0.0.0.0` for an IPv4 group and interface index `0` for an IPv6 group.

A string is an IPv4 interface address and is accepted only for an IPv4 group. A number primitive is an IPv6 interface index, an integer from 0 through 4294967295, and is accepted only for an IPv6 group. The call does not use `ToNumber`.

A string on an IPv6 group throws `TypeError` with `The network interface must be an index.` A number on an IPv4 group, or any other value on an IPv4 group, throws `TypeError` with `The network interface must be an address.` A string that is not an IPv4 address throws that address message. A number that is not that integer, or any other value on an IPv6 group, throws the index message.

`joinMulticast` checks the net permission for the group address with no port. A denial throws `Yuzuko.errors.NotCapable` and does not change the socket. `leaveMulticast` does not check the net permission.

Joining sets `IP_ADD_MEMBERSHIP`, and `IPV6_JOIN_GROUP` on macOS or `IPV6_ADD_MEMBERSHIP` on Linux. Leaving sets `IP_DROP_MEMBERSHIP`, and `IPV6_LEAVE_GROUP` on macOS or `IPV6_DROP_MEMBERSHIP` on Linux.

A failure throws `Error` with `The multicast group could not be joined.` or `The multicast group could not be left.` A later `send` still checks its destination. `disconnect`, `setBroadcast`, `joinMulticast`, and `leaveMulticast` throw `BadResource` with `The socket is closed.` when the socket is already closed.

## TCP

The `tcp` feature installs `Yuzuko.listenTcp`, `Yuzuko.connectTcp`, `Yuzuko.TcpListener`, and `Yuzuko.TcpConn` on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent.

`listenTcp` and `connectTcp` check the net permission in Permissions. A process with no policy may connect to any address the operating-system user can use. The names are not on `globalThis`.

`listenTcp` and `connectTcp` are not constructors. `Yuzuko.TcpListener` and `Yuzuko.TcpConn` have no public constructor. `new Yuzuko.TcpListener()` and `new Yuzuko.TcpConn()` throw `TypeError` with `Illegal constructor`. Calling a method, or reading an address, on a value that is not that object throws `TypeError` with `illegal invocation`.

### listenTcp options

`listenTcp(options)` binds a TCP socket and returns the `TcpListener`. It has length 0.

An omitted argument, `null`, or `undefined` binds `127.0.0.1` and port `0`. `options` otherwise must be an object. Anything else throws `TypeError` with `Options must be an object.` Unknown fields are ignored.

`reusePort` may be omitted, `null`, `undefined`, or `false`. The boolean primitive `true` creates the socket and sets `SO_REUSEPORT` before `bind` on macOS and Linux, and an IPv6 address is still IPv6-only. Any other value throws `TypeError` with `reusePort must be a boolean.` On Windows, `true` throws `Yuzuko.errors.NotSupported` with `Windows cannot reuse a listening port.` before a socket is created.

An IPv6 address is bound IPv6-only, so `::` does not accept an IPv4 connection. On macOS and Linux that is `IPV6_V6ONLY` set before `bind`. On Windows the operating-system default is IPv6-only.

`hostname` defaults to `"127.0.0.1"` when it is omitted or `undefined`. A present value is converted with `ToString`. `localhost` is ASCII case-insensitive and means `127.0.0.1`. Any other value must be an IP address, without surrounding brackets. A DNS name, an empty string, or a bracketed address throws `TypeError` with `The hostname must be an IP address or "localhost".` There is no DNS lookup.

`port` defaults to `0` when it is omitted or `undefined`. A present value is converted with `ToNumber` and must be an integer from 0 through 65535. `-0` is 0. Any other result throws `TypeError` with `The port must be an integer from 0 through 65535.` If `ToString` or `ToNumber` throws, or a getter throws, `listenTcp` throws that exception. When the options cannot be read for any other reason, it throws `TypeError` with `The options could not be read.` Port `0` asks the operating system for an ephemeral port.

The call binds before it returns and blocks the caller for that bind. A failure whose kind is listed in Socket errors throws that class. Any other failure throws `Error` with `The socket could not bind.` The messages do not include operating-system text.

`addr` on a listener returns a new plain object on each read. The object is not frozen. `addr` is a getter with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. `hostname` is the bound IP address, so a `localhost` bind reports `127.0.0.1`. `port` is the bound port and is not `0` after an ephemeral bind.

`accept()` has length 0. It returns a promise for the next connection and does not block the realm thread. The promise resolves a `TcpConn`. At most one `accept` waits on a listener.

A second call rejects `Busy` with `An accept is already waiting.` A closed listener rejects `BadResource` with `The socket is closed.` `close` while an accept is waiting rejects that same message.

An operating-system failure whose kind is listed in Socket errors rejects that class. Any other operating-system failure rejects `Error` with `The connection could not be accepted.` A panic in the background call rejects that same message. The messages do not include operating-system text. When the runtime cannot create that promise, `accept` throws `TypeError` with `The socket operation failed.`

### connectTcp

`connectTcp(addr)` has length 1. Fewer arguments throw `TypeError` with `Not enough arguments.` `addr` must be an object. `null`, `undefined`, or any other value throws `TypeError` with `The address must be an object.` A failure while reading it throws `TypeError` with `The address could not be read.` The exact ASCII case-insensitive name `localhost` means `127.0.0.1` and is not a DNS lookup.

An IP address, without surrounding brackets, is that address. A decimal, hexadecimal, or shortened IPv4 form is that address and is not a DNS lookup. A leading zero that has both a decimal and an octal reading is still a DNS name. The net check denies it when either reading is denied and allows it only when both readings are allowed.

Any other non-empty name is a DNS name. The lookup uses the trimmed text, including its case and a trailing DNS root dot. An empty string or a bracketed address throws `TypeError` with `The hostname must be an IP address or "localhost".`

The address's `port` uses `ToNumber` and must be an integer from 1 through 65535. An omitted `port` throws. Any other result throws `TypeError` with `The port must be an integer from 1 through 65535.` The net check uses the host string before the lookup. A name denial throws `Yuzuko.errors.NotCapable` before a promise is returned.

The call then returns a promise, resolves the name, checks each restricted address again, and connects to the allowed addresses in order. The promise resolves a `TcpConn` for the first success. When every resolved address is denied, the promise rejects `Yuzuko.errors.NotCapable`.

A name that cannot be resolved rejects `Error` with `The host could not be resolved.` A lookup that the operating system reports as timed out is that resolve failure, not `TimedOut`. A connect failure uses the classes in Socket errors. When every address fails, the rejection is the last of those failures.

Any other failure rejects `Error` with `The connection could not be opened.` A panic rejects that message. When the runtime cannot create that promise, `connectTcp` throws `TypeError` with `The socket operation failed.`

`localAddr` and `remoteAddr` each return a new plain object on each read. The object is not frozen. Each property is a getter with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. `hostname` is an IP address without brackets. `port` is the local or peer port. A connection disables Nagle's algorithm when the operating system allows it.

`read(buffer)` has length 1. `buffer` is a `BufferSource`: an `ArrayBuffer`, a `SharedArrayBuffer`, or a view, including a view with a byte offset. A string or any other value throws `TypeError` with `The data must be a BufferSource.` A detached buffer throws `The buffer is detached.` A buffer longer than 2147483647 bytes throws `The buffer is too large.` A zero-length buffer resolves `0` and does not wait.

Otherwise the call returns a promise and reads on a background thread. The promise resolves the number of bytes copied into `buffer`, which may be less than `buffer.byteLength`, or `null` when the peer has ended the stream. The copy happens when the promise settles. If `buffer` was detached or no longer covers those bytes, the promise rejects `Error` with `The buffer is detached.` At most one `read` waits on a connection.

A second call rejects `Busy` with `A read is already waiting.` A `write` may wait at the same time. A closed connection rejects `BadResource` with `The socket is closed.` `close` while a read is waiting rejects that same message, including when the operating system reports end of stream because this side closed.

A failure whose kind is listed in Socket errors rejects that class. A clean read of zero bytes resolves `null` and is not `UnexpectedEof`. A poll while the read is waiting is not `TimedOut`, and that wait does not hold a pool thread. Any other operating-system failure rejects `Error` with `The bytes could not be read.` A panic rejects that same message. When the runtime cannot create that promise, `read` throws `TypeError` with `The socket operation failed.`

`write(data)` has length 1. `data` uses the same `BufferSource` rules and the same 2147483647-byte limit. Those checks throw before a promise is returned.

The bytes are copied before the call returns, so the caller may reuse the buffer. An empty buffer resolves `0` and does not wait. Otherwise the call returns a promise, writes every copied byte, and resolves that count. It does not resolve a short write.

At most one `write` waits. A second call rejects `Busy` with `A write is already waiting.` A closed connection rejects `BadResource` with `The socket is closed.` A failure whose kind is listed in Socket errors rejects that class.

A poll while the write is waiting is not `TimedOut`, and that wait does not hold a pool thread. A write that returns zero rejects `WriteZero` with `The bytes could not be written.` Any other operating-system failure rejects `Error` with `The bytes could not be written.` A panic rejects that same message. When the runtime cannot create that promise, `write` throws `TypeError` with `The socket operation failed.`

`close()` has length 0 on a listener and on a connection. It ends the socket. A second `close` throws `BadResource` with `The socket is closed.` Dropping the last handle also closes it. An open listener or connection does not keep the process alive. A waiting `accept`, `connectTcp`, `read`, or `write` does, until that promise settles. There is no half-close. DNS names and TLS are described in DNS and TLS.

## DNS

`Yuzuko.resolveDns` is installed when `tcp` or `udp` is enabled, on the main realm and in a dedicated worker. It is absent when both features are off. An `AudioWorklet` processor realm does not have it. It is not a constructor.

### resolveDns arguments

`resolveDns(host, type)` returns a promise of an array of address strings. It has length 2. `host` and `type` must be string primitives. Another type does not run `ToString`.

A host that is not a string throws `TypeError` with `The host must be a string.` An empty host throws `The host must not be empty.` A type that is not a string, or a string other than `"A"`, `"AAAA"`, `"CNAME"`, `"NS"`, `"PTR"`, `"MX"`, `"TXT"`, `"SRV"`, `"SOA"`, `"CAA"`, or `"NAPTR"`, throws `TypeError` with `The record type must be "A", "AAAA", "CNAME", "NS", "PTR", "MX", "TXT", "SRV", "SOA", "CAA", or "NAPTR".` Those checks throw before a promise is returned and do not look up a name.

The net check is the host with no port, so a grant of that host with no port allows the call and a grant of one port does not. A denial throws `Yuzuko.errors.NotCapable` before a promise is returned. The message quotes the host and does not add a port.

### DNS lookup and results

The lookup uses the trimmed host, including its case and a trailing DNS root dot. A decimal, hexadecimal, or shortened IPv4 form is that address and is not a DNS lookup. A leading zero that has both a decimal and an octal reading is still a DNS lookup. It does not rewrite `localhost` to `127.0.0.1`.

`"A"` and `"AAAA"` use `getaddrinfo`. The other types also query the system resolver.

`"A"` keeps IPv4 addresses and `"AAAA"` keeps IPv6 addresses. Duplicate addresses are removed. The promise resolves a frozen array of those strings. A name that exists and has no records of that type resolves `[]`.

A name that cannot be resolved rejects `Error` with `The host could not be resolved.` A lookup that the operating system reports as timed out is that same failure, not `Yuzuko.errors.TimedOut`.

- `"A"` and `"AAAA"` resolve those address strings.
- `"CNAME"`, `"NS"`, and `"PTR"` resolve string arrays.
- `"MX"` resolves `{ preference, exchange }`.
- `"TXT"` resolves an array of character-string arrays, one inner array per record, and invalid UTF-8 uses the replacement character.
- `"SRV"` resolves `{ priority, weight, port, target }`.
- `"SOA"` resolves `{ mname, rname, serial, refresh, retry, expire, minimum }`.
- `"CAA"` resolves `{ critical, tag, value }`, and `critical` is the Issuer Critical flag, bit 0 of the flags in RFC 8659 numbering, which is the `0x80` bit of the octet.
- `"NAPTR"` resolves `{ order, preference, flags, services, regexp, replacement }`.

Only records of the requested type are returned. Each returned array is frozen, including each inner string array of a `TXT` answer, and each record object is frozen. A `CNAME` in the answer does not become a record of another type. Domain names have no trailing dot.

For the other types, an empty answer resolves `[]`. `NXDOMAIN`, `SERVFAIL`, a timeout, and any other resolver failure reject `Error` with `The host could not be resolved.`

## TLS

`Yuzuko.connectTls`, `Yuzuko.startTls`, and `Yuzuko.TlsConn` are installed when `tcp` is enabled, on the main realm and in a dedicated worker. They are absent when `tcp` is off. An `AudioWorklet` processor realm does not have them. They are not on `globalThis`.

`connectTls` and `startTls` are not constructors. `Yuzuko.TlsConn` has no public constructor. `new Yuzuko.TlsConn()` throws `TypeError` with `Illegal constructor`. Calling a method, or reading an address, on a value that is not a `TlsConn` throws `TypeError` with `illegal invocation`.

### connectTls

`connectTls(options)` has length 1. `options` must be an object. `hostname` uses the same destination rules as `connectTcp`, including a DNS name.

`port` defaults to 443 when it is omitted or `undefined`. A present port uses `ToNumber` and must be an integer from 1 through 65535.

`caCerts` is an optional array of PEM strings. Those certificates are trusted in addition to the default web PKI roots. `caCerts` that is not an array, or an element that is not a string, throws `TypeError` with `caCerts must be an array of PEM strings.` An empty PEM, a PEM that cannot be parsed, or a certificate that cannot be added throws `TypeError` with `The certificate is not valid PEM.` Those checks throw before a promise is returned.

The net check uses the hostname and port before the lookup. A name denial throws `Yuzuko.errors.NotCapable` before a promise is returned.

The call then returns a promise. It resolves the name, checks restricted addresses, connects, and completes the TLS handshake before the promise resolves. The promise resolves a `TlsConn`.

Certificate verification is not skipped. The server name is `hostname`. A handshake that does not finish rejects `Error` with `The TLS handshake failed.` A connect or resolve failure uses the same classes and messages as `connectTcp`. The handshake does not use the short poll timeout.

`startTls(conn, options)` upgrades an open `TcpConn`. `conn` must be a `TcpConn`. Another value throws `TypeError` with `The connection must be a TcpConn.` `options.hostname` is the server name and is checked with the same string rules as a connect hostname. `options.caCerts` uses the same PEM rules.

The net check uses that hostname and the connection's remote port before the TCP stream is taken. A denial throws `Yuzuko.errors.NotCapable` and leaves the `TcpConn` open. A read or a write that is already waiting throws `Busy` with `A read is already waiting.` or `A write is already waiting.` and leaves the connection open. A closed `TcpConn` throws `BadResource` with `The socket is closed.` Otherwise the call takes the TCP stream, marks the `TcpConn` closed without shutting the socket down, and returns a promise.

The handshake runs before the promise resolves. The promise resolves a `TlsConn`. A handshake failure leaves the `TcpConn` closed and rejects `Error` with `The TLS handshake failed.`

`TlsConn` has `read`, `write`, `close`, `localAddr`, and `remoteAddr`. They follow `TcpConn`, including the socket error classes. A `write` runs while a `read` is waiting for data, so the connection is full duplex. A waiting read polls about every 50 ms and does not hold a pool thread, so `close` can finish. That wait is not `TimedOut`. `close` shuts the socket down. When a read holds the stream, `close` marks the connection closed and that read drops the stream instead of putting it back.

## Socket errors

`listenDatagram`, `listenTcp`, `Datagram.send`, `Datagram.receive`, `Datagram.connect`, `TcpListener.accept`, `connectTcp`, `TcpConn.read`, `TcpConn.write`, `connectTls`, `startTls`, `TlsConn` `read` and `write`, and `listenHttp` map an operating-system failure that is not a poll retry onto `Yuzuko.errors`. The classes are installed in every build. The thrown value is the constructor captured when the realm started. Replacing the property later does not change it. `instanceof` that class and `instanceof Error` are both true. `name` is the class name.

| Kind | Class | Message |
| --- | --- | --- |
| address already in use | `AddrInUse` | The address is already in use. |
| address not available | `AddrNotAvailable` | The address is not available. |
| connection refused | `ConnectionRefused` | The connection was refused. |
| connection reset | `ConnectionReset` | The connection was reset. |
| connection aborted | `ConnectionAborted` | The connection was aborted. |
| not connected | `NotConnected` | The socket is not connected. |
| timed out | `TimedOut` | The socket operation timed out. |
| broken pipe | `BrokenPipe` | The socket pipe is broken. |
| unexpected end of file | `UnexpectedEof` | The socket reached the end of the stream. |
| network unreachable | `NetworkUnreachable` | The network is unreachable. |
| write returned zero | `WriteZero` | The bytes could not be written. |

A poll that is waiting tries again about every 50 ms and does not hold a pool thread, so `close` can finish and other host work can run. That wait, an interrupted call, and a would-block result are retried. They are not `TimedOut`, `Interrupted`, or `WouldBlock`.

`InvalidInput` throws `TypeError` with that call's generic message. The thrown operating-system error has `code` set to the errno name Deno would set, when that name exists. A UDP receive that the operating system reports as a connection reset keeps waiting.

- A failure that is not in the table keeps the generic `Error` message for that call: `The socket could not bind.`, `The connection could not be opened.`, `The connection could not be accepted.`, `The bytes could not be read.`, `The bytes could not be written.`, `The datagram could not be sent.`, `The datagram could not be received.`, or `The socket could not be connected.`
- `listenTcp`, `listenDatagram`, and `listenHttp` throw that class synchronously when the bind reports a kind in the table. A closed socket, listener, connection, or HTTP server throws `BadResource` with `The socket is closed.`
- A malformed HTTP request rejects `Http` with `The request could not be read.`
- An HTTP write that returns zero rejects `WriteZero` with `The response could not be written.`

## HTTP

The `http` feature installs `Yuzuko.listenHttp`, `Yuzuko.HttpServer`, and `Yuzuko.HttpRequest` on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent.

`listenHttp` checks the net permission in Permissions. A process with no policy may accept connections on any address the operating-system user can use. The feature does not enable `tcp` or `fetch`.

The names are not on `globalThis`. `listenHttp` is not a constructor. `Yuzuko.HttpServer` and `Yuzuko.HttpRequest` have no public constructor. `new Yuzuko.HttpServer()` and `new Yuzuko.HttpRequest()` throw `TypeError` with `Illegal constructor`.

Calling a method, or reading `addr`, `method`, `url`, or `body`, on a value that is not that object throws `TypeError` with `illegal invocation`.

### listenHttp options

`listenHttp(options)` binds a TCP socket and returns the `HttpServer`. It has length 0.

An omitted argument, `null`, or `undefined` binds `127.0.0.1` and port `0`. `options` otherwise must be an object. Anything else throws `TypeError` with `Options must be an object.` Unknown fields are ignored.

`tls` may be omitted, `null`, or `undefined`, which listens in cleartext. A present value is the PEM listener described below.

`reusePort` may be omitted, `null`, `undefined`, or `false`. The boolean primitive `true` creates the socket and sets `SO_REUSEPORT` before `bind` on macOS and Linux, and an IPv6 address is still IPv6-only. Any other value throws `TypeError` with `reusePort must be a boolean.` On Windows, `true` throws `Yuzuko.errors.NotSupported` with `Windows cannot reuse a listening port.` before a socket is created.

`hostname` defaults to `"127.0.0.1"` when it is omitted or `undefined`. A present value is converted with `ToString`. `localhost` is ASCII case-insensitive and means `127.0.0.1`. Any other value must be an IP address, without surrounding brackets. A DNS name, an empty string, or a bracketed address throws `TypeError` with `The hostname must be an IP address or "localhost".` There is no DNS lookup.

`port` defaults to `0` when it is omitted or `undefined`. A present value is converted with `ToNumber` and must be an integer from 0 through 65535. `-0` is 0. Any other result throws `TypeError` with `The port must be an integer from 0 through 65535.` If `ToString` or `ToNumber` throws, or a getter throws, `listenHttp` throws that exception. When the options cannot be read for any other reason, it throws `TypeError` with `The options could not be read.` Port `0` asks the operating system for an ephemeral port.

An IPv6 address is bound IPv6-only, so `::` does not accept an IPv4 connection. On macOS and Linux that is `IPV6_V6ONLY` set before `bind`. On Windows the operating-system default is IPv6-only.

The call binds before it returns and blocks the caller for that bind. A failure whose kind is listed in Socket errors throws that class. Any other failure throws `Error` with `The socket could not bind.` The message does not include operating-system text.

### HTTP protocol versions and TLS

The server speaks HTTP/1.0, HTTP/1.1, and HTTP/2. Each accepted connection carries one request.

`tls` omitted, `null`, or `undefined` listens in cleartext. A present `tls` must be an object. Anything else, including an array, throws `TypeError` with `tls must be an object.` `cert` and `key` are required strings. `cert` is a PEM certificate chain and `key` is a PEM private key.

- The first certificate is the leaf. A missing or non-string `cert`, or a `cert` string that contains no PEM certificate, throws `TypeError` with `The certificate must be PEM.`
- A missing or non-string `key`, or a `key` string that is not PEM, throws `TypeError` with `The private key must be PEM.`
- A certificate block that does not parse, or a key that does not match the leaf, throws `TypeError` with `The certificate could not be read.`
- The listener offers TLS 1.3 and TLS 1.2 and does not ask for a client certificate.

ALPN offers `h2` and then `http/1.1`. Negotiated `h2` serves one HTTP/2 request. Any other ALPN result, including none, serves one HTTP/1 request on that TLS connection. A failed handshake rejects `accept` with `Yuzuko.errors.Http` and `The request could not be read.` Cleartext HTTP/2 is only a connection whose first bytes are the 24-byte preface `PRI * HTTP/2.0` CR LF CR LF `SM` CR LF CR LF. Any other first bytes are HTTP/1. A preface that has not finished uses the same accept deadline as a slow HTTP/1 client.

### HTTP/2 requests

An HTTP/2 request uses `:method` and `:path`. `:path` must be origin-form, begin with `/`, be at most 8192 bytes, and is returned without decoding. `content-length` must match the DATA frames. Duplicate `content-length` values must be identical.

A missing `content-length` reads until the stream ends. `transfer-encoding` rejects the request. The body limit is 1048576 bytes.

### HTTP/1 requests

An HTTP/1 request version must be `HTTP/1.0` or `HTTP/1.1`. The request target must be origin-form, beginning with `/`, at most 8192 bytes, and is returned without decoding. A missing `Host` header is accepted.

`Transfer-Encoding` is accepted only when every coding is `identity`, and it does not replace `Content-Length`. A missing `Content-Length` is an empty body. Duplicate `Content-Length` values must be identical.

The server does not send `100 Continue`. Bytes after the request body are ignored. The connection disables Nagle's algorithm when the operating system allows it.

### HTTP accept and request properties

`addr` on a server returns a new plain object on each read. The object is not frozen. `addr` is a getter with no setter. In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. `hostname` is the bound IP address, so a `localhost` bind reports `127.0.0.1`. `port` is the bound port and is not `0` after an ephemeral bind.

`accept()` has length 0. It returns a promise for the next request and does not block the realm thread. The promise resolves an `HttpRequest`. At most one `accept` waits.

A second call rejects `Busy` with `An accept is already waiting.` A closed server rejects `BadResource` with `The socket is closed.` `close` while an accept is waiting rejects that accept with `BadResource` and the same message.

A header block longer than 65536 bytes, or a body longer than 1048576 bytes, rejects `Error` with `The request is too large.` A malformed request rejects `Http` with `The request could not be read.` A request that has not fully arrived 10 seconds after its connection was accepted rejects the same way and closes that connection, so a silent or slow client does not hold the server.

A waiting `accept` does not hold a pool thread. An operating-system failure while accepting the connection rejects the class in Socket errors, or `Error` with `The connection could not be accepted.` when the kind is not listed. A panic in the background call rejects `Http` with `The request could not be read.` The messages do not include operating-system text. When the runtime cannot create that promise, `accept` throws `TypeError` with `The socket operation failed.`

`method` is the request method. `url` is the request target, including the query. `body` returns a new `Uint8Array` of the request body on each read. That view is not frozen. `method`, `url`, and `body` are getters with no setter. In strict mode, assigning one throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged.

### HTTP responses

`respond(body, status, headers)` has length 1. `body` is a string primitive or a `BufferSource`: an `ArrayBuffer`, a `SharedArrayBuffer`, or a view, including a view with a byte offset. A string is encoded as UTF-8. Any other value throws `TypeError` with `The data must be a string or a BufferSource.` A detached buffer throws `The buffer is detached.` A body longer than 1048576 bytes throws `The data is too large.` Those checks throw before a promise is returned.

The bytes are copied before the call returns, so the caller may reuse the buffer. `status` defaults to `200` when it is omitted or `undefined`. A present value is converted with `ToNumber` and must be an integer from 200 through 599, because `respond` writes the final response. Any other result throws `TypeError` with `The status must be an integer from 200 through 599.` A `204` or `304` status with a non-empty body throws `TypeError` with `A 204 or 304 response cannot have a body.` The call then returns a promise and writes on a background thread.

A client that does not read the response does not hold a pool thread.

On HTTP/1 the response is `HTTP/1.1` with that status, a reason phrase, `Content-Length`, `Content-Type`, and `Connection: close`. On HTTP/2 the response is `:status` with `content-length` and `content-type`, then DATA, then GOAWAY, and it does not include `connection`. An HTTP/2 header value must be visible ASCII. Any other value rejects `Error` with `The response could not be written.` A `204` or `304` response omits `Content-Length`, `Content-Type`, and the body.

A string uses `text/plain;charset=UTF-8`. A buffer uses `application/octet-stream`.

#### Response headers

`headers` may be omitted, `null`, or `undefined`, and then that content type is unchanged. Otherwise it must be an object and not an array. Any other value throws `TypeError` with `The headers must be an object.` Own enumerable string keys are header names, in enumeration order, at most 64.

More than 64 throws `TypeError` with `There are too many headers.` A name must be an RFC 9110 token. An empty or other invalid name throws `TypeError` with `The header name is invalid.` `content-length`, `transfer-encoding`, and `connection` throw `TypeError` with `The header cannot be set.` The comparison ignores ASCII case.

A value must be a string primitive and must not contain CR, LF, or NUL. The call does not use `ToString`. Any other value throws `TypeError` with `The header value is invalid.` A `content-type` entry replaces the default, the last one wins, and it is written once as `Content-Type`.

Every other header is written after `Content-Type`, once per entry, keeping the caller's spelling. On HTTP/1 those headers come before `Connection: close`. Duplicate names other than `content-type` each become their own line.

#### Response write results

The promise resolves `undefined`, and the connection then closes. A second `respond` while a write is waiting rejects `Busy` with `A response is already waiting.` A second `respond` after the write has succeeded throws `Error` with `The response was already sent.` A closed request rejects `BadResource` with `The socket is closed.` A failed write whose kind is listed in Socket errors rejects that class and closes the request.

A write that returns zero rejects `WriteZero` with `The response could not be written.` and closes the request. Any other failed write rejects `Error` with `The response could not be written.` and closes the request. A panic rejects that `Error`. When the runtime cannot create that promise, `respond` throws `TypeError` with `The socket operation failed.`

### Closing HTTP servers and requests

`close()` has length 0. It closes the listening socket. A second `close` throws `BadResource` with `The socket is closed.` Dropping the last server handle also closes the listener. An accepted request stays open until `respond` finishes or that request is dropped. Dropping a request closes its connection. An open server or request does not keep the process alive. A waiting `accept` or `respond` does, until that promise settles.

## Signals

The `signal` feature installs `Yuzuko.addSignalListener` and `Yuzuko.removeSignalListener` on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent. There is no permission prompt. The feature does not enable `window`. The names are not on `globalThis`. Neither function is a constructor.

`addSignalListener(signal, listener)` and `removeSignalListener(signal, listener)` each have length 2. Fewer arguments throw `TypeError` with `Not enough arguments`. Extra arguments are ignored.

`signal` must be a string primitive. The call does not use `ToString`. Any other type throws `TypeError` with `The signal must be a string.` On macOS and Linux the catchable names are `SIGHUP`, `SIGINT`, `SIGQUIT`, `SIGPIPE`, `SIGALRM`, `SIGTERM`, `SIGUSR1`, `SIGUSR2`, `SIGCHLD`, `SIGCONT`, `SIGTSTP`, `SIGTTIN`, `SIGTTOU`, `SIGURG`, `SIGXCPU`, `SIGXFSZ`, `SIGVTALRM`, `SIGPROF`, `SIGWINCH`, and `SIGIO`.

Linux also catches `SIGPWR` and `SIGSTKFLT`. macOS also catches `SIGINFO` and `SIGEMT`.

- `SIGKILL` and `SIGSTOP` throw `TypeError` with `The signal cannot be caught.`
- Any other name, including `SIGABRT`, `SIGILL`, `SIGTRAP`, `SIGBUS`, `SIGFPE`, `SIGSEGV`, and `SIGSYS`, throws `TypeError` with `The signal is not supported.`
- On Windows only `SIGINT` and `SIGTERM` can be caught. Any other name from that Unix list throws `Yuzuko.errors.NotSupported` with `Windows cannot catch this signal.`
- On Windows, `SIGKILL`, `SIGSTOP`, and a name outside that list, including `SIGABRT`, throw the same type errors as on Unix.

`listener` must be a function. Any other value throws `TypeError` with `The listener must be a function.`

`addSignalListener` registers `listener` for that signal in the calling realm. The same function object is registered once; a second add for that pair does nothing. `removeSignalListener` removes one registration of that function object in the calling realm. Removing a function that is not registered succeeds.

Listeners run in registration order, on the realm thread, with no arguments and with `this` as `undefined`. A return value is ignored. A listener added during a delivery does not run for that delivery. A listener removed before it is called does not run.

A listener that throws does not skip the later listeners for that delivery. The exception is reported with `reportError`. During `yuzuko test` it fails the test.

The first listener for a signal, in any realm, replaces that signal's default action. The handler only records the signal. It does not run JavaScript.

Each recorded signal is delivered once to every realm that has a listener for it. Those listeners then run on that realm's thread. Removing the last listener for a signal, across every realm, restores the previous disposition.

Shutting down a realm drops only that realm's listeners. A dedicated worker's shutdown does not restore the default action while the main realm, or another worker, still has a listener. A registered listener does not keep the process alive. A delivery that has been recorded and not yet run does, until those listeners are called.

If the operating system cannot install the handler, `addSignalListener` throws `Error` with `The signal could not be caught.` and does not register that listener. A signal that cannot be recorded is dropped.

On Unix the handler is installed with `sigaction`, `SA_RESTART`, and without `SA_RESETHAND`. The signal number is the platform's libc constant.

On Windows, `SIGINT` is `CTRL_C_EVENT` and `SIGTERM` is `CTRL_BREAK_EVENT`, because Windows has no `SIGTERM`. There is no second name for Ctrl+Break. A Windows process without a console does not observe those events.

The handler returns that it handled the event only while a listener for that signal remains, so the process is not terminated. Other console events keep their default action.

`Yuzuko.raiseSignal(signal)` exists only during `yuzuko test`, on the main realm and in a dedicated worker, and only when `signal` is enabled. It is absent during `yuzuko run` and `yuzuko repl`. It has length 1.

It uses the same `signal` checks. It asks the operating system to deliver that signal to this process and returns after the delivery has been queued for this realm. It does not call the listener. No listener for that signal in this realm throws `Error` with `The signal is not caught.` and does not deliver the signal.

If the operating system does not accept the signal, or the delivery is not queued, it throws `Error` with `The signal could not be delivered.` On Unix the call is `raise`. On Windows it is `GenerateConsoleCtrlEvent` for the console process group.

## Child processes

The `child` feature installs `Yuzuko.spawn` and `Yuzuko.Child` on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent.

`spawn` checks the run permission, read access to `cwd`, each name in `env`, and, unless `clearEnv` is `true`, env access for the whole environment, as specified in Permissions. The feature does not enable `window`.

The names are not on `globalThis`. `Yuzuko.spawn` is not a constructor. `new Yuzuko.Child()` throws `TypeError` with `Illegal constructor`.

### spawn arguments

`Yuzuko.spawn(command, options)` has length 1. Fewer arguments throw `TypeError` with `Not enough arguments`. Extra arguments are ignored.

`command` must be a non-empty string primitive. The call does not use `ToString`. Any other type throws `TypeError` with `The command must be a string.` An empty string throws `TypeError` with `The command must not be empty.` `options` may be omitted, `null`, or `undefined`.

Omitted options pass no arguments and use the default streams, environment, and directory. Any other value that is not an object, including an array, throws `TypeError` with `Options must be an object.` A getter that throws throws that exception.

- `options.args` may be omitted, `null`, or `undefined`, and then the child receives no arguments. Otherwise it must be an array of at most 4096 string primitives. Any other value throws `TypeError` with `The arguments must be an array of strings.`
- More than 4096 arguments throws `TypeError` with `There are too many arguments.`
- A `command` or argument that contains a null character throws `TypeError` with `The command and arguments must not contain a null character.`
- Fields other than `args`, `stdin`, `stdout`, `stderr`, `env`, `cwd`, `clearEnv`, `uid`, `gid`, and `signal` are ignored and are not read.

`options.stdin` may be omitted, `null`, or `undefined`, and then standard input is `"null"`. Otherwise it must be the string primitive `"null"`, `"inherit"`, or `"piped"`. The call does not use `ToString`.

Any other value, including `"collect"`, throws `TypeError` with `The standard input must be "null", "inherit", or "piped".` `options.stdout` and `options.stderr` may be omitted, `null`, or `undefined`, and then that stream is `"collect"`. Otherwise each must be the string primitive `"null"`, `"inherit"`, `"piped"`, or `"collect"`. The call does not use `ToString`. Any other value throws `TypeError` with `The standard stream must be "null", "inherit", "piped", or "collect".`

The stream modes are:

- `"null"` closes that stream.
- `"inherit"` uses the parent's stream.
- `"piped"` connects a pipe.
- `"collect"` connects a pipe that the runtime reads.

### Child environment

`options.env` may be omitted, `null`, or `undefined`. Otherwise it must be an object and not an array. Any other value throws `TypeError` with `The environment must be an object.` Own enumerable string keys overlay the inherited environment.

`options.clearEnv` may be omitted, `null`, `undefined`, or `false`, and then the environment is not cleared. The boolean primitive `true` clears it before those keys are applied. The call does not use `ToBoolean`. Any other value throws `TypeError` with `clearEnv must be a boolean.` When `clearEnv` is `true`, each assigned name is checked and the whole environment is not, and a removal on that empty environment does nothing. Otherwise creating the child requires env access for the whole environment, including when `env` is omitted and when the object replaces only some names, because the child inherits every variable the overlay does not replace.

Names inherited from the prototype are ignored, and so are symbol keys. A key follows `Yuzuko.env`: a non-empty string with no `=` and no NUL. The call does not use `ToString`. An empty name throws `TypeError` with `The name must not be empty.` A name containing `=` or NUL throws `TypeError` with `The name must not contain `=` or NUL.` A value must be a string primitive or `null`.

`null` removes that name. A string sets it. Removals are applied before assignments, so on Windows, where names are case-insensitive, a removed spelling still ends as the assigned value when both are present. `undefined` or any other value throws `TypeError` with `The value must be a string or null.` A string containing NUL throws `TypeError` with `The value must not contain NUL.` `options.uid` and `options.gid` may be omitted, `null`, or `undefined`, and then that id is unchanged.

### User and group IDs

A present value must be a number primitive and an integer from 0 through 4294967295. The call does not use `ToNumber`. Any other value throws `TypeError` with `The user id must be an integer from 0 through 4294967295.` or `The group id must be an integer from 0 through 4294967295.` On Windows a present id throws `Yuzuko.errors.NotSupported` with `Windows cannot set a user or group id.` before the process is created.

The number is checked first, so a value such as `-1` is `TypeError` on every operating system. On Unix the id is passed to the child. An operating-system denial uses the spawn error class. There is no permission beyond `run`.

### Spawn abort signal

`options.signal` may be omitted, `null`, or `undefined`. Otherwise it must be a host `AbortSignal`. `Symbol.hasInstance` and the instance's prototype are not consulted. Any other value throws `TypeError` with `The signal must be an AbortSignal.` A host signal is still accepted when `Symbol.hasInstance` returns false and when its prototype is null.

`aborted` is the getter captured from `AbortSignal.prototype` when the realm is installed. A replaced accessor is not read. When that value is the boolean `true`, `spawn` throws `DOMException` `AbortError` with `The signal has already been aborted.` and does not create the process. The call does not use `ToBoolean`.

After a successful spawn, `abort` terminates the child the same way as `kill()` with no argument. If adding that listener throws, the child is terminated and `spawn` throws that exception. The `Child` object is not returned.

### Child working directory

`options.cwd` may be omitted, `null`, `undefined`, or `""`, and then the child inherits the current directory. Otherwise it is a string or a `file:` URL, checked the same way as `Yuzuko.chdir`. A value that is neither throws `TypeError` with `The path must be a string or a file URL.`

- A URL that is not `file:` throws `TypeError` with `The URL scheme must be file.`
- An invalid URL throws `TypeError` with `The URL is invalid.`
- A `file:` URL that is not a path throws `TypeError` with `The file URL is invalid.`
- A path containing NUL throws `TypeError` with `The path must not contain NUL.`
- A relative path is joined to the process current directory before the read check, and the child uses that absolute directory.

The path must already be a directory. A missing path throws `NotFound` with `The directory was not found.` A path that is not a directory throws `NotADirectory` with `The path is not a directory.` These failures are not `DOMException`.

### Process creation and lifetime

Any other failure to create the process throws the class Deno uses for that operating-system error, with `The child process could not be started.` `InvalidInput` throws `TypeError`. A kind Deno leaves as a generic error throws `Error`. When Deno would set `code`, that property is set. The message does not include operating-system text.

The call does not use a shell.

The call blocks only while the operating system creates the process. If that fails, no child remains. JavaScript signal listeners are not installed in the child.

A running child keeps the event loop alive until it has exited. A collected stream keeps it alive until that collection finishes. A piped read or write keeps it alive until that promise settles.

If a pipe fills and the caller does not read it, or a piped standard input stays open while the child reads until the end of input, the child blocks, and `status()` and `output()` wait until the caller reads, closes standard input, or kills the process.

Realm shutdown terminates any child that is still running. Dropping the `Child` object does not terminate the process. It does close a piped standard input that is still open.

### Child streams

The returned `Child` has `pid`, the process id as a number, including after the child has exited. `stdinMode`, `stdoutMode`, and `stderrMode` are those mode strings.

`pid`, each mode, `stdin`, `stdout`, and `stderr` are getters with no setter. In strict mode, assigning one throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. The child is not frozen.

`stdin` is a `WritableStream` when standard input is `"piped"`, and `null` otherwise. `stdout` and `stderr` are each a `ReadableStream` when that stream is `"piped"`, and `null` otherwise. Each read of one of those getters returns the same stream.

A pull reads at most 16384 bytes. Piped streams have no byte cap. A chunk that is not a buffer source errors the writable stream with `TypeError` `The data must be a BufferSource.` A write that returns no bytes errors it with `TypeError` `The write wrote no bytes.` Closing or aborting the writable stream closes standard input.

Canceling `stdout` or `stderr` closes the host end of that pipe, so a later write by the child fails. A read already waiting keeps the pipe open until it returns.

The getters throw `TypeError` with `illegal invocation` when the receiver is not a `Child`. The receiver is recognized by its host brand. `Symbol.hasInstance` and the instance's prototype are not consulted. A host `Child` is still accepted when `Symbol.hasInstance` returns false and when its prototype is null. `Object.create(Child.prototype)` throws.

#### BufferSource recognition for child streams

A chunk is a `BufferSource` by its internal slot. The kind of a `TypedArray` is the string returned by the `Symbol.toStringTag` getter captured from the prototype of `Uint8Array.prototype` when the realm is installed. Calling that getter reads the typed array name.

`"Uint8Array"` uses the value itself. Any other string is another typed array view. `undefined` means it is not a `TypedArray`. A replaced accessor and an own `Symbol.toStringTag` are not read.

A `DataView` is a value for which the `ArrayBuffer.isView` captured at that time returns true and that name is absent. An `ArrayBuffer` and a `SharedArrayBuffer` are recognized by the `byteLength` getters captured from their prototypes. Calling a getter reads the buffer slot. A replaced `ArrayBuffer.isView` and a replaced getter are not read.

`Symbol.hasInstance` and the prototype are not consulted. A view or buffer is still accepted when its prototype is null. An object that only inherits those prototypes, or that only defines an own `Symbol.toStringTag`, is not a `BufferSource` and errors the writable stream with `TypeError` `The data must be a BufferSource.` The stream constructors, `Uint8Array`, `TypeError`, `ArrayBuffer.isView`, and the controller methods are captured when the realm is installed. Replacing those globals does not change the stream or the chunk conversion.

#### Reading and writing piped streams

`readStdout(buffer)` and `readStderr(buffer)` have length 1. `buffer` is a `BufferSource`: an `ArrayBuffer`, a `SharedArrayBuffer`, or a view, including a view with a byte offset. Any other value throws `TypeError` with `The data must be a BufferSource.` A detached buffer throws `The buffer is detached.` A buffer longer than 2147483647 bytes throws `The buffer is too large.` Those checks throw before a promise is returned.

A zero-length buffer resolves `0` and does not read. Otherwise the promise resolves the number of bytes written into `buffer`, or `null` at the end of the stream. A later read after the end resolves `null` again.

One read can wait on each stream. A second read throws `TypeError` with `A read is already waiting.` When that stream is not `"piped"`, the call throws `TypeError` with `The standard output is not piped.` or `The standard error is not piped.` A read failure rejects `Error` with `The bytes could not be read.` and does not terminate the process. If the promise cannot be created, the call throws `TypeError` with `The bytes could not be read.`

`writeStdin(data)` has length 1. `data` uses those same `BufferSource` checks, which throw before a promise is returned. The bytes are copied before the call returns. The promise resolves the number of bytes written.

One write can wait. A second write throws `TypeError` with `A write is already waiting.` When standard input is not `"piped"`, the call throws `TypeError` with `The standard input is not piped.` After it has been closed, a write throws `TypeError` with `The standard input is closed.` A write failure rejects `Error` with `The bytes could not be written.` If the promise cannot be created, the call throws `TypeError` with `The bytes could not be written.` `closeStdin()` has length 0.

It closes a piped standard input. A second call throws `TypeError` with `The standard input is closed.` When standard input is not `"piped"`, it throws `TypeError` with `The standard input is not piped.` A write that is already waiting finishes, and the pipe then closes.

#### Child output, status, and kill

`output()` has length 0. It returns a promise for `{ code, signal, stdout, stderr }` when neither standard output nor standard error is `"piped"`. The object is frozen. `stdout` and `stderr` stay writable views.

A piped standard input still allows `output()`. When either of those two streams is `"piped"`, `output()` throws `TypeError` with `The child output is not collected.` A second call returns the same promise.

`code` is the exit status, or `null` when the process was terminated by a signal. `signal` is that signal's number, or `null` when the process exited. On Windows `signal` is always `null`.

`stdout` and `stderr` are `Uint8Array` values. A `"collect"` stream holds the bytes and is limited to 1048576 bytes. A `"null"` or `"inherit"` stream is an empty `Uint8Array`. A larger collected stream terminates the process and rejects `output()` and `status()` with `Error` `The child output is too large.` Another collection failure rejects with `Error` `The child process failed.` If the promise cannot be created, `output()` throws `TypeError` with `The child process failed.`

`status()` has length 0. It returns a promise for a frozen `{ code, signal }` with the same `code` and `signal` rules. A second call returns the same promise. It does not read the pipes.

If the promise cannot be created, `status()` throws `TypeError` with `The child process failed.` `kill(signal)` has length 0. An omitted argument or `undefined` terminates a running process and does nothing when the process has already exited. Calling it again succeeds.

On Unix that call sends `SIGKILL`. On Windows it calls `TerminateProcess` with exit code 1.

A present argument must be a string primitive. `null` or any other value throws `TypeError` with `The signal must be a string.` The name is checked even after the process has exited. On Unix the name is one of the catchable signals, or `SIGKILL`, `SIGSTOP`, or `SIGABRT`.

Any other name throws `TypeError` with `The signal is not supported.` On Windows `"SIGKILL"` and `"SIGTERM"` call `TerminateProcess` with exit code 1. Any other string, including `"SIGINT"`, throws `Yuzuko.errors.NotSupported` with `Windows cannot signal a child with this signal.` Killing the process closes its pipes, so a blocked read ends.

`output()`, `status()`, `kill()`, `readStdout`, `readStderr`, `writeStdin`, and `closeStdin` throw `TypeError` with `illegal invocation` when the receiver is not a `Child`.

## Foreign functions

The `ffi` feature installs `Yuzuko.dlopen` and `Yuzuko.Library` on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not have them. With the feature off, the names are absent. `dlopen` checks the ffi permission in Permissions. The feature does not enable `window`. The names are not on `globalThis`. `Yuzuko.dlopen` is not a constructor. `new Yuzuko.Library()` throws `TypeError` with `Illegal constructor`.

`Yuzuko.dlopen(path, symbols)` has length 2. Fewer arguments throw `TypeError` with `Not enough arguments`. Extra arguments are ignored.

`path` must be a non-empty string primitive. The call does not use `ToString`. Any other type throws `TypeError` with `The path must be a string.` An empty string throws `TypeError` with `The path must not be empty.` A path that contains a null character throws `TypeError` with `The path must not contain a null character.`

`symbols` must be an object. `null`, `undefined`, and any other non-object throw `TypeError` with `The symbols must be an object.` Reading a property that throws throws that exception. A failure to read the object throws `TypeError` with `The symbols could not be read.`

Each own enumerable string property is one symbol. Names inherited from the prototype are ignored, and so are symbol keys. The property name is the C name passed to the loader.

A name that is not a string throws `TypeError` with `The symbol name must be a string.` An empty name throws `TypeError` with `The symbol name must not be empty.` A name that contains a null character throws `TypeError` with `The symbol name must not contain a null character.` More than 256 symbols throws `TypeError` with `There are too many symbols.` The property value must be an object and not an array. Any other value throws `TypeError` with `The symbol definition must be an object.`

`parameters` may be omitted, `null`, or `undefined`, and then the function takes no arguments. Otherwise it must be an array of at most 4 string primitives. An array longer than 4 is rejected before its elements are read. Each element is `"i32"`, `"f64"`, `"pointer"`, `"buffer"`, or `"cstring"`.

`result` may be omitted, `null`, or `undefined`, and then the result is `void`. Otherwise it must be the string primitive `"void"`, `"i32"`, `"f64"`, `"pointer"`, or `"cstring"`. `"buffer"` is not a result. These strings do not use `ToString`.

An `"f64"` parameter cannot be mixed with another parameter type, there are at most 2 `"f64"` parameters, and `result` is then `void` or `"f64"`. `"i32"`, `"pointer"`, `"buffer"`, and `"cstring"` are the integer class. They may be mixed with each other, there are at most 4, and `result` is then `void`, `"i32"`, `"pointer"`, or `"cstring"`. A `void`, `"i32"`, `"pointer"`, or `"cstring"` result with no parameters is allowed.

Any other shape throws `TypeError` with `The function type is not supported.` These checks run before the library is opened.

### Library loading

The permission check runs after those symbol checks and before the library is opened. A path containing `/` or `\` uses the path rules in Permissions. A path with no separator is allowed only when `ffi` is granted as a whole. The call then blocks while the operating system loads the library and resolves every symbol.

On Unix it is `dlopen` with `RTLD_NOW` and `RTLD_LOCAL`, then `dlsym` for each C name. A path that contains `/` or `\` is joined to the current directory when it is not already absolute, and that absolute path is passed to `dlopen`. A name with no separator is passed through and searched by the loader. The Mach-O leading underscore is not part of the C name.

On Windows a path with no separator is `LoadLibraryW` of that name as UTF-16, so the loader searches. A path that contains `/` or `\` is joined to the current directory when it is not already absolute, including a drive-relative path such as `C:name`, and that absolute path is passed to `LoadLibraryExW` with `LOAD_WITH_ALTERED_SEARCH_PATH`. The loader opens that file and does not search for another file of the same relative name. `GetProcAddress` resolves each name.

On any other operating system the load fails. If the load fails, or any symbol is missing, `dlopen` throws `Error` with `The library could not be opened.` and does not return a library. A partial library is not left open.

### Library symbols and arguments

The returned `Library` has `symbols`, one object. Each read returns that same object. `symbols` is a getter with no setter.

In strict mode, assigning it throws `TypeError` and leaves the value unchanged. A classic script continues with the value unchanged. The symbols object is not frozen. The library is not frozen.

Its own properties are host functions, named by the C names. A function's length is its parameter count. Calling one is not a construct call.

Fewer arguments than the length throw `TypeError` with `Not enough arguments`. Extra arguments are ignored and are not converted.

An `"i32"` argument uses `ToInt32`, so `valueOf` runs. An `"f64"` argument uses `ToNumber`. If `ToInt32` or `ToNumber` throws, that exception propagates.

A `"pointer"` argument is `null`, a bigint primitive, or a number primitive. `null` and `0n` are the null pointer. A bigint must be an unsigned value that fits in a pointer. A number must be an integer from 0 through `Number.MAX_SAFE_INTEGER` that fits in a pointer. The call does not use `ToBigInt` or `ToNumber`, so a boxed bigint, a number object, and `undefined` are rejected.

- A `"buffer"` argument is a `BufferSource`: an `ArrayBuffer`, a `SharedArrayBuffer`, or a view, including a view with a byte offset. A detached buffer throws `TypeError` with `The buffer is detached.`
- Any other value throws `TypeError` with `The data must be a BufferSource.`
- A buffer longer than 2147483647 bytes throws `The buffer is too large.`
- The pointer passed to C addresses those bytes. A zero-length buffer may have a null data pointer, and that pointer is what is passed. The length is not implied; the caller passes it as a separate `"i32"` when the C function needs it.

A `"cstring"` argument is a string primitive. The call does not use `ToString`. Any other value throws `TypeError` with `The string must be a string.` A string containing a null character throws `TypeError` with `The string must not contain a null character.` The pointer passed to C addresses that string as UTF-8 with a trailing NUL. A conversion that fails without an exception throws `TypeError` with `The argument could not be converted.`

A buffer or C-string pointer is valid only for that synchronous call. The C function must not retain it and must not call back into JavaScript. Bytes written into a buffer are visible in the JavaScript buffer when the call returns.

Results convert as follows:

- A `void` result is `undefined`.
- An `"i32"` or `"f64"` result is a number. An `"i32"` result is the low 32 bits, read as a signed integer.
- A `"pointer"` result is a bigint. The null pointer is `0n`, not JavaScript `null`.
- A `"cstring"` result reads bytes until NUL, at most 1048576 bytes, and returns a string. Invalid UTF-8 becomes U+FFFD. A null pointer returns JavaScript `null`. If no NUL appears within 1048576 bytes, the call throws `Error` with `The result is not a C string.` An invalid native pointer has undefined behavior and may crash the process.

There is no `libffi`. An `"f64"` call uses one homogeneous `extern "C"` function of that shape: `() -> void`, `() -> f64`, `(f64) -> f64`, `(f64, f64) -> f64`, `(f64) -> void`, or `(f64, f64) -> void`.

An integer-class call passes each argument in a pointer-sized integer register and passes only the declared arguments. An `"i32"` argument is zero-extended into that register. On the five targets in Platforms, a callee compiled for `int` reads the low 32 bits, and an `int` result is those low 32 bits of the return register. Every combination of up to 4 integer-class parameters with a `void`, `"i32"`, `"pointer"`, or `"cstring"` result is supported, including a result with no parameters.

`close()` has length 0. It unloads the library. On Unix that is `dlclose`. On Windows it is `FreeLibrary`.

If the operating system refuses to unload, the library still stays closed to JavaScript. A second `close` throws `Error` with `The library is closed.` A call after `close` throws `Error` with `The library is closed.` `symbols`, `close`, and a symbol call throw `TypeError` with `illegal invocation` when the receiver or the function is not the library's.

Dropping the `Library` unloads it. The `Library` must stay reachable while a symbol function runs. An open library does not keep the process alive. Realm shutdown unloads every library that is still open.

## Modules

Every static import, dynamic `import()`, `import defer`, `import.defer()`, `import.source()`, and entry path goes through `oxc_resolver`, then, for TypeScript, through the type erasure below. The loader does not invoke `tsc` or the oxc CLI.

`import.meta.url` is the absolute `file:` URL of the source file that was resolved, including a `.ts` or `.mts` URL. A fragment on the specifier stays on that URL. `import.meta.filename` and `import.meta.dirname` omit the fragment.

`import.meta.filename` is the file-system path of that URL, and `import.meta.dirname` is the directory of that path. `dirname` has no trailing separator except when the file is at a root. A module URL that is not `file:` omits both properties.

`import.meta.resolve(specifier)` resolves `specifier` with that same loader, relative to this module, and returns the absolute `file:` URL. A fragment on `specifier` stays on the returned URL. The function's name is `resolve`, its length is 1, and it is not a constructor. It converts each argument with `ToString`.

A second argument is the parent module's `file:` URL. Omitting it, or passing `undefined`, uses the module that created the function, including when `resolve` was destructured.

A `file:` specifier is normalized to an absolute `file:` URL and does not require the file to exist. Any other specifier that does not resolve to a module file throws `TypeError` with the same message as a failed import.

Resolution options:

- Conditions are `import` and `default`. The `types` and `require` conditions are not used, so a resolver result is never a `.d.ts` or a CommonJS entry chosen by `require`.
- Extensions searched are `.ts`, `.mts`, `.js`, `.mjs`, `.json`, and `.wasm`.
- `extensionAlias` maps a `.js` specifier to `.ts` then `.js`, and a `.mjs` specifier to `.mts` then `.mjs`. `import "./foo.js"` loads `foo.ts` when that file exists.
- `tsconfig.json` discovery, `extends`, project references, `baseUrl`, and `paths` are oxc_resolver's. `compilerOptions.target`, `module`, `jsx`, and `strict` do not change loading.
- A bare specifier resolves through `package.json` `"imports"` and `"exports"` when oxc_resolver finds a file. Nothing is downloaded. `node:` throws `TypeError`. A result whose module type is CommonJS, an addon, or a declaration file throws `TypeError`.
- JSON, text, and bytes modules load with `with { type: "json" }`, `with { type: "text" }`, and `with { type: "bytes" }`. A `.wasm` evaluation import is linked as described below.
- An evaluation import reads a file only when every resolved form is `.js`, `.mjs`, `.cjs`, `.ts`, `.mts`, or `.wasm`, or when every form is `.json` and the import uses `{ type: "json" }`. The forms are the path the loader resolved and the canonical path when the file or its parent exists. A symlink is included.

  A target with another extension is not read, and the import throws `TypeError` with `<path> must be imported with { type: "text" } or { type: "bytes" }`. That `<path>` is the path the importer named, not the canonical target of a symlink. `.d.ts` and `.d.mts` throw `TypeError` with `cannot execute declaration file <path>` and are not read.

### WebAssembly modules

The loader loads `.wasm` as an ES module, in two forms: a direct import and `import source`.

A direct import instantiates the module and exposes its exports:

```js
import { add } from "./add.wasm";
```

`await import("./add.wasm")` does the same. The namespace follows the WebAssembly ES module integration. A function export is a JavaScript function. A memory export is a `WebAssembly.Memory`. A table export is a `WebAssembly.Table`. A global export is the value it holds.

`import defer * as ns from "./add.wasm"` compiles and links that module. `new WebAssembly.Instance`, and evaluation of the Wasm module's own imports, run on the first observation of `ns`.

Imports declared inside the Wasm module are specifiers. The loader resolves each one relative to the `.wasm` file with `oxc_resolver`, evaluates that module, and passes its exports as the import object. The target may be JavaScript, TypeScript, or another `.wasm` module. A missing export or a type mismatch fails instantiation and rejects the module graph.

A source-phase import compiles the bytes and does not instantiate them:

```js
import source mod from "./add.wasm";
// mod instanceof WebAssembly.Module
```

The Wasm module's own imports are not evaluated for a source-phase import. `WebAssembly.instantiate` is how that `Module` is instantiated later. `WebAssembly.namespaceInstance(namespace)` returns the `WebAssembly.Instance` for a WebAssembly module namespace. Any other value throws `TypeError`. oxc parses `import source` and leaves it in the graph.

A source-phase import of JavaScript or TypeScript returns a `ModuleSource`. That constructor is not a global. The object's prototype chain includes `%AbstractModuleSource%.prototype`, the same prototype `WebAssembly.Module` uses. The file is fetched and parsed. Its imports are not loaded or evaluated.

```js
import source worker from "./worker.ts";
const w = new Worker(worker);
```

`import.source("./worker.ts")` does the same. Repeated source-phase imports of one URL in one module-map generation return that same object. A `--watch-hmr` reload returns a new object for that URL when that module is re-evaluated, and returns the same object when it is not.

`ModuleSource` is structured-cloneable: a clone in another realm is a `ModuleSource` for that URL. `import(moduleSource)` does not evaluate the source: V8 converts the specifier to a string before the host callback.

`new Worker(moduleSource)` infers `{ type: "module" }`. `{ type: "classic" }` throws `TypeError`. A `WebAssembly.Module` is not a worker script.

A source-phase import of a JSON, text, or bytes module throws `TypeError`.

The pinned `v8` must report the module request phase to the host resolver. Invalid Wasm bytes reject evaluation. Dedicated workers use this same loader.

### Text and bytes modules

`import value from "./file" with { type: "text" }` and `import(url, { with: { type: "text" } })` load any file as a synthetic module whose default export is a string. The bytes are decoded as UTF-8. An invalid sequence becomes U+FFFD. A leading byte order mark stays in the string as U+FEFF. The file stays raw source, so `.js`, `.ts`, `.json`, `.wasm`, and extension-less files are left unparsed.

`import value from "./file" with { type: "bytes" }` and `import(url, { with: { type: "bytes" } })` load any file as a synthetic module whose default export is a `Uint8Array` of the raw bytes. `value.buffer` is an immutable `ArrayBuffer`: `immutable` is true, `resizable` is false, and the buffer stays attached. `resize`, `transfer`, `transferToImmutable`, and a write through the view throw `TypeError`. An empty file is a zero-length view.

The string or `Uint8Array` is created when the module evaluates. The only export is `default`, so a named import fails to link. `import source` of a text or bytes module throws `TypeError`. Dedicated workers use this loader.

`ArrayBuffer.prototype.immutable`, `transferToImmutable`, and `sliceToImmutable` are part of the realm. `immutable` is false on an ordinary buffer. `transferToImmutable` detaches its receiver and returns an immutable buffer. `sliceToImmutable` returns an immutable copy of a byte range and leaves its receiver attached.

#### Import type attributes

The `type` attribute is what selects the record. `file.wasm` or `file.json` with `{ type: "text" }` or `{ type: "bytes" }` is that synthetic module. A `.json` file imported without `{ type: "json" }` throws.

- `{ type: "json" }` on a file whose extension is not `.json` loads that file as JavaScript or TypeScript, except a `.wasm` file, which stays a WebAssembly module.
- An unrecognized `type` on JavaScript or TypeScript, such as `"css"` or `"javascript"`, leaves the module as a script.
- A `.txt` file, an extension-less file, and any other file that is not a JavaScript, TypeScript, JSON, or WebAssembly module needs `{ type: "text" }` or `{ type: "bytes" }`.
- The extension comparison is case-sensitive, so `.JSON` is not a `.json` module.

#### Symlinked imports

A symlink is an evaluation import only when the lexical path and the canonical target are the same kind of module. Otherwise the file is not read, and the import throws the same `TypeError` as above.

#### Recorded module graphs

A text, bytes, or json import of a file in a recorded module graph is not a read check when that file is inside the entry's directory. The entry graph is recorded before the entry evaluates, and again before a hot reload evaluates, by the same walk Packaging uses: static imports and exports, including `import defer` and `import source`, and `import()`, `import.defer()`, and `import.source()` when the argument is one concrete specifier. A static import that does not resolve is left out, and the files that did resolve stay. A computed specifier does not add a file.

`--deny-read` does not apply to the files that are in a recorded graph, including when a later import of that same file uses a computed specifier.

Before a module worker evaluates, that worker's graph is recorded the same way and added to the files already recorded. A hot reload records the entry again and keeps those worker graphs. A classic worker does not add a graph.

A file in a recorded graph is checked again when it is opened:

- The opened file must still be one of those files and inside the entry's directory.
- A file outside that directory is a read check, including a symlink whose target is outside it.
- A different file, including one reached by swapping a symlink, is a read check, and a missing grant throws `NotCapable` without reading it.

#### Read checks by import kind

A text, bytes, or json import of a file outside those graphs requires read before the module cache and before the read, including `{ type: "json" }` on a file that is then parsed as a script. A missing grant throws `NotCapable` and the file is not read. That denial names the path the importer named.

A JavaScript, TypeScript, or WebAssembly evaluation import is not a read check when every resolved form is that kind of file.

#### Module map keys

The module map key is the resolved URL, the module type, and a generation. A fragment is part of that URL, so `./mod.js` and `./mod.js#1` are different records of the same file.

JavaScript, TypeScript, and a Wasm evaluation import share one record. `"text"`, `"bytes"`, and `"json"` are separate records of the same URL.

A failed load leaves its key empty, so after an import that failed for lack of a `type` attribute, a later import with the attribute can succeed, and a later import without it fails again. The same URL, type, and generation reuse one module record, and a repeated bytes import in that generation is the same `Uint8Array`.

#### Module generations and reloading

`yuzuko run`, `yuzuko test`, `yuzuko repl`, and a dedicated worker stay on generation 0.

`yuzuko run --watch-hmr` re-evaluates a module when its file changes, or when it statically imports a module that is re-evaluated, including `import source` and `import defer`. Those importers are new module records. A dependency whose file did not change, and that does not statically import a re-evaluated module, stays the record that already ran. `import.meta.url` and the script origin stay the canonical `file:` URL.

Each re-evaluated specifier is compiled at the next generation. After that graph evaluates, module records, synthetic sources, and source-phase objects from earlier generations of those specifiers are dropped. A module that was not re-evaluated stays in the map, including one the new graph no longer imports.

A compile or link failure drops only the new generation and leaves the previous graph in place. `--watch` starts a new isolate, and that isolate's module map dies with it. See CLI.

### Deferred evaluation

`import defer` fetches and links the module with the rest of the graph. The module body runs when code first observes the deferred namespace. The static form is `import defer * as ns from "./mod.ts"`. `import defer from "./mod.ts"` is an ordinary default import whose local name is `defer`. `import defer { x } from "./mod.ts"` and `import defer name from "./mod.ts"` are syntax errors.

A string key other than `"then"` observes the namespace through `[[Get]]`, `[[GetOwnProperty]]`, `[[HasProperty]]`, `[[DefineOwnProperty]]`, and `[[Delete]]`. `[[OwnPropertyKeys]]` observes it for every key, so `Object.keys`, `Object.getOwnPropertySymbols`, `Object.isFrozen`, and `Object.isSealed` evaluate the module.

Reading `"then"` or a symbol, including `Symbol.toStringTag`, leaves the module unevaluated. `ns[Symbol.toStringTag]` is `"Deferred Module"` before and after evaluation. `Object.prototype.toString` reports `[object Deferred Module]`.

`ns.then` is `undefined`, including when the module exports `then`. The deferred namespace omits that name, so `"then" in ns` is false before and after evaluation, and reading it leaves the module unevaluated. After another observation evaluates the module, `ns.then` stays `undefined`.

A deferred namespace and the ordinary namespace of the same module are different objects. Repeated `import defer` of one module share one deferred namespace. An ordinary import evaluates the module once, and the deferred namespace then reads that same module state.

A module with top-level await, and the modules its evaluation needs, runs while the importer is evaluated. A synchronous module reached only through `import defer` stays unevaluated until observation. `import.defer(specifier)` fulfills with the deferred namespace after asynchronous dependencies settle, and rejects when one of those dependencies throws.

A parse error, a link error, or a missing module fails the importer immediately. An evaluation error is thrown by the observation, and a later observation throws that same error.

JSON still requires `with { type: "json" }`. The text is parsed when the deferred namespace is observed. Text and bytes still require `with { type: "text" }` and `with { type: "bytes" }`. The string or `Uint8Array` is created when that namespace is observed. `import.defer(specifier, { with })` accepts the same import attributes as `import()`. Dedicated workers use this same loader.

### Loading a dynamic import

`import()`, `import.defer()`, and `import.source()` read the files of the graph they load, and erase TypeScript, without blocking the event loop. The runtime resolves, checks, and compiles each module on the realm's thread, and evaluates the graph there once all of it is loaded. A WebAssembly module of more than 65536 bytes that `import()` or `import.defer()` evaluates is compiled without blocking the event loop, unless it names a `wasm:js-string` or `wasm:js/string-constants` import. Calls complete in the order they were made, so a later call does not evaluate before an earlier one.

A call whose graph is already loaded, with no earlier call waiting, evaluates before the call returns. The entry's static graph is read before the entry evaluates, on the realm's thread.

### TypeScript erasure

TypeScript source (`.ts`, `.mts`) is parsed with oxc, and its types are replaced with spaces before V8 compiles the module. Line terminators stay, and each other erased UTF-16 code unit becomes one space. Every remaining token keeps its line and column, so an exception stack names the position in the `.ts` file without a source map. JavaScript syntax is not downleveled. `.tsx` fails to load.

Erasure removes:

- Type annotations, type parameters, type arguments, `as`, `satisfies`, `!`, `?` on a parameter or a class member, and a `this` parameter.
- `interface`, `type`, every `declare` declaration, overload signatures, index signatures, and abstract members.
- `abstract`, `implements`, `public`, `private`, `protected`, `readonly`, and `override`.
- `import type`, `export type`, and a specifier marked `type`.
- A namespace that contains only types.

A `;` takes the place of one erased character where the next line would otherwise continue the previous one. When the type parameters or the return type of an arrow function span lines, its `(` or `)` moves to the other side of that type. No other character changes.

An import without `type` stays, even when only types use it. Importing a type by name without `type` then fails to link, because the target does not export that name. `import { type A } from "./a.ts"` still loads `./a.ts`, and `import type { A } from "./a.ts"` does not. Import specifiers are left unchanged, including a `.ts` extension.

### Transforming TypeScript syntax

Syntax that has runtime code cannot be erased. A module that contains it fails to load with a message that names the path, line, column, and syntax, and `--transform-types`. That syntax is:

- `enum` and `const enum`
- A namespace that contains a value
- A parameter property
- An import alias, `import A = B.C`
- An angle-bracket type assertion, `<T>value`

`--transform-types` accepts that syntax through oxc's TypeScript transform. It is a flag of `yuzuko run`, `yuzuko test`, `yuzuko repl`, and `yuzuko package`, and `flags` in `yuzuko.json` accepts it. It covers every module of the process, including dynamic imports and dedicated workers. Only a module that contains the syntax is printed again, and an exception stack names the line and column of the printed code there. Every other module is erased in place. `import a = require("a")` and `export =` fail with and without the flag.

Erasure is cached in memory for the process, keyed by path, modified time, and length. The loader does not write a `.js` file next to the source.

A parse failure rejects module evaluation with the source path. Dynamic `import()` and workers use this same loader.

## Console

`console` prints with one inspector. `log`, `info`, `debug`, `warn`, `error`, `trace`, `assert`, `dir`, `dirxml`, `table`, `group`, `groupCollapsed`, and the values after a `timeLog` label use it. `time`, `timeEnd`, `count`, `countReset`, and the `timeLog` label still use `ToString`. A throwing label conversion is rethrown.

A line is dropped when standard output or standard error does not accept it, as when the reader of a pipe has exited. The program continues.

`console.group()` with no arguments prints `console.group`.

`console.timeStamp(label)` prints `timeStamp @ {milliseconds} ms` when the label is omitted, and `timeStamp: {label} @ {milliseconds} ms` when it is present. The milliseconds are `performance.now()`, printed with three digits after the decimal point. Further arguments are ignored. The label uses `ToString`, and a throw is rethrown.

The inspector prints the contents of an object as text. `console` writes that text with no color. It does not call a user inspection hook. A non-enumerable symbol property is omitted, including `Symbol.iterator`, `Symbol.toStringTag`, and `Symbol.species` when they are methods or accessors. An enumerable symbol key is printed. In a value position a symbol description that is not an identifier is quoted, as `Symbol("a b")`. As a property key the same description stays unquoted, as `Symbol(a b)`.

A subclass prints under its own constructor name. That name is chosen by calling `Function.prototype[Symbol.hasInstance]`, captured when the realm is installed, with that constructor as `this`. A replaced `Symbol.hasInstance` is not consulted. The walk still uses the constructor's current `prototype`.

The printer reads fields through the ordinary getters, so a subclass of `Array`, `Map`, `Error`, `URL`, `Headers`, or `URLSearchParams` still prints. `class MyArray extends Array` with two elements prints `MyArray(2) [ 1, 2 ]`.

Depth is 4. A plain object nested deeper than that prints as `[Name]`, such as `[Object]`. An empty object or empty array at that depth still prints `{}` or `[]`. A null prototype with no constructor prints `[Object: null prototype]`.

`compact` is 3 and `breakLength` is 80. Line breaking uses UTF-16 length. Array columns use display width.

- An array or typed array shows at most 100 elements and then `... N more items`.
- A `Map` or `Set` shows at most 100 entries.
- A string nested inside a value is cut after 10000 UTF-16 code units with `... N more characters`.

A string passed directly to `console.log` is written raw, without quotes and without that cut. The REPL quotes a string completion.

Nested strings use the first of `"`, `'`, and `` ` `` that the string does not contain. That quote and `\` are escaped. U+0008, U+000C, U+000A, U+000D, U+0009, and U+000B print as `\b`, `\f`, `\n`, `\r`, `\t`, and `\v`. Other controls through U+001F, and U+007F through U+009F, print as `\xHH`. U+2028 is left unchanged.

An own accessor prints `[Getter]`, `[Setter]`, or `[Getter/Setter]` and is not called, including when that accessor shadows a host attribute. A getter that is not an own property runs when that field is requested, which is how `DataView`, `URL`, a host attribute, and a getter on a user class read their values. `class OnlyGet { get a() { return 1 } }` prints `OnlyGet { a: 1 }`.

A setter without a getter prints `[Setter]`. When that getter throws, the printer keeps going and prints `[Getter]` or `[Getter/Setter]`. A prototype object does not run its accessors, so `AbortController.prototype` prints `signal` as `[Getter]` and prints under that constructor name.

A throwing `Symbol.toStringTag` is omitted. An ordinary object prints its own enumerable properties. Inherited data properties stay hidden.

A host class instance prints the attributes of the nearest built-in interface on its prototype chain. `AbortController` prints `signal`. `AbortSignal` prints `aborted`, `reason`, and `onabort`. `new AbortController()` prints:

```
AbortController {
  signal: AbortSignal { aborted: false, reason: undefined, onabort: null }
}
```

### Printing host objects

`Event` prints `bubbles`, `cancelable`, `composed`, `currentTarget`, `defaultPrevented`, `eventPhase`, `srcElement`, `target`, `returnValue`, `timeStamp`, and `type`.

- `CustomEvent` adds `detail`.
- `MessageEvent` adds `data`, `origin`, `lastEventId`, `source`, and `ports`.
- `ErrorEvent` adds `message`, `filename`, `lineno`, `colno`, and `error`.
- `CloseEvent` adds `wasClean`, `code`, and `reason`.
- `ProgressEvent` adds `lengthComputable`, `loaded`, and `total`.
- `PromiseRejectionEvent` adds `promise` and `reason`.

Getters on a host prototype between the instance and that interface follow those attributes, which is how `PointerEvent` prints `clientX` and `pointerId`, and how `TouchEvent` prints `touches`, `changedTouches`, and `altKey`.

- `File` prints `name`, `lastModified`, `size`, and `type`.
- `Blob` prints `size` and `type`.
- `Request` prints `bodyUsed`, `headers`, `method`, `redirect`, `url`, `cache`, `duplex`, `signal`, and `body`.
- `Response` prints `body`, `bodyUsed`, `headers`, `ok`, `redirected`, `status`, `statusText`, `url`, and `type`.

- `TextEncoder` prints `encoding`.
- `TextDecoder` prints `encoding`, `fatal`, and `ignoreBOM`.
- `Performance` prints `timeOrigin`.
- `PerformanceEntry` prints `name`, `entryType`, `startTime`, `duration`, `id`, and `navigationId`.

`PerformanceMark` and `PerformanceMeasure` add `detail`. `ImageData` prints `data`, `width`, `height`, `pixelFormat`, and `colorSpace`. `ReadableStream` and `WritableStream` print `locked`.

The same rule lists the attributes of `TextEncoderStream`, `TextDecoderStream`, `TransformStream`, `CompressionStream`, `DecompressionStream`, stream readers, writers, and controllers, `MessageChannel`, `MessagePort`, `FileReader`, `Worker`, `WebSocket`, `WebSocketStream`, `EventSource`, `DOMPoint`, `DOMRect`, `DOMQuad`, and `DOMMatrix`. An attribute this runtime does not implement is omitted.

A known interface omits every other own property, so an own field on an `AbortController` stays hidden, and a data field added by a subclass stays hidden. A getter on a subclass prototype is printed after those attributes. The subclass still prints under its own constructor name. A known interface still prints its attributes when a plain object at that depth would print `[Name]`.

When a controller is its own abort reason (`controller.abort(controller)`), the printer uses the circular marker.

### Printing own properties

A host class outside that list, such as `Yuzuko.Window`, prints the getters on its host prototypes, parent before child, and then its own enumerable properties. `EventTarget` has no attributes, so an own property prints, as `EventTarget { a: 1 }`. Methods stay hidden.

Non-enumerable names stay hidden except `cause` on an error and `errors` on an `AggregateError` when that value is an array. Those two are wrapped in brackets when they are not enumerable, as `[cause]:` and `[errors]:`.

The first repeated object is `<ref *1>` where it is expanded and `[Circular *1]` where it appears again. Later identities continue from that count. A revoked proxy throws `TypeError` with the message `Cannot inspect a proxy that has been revoked.` A live proxy prints its target.

### Format specifiers

The first argument is a format string only when it is a string primitive and another argument follows.

- `%s` is `ToString` and rethrows.
- `%d` and `%i` are `ToNumber` truncated toward zero, so `{ valueOf() { return 3.9 } }` prints `3` and `"10px"` prints `NaN`.
- `%f` is `ToNumber`. A symbol prints `NaN` for `%d`, `%i`, and `%f`.
- `%o` and `%O` inspect.
- `%j` is `JSON.stringify`.

With `%j`, a circular structure prints `[Circular]`. `undefined`, a function, or a symbol leaves the characters `%j` and still consumes the argument.

- `%c` consumes its argument and prints nothing.
- `%%` prints `%`.
- A trailing `%` stays.

An unknown specifier such as `%q` stays and does not consume an argument. A specifier with no argument left stays.

Further arguments are separated by a space.

### URL and header printing

`URL` prints `href`, `origin`, `protocol`, `username`, `password`, `host`, `hostname`, `port`, `pathname`, `hash`, and `search`, including empty strings. `searchParams` and other own properties are omitted.

`Headers` prints entries sorted by UTF-16 code units, and duplicate names are joined with `, `. `URLSearchParams` prints pairs in insertion order as `"name" => "value"`. That text stays on one line when its UTF-16 length is at most 80, so `URLSearchParams { "a" => "1", "b" => "2" }` is one line. When it wraps, the closing `}` stays on the last pair's line.

A subclass of any of the three uses the subclass constructor name. A host `URL`, `Headers`, or `URLSearchParams` is recognized by its host brand. `Symbol.hasInstance` and the instance's prototype are not consulted. An impostor prints as an ordinary object.

A subclass that calls the host constructor still uses the subclass name. A null prototype still uses the record layout, and the name falls back to `URL`, `Headers`, or `URLSearchParams`.

### Primitive, array, and error printing

- A `BigInt` prints with an `n` suffix.
- `-0` prints as `-0`.
- An array puts spaces inside the brackets, as `[ 1, 2 ]`.
- A hole prints `<1 empty item>` or `<N empty items>`.

Integer indexes come first, in numeric order. Other keys keep insertion order.

An error is a native error or a host `DOMException`, `QuotaExceededError`, `WebSocketError`, or `WebTransportError`. `GPUPipelineError` is a `DOMException`. An error prints its stack, then any extra own properties.

`Symbol.hasInstance` and the prototype are not consulted. A value that only inherits `Error.prototype` prints as an ordinary object. Hiding `cause` uses the same check.

A `Promise`, `Map`, `Set`, typed array, `ArrayBuffer`, `DataView`, `Date`, `RegExp`, and function print in the shapes covered by the console tests. `WeakMap` and `WeakSet` print `<items unknown>`.

### Temporal value printing

A `Temporal.Instant`, `Temporal.ZonedDateTime`, `Temporal.PlainDate`, `Temporal.PlainTime`, `Temporal.PlainDateTime`, `Temporal.PlainYearMonth`, `Temporal.PlainMonthDay`, or `Temporal.Duration` prints as `ToString`, including a subclass.

- `Temporal.PlainDate.from("2020-01-02")` prints `2020-01-02`.
- `new Temporal.Duration()` prints `PT0S`.
- `Temporal.Duration.from({ hours: -1, minutes: -2 })` prints `-PT1H2M`.

Own properties stay hidden. The same value printed twice stays as two copies.

The brand is the `toString` captured from that constructor's prototype when the realm is installed. Calling it checks the internal slot, so `Symbol.hasInstance` and the instance's prototype are not consulted. A throw from a receiver without that slot is ignored.

When the brand matches and the instance has an own `toString` or a non-null prototype, `ToString` runs, so a replaced `toString` supplies the text. A non-primitive result continues to `valueOf`. A throw from that conversion is rethrown.

When the brand matches, the prototype is null, and there is no own `toString`, that captured text is printed. `Object.setPrototypeOf(Temporal.PlainDate.from("2020-01-02"), null)` prints `2020-01-02`.

`Temporal`, `Temporal.Now`, a Temporal prototype, and an object that only sets `Symbol.toStringTag` print as ordinary objects. A Temporal value nested past the depth limit still prints its `ToString` text.

## OpenTelemetry

The `otel` feature does not add a property of `Yuzuko`. While `OTEL_YUZUKO` enables export, the realm registers the OpenTelemetry JavaScript globals described below, on the main realm and in a dedicated worker. An `AudioWorklet` processor realm does not receive them. A build without `otel` does not register them.

Export is off unless `OTEL_YUZUKO` is `true`, `1`, or `yes`, compared as ASCII case-insensitive. Unset, empty, `false`, and `0` leave export off: nothing is exported, and those globals are not set, so a user-installed OpenTelemetry JavaScript SDK can register. Any other `OTEL_YUZUKO` value prints `OTEL_YUZUKO must be unset, empty, true, false, 1, 0, or yes.` and the process exits 1.

The variable is read once at process start. A later `Yuzuko.env.set` or `Yuzuko.env.delete` does not change it.

### Console export modes

`OTEL_YUZUKO_CONSOLE` chooses what the runtime `console` does with a line while export is on.

- `capture` is the default: the line is written as Console describes and is also exported.
- `replace` exports the line and does not write it.
- `ignore` writes the line and does not export it.

Any other value prints `OTEL_YUZUKO_CONSOLE must be capture, replace, or ignore.` and the process exits 1. The runtime `console` is the one installed with the realm. Replacing `console.log` later is not observed.

### Console log records

- `log`, `info`, `dir`, `dirxml`, `table`, `group`, `groupCollapsed`, `timeLog`, `count`, `timeEnd`, and `timeStamp` are severity INFO.
- `debug` is DEBUG.
- `warn`, a duplicate `time`, a missing `timeLog` or `timeEnd` timer, and a missing `countReset` are WARN.
- `error`, `trace`, and a failing `assert` are ERROR.

The log body is the line Console would write, including the `group` indent. `time` and `countReset` export only when they print.

A call whose only argument is a native error also sets `exception.type` to that error's constructor name, `exception.message` to its `message` string, and `exception.stacktrace` to its `stack` string. A getter that throws omits those three attributes, and the line is still emitted. Any other argument list does not set them. `console.trace` does not set them.

`ignore` does not export console lines. It still exports a permission audit and an error that fails the process.

### Registered OpenTelemetry globals

While export is on, the realm registers `Symbol.for("opentelemetry.js.api.1")` before user code runs. The value's `version` is `1.10.0`. `trace` is a tracer provider, `metrics` is a meter provider, `logs` is a logger provider, `context` is a context manager, and `propagation` is a text-map propagator.

`Symbol.for("io.opentelemetry.js.api.logs")` is a function that returns that logger provider when called with `1`. An installed `@opentelemetry/api` package uses the first global when its major version is 1 and its minor version is at most 10, and does not need `setGlobalTracerProvider`. `@opentelemetry/api` 1.10 reads `logs` from that global. `@opentelemetry/api-logs` calls the function.

A call to `setGlobalTracerProvider`, `setGlobalMeterProvider`, `setGlobalLoggerProvider`, or `setGlobalContextManager` after that registration does not replace the runtime provider. There is no `Yuzuko.telemetry`.

`SpanKind` is `INTERNAL` 0, `SERVER` 1, `CLIENT` 2, `PRODUCER` 3, and `CONSUMER` 4. `SpanStatusCode` is `UNSET` 0, `OK` 1, and `ERROR` 2.

### Tracers, meters and spans

`getTracer(name, version)` and `getMeter(name, version)` use that instrumentation scope. An empty name is `yuzuko`. The runtime's own spans, metrics, and logs use scope `yuzuko` and version `Yuzuko.version.yuzuko`.

`startSpan(name, options, context)` and `startActiveSpan` follow the `@opentelemetry/api` argument order: the function may be the second argument, or follow options, or follow options and a context. `startActiveSpan` returns the callback's result and does not end the span. `options.kind`, `options.startTime`, `options.attributes`, `options.links`, and `options.root` apply.

### OpenTelemetry timestamps

`startTime`, the time passed to `end`, an event, or `recordException`, and a log `timestamp` are epoch milliseconds, a `Date`, a `Temporal.Instant`, a `Temporal.ZonedDateTime`, or a `[seconds, nanoseconds]` pair. An instant or a zoned date-time calls the `epochNanoseconds` getter captured from that constructor's prototype when the realm is installed.

The getter checks the internal slot, so `Symbol.hasInstance` and the instance's prototype are not consulted. A throw from a receiver without that slot is ignored. A later replacement of that accessor is not observed, and an own `epochNanoseconds` on the instance is not read.

### Span attributes and methods

A span attribute is a string, a boolean, a finite number, a bigint clamped to the int64 range, or a homogeneous array of those. Other values are ignored.

`setAttribute`, `setAttributes`, `updateName`, `setStatus`, `addEvent`, and `addLink` change a recording span. `recordException` adds an `exception` event and does not set status. `end` ends it.

A non-recording span still has a trace id and a span id, `isRecording()` is false, and it is not exported. Its trace flags are `00`.

### Context propagation

`context.active`, `context.with`, and `context.bind` use the realm's continuation-preserved embedder data. `with` restores the previous context when the callback returns, including when it throws. An empty context stores `undefined`.

A promise reaction restores the continuation captured when that reaction was created, including `undefined`, so a context published immediately before the promise resolves does not stay active in the reaction. `setTimeout`, `setInterval`, and a dedicated worker's `requestAnimationFrame` capture the context at the call and restore it for the callback. Host timers do not.

`setValue` of a value whose `spanContext()` returns string `traceId` and `spanId` copies those onto the context, along with the sampled flag and `traceState`. The key `Symbol.for("OpenTelemetry Context Key SPAN")` is the span key.

Baggage is stored on a host symbol from V8's API symbol registry. `Symbol.for` does not return that symbol, and `Symbol.for("OpenTelemetry Baggage Key")` is not read.

### Propagator configuration

`OTEL_PROPAGATORS` is read once, and only while export is on.

- Unset or empty enables `tracecontext` and `baggage`.
- `none` enables neither.
- A comma-separated list may contain `tracecontext`, `baggage`, or both.

Any other name, including `b3` and `jaeger`, and `none` combined with another name, prints `OTEL_PROPAGATORS must be unset, empty, none, or a comma-separated list of tracecontext and baggage.` and the process exits 1.

`propagation.fields()` lists `traceparent` and `tracestate` when `tracecontext` is on, and `baggage` when `baggage` is on.

`inject` writes a W3C `traceparent` of `00-{traceId}-{spanId}-{flags}` and replaces an existing `traceparent` when `tracecontext` is on. `tracestate` and `baggage` are copied as strings when their propagator is on.

`extract` accepts a `traceparent` only when `tracecontext` is on and the value is exactly `00-`, 32 hex digits that are not all zero, `-`, 16 hex digits that are not all zero, `-`, and 2 hex digits. Hex may be either case. The sampled flag is the low bit.

`extract` stores the `baggage` header value, and `inject` writes that string, when `baggage` is on.

### Automatic fetch and server spans

A `fetch` of `http:` or `https:` starts one client span when `fetch` is called. The span name is the method. The kind is client. The parent is the active context at the call.

Attributes at start are `http.request.method`, `url.full`, `url.scheme`, `url.path`, and `url.query` when the URL has a query. The span ends when the response headers arrive, including a network error, and before the JavaScript promise resolves.

`http.status_code` is the status. Status 400 and above, and a network error, set span status ERROR.

`file:`, `data:`, and `blob:` are not traced. One `fetch` is one span, including redirects inside that call.

When `tracecontext` is on, the client span's `traceparent` and `tracestate` are set on the request before the first hop and replace a caller `traceparent`. Redirects keep that `traceparent`. When `tracecontext` is off, the caller's `traceparent` and `tracestate` stay as the caller set them.

`XMLHttpRequest`, `EventSource`, and `importScripts` are not traced.

`Yuzuko.listenHttp` starts one server span when the request is delivered to JavaScript. The span name is the method. The kind is server.

The parent is a valid incoming `traceparent` when `tracecontext` is on, otherwise the active context when the request is delivered, otherwise a new trace. The first `traceparent` and the first `tracestate` are kept, compared as header names without case.

Attributes at start are `http.request.method`, `url.full`, `url.scheme`, `url.path`, `url.query` when the target has a query, and `network.protocol.version` of `1.0`, `1.1`, or `2`. `url.scheme` is `https` when the listener was bound with `tls`, and `http` otherwise, including cleartext HTTP/2. `url.full` is `{scheme}://{address}:{port}{target}` using the bound address, with an IPv6 address in brackets. `http.route` is not set.

The span ends when `respond` has accepted the status, headers, and body and is about to write, or when the request is dropped without `respond`.

- `http.response.status_code` is set for `respond`.
- A status of 500 or above sets span status ERROR.
- A drop sets span status ERROR and `error.type` `dropped`.

The promise reaction for `await server.accept()` restores the context captured when that `await` began, including an empty context. A span started after the `await` is a child of that earlier context, or a new trace when the `await` had none. It is not a child of the server span. The server span is still exported under the parent above.

### Server, user, and runtime metrics

Server metrics use cumulative temporality.

`http.server.request.duration` is a histogram in seconds with boundaries `0.005`, `0.01`, `0.025`, `0.05`, `0.075`, `0.1`, `0.25`, `0.5`, `0.75`, `1`, `2.5`, `5`, `7.5`, and `10`. The duration starts when the request bytes have been read and ends at `respond` or drop.

`http.server.request.body.size` and `http.server.response.body.size` are histograms in bytes with boundaries `0`, `100`, `1000`, `10000`, `100000`, `1000000`, `10000000`, `100000000`, and `1000000000`. The response size is the `respond` body. A drop does not record a response size.

`http.server.active_requests` is a gauge. It increases when the request is delivered and decreases when the span ends.

Attributes are `http.request.method`, `url.scheme`, `network.protocol.version`, `server.address`, `server.port`, `http.response.status_code`, and `error.type` where they are set as described above. `http.server.active_requests` omits status, protocol version, and `error.type`. `server.address` is the bound address without brackets. `server.port` is the bound port.

User metrics are `createCounter`, `createUpDownCounter`, `createHistogram`, `createGauge`, `createObservableCounter`, `createObservableUpDownCounter`, and `createObservableGauge`.

- A counter ignores a negative, non-finite, or missing value.
- An up-down counter ignores a non-finite value and accepts a negative value.
- A gauge stores the last finite value.
- A histogram records a finite value, including a negative value, into explicit buckets.

The default boundaries are `0`, `5`, `10`, `25`, `50`, `75`, `100`, `250`, `500`, `750`, `1000`, `2500`, `5000`, `7500`, and `10000`. `advice.explicitBucketBoundaries` replaces them when it is a strictly increasing list of finite numbers. Otherwise the default is used. `description` and `unit` are the instrument options.

Observable callbacks stay on the realm that added them. They run on that realm's thread at the metric export interval and, for `yuzuko run`, `yuzuko test`, and a dedicated worker, once more before the realm is torn down. Sync instruments are exported on that same flush and on process exit even when no interval has fired.

Measurements are numbers. A bigint measurement is converted with `Number`.

When the metrics exporter is not `none`, that same flush records the V8 JS runtime metrics. `v8js.gc.duration` is a histogram in seconds with the same boundaries as `http.server.request.duration`, and `v8js.gc.type` is `minor` for a scavenge, `minor_mark_sweep` for V8's minor mark-sweep, `major` for mark-sweep-compact, `incremental` for incremental marking, and `weakcb` for weak callbacks.

`v8js.memory.heap.space.available_size`, `v8js.memory.heap.space.physical_size`, `v8js.memory.heap.space.size`, and `v8js.memory.heap.used` are up-down counters in bytes. Each point is the current size of one heap space, and `v8js.heap.space.name` is that space's V8 name, including `new_space`, `old_space`, `code_space`, `large_object_space`, `trusted_space`, and the other names V8 reports for this embed. `v8js.memory.heap.used` is `space_used_size`.

`v8js.resource.active` is a gauge in `{resource}`. `v8js.resource.type` `Timeout` counts referenced `setTimeout` and `setInterval` timers. A host timer and a timer passed to `unrefTimer` are not counted. `Immediate`, `TCPWrap`, `TCPServerWrap`, and `TTYWrap` are not reported.

The scope of these metrics is `yuzuko` at `Yuzuko.version.yuzuko`.

### Resource attributes

`OTEL_SERVICE_NAME` sets `service.name`. Otherwise `service.name` comes from `OTEL_RESOURCE_ATTRIBUTES`, otherwise `unknown_service`.

The resource also has `telemetry.sdk.name` `yuzuko`, `telemetry.sdk.language` `rust`, `telemetry.sdk.version` and `process.runtime.version` equal to `Yuzuko.version.yuzuko`, and `process.runtime.name` `yuzuko`. Those five are not replaced by `OTEL_RESOURCE_ATTRIBUTES`. Other keys in that variable are resource attributes.

The syntax is a comma-separated `key=value` list. A comma or equals sign in a value is escaped with a backslash.

### Trace sampling

`OTEL_TRACES_SAMPLER` is `always_on`, `always_off`, `traceidratio`, `parentbased_always_on`, `parentbased_always_off`, or `parentbased_traceidratio`. The default is `parentbased_always_on`. `OTEL_TRACES_SAMPLER_ARG` is the ratio in the closed range from 0 to 1 for a ratio sampler. The default ratio is 1.

The decision uses the last 8 bytes of the trace id as a big-endian integer. A parent-based sampler follows the parent's sampled flag when a parent exists. Any other sampler name, or a ratio outside that range, exits 1.

### OpenTelemetry exporters

`OTEL_TRACES_EXPORTER`, `OTEL_METRICS_EXPORTER`, and `OTEL_LOGS_EXPORTER` are `otlp`, `console`, or `none`. The default is `otlp`.

`OTEL_EXPORTER_OTLP_PROTOCOL` is `http/protobuf` by default, or `http/json`, or `console`. `console` selects the console exporter for every signal whose exporter is `otlp`. `grpc` and any other protocol print `The OpenTelemetry protocol is not supported.` and the process exits 1. Per-signal `OTEL_EXPORTER_OTLP_TRACES_PROTOCOL`, `OTEL_EXPORTER_OTLP_METRICS_PROTOCOL`, and `OTEL_EXPORTER_OTLP_LOGS_PROTOCOL` override that signal.

The endpoint defaults to `http://localhost:4318`. `OTEL_EXPORTER_OTLP_ENDPOINT` replaces it. The exporter connects to the addresses the endpoint host resolves to, in resolver order, and uses the first one that accepts, so `localhost` reaches a collector that listens on `127.0.0.1` when `::1` comes first.

A signal endpoint (`OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_METRICS_ENDPOINT`, `OTEL_EXPORTER_OTLP_LOGS_ENDPOINT`) is the full URL and is not given a suffix. Otherwise the runtime appends `/v1/traces`, `/v1/metrics`, or `/v1/logs`.

Headers are `OTEL_EXPORTER_OTLP_HEADERS` and the per-signal header variables, as `key=value` pairs separated by commas. A per-signal header replaces the same key.

The console exporter writes stderr when a span ends, when a log is emitted, and when metrics are flushed:

```text
SPAN {name} [{traceId}/{spanId}] {KIND} {milliseconds}ms
  parent: {spanId}
  scope: {name}@{version}
  {key}: {value}
LOG [{SEVERITY}] {rfc3339} {body}
  scope: yuzuko@{version}
  {key}: {value}
  trace: {traceId}/{spanId}
METRIC {name} {kind}
  value: {value}
  {key}: {value}
  scope: {name}@{version}
```

### Console exporter fields

- `KIND` is `INTERNAL`, `SERVER`, `CLIENT`, `PRODUCER`, or `CONSUMER`.
- `parent` is omitted when there is no parent.
- A log attribute line is omitted when the log has no attributes.
- A string array prints as `[a,b]`.

- `trace` is omitted when the log has no span.
- A histogram prints `count` and `sum` instead of one `value`.
- Milliseconds use three digits after the decimal point.

### OTLP HTTP export

OTLP HTTP uses `Content-Type: application/x-protobuf` or `application/json`. OTLP JSON encodes `traceId` and `spanId` as hexadecimal strings, 64-bit numbers as strings, and enum values as integers.

The exporter uses the runtime's own HTTP client. It does not use `fetch`, does not check the net permission, and does not prompt. A failed export is reported on stderr and does not fail the process.

### Export timing and limits

`OTEL_EXPORTER_OTLP_TIMEOUT` is the timeout in milliseconds. The default is 10000.

- `OTEL_BSP_SCHEDULE_DELAY` defaults to 5000, `OTEL_BSP_MAX_QUEUE_SIZE` to 2048, and `OTEL_BSP_MAX_EXPORT_BATCH_SIZE` to 512.
- `OTEL_BLRP_SCHEDULE_DELAY` defaults to 1000, with the same queue and batch defaults.
- `OTEL_METRIC_EXPORT_INTERVAL` defaults to 60000.

A set timeout, delay, interval, queue size, or batch size must be a positive integer. A set count or length limit must be a non-negative integer.

- `OTEL_SPAN_ATTRIBUTE_COUNT_LIMIT`, `OTEL_SPAN_EVENT_COUNT_LIMIT`, and `OTEL_SPAN_LINK_COUNT_LIMIT` default to 128.
- `OTEL_ATTRIBUTE_COUNT_LIMIT` is the default span-attribute limit and the log and metric attribute limit.
- `OTEL_ATTRIBUTE_VALUE_LENGTH_LIMIT` is unset, which means values are not truncated.
- `OTEL_EVENT_ATTRIBUTE_COUNT_LIMIT` and `OTEL_LINK_ATTRIBUTE_COUNT_LIMIT` default to the span attribute limit.

### Permission audit log

`YUZUKO_AUDIT_PERMISSIONS` is read on the first permission check and is not read again after `Yuzuko.env.set` or `Yuzuko.env.delete`. Unset or empty records nothing.

The exact value `otel` emits one log at severity INFO for each check, allowed or denied, while export is on and the logs exporter is not `none`. The body is `allow {name}` or `deny {name}` when the check has no value, and `allow {name} {value}` or `deny {name} {value}` otherwise.

`{name}` is `read`, `write`, `net`, `env`, `run`, or `ffi`. Attributes are `yuzuko.permission.type` and, when the value is not empty, `yuzuko.permission.value`.

The `otel` audit log uses the active context on that thread. After `await server.accept()` that context is the one the `await` captured.

### Permission audit file

Any other non-empty value is a file path. Each check appends one JSON object and a newline: `v` is the number `1`, `datetime` is UTC RFC 3339 with milliseconds, `permission` is the name, and `value` is the checked value or `null`. That file is written when export is off. A write error prints `Permission audit failed: {error}` and does not fail the check.

`YUZUKO_TRACE_PERMISSIONS=1` adds `yuzuko.permission.stack` and a JSON `stack` array. Any other value of that variable adds neither. A frame is `at {function} ({script}:{line}:{column})`, and the function name is `<anonymous>` when the frame has none. The stack is omitted on a thread that has no JavaScript scope.

`query` does not record a check. A later look at a descriptor that was already checked does not record another line.

### Error export and limitations

A rejected evaluation is exported at severity ERROR before the process fails. The body is the rejection text. When the reason is a native error, the log also has `exception.type`, `exception.message`, and `exception.stacktrace`. An unhandled rejection that fails the process is exported at severity ERROR with the body `unhandled rejection: {reasons}`. The host function that prints `reported error:` exports that same line at severity ERROR.

There is no gRPC exporter, no HTTP/2 transport for export, and no cron instrumentation. A dedicated worker copies the parent's trace context at `new Worker()` and publishes it before the worker script runs. A context that becomes active on the parent after that call is not copied. The user can pass `traceparent` in a message.

## CLI

```text
yuzuko run <entry.js|entry.ts> [arg...]
yuzuko run --watch [--no-clear-screen] <entry.js|entry.ts> [arg...]
yuzuko run --watch-hmr [--no-clear-screen] <entry.js|entry.ts> [arg...]
yuzuko test [<path>...] [--filter <substring>]
yuzuko package <entry.js|entry.ts> [--config <file>] [--output <path>]
yuzuko repl
yuzuko --v8-options
```

Permission flags, before the entry: `-A`, `--allow-all`, `--allow-read[=<path>...]` (`-R`), `--allow-write[=<path>...]` (`-W`), `--allow-net[=<host>...]` (`-N`), `--allow-env[=<name>...]` (`-E`), `--allow-run[=<command>...]`, `--allow-ffi[=<path>...]`, and the matching `--deny-*` flags. `--no-prompt` skips the question. The rules are in Permissions.

`--transform-types` is a flag of `run`, `test`, `package`, and `repl`. For `run` it belongs before the entry. See Transforming TypeScript syntax.

`yuzuko` with no command starts the same session as `yuzuko repl`. `console.log` prints. `Yuzuko` is present. `Yuzuko.test` is absent. A session that never constructs a window opens none. `yuzuko help`, `yuzuko --help`, and `yuzuko -h` print usage and do not start a session.

### Arguments and permission flags

`yuzuko run <entry> [arg...]` evaluates the entry module. Tokens after the entry become `Yuzuko.args`, including a token that starts with `-`. A token that starts with `-` before the entry is `--watch`, `--watch-hmr`, `--no-clear-screen`, `--transform-types`, a permission flag in Permissions, or a V8 flag. Any other one is an unknown flag and the process exits 2.

The policy is installed before the entry runs. When stdin is a terminal and `--no-prompt` is absent, a missing grant asks. Otherwise the call throws `NotCapable`.

`yuzuko repl` accepts only permission flags, `--transform-types`, and V8 flags. Any other argument prints `yuzuko repl` and exits 2. The session does not ask and does not read `yuzuko.json`.

### V8 flags

`yuzuko run`, `yuzuko test`, and `yuzuko repl` pass a flag they do not define to V8, as Node.js does. `yuzuko run --max-old-space-size=4096 game.ts` sets the old-space limit in MiB. V8 reads `-` and `_` in a name as the same character, and `--no-` turns a boolean flag off. A value follows `=`, not a space.

A flag V8 does not have is an unknown flag. The flags apply to the main realm and to every dedicated worker. A flag given here wins over `flags` in `yuzuko.json` and over the V8 flags this runtime sets itself. V8 flags are not stable between V8 versions, and one can disable a feature this runtime documents.

`yuzuko --v8-options` prints the flags of this V8 build with their defaults and exits 0. `yuzuko package` rejects V8 flags on the command line. A packaged application takes them from `flags`, and its own arguments are all `Yuzuko.args`.

### The `--` separator

`--` before the entry consumes that separator and takes the next token as the entry, including an entry whose name starts with `-`. One `--` placed immediately after the entry is discarded and is not an argument.

- `yuzuko run game.ts --fullscreen` records `["--fullscreen"]`.
- `yuzuko run game.ts -- --fullscreen` records the same array.
- `yuzuko run game.ts -- --` records `["--"]`.
- `yuzuko run -- script.ts -- x` records `["x"]`.
- `yuzuko run game.ts --watch` records `["--watch"]` and does not watch.

`yuzuko run` with no entry, including `yuzuko run --`, exits 2.

### Watch and hot reload

`yuzuko run --watch <entry> [arg...]` evaluates the entry and, when a watched file changes, starts a new isolate and a new realm. `yuzuko run --watch-hmr <entry> [arg...]` keeps the isolate and the realm and evaluates the next module graph there. The two flags cannot be combined. `--no-clear-screen` is valid only with one of them. Combining the flags, or passing `--no-clear-screen` alone, exits 2. A missing entry exits 2.

The watcher notes the entry and every module file the loader compiles, including a file whose compile fails. It does not walk `node_modules`. A new import is noticed when the file that imports it changes. A change waits for 200 ms of quiet. The event loop polls about every 50 ms while a watch flag is set. When stderr is a terminal, the screen clears before the next run unless `--no-clear-screen` is set. The sequence is `ESC [ H ESC [ 2 J ESC [ 3 J`.

An idle event loop does not exit the process. `--watch` prints `Watcher Process finished. Restarting on file change...` and waits outside that isolate. `--watch-hmr` waits in the same realm. The next quiet change starts the next run.

A compile or evaluation error is printed. `--watch` then prints `Watcher Process failed. Restarting on file change...` and waits. `--watch-hmr` prints `HMR failed to reload <path>.` When the new graph fails to compile or link, the previous graph keeps running.

When evaluation of a re-evaluated module throws, listeners, timers, and animation callbacks from the modules being re-evaluated are already removed, and a dedicated worker or GPU device those modules created is already gone. A window or `AudioContext` whose creating module was not re-evaluated stays, including audio nodes the failed evaluation added to a context that stayed. The new graph's generation stays current.

`Yuzuko.exit` ends the session with that status. Ctrl+C ends the process the same way as `yuzuko run` without a watch flag.

Status lines go to stderr. `--watch` prints `Watcher Process started.` and `Watcher Restarting! File change detected: <path>`. `--watch-hmr` prints `HMR Process started.` and, after a successful reload, `HMR Reloaded <path>.`

Own properties of `globalThis` survive `--watch-hmr`. A module is re-evaluated when its file changes or when it statically imports a re-evaluated module. A module that is not re-evaluated stays, and so does a `Yuzuko.Window` or `AudioContext` it created: the same object, its listeners, its animation callbacks, pointer lock, queued input, its accessible tree, and playback on that context.

Listeners, timers, and animation callbacks registered by a re-evaluated module are removed before it runs again, including ones on a window that stays. A dedicated worker or GPU device created by a re-evaluated module is terminated. One created by a module that stays is left.

Loaded fonts are cleared only when every previously evaluated module is re-evaluated. Files, sockets, signals, child processes, and host jobs are not tracked per module, so a hot reload leaves them in place, including ones a re-evaluated module opened. `--watch` drops every window and audio context by leaving the realm.

A window whose creating module is not re-evaluated keeps its size, position, fullscreen state, pointer lock, queued input, animation callbacks from that module, and accessible tree. Calling `attachAccessibleRoot` again on that window throws `AlreadyAttached`.

A running `AudioContext` from that module keeps its nodes, its buffers, its output device, and its clock. An `OfflineAudioContext` is left as it is. An `AudioWorklet` processor realm stays with its context.

A module that imports the changed file is re-evaluated with it. The module that creates the window stays unevaluated when it does not import the changed file, for example when the changed file is the one that imports the window module. A single file that calls `new Yuzuko.Window()` runs that call again when that file changes, because the creating module is the module that changed.

After the new graph is evaluated, a window or realtime `AudioContext` created by a re-evaluated module is closed when this evaluation did not create a replacement and it is not reachable from `globalThis` through own enumerable data properties of objects and arrays. That walk does not call getters and does not read values a function captured. At most 4096 objects are visited, and an object with more than 4096 own properties ends the walk; nothing is closed in that case. `globalThis.game = { win }` keeps `win`.

A window or context created by a module that was not re-evaluated stays even when that walk cannot see the module binding. A source `start()`ed by a re-evaluated module plays together with sources already connected in a context that stayed.

- `getContext("2d")` on a surface whose window stayed is the same context.
- `getContext("webgpu")` is the same context.
- `getContext("webgl")` and `getContext("webgl2")` are the same context.

A device created by a re-evaluated module is lost, and `configure` takes a new device. A device created by a module that stayed is still that device.

A changed module that is reached only by dynamic `import()` is re-evaluated, and the namespace from the previous `import()` is not updated. A failed first evaluation drops windows and realtime contexts from that attempt except ones left reachable from `globalThis`, because that generation's module records are discarded.

`--watch-hmr` re-evaluates modules. It does not patch source that is already running. There is no `import.meta.hot`.

### REPL evaluation

REPL chunks are not ES modules. See `docs/deviations.md`.

The prompt is `> `. Each complete chunk is evaluated, its completion value is printed with the console inspector, and queued microtasks and already-due macrotasks run before the next prompt. A string completion is quoted. A timer that schedules itself again with delay 0 runs once for that chunk and does not keep the prompt waiting.

`1 + 1` prints `2`. A TypeScript annotation is erased before evaluation, so `const labeled: number = 3` then `labeled` prints `3`. An `enum` is a syntax error without `--transform-types`. Top-level `await` prints the resolved value. `await import()` of a relative `.ts` file loads it the same way `yuzuko run` loads a module, from the current directory.

A thrown exception is reported and the next chunk still runs. EOF on an empty line exits 0. `Yuzuko.exit` ends the session with that status, and the completion value and an exception stack are not printed. A timer can call it while the prompt is waiting, except during a Windows pipe read, which blocks until the next line. See Process.

A completion is colored when stdout is a terminal. A non-empty `FORCE_COLOR` colors it when stdout is not a terminal. A non-empty `NO_COLOR` disables color when `FORCE_COLOR` is empty or absent. `console` prints uncolored text.

- A number, a bigint, and a boolean are yellow.
- `undefined` and an empty array hole are grey.
- `null` is bold.
- A string and a symbol are green.

- A date is magenta.
- A Temporal object is cyan.
- A regular expression is red.
- A function, `<ref *1>`, `[Circular *1]`, `[Getter]`, `[Setter]`, `[Getter/Setter]`, a collapsed object such as `[Object]`, `<pending>`, `<rejected>`, `<items unknown>`, `(detached)`, and `[Uint8Contents]` are cyan.

An identifier property name has no color. A syntax error and a thrown exception keep their text and are red.

An unclosed `(`, `{`, `[`, string, template literal, or block comment keeps the continuation prompt `... ` and is not evaluated. A trailing `.` that continues a member access does the same. A finished invalid chunk reports a syntax error, and the next chunk still runs.

### REPL line editing keys

On a terminal, the line editor uses the Node.js readline emacs bindings.

- Left and Right, or Ctrl-B and Ctrl-F, move one character.
- Up and Down, or Ctrl-P and Ctrl-N, recall chunks submitted in this session.
- Ctrl-A and Home move to the start of the current line.
- Ctrl-E and End move to the end of that line.
- Ctrl-Left and Escape then B move one word left.
- Ctrl-Right and Escape then F move one word right.
- Backspace deletes the character on the left.

- Ctrl-D and Delete delete the character on the right, and Ctrl-D on an empty buffer ends the session.
- Ctrl-U deletes back to the start of the line.
- Ctrl-K deletes through the end of the line.
- Ctrl-W deletes the word on the left.
- Escape then D deletes the word on the right.
- Ctrl-Y inserts the text last removed by Ctrl-U or Ctrl-K.
- Ctrl-L clears the screen and redraws the buffer.

History ends when the process exits.

### REPL completion

Tab completes names from this realm. `Ma` offers `Math`. `Math.` offers properties including `abs`. A binding created by an earlier chunk in the same session is offered. A name that does not exist is not invented.

### REPL input and the event loop

A pipe reads complete lines and treats EOF as the end of the session. While a Unix terminal or a Windows console waits for the next key, the event loop still runs. Timers, host tasks, and open windows keep receiving turns, so `requestAnimationFrame`, input, and drawing continue, and a key still interrupts that wait. A host job that has already finished runs before the editor blocks, and a job that finishes during the wait interrupts it.

The Windows console runs with virtual terminal input, so the keys above arrive as the same sequences a Unix terminal sends.

A Unix pipe also runs the loop while it waits for the next line. A Windows pipe blocks until the next line arrives.

### REPL input highlighting

The completion color switch also colors the input line. The cursor column counts the input characters and ignores color codes.

- A string or template is green.
- A number, a bigint, `true`, `false`, and `null` are yellow.
- A keyword is cyan.
- `undefined` and a comment are grey.
- `Infinity` and `NaN` are yellow.

- An identifier before `(` is intense blue.
- A regular expression is red.
- `from` is cyan only when a string literal follows it.

## Tests

Rust unit tests use `cargo test`. Script tests use `Yuzuko.test`. Web-platform behavior uses upstream WPT, also under `cargo test`. There is no `yuzuko wpt` subcommand. WPT is a test of this runtime, not a product command. WebGPU conformance uses the upstream WebGPU CTS, also under `cargo test`. There is no `yuzuko cts` subcommand. WebGL conformance uses the upstream Khronos WebGL tests, also under `cargo test`. There is no `yuzuko` subcommand for that suite.

### `Yuzuko.test`

`Yuzuko.test` is installed only when the process is `yuzuko test`. `yuzuko run` does not have it.

```js
Yuzuko.test("addition", () => {
  if (1 + 1 !== 2) throw new Error("bad sum");
});

Yuzuko.test("async decode", async () => {
  const bitmap = await createImageBitmap(blob);
  if (bitmap.width !== 2) throw new Error("width");
});

Yuzuko.test({
  name: "macos window",
  ignore: Yuzuko.build.os !== "darwin",
  fn() {},
});

Yuzuko.test.ignore("later", () => {});
Yuzuko.test.only("focus this", () => {});
```

The call forms are `(fn)` when the function has a name, `(name, fn)`, `(name, options, fn)`, and `(options)`. `options` is `{ name, fn, ignore, only, timeout, permissions }`. `fn` may be async and receives a `TestContext`. `t.step(name, fn)` registers a nested step. A nested `Yuzuko.test` call throws. Registration happens while the module evaluates, before any test runs.

`timeout` and `permissions` follow `Deno.test`:

- `timeout` is an integer number of milliseconds. A test that has not settled by then fails with `Test timed out after <timeout>ms.` A body that never yields is not interrupted.
- `permissions` is `"inherit"`, `"none"`, or an object with `read`, `write`, `net`, `env`, `run`, and `ffi`, each `true`, `false`, `"inherit"`, or an array of values. A kind the object leaves out is not granted. Asking for what the process lacks fails the test with `NotCapable`. A deny of the process stays.

Discovery follows `*_test.js`, `*.test.js`, `*_test.ts`, and `*.test.ts`. Each directory is visited once, including through a symlink to a directory, so a symlink cycle is not walked again. A directory that cannot be resolved is scanned without following its symlinks.

The test runner loads those files through the same oxc resolver and TypeScript erasure. Arguments are files or directories. `--filter` keeps tests whose names contain the substring.

The run installs the permission policy described in Permissions and does not ask. A missing grant throws `NotCapable`.

`--allow-all` grants every kind. `--allow-*` grants only the values it names. The runner does not apply `permissions` from `yuzuko.json`.

The runner evaluates one file at a time in one isolate, in registration order. A thrown exception or a rejected promise fails that test, and so does an uncaught exception reported while it runs. Ignored tests are reported and do not fail the run.

If any test sets `only`, the run executes only those tests and then exits 1, so a focused test cannot stay green.

The summary line is `ok | <passed> passed | <failed> failed | <ignored> ignored`. Exit status is 0 when every executed test passes and none set `only`. It is 1 when a test fails or any test set `only`.

`Yuzuko.exit` during evaluation or from a test function stops the run with that status, and the summary line is not printed.

A running realtime `AudioContext` keeps rendering while a test function runs and while its promise is pending. It does not keep the test from finishing: the runner stops rendering between tests and continues when the next test starts. An `ended` event or a worklet message that is still to come arrives during a later test.

There is no op or resource sanitizer. Those track a host-call layer this runtime does not have. The runner does fail a test that leaves a timer it started, or that produces an unhandled rejection after the test function settles.

`Yuzuko.build` is described in Process. `os` in the example above is `"darwin"`, `"linux"`, or `"windows"`.

`Yuzuko.__test` injects pointer, key, IME, wheel, focus, menu, tray, and gamepad input, and, when `accessibility` is enabled, assistive-technology actions. `yuzuko test` installs those members only when `YUZUKO_TEST_INPUT=1`. Without that variable they are absent. `yuzuko run` and `yuzuko repl` do not install them.

`YUZUKO_PRESENT_READBACK=1` installs `Yuzuko.__test.swapchainPixel` on `yuzuko run` and on `yuzuko test`. It returns the center pixel of that window's latest swapchain present, as RGBA unorm8, or `null` when that present was not copied.

Use `Yuzuko.test` for behavior WPT does not cover: `Window`, input mapping, IME event order, present, the canvas renderer fallback, the CLI, and timer and microtask order.

### WPT

Web APIs are tested with [web-platform-tests](https://github.com/web-platform-tests/wpt), upstream, not with copies of those tests.

`tests/wpt/suite` is a git submodule pinned to one upstream commit. Upgrading the pin is its own change, separate from a feature change. `tests/wpt/expectations/` holds one JSON file per top-level suite.

`cargo test -p yuzuko --test wpt` executes the enrolled testharness tests in a fresh realm per file. The runner loads upstream `testharness.js` and reports each subtest. It runs `.any.js` variants and testharness documents that do not need a layout engine.

A variant whose `promise_setup` rejects through `assert_implements_optional`, and whose subtests did not run, is omitted from the file result. Upstream `testharness.js` records that rejection as a harness error. Dedicated `.worker.js` files run in a worker.

Files that need a DOM node, CSS layout, or a WebView stay in the expectation file as `{"ignore": "text"}`. `text` is the reason.

A file the runner can execute may still skip on one host. A host is an operating system: `linux`, `macos`, or `windows`. A file that passes on some runs and misses on others for the same host is `flaky` instead of `ignore`. `flaky` uses the same shape.

Suites that need the network (`fetch`, and any test that loads an HTTP resource) use the WPT server from that cargo test. `url`, `encoding`, and the other enrolled directories that do not load an HTTP resource run without that server.

Expectation leaves use these values:

| Value | Meaning |
| --- | --- |
| `true` | Every subtest is expected to pass |
| `false` | The whole file is expected to fail |
| `{"expectedFailures": ["name"]}` | Those subtests fail. The rest pass |
| `{"ignore": "text"}` | Skip the file on every host. `text` is a non-empty reason. `YUZUKO_WPT_NO_IGNORE=1` runs it anyway |
| `{"ignore": {"reason": "text", "os": ["windows"]}}` | Skip on `windows`. `os` lists `linux`, `macos`, and `windows` in that order. One object is one reason |
| `{"expectedFailures": ["name"], "ignore": {"reason": "text", "os": ["windows"]}}` | Skip the file on `windows`. On the other hosts, those subtests fail and the rest pass |
| `{"flaky": "text"}` | Run the file on every host, up to three times, until the expectation matches. `text` is a non-empty reason |
| `{"expectedFailures": ["name"], "flaky": {"reason": "text", "os": ["macos"]}}` | On `macos`, retry until the expectation matches, at most three times. On the other hosts, run once. Those subtests fail and the rest pass |

#### WPT expectation values

`ignore` and `flaky` are one reason. A string covers every host. An object has `reason` and `os`. When `os` lists all three operating systems, write the reason string.

A file this runner always skips uses `{"ignore": "text"}`. A conditional `ignore` is only for a file the runner can execute, and the runner rejects it on a file that it always skips. `flaky` is also only for a file the runner can execute.

- The same host is not both `ignore` and `flaky`.
- An all-host `ignore` does not combine with `flaky` or `expectedFailures`.
- An all-host `flaky` does not combine with `ignore`.
- `false` is a whole-file failure and does not combine with `ignore` or `flaky`.

On a flaky host the runner tries the file up to three times and keeps the first attempt that matches the expectation. If none match, the last attempt fails the cargo test.

`YUZUKO_WPT_NO_IGNORE=1` runs ignored files and does not disable `flaky`. The cargo test fails when a result differs from the expectation, including a subtest that starts passing.

#### Updating WPT expectations

`YUZUKO_WPT_UPDATE=1 cargo test -p yuzuko --test wpt` rewrites the expectation files to the results just observed. It runs each file once.

- It keeps an all-host reason when the runner still skips the file.
- It keeps an `ignore` for a host that did not run.
- It keeps `flaky`.
- A whole-file failure is written as `false`.

`YUZUKO_WPT_NO_IGNORE=1` together with update records this host's result and drops the `ignore` that covered this host. The next run then passes.

Update expectations in the same change that changes the results.

A name in `expectedFailures` must fail on every host that runs the file. A file `ignore` skips the file before it runs.

The first runner is single-process and sequential, because V8 and winit stay on the main thread. Splitting suites across processes, one top-level directory each, can come later.

A change that adds or changes a web API enrolls the upstream directories for that API and runs them. Tests in those directories that need an absent host stay ignored in expectations. The `ignore` value says why.

The enrolled upstream directories are `url`, `encoding`, `hr-time`, `user-timing`, `performance-timeline`, `html/webappapis/atob`, `html/webappapis/timers`, `FileAPI`, `dom/events`, `wasm/jsapi`, `console`, constructor tests under `pointerevents` and `uievents` that do not need an element, `html/canvas` image and `createImageBitmap` tests that operate on blobs (plus the image fixtures those tests use), `html/canvas/offscreen` and the 2D context tests that do not need a displayed HTML canvas (run on the CPU renderer), `fetch`, `streams`, `compression`, `urlpattern`, `WebCryptoAPI`, `mimesniff`, `wasm/webapi`, `css/geometry`, `gamepad`, `clipboard-apis`, the `DataTransfer` string-store tests under `html/editing/dnd/datastore`, `screen-wake-lock`, `css/css-font-loading`, dedicated-worker tests that do not need a document, `webaudio`, and `webgl`.

`requestidlecallback` is enrolled with the main-global idle callbacks. `eventsource` and `websockets` are enrolled with those clients. `webtransport` is enrolled with `WebTransport`. `webcodecs` is enrolled with `VideoDecoder`, `AudioDecoder`, `VideoFrame`, `AudioData`, and `ImageDecoder`. The JPEG XL `ImageDecoder` documents are enrolled with that decoder.

`dom/abort` is enrolled with `AbortSignal`. `html/webappapis/microtask-queuing` and `html/webappapis/structured-clone` are enrolled with `queueMicrotask` and `structuredClone`. `imagebitmap-renderingcontext` is enrolled with `ImageBitmapRenderingContext`.

Files that need a document, a frame, or `requestAnimationFrame` on `globalThis` stay ignored or fail as recorded.

`webgl` is enrolled with `WebGLRenderingContext` and `WebGL2RenderingContext`. For that directory the runner provides `document.createElement("canvas")` as an `OffscreenCanvas`, and `getContext("experimental-webgl")` on that canvas selects the WebGL 1 context. The product global has no `document`, and `getContext` still accepts `"webgl"` and `"webgl2"`.

A file that needs an HTML image stays ignored. A reftest that presents the drawing buffer stays ignored. A script whose type is not a JavaScript MIME type, including a WebGL shader, is not evaluated.

Pixel comparisons for Canvas 2D use the CPU renderer. Unorm8 sRGB pixels that did not cross a color-space boundary match exactly. A conversion from that output into another color space may differ by one unorm8 code point. `putImageData` and `ImageBitmap` float16 samples may differ by one float16 ulp.

Where WPT has no reference, a `Yuzuko.test` golden image covers the case. The GPU renderer has a smoke test that one frame reaches a surface. Test both `YUZUKO_CANVAS=cpu` and the `"cpu"` fallback when the GPU is unavailable.

WebGPU tests may skip when `YUZUKO_SKIP_GPU=1` and no GPU is available. A skip is not a failure.

Event order, the key map, and the IME state machine are `Yuzuko.test` tests. Decoders also have golden files, corrupt input, and limit checks beside the WPT cases.

### WebGPU CTS

WebGPU is tested with the [WebGPU Conformance Test Suite](https://github.com/gpuweb/cts), upstream, not with copies of those tests.

`tests/webgpu/suite` is a git submodule pinned to one upstream commit. Upgrading the pin is its own change, separate from a feature change.

`tests/webgpu/expectations/` holds one JSON file per leading query component, the same way `tests/wpt/expectations/` holds one JSON file per top-level suite. `unittests.json` records cases whose names start with `unittests:`. `webgpu.json` records cases whose names start with `webgpu:`.

The WPT `webgpu` directory stays the empty placeholder from upstream web-platform-tests. These cases run from this pin.

The suite is TypeScript. From `tests/webgpu/suite`, `npm ci --ignore-scripts` and `npx grunt standalone` compile the standalone build into `out/`. That directory is not committed. `cargo test -p yuzuko --test webgpu_cts` loads `out/` in one yuzuko process and runs the enrolled queries. There is no `yuzuko cts` subcommand.

#### Enrolled WebGPU queries

`unittests:*` exercises the CTS harness and does not create a GPU device. The enrolled `webgpu:` queries cover validation and operation of buffers, samplers, textures, texture views, bind-group layouts, pipeline layouts, error scopes, query sets, shader modules, compute pipelines, queue writes and submits, including `writeTexture`, copy, `clearBuffer`, and vertex-buffer encoding, sampling, shader compilation info, vertex formats, device loss, labels, and the IDL constants, constructors, and object shape. They also cover bind-group creation, texture destruction, debug markers, beginning a render or compute pass, encoder state, draw and pipeline binding, render-pipeline primitive and depth-stencil state, buffer image copies, destroyed textures and query sets, adapter info and `requestAdapter`, `copyTextureToTexture`, zero-initialized textures, and canvas configuration, context creation, the current texture, and the preferred canvas format.

The compatibility queries are host checks for texture creation, cube-array views, depth bias clamp, and fragment color state. On Linux those cases are ignored: lavapipe in Mesa 21 does not meet the compatibility defaults, so `requestAdapter` with `featureLevel` `"compatibility"` resolves `null`.

Shader execution stays out except `webgpu:api,operation,compute,basic:memcpy:*`, `webgpu:api,operation,rendering,basic:clear:*`, and `webgpu:api,operation,rendering,basic:fullscreen_quad:*`. `large_dispatch`, `large_draw`, shader-language compatibility tests, and capability-limit sweeps stay out. The HTML canvas reftests stay out.

OffscreenCanvas readback is enrolled for `webgpu:web_platform,canvas,readbackFromWebGPUCanvas:offscreenCanvas,snapshot:*`, `drawTo2DCanvas:*`, `transferToImageBitmap_unconfigured_nonzero_size:*`, `transferToImageBitmap_zero_size:*`, and `transferToImageBitmap_huge_size:*`. Onscreen cases in those queries skip because there is no document. `onscreenCanvas,snapshot` and `onscreenCanvas,uploadToWebGL` stay out.

`YUZUKO_CTS_FILTER` runs one query in place of the enrolled queries, for example `YUZUKO_CTS_FILTER='webgpu:api,operation,buffers,map:*'`. An expectation file does not list queries.

The enrolled queries are:

- `unittests:*`
- `webgpu:api,validation,createSampler:*`
- `webgpu:api,validation,createTexture:*`
- `webgpu:api,validation,createView:*`
- `webgpu:api,validation,texture,destroy:*`
- `webgpu:api,validation,buffer,create:*`
- `webgpu:api,validation,buffer,destroy:*`
- `webgpu:api,validation,buffer,mapping:*`
- `webgpu:api,validation,createBindGroup:*`
- `webgpu:api,validation,createBindGroupLayout:*`
- `webgpu:api,validation,getBindGroupLayout:*`
- `webgpu:api,validation,createPipelineLayout:*`
- `webgpu:api,validation,error_scope:*`
- `webgpu:api,validation,debugMarker:*`
- `webgpu:api,validation,query_set,create:*`
- `webgpu:api,validation,query_set,destroy:*`
- `webgpu:api,validation,compute_pipeline:*`
- `webgpu:api,validation,shader_module,*`
- `webgpu:api,operation,shader_module,compilation_info:*`
- `webgpu:api,validation,queue,writeBuffer:*`
- `webgpu:api,validation,queue,writeTexture:*`
- `webgpu:api,validation,queue,submit:*`
- `webgpu:api,validation,queue,destroyed,buffer:*`
- `webgpu:api,validation,queue,destroyed,query_set:*`
- `webgpu:api,validation,queue,destroyed,texture:*`
- `webgpu:api,validation,encoding,beginComputePass:*`
- `webgpu:api,validation,encoding,beginRenderPass:*`
- `webgpu:api,validation,encoding,encoder_state:*`
- `webgpu:api,validation,encoding,cmds,copyBufferToBuffer:*`
- `webgpu:api,validation,encoding,cmds,clearBuffer:*`
- `webgpu:api,validation,encoding,cmds,debug:*`
- `webgpu:api,validation,encoding,cmds,setBindGroup:*`
- `webgpu:api,validation,encoding,cmds,render,draw:*`
- `webgpu:api,validation,encoding,cmds,render,setVertexBuffer:*`
- `webgpu:api,validation,encoding,cmds,render,setIndexBuffer:*`
- `webgpu:api,validation,encoding,cmds,render,setPipeline:*`
- `webgpu:api,validation,encoding,queries,begin_end:*`
- `webgpu:api,validation,render_pipeline,depth_stencil_state:*`
- `webgpu:api,validation,render_pipeline,primitive_state:*`
- `webgpu:api,validation,image_copy,buffer_related:*`
- `webgpu:api,operation,sampling,*`
- `webgpu:api,operation,buffers,map:*`
- `webgpu:api,operation,buffers,map_ArrayBuffer:*`
- `webgpu:api,operation,buffers,map_detach:*`
- `webgpu:api,operation,buffers,map_oom:*`
- `webgpu:api,operation,buffers,createBindGroup:*`
- `webgpu:api,operation,vertex_state,*`
- `webgpu:api,operation,command_buffer,copyBufferToBuffer:*`
- `webgpu:api,operation,command_buffer,clearBuffer:*`
- `webgpu:api,operation,command_buffer,basic:*`
- `webgpu:api,operation,onSubmittedWorkDone:*`
- `webgpu:api,operation,adapter,info:*`
- `webgpu:api,operation,adapter,requestAdapter:*`
- `webgpu:api,operation,pipeline,default_layout:*`
- `webgpu:api,operation,command_buffer,copyTextureToTexture:*`
- `webgpu:api,operation,resource_init,texture_zero:*`
- `webgpu:api,operation,device,*`
- `webgpu:api,operation,uncapturederror:*`
- `webgpu:api,operation,labels:*`
- `webgpu:api,operation,queue,writeBuffer:*`
- `webgpu:idl,constants,flags:*`
- `webgpu:idl,constructable:*`
- `webgpu:idl,javascript:*`
- `webgpu:compat,api,validation,texture,createTexture:*`
- `webgpu:compat,api,validation,texture,cubeArray:*`
- `webgpu:compat,api,validation,render_pipeline,depth_stencil_state:*`
- `webgpu:compat,api,validation,render_pipeline,fragment_state:*`
- `webgpu:api,operation,compute,basic:memcpy:*`
- `webgpu:api,operation,rendering,basic:clear:*`
- `webgpu:api,operation,rendering,basic:fullscreen_quad:*`
- `webgpu:web_platform,canvas,configure:*`
- `webgpu:web_platform,canvas,context_creation:*`
- `webgpu:web_platform,canvas,getCurrentTexture:*`
- `webgpu:web_platform,canvas,getPreferredCanvasFormat:*`
- `webgpu:web_platform,canvas,readbackFromWebGPUCanvas:offscreenCanvas,snapshot:*`
- `webgpu:web_platform,canvas,readbackFromWebGPUCanvas:drawTo2DCanvas:*`
- `webgpu:web_platform,canvas,readbackFromWebGPUCanvas:transferToImageBitmap_unconfigured_nonzero_size:*`
- `webgpu:web_platform,canvas,readbackFromWebGPUCanvas:transferToImageBitmap_zero_size:*`
- `webgpu:web_platform,canvas,readbackFromWebGPUCanvas:transferToImageBitmap_huge_size:*`

Each file in `tests/webgpu/expectations/` is one JSON object. Each key is a CTS case name, including the leading component. Leaves use these values:

| Value | Meaning |
| --- | --- |
| `true` | The case passes |
| `false` | The case does not pass. The CTS reports that as `fail` or `warn` |
| `{"ignore": "text"}` | Skip the case on every host before it runs. `text` is a non-empty reason. `YUZUKO_CTS_NO_IGNORE=1` runs it anyway |
| `{"ignore": {"reason": "text", "os": ["windows"]}}` | Skip on `windows`. `os` lists `linux`, `macos`, and `windows` in that order. One object is one reason. On the other hosts the case passes |

#### WebGPU expectation values

`ignore` is one reason. A string covers every host. An object has `reason` and `os`. When `os` lists all three operating systems, write the reason string.

`false` stands alone and does not keep `ignore`. An all-host `ignore` does not combine with another result. A host is an operating system: `linux`, `macos`, or `windows`.

A CTS `skip` is the case calling skip. It is not `true` or `false`. The cargo test fails when a result differs from the expectation, including a case that starts passing, a new case, or an enrolled case that did not run. An `ignore` skips the case before it runs.

#### Updating WebGPU expectations

`YUZUKO_CTS_UPDATE=1 cargo test -p yuzuko --test webgpu_cts` rewrites each suite file that ran to the results just observed.

- It keeps an all-host reason when that case still does not run.
- It keeps an `ignore` for a host that did not run.
- A case that does not pass is written as `false`.
- With `YUZUKO_CTS_FILTER` set, the update keeps cases in that suite file that did not run.

`YUZUKO_CTS_NO_IGNORE=1` together with update records this host and drops the `ignore` that covered this host when the case passes or does not pass.

A CTS `skip` keeps an existing ignore reason. When the case has none, update records the CTS skip message as an all-host ignore. Update stops when the case skipped and the CTS recorded no message.

### WebGL CTS

WebGL is tested with the Khronos [WebGL](https://github.com/KhronosGroup/WebGL) `sdk/tests` tree, upstream, not with copies of those tests, and not with the frozen `conformance-suites` snapshots.

`tests/webgl/suite` is a git submodule pinned to one upstream commit. Upgrading the pin is its own change, separate from a feature change.

`tests/webgl/expectations/` holds one JSON file per leading directory, the same way `tests/webgpu/expectations/` holds one JSON file per leading query component. `conformance.json` records paths that start with `conformance/`. `conformance2.json` records paths that start with `conformance2/`.

Each key is an HTML path under `sdk/tests`, including that directory. A leaf uses the same values as a WebGPU CTS expectation.

`cargo test -p yuzuko --test webgl_cts` runs the enrolled files in one yuzuko process per file. There is no `yuzuko` subcommand for the suite. The runner supplies a canvas for that file only. The product realm has no `document` and no `window`.

The enrolled files are the `ENROLLED` list in `crates/yuzuko/tests/webgl_cts.rs`. `tests/webgl/expectations/` has one key for each of them.

`YUZUKO_WEBGL_CTS_FILTER` runs the enrolled paths that contain that string. A filter that ends with `/` runs every HTML file under that `sdk/tests` directory, except directories named `resources` and `manual`. When the filter matches no enrolled path and does not end with `/`, that string is one path. `YUZUKO_WEBGL_CTS_UPDATE=1` rewrites each category file that ran and keeps keys that did not run. `YUZUKO_WEBGL_CTS_NO_IGNORE=1` runs an ignored file.

## Packaging

### Bundle contents and targets

`yuzuko package` produces an application that starts from a double click. The bundle contains the `yuzuko` executable that ran the command, the entry module graph, and the assets listed in the config. That executable keeps the Cargo features it was built with. `yuzuko package` does not rebuild it.

A packager built with `--no-default-features` is the JavaScript runtime from Build features. Adding `--features <list>` to that build includes the listed subset. The default packager includes every feature.

The targets are the five triples in Platforms. The macOS output is a `.app`. Windows and Linux outputs are directories. There is no WebView and no `backend` choice.

### Bundled executable launch

The `Contents/MacOS` binary and opening the `.app` both run the packaged entry. A bundled executable always runs that entry. Arguments other than a `-psn_` token become `Yuzuko.args`, and the executable does not dispatch `run`, `test`, `package`, or `repl`.

When `yuzuko.bundle.json` is present and cannot be read, the process exits 1 and prints `The packaged application manifest is not valid.` When that file is read and its `entry` is not a bundle path, the process exits 1 and prints `The packaged application entry is not valid.` Neither case dispatches a command.

A path copied into the bundle follows the relative-path rules of an update payload. A path that does not is an error, and `yuzuko package` fails before anything is written, printing `bundle path is not allowed:` and that path.

`import.meta.url` is a `file:` URL under `Contents/Resources/app/`. A listed asset outside the entry directory is fetched from that tree, and a `file:` URL outside it fails. An omitted window title is the config `name`. The launch directory stays the caller's current directory.

### Platform identity in bundles

Windows and Linux directories from the same packager store the AppUserModelID, the `.desktop` id, and the icon bytes. The Windows executable in a bundle is marked as a GUI-subsystem image, so a double click opens no console window. Standard handles a parent passes in still receive output.

A Windows bundle sets that AppUserModelID for the process before its first window and uses `AppIcon.ico` for the window and taskbar icon. A Linux bundle sets the X11 `WM_CLASS` and the Wayland `app_id` to the identifier, uses the widest PNG under `icons/` as the window icon, and its `.desktop` entry names the identifier as `StartupWMClass`. Its executable file is the slug of `name` and sits next to the `app` and `icons` directories, so a slug of either name fails the command before anything is written.

### Bundled module graph

The module graph follows static imports and exports, including `import defer` and `import source`. Type-only imports stay unloaded.

`import()`, `import.defer()`, and `import.source()` are followed when the argument reduces to one specifier and that specifier resolves to a file. The specifier may be a string literal, a template literal with no substitution, or those strings joined by `+`. It may also be `import.meta.resolve` of such a specifier. A second argument is part of that form only when it is `import.meta.url`.

It may also be `new URL(specifier, import.meta.url)`, or that expression's `.href` or `.toString()`. Parentheses and TypeScript `as`, `satisfies`, angle assertions, and non-null assertions wrap the same forms.

A dynamic specifier that fails to resolve stays out of the bundle, so a missing file, a `node:` specifier, or a remote URL does not fail `yuzuko package`. A computed argument, a template substitution, a binding, and a `Worker` URL stay out. A JavaScript `import source` is a graph edge, so `new Worker(moduleSource)` from that import packages the worker module and the static imports of that file.

`.wasm` and `.json` files in the graph are copied as bytes. Imports written inside those files are followed only from a parsed JavaScript or TypeScript module.

A static import, a re-export, or a concrete dynamic import whose options object literal says `type: "text"` or `type: "bytes"` copies that file and leaves its source unparsed. Another edge that imports the same file as JavaScript or TypeScript parses it.

### Package config file

The config file is `yuzuko.json` or `yuzuko.jsonc`. `yuzuko.jsonc` is JSON with `//` and `/* */` comments and with trailing commas. `yuzuko.json` is strict JSON.

Discovery starts at the entry file's directory and walks toward the root. The nearest directory that contains either file wins. Both names in that directory is an error.

The entry is the path argument. `yuzuko package` with no path fails before anything is written. `--config` names the file and skips the walk.

`--output` replaces the output path for the host OS. The output must not be the config directory or one of its ancestors. An existing output is replaced only when it is a bundle that `yuzuko package` wrote, an `.app` with `Contents/Resources/yuzuko.bundle.json` or a directory with `yuzuko.bundle.json`. Any other existing path is an error and is left in place.

A command-line value wins over the file.

`flags` is an array of command-line flags, spelled as on the command line: `--transform-types` and V8 flags. `yuzuko run` reads it from the config found from the entry, and `yuzuko test` from the config found from the current directory. `yuzuko repl` does not read it. The array is applied in order and the command line after it, so a V8 flag on the command line wins. No flag turns `--transform-types` off.

A permission flag in `flags` is an error that names `permissions`. Any other flag is an unknown flag, including `--watch`. Either error ends the command with status 1 before the entry runs or a bundle is written.

`yuzuko package` copies `flags` into the manifest, adds `--transform-types` when the command has it, and omits the key when the array is empty. The packaged application launches with those flags. Without `--transform-types`, a module in the graph that contains the syntax in Transforming TypeScript syntax fails the command before anything is written. An update leaves the manifest key in place. A manifest whose `flags` value is not an array of strings, or has an unknown flag, fails to launch.

Unknown keys are errors. There is no `exports` key. Paths are relative to the config file and must stay inside that directory.

```jsonc
{
  // Display name. The default window title when `title` is omitted.
  "name": "My Game",
  "version": "1.0.0",
  "identifier": "com.example.mygame",
  "icons": {
    "macos": "./icons/app.icns",
    "windows": "./icons/app.ico",
    "linux": "./icons/app.png"
  },
  "assets": ["./assets/**"],
  "output": {
    "macos": "./dist/MyGame.app",
    "windows": "./dist/MyGame",
    "linux": "./dist/my-game"
  },
  "macos": {
    "codesignIdentity": "-"
  },
  "permissions": {
    "read": ["./assets"],
    "net": ["updates.example.com"],
    "env": false
  },
  "flags": ["--max-old-space-size=4096"]
}
```

| Field | Meaning |
| --- | --- |
| `name` | Display name. Used as the default `Window` title, the macOS menu-bar name, and the bundle name. When omitted, the config directory's name is used. On Linux the executable file is the slug of this name, and a slug of `app` or `icons` fails `yuzuko package` before anything is written |
| `version` | Stored in the bundle and compared by `autoUpdate`. Exposed as `Yuzuko.appVersion`. Dot-separated decimal integers from 0 through 2^64−1, at most 32 components, each at most 20 digits. A missing trailing component is 0, so `1.0` equals `1.0.0`. A missing version is `"0.0.0"`. Any other form fails `yuzuko package` before anything is written |
| `identifier` | Reverse-DNS id. macOS `CFBundleIdentifier`, the Windows AppUserModelID, and the Linux `.desktop` id. When omitted, `com.yuzuko.<slug>` from `name`. At least two labels. Each label starts with an ASCII letter and then contains letters, digits, or `-` |
| `icons.macos` | An `.icns` path, or an array of `{ "path", "size" }` PNGs assembled at package time. A missing file is an error. No entry means the bundle has no custom icon |
| `icons.windows` | An `.ico` path. PNGs are not assembled. It becomes the executable's icon resource, which Explorer, taskbar pins, and shortcuts show, and is copied as `AppIcon.ico` for the window icon. A file that is not a valid icon directory fails `yuzuko package` |
| `icons.linux` | A `.png` path, or the same PNG array as macOS |
| `assets` | Globs copied into the bundle, relative to the config file. The module graph is included without being listed. Paths that escape the config directory are errors. `**` follows a symlink to a directory and walks each directory once, so a symlink loop ends |
| `output.macos` | A path ending in `.app` |
| `output.windows` | A directory path. `.msi` is not produced |
| `output.linux` | A directory path. `.deb`, `.rpm`, and `.AppImage` are not produced |
| `macos.codesignIdentity` | Passed to `codesign`. `"-"` or omission is an ad-hoc signature, which `codesign --verify` accepts, so the `.app` opens from Finder on this Mac. A named identity that `codesign` rejects fails the command |
| `permissions` | `read`, `write`, `net`, `env`, `run`, and `ffi`. Each value is `true`, `false`, or an array of strings. `true` allows the kind. `false` denies it. An array allows those values. An omitted name is denied when the packaged application launches. The key itself may be omitted, and the launch then allows every check. Relative paths are resolved against the bundle `app/` directory. An unknown name, or a value that cannot be stored, fails `yuzuko package` before anything is written. The object is copied into `yuzuko.bundle.json` |
| `flags` | An array of `--transform-types` and V8 flags. The packaged application launches with them. Empty when omitted |

An output path whose extension is `.dmg`, `.msi`, `.deb`, `.rpm`, or `.AppImage` fails the command. Those formats are not produced.

Inside the `.app`, the entry and the assets keep their paths relative to the config file, under `Contents/Resources/app/`. `import.meta.url` and `fetch` of a `file:` URL refer to that tree. The process current directory stays the directory from which the user launched the app.

Window position, size, `decorations`, `transparent`, and the other `Yuzuko.Window` options stay in the script. The config does not open a window. `yuzuko run` reads the same file to fill an omitted window `title` from `name` and to install `permissions`. A relative path in that object is resolved against the config directory.

There is no `backend` key. There is no `deepLinks` key. There is no `errorReporting` key. There is no `release` key. A bad identifier, a missing icon, an unknown key, and both config names in one directory fail before anything is written.

## Automatic updates

`Yuzuko.appVersion` and `Yuzuko.autoUpdate` are installed on the main global. They are absent in a dedicated worker.

`appVersion` is the packaged manifest `version` captured when the realm starts, or `null` when the process is not a packaged application or that version cannot be read. Assigning to the property does not change the version `autoUpdate` compares.

Nothing is fetched while `yuzuko package` runs, and nothing is fetched at process start. There is no `apply()`, and the running process is not replaced.

`autoUpdate(options)` returns a promise. The promise is the first check. It resolves to `undefined`. When the process is not packaged, the promise resolves without contacting a host and without calling `onUpdateReady`. This includes `yuzuko run`, `yuzuko repl`, and `yuzuko test`. Options are still validated.

### The `url` option

`options` may be omitted. A present argument that is not an object, including a function or an array, throws `TypeError` `Yuzuko.autoUpdate expects an options object.` `url`, when present and not `undefined`, is a string primitive or a `URL` instance.

A `URL` is the host brand. `Symbol.hasInstance` and the instance's prototype are not consulted. A host `URL` is still accepted when `Symbol.hasInstance` returns false.

Its `href` is the getter captured from `URL.prototype` when the realm is installed. A replaced accessor and an own `href` are not read. A null prototype still yields that string.

The string must be a string primitive. The text must be an absolute `http:` or `https:` URL with a host. Any other value throws `TypeError` `url must be an absolute http or https URL.` This check runs before the promise is returned, including when the process is not packaged.

An omitted `url` on a packaged application rejects the promise with `InvalidStateError` `There is no update feed.` and does not open a connection. An omitted `url` when the process is not packaged still resolves without contacting a host.

### The `publicKey` option

`publicKey`, when present and not `undefined`, must be a string primitive. The string is standard base64, with padding, of a 32-byte Ed25519 public key that is not a low-order point. Any other value throws `TypeError` `publicKey must be standard base64 of a 32-byte Ed25519 public key.` This check runs before the promise is returned, including when the process is not packaged.

An omitted `publicKey` on a packaged application rejects the promise with `InvalidStateError` `There is no update trust anchor.` after the missing-feed check, and does not open a connection. An omitted `publicKey` when the process is not packaged still resolves without contacting a host.

### Callback and interval options

`onUpdateReady`, when present and not `undefined`, must be a function, or the call throws `TypeError` `onUpdateReady must be a function.` `interval`, when present and not `undefined`, must be a finite number from 1 through 2147483647. The fractional part is truncated toward zero. Any other value throws `TypeError` `The update interval must be a finite number of milliseconds from 1 through 2147483647.` Other fields are ignored.

Extra arguments are ignored. A getter that throws rejects the call with that exception.

### Update feed

`url` is the feed address for that call. A call that omits `url` does not contact a default host. `autoUpdate` reads `{url}/feed.json`, inserting a slash before `feed.json` when `url` has no trailing slash. A query or fragment on `url` is not sent. Userinfo is not sent. Redirects are not followed. The address is not stored in the bundle. A later version of the application passes its own `url`.

The feed document is JSON. Unknown fields are ignored.

```json
{
  "version": "1.2.0",
  "payload": "1.2.0.yuzuko",
  "signature": "<standard base64 of the 64-byte signature>"
}
```

`version` is a string in the form in the config table.

`payload` is a relative path under `url`: no scheme, no leading slash, no empty segment, no segment that ends in `.` or a space (which also excludes `.` and `..`), no query, and no backslash. Each path is at most 1024 bytes.

`signature` is standard base64, with padding, of the 64-byte Ed25519 signature of the exact payload bytes. A missing `signature`, a signature that is not that encoding, or a payload path that is not relative rejects the call and stages nothing.

`publicKey` is the trust anchor for that call. The feed cannot supply a key.

The key that verifies a payload is written as 32 raw bytes to `Updates/public-key`, beside the payload and the signature. The next launch reads that file. It does not read a key from the config, from the feed, or from a file named `yuzuko.update-key`.

A later version of the application, once its tree is applied, passes its own `publicKey`. That is how the trust anchor changes.

Newer means the feed version is strictly greater than the manifest `version` and, when `Updates/payload` has a readable `YUZUKO2` header whose version is greater than the manifest, strictly greater than that staged version. The comparison uses the numeric rules in the config table. `1.10` is greater than `1.9`. Leading zeros do not change a component's value.

A staged file that is missing, truncated, or not that framing does not raise the floor. When the feed version is not strictly greater, the promise resolves, any staged files stay, and `onUpdateReady` is not called.

When it is strictly greater, the payload is downloaded and staged in the same call. `onUpdateReady(version)` then runs with the feed version, before the promise resolves. A throw from that callback rejects the promise. The stage stays.

`interval` is the delay in milliseconds before the next check. Omitted, the call checks once. Present, the first check runs immediately, and after that check succeeds another runs when the interval elapses. The promise represents only the first check.

A later check that stages a payload calls the same `onUpdateReady`. A later failure does not reject the settled promise and does not call `onUpdateReady`. The next interval still runs. A throw from a later `onUpdateReady` is reported with `reportError`, and the interval continues.

A throw from the first `onUpdateReady` does not start the interval. A later `autoUpdate` call cancels the previous interval. An in-flight check still settles its own promise. Only the latest call's interval continues, and only that call's `onUpdateReady` runs.

A payload already staged is not downloaded again when the stored signature is the feed signature, the stored public key is the key passed to this call, and the payload file is present. That check does not call `onUpdateReady` again.

The response must be HTTP 200. `Transfer-Encoding: chunked` is a failure. When `Content-Length` is present, end of stream before that many bytes is a truncated body. Without `Content-Length`, the body ends when the connection closes. A feed document larger than 1 MiB, or a payload larger than 512 MiB, is a failure. A response that does not finish within 30 seconds is a failure. `http:` and `https:` are both fetched. `https:` uses rustls and the webpki root set.

### Update payload and staging

The signature is verified with the `publicKey` passed to this call before anything is staged. Its version line must be the same string as the feed `version` and must be strictly greater than the floor above.

Its identifier line must equal the manifest `identifier`. A packaged manifest always has one. A manifest with no well-formed identifier rejects the check with `InvalidStateError` `The update payload is not valid.` and does not open a connection. A payload for another identifier is not staged, and the files already in `Updates/` stay.

The payload is this framing.

```text
YUZUKO2
<version>
<identifier>
<entry>
<count>
```

Then, for each of the `count` files, a `/`-separated relative path, a decimal byte length, and exactly that many bytes. `count` is at most 100000. The entry path must name one of the files.

The identifier follows the config table: at least two labels, each starting with an ASCII letter and then letters, digits, or `-`. Paths follow the same rules as the feed's `payload`.

There is no trailing byte. Duplicate paths are rejected. A payload that does not verify, or that does not meet this framing, is not staged. That failure does not replace a payload already staged.

A verified payload is written as `Updates/payload` (the exact bytes), `Updates/signature` (the raw 64-byte signature), and `Updates/public-key` (the raw 32-byte key), under `Contents/Resources` on macOS and next to the manifest in a directory bundle. A failed check does not create or replace those files and does not change `app/`.

The updater publishes the three files as one directory. Publication and application share a process-independent lock. If publication is interrupted before the new directory takes its place, the next launch restores the previous staged directory.

### Applying an update

The next launch of that same packaged executable applies a staged update before it reads the entry. It reads `Updates/public-key`, verifies the staged bytes with that key, requires the payload identifier to equal the manifest `identifier`, and requires the payload version to be strictly greater than the manifest version. It then replaces the whole `app/` tree, sets the manifest `version` and `entry`, and deletes the stage, including the key.

The identifier in the manifest stays. Applying does not replace the executable, `Info.plist`, or icons. The launch that called `autoUpdate` keeps running the entry it already loaded.

A feed that is not newer does not replace the entry. A bad or missing signature, a transport failure, or a truncated body does not.

When apply fails, including when the staged key is missing or not a usable Ed25519 public key, or when any of `Updates/payload`, `Updates/signature`, and `Updates/public-key` is present while another of those three is missing, the stage is deleted and that launch runs the previous entry. When none of those three files is present, there is no staged update and that directory is left in place. The script is not told about that apply failure.

### Update failures

| Failure | Exception | Message |
| --- | --- | --- |
| Packaged call omits `url` | `InvalidStateError` | There is no update feed. |
| Packaged call omits `publicKey` | `InvalidStateError` | There is no update trust anchor. |
| Manifest version is not comparable | `InvalidStateError` | The packaged version cannot be compared. |
| Feed document, version, payload path, or signature encoding | `InvalidStateError` | The update feed is not valid. |
| Signature does not verify | `InvalidStateError` | The update signature is not valid. |
| Payload framing does not match, its identifier is not the manifest identifier, or the manifest identifier is missing or not well formed | `InvalidStateError` | The update payload is not valid. |
| Status is not 200, the connection fails, the body is chunked, a limit is exceeded, or the response times out | `NetworkError` | The update could not be downloaded. |
| The connection closes before `Content-Length` bytes arrive | `NetworkError` | The connection closed before the body ended. |
| The net permission is not granted | `NotCapable` | Requires net access, run again with the --allow-net flag |

These failures reject the promise of the check that hit them. A process that is not packaged does not hit them.

## Distribution

The Release workflow, `.github/workflows/release.yml`, is manual. Its tag input is a tag that is already on the repository, such as `v0.2.0`. The workflow builds that tag.

The tag's workspace `version` is the same number without the leading `v`. A tag that does not match fails the run.

The build is `cargo build -p yuzuko --release` with the default Cargo features, once for every triple in Platforms. The release build does not restore a Cargo cache. `x86_64-apple-darwin` is cross-compiled on the macOS arm64 runner. `aarch64-unknown-linux-gnu` is built on the Linux arm64 runner.

Both Linux binaries are built inside an `ubuntu:20.04` container, so they need glibc 2.31 or later. The workflow fails when a Linux binary references a glibc symbol version newer than 2.31. The CI workflow links the Linux test, Linux WPT, and Linux Clippy jobs in that same container, so a symbol those jobs cannot link fails CI before a release.

The Windows binary keeps the static CRT from `.cargo/config.toml`.

The workflow uploads these assets to the GitHub release for that tag:

| Asset | Contents |
| --- | --- |
| `yuzuko-aarch64-apple-darwin` | `aarch64-apple-darwin` binary |
| `yuzuko-x86_64-apple-darwin` | `x86_64-apple-darwin` binary |
| `yuzuko-aarch64-unknown-linux-gnu` | `aarch64-unknown-linux-gnu` binary |
| `yuzuko-x86_64-unknown-linux-gnu` | `x86_64-unknown-linux-gnu` binary |
| `yuzuko-x86_64-pc-windows-msvc.exe` | `x86_64-pc-windows-msvc` binary |
| `yuzuko.d.ts` | The root declaration file at that tag |

The Linux binaries link GTK 3, libxdo, libudev, libayatana-appindicator, and ALSA. A machine that runs them needs those shared libraries. The assets are not notarized and have no Authenticode signature.

The repository keeps GitHub release immutability enabled. The workflow attaches these assets to a draft release, requires each uploaded asset's SHA-256 to match the built file, and then publishes the draft. Publishing locks the assets and the tag.

A run that finds the release already published does not add or replace an asset. It requires the same asset names and digests, and it requires the release to be immutable. A missing asset, a different digest, or a release that is not immutable fails the run.

The same binaries are published inside `@yuzuko/cli-darwin-arm64`, `@yuzuko/cli-darwin-x64`, `@yuzuko/cli-linux-arm64`, `@yuzuko/cli-linux-x64`, and `@yuzuko/cli-win32-x64`. A Unix package contains `bin/yuzuko`. `@yuzuko/cli-win32-x64` contains `bin/yuzuko.exe`. Each package sets `os` and `cpu`, and `preferUnplugged`, and does not set `bin`.

`@yuzuko/cli` is an ES module and requires Node.js 22 or newer. It lists all five as `optionalDependencies`. npm installs the one that matches the installing Node process. `@yuzuko/cli` has no install script.

The `yuzuko` command is the JavaScript shim. It resolves that package's executable with `import.meta.resolve` and runs it with the same arguments and standard streams. It does not download a GitHub release asset. It exits with the binary's status.

When the binary reports no status, the command exits 1. An unsupported platform prints an error and exits 1. A missing optional package does the same and names `--omit=optional`.

`@yuzuko/types` publishes that same `yuzuko.d.ts`. The package `types` entry is the file. A TypeScript program includes the globals with `/// <reference types="@yuzuko/types" />`, or by listing `@yuzuko/types` in `compilerOptions.types`.

### The `create-yuzuko` command

`create-yuzuko` is an ES module and requires Node.js 22 or newer. It has no install script. `npm create yuzuko` runs the `create-yuzuko` command. `npm create` is an alias of `npm init`, and `npm init yuzuko` runs the same command.

The command is `create-yuzuko [directory] [--template <name>]`. `--template` and `-t` select a template. The templates are `2d` (Canvas 2D), `webgl` (WebGL), `webgpu` (WebGPU), `three` (Three.js), and `pixi` (PixiJS). Their files live in `templates` in the `create-yuzuko` package.

### Template prompts

When standard input is a terminal, a missing directory or template is asked for. `--no-interactive` does not ask. `--interactive` asks even when standard input is not a terminal.

The project-name question defaults to `yuzuko-app`. `.` means the current directory.

The template question lists Canvas 2D, WebGL, WebGPU, Three.js, and PixiJS, and starts on Canvas 2D. Arrow keys change the selection and Enter accepts it. Cancelling a question prints `Operation cancelled.` and exits 1, and writes nothing.

When the command does not ask, a missing directory is the current directory and a missing template is `2d`.

An unknown template name fails before anything is written and names `2d`, `webgl`, `webgpu`, `three`, and `pixi`. A path that is not a directory fails before anything is written. The command creates the directory when it is absent. When any file the template writes already exists, or when a parent of one of those files exists and is not a directory, the command fails before anything is written and leaves the existing file in place.

### Template files

Every template writes `package.json`, `tsconfig.json`, `main.ts`, `main_test.ts`, and `src/window.ts`. The `webgl` template also writes `src/triangle.ts`, `src/triangle.vert.glsl`, `src/triangle.frag.glsl`, and `src/shaders.d.ts`. The `webgpu` template also writes `src/triangle.ts`, `src/triangle.wgsl`, and `src/shaders.d.ts`.

The `three` template also writes `src/renderer.ts` and `src/scene.ts`. The `pixi` template also writes `src/renderer.ts`, `src/stage.ts`, `src/pixi.js`, and `src/pixi.d.ts`.

### Generated project configuration

The written `package.json` sets `private` and `"type": "module"`. Its `name` is the directory's base name in lowercase. Characters outside an npm package name become `-`.

Leading and trailing `.`, `_`, and `-` are removed. A name longer than 214 characters is cut to that length. A name that is empty after that is `yuzuko-app`.

- `scripts.start` is `yuzuko run main.ts`.
- `scripts.dev` is `yuzuko run --watch-hmr main.ts`.
- `scripts.test` is `yuzuko test`.
- `scripts.check` is `tsc`.

`devDependencies` lists `@yuzuko/cli` and `@yuzuko/types` at the `create-yuzuko` version, with a caret range, and `typescript` at `7.1.2`. The `three` template also lists `three` in `dependencies` and `@types/three` in `devDependencies`, both at `0.188.0`. The `pixi` template lists `pixi.js` in `dependencies` at `8.24.0`.

`tsconfig.json` sets `lib` and `module` to `ESNext`, `strict`, `noEmit`, `allowImportingTsExtensions`, and `compilerOptions.types` to `@yuzuko/types`. The `webgl` and `webgpu` templates also set `allowArbitraryExtensions`. Every template's `tsconfig.json` sets `allowUnusedLabels` and `allowUnreachableCode` to false. It enables:

- `exactOptionalPropertyTypes`
- `noFallthroughCasesInSwitch`
- `noImplicitOverride`
- `noImplicitReturns`
- `noPropertyAccessFromIndexSignature`
- `noUncheckedIndexedAccess`
- `noUncheckedSideEffectImports`
- `noUnusedLocals`
- `noUnusedParameters`
- `verbatimModuleSyntax`
- `erasableSyntaxOnly`
- `isolatedModules`

### Template window module

`src/window.ts` exports a `Yuzuko.Window` at 720 by 420 CSS pixels with the title `Yuzuko` and closes that window when `Escape` is pressed. `src/window.ts` does not import `main.ts`. `main.ts` imports the window from `src/window.ts`. Saving `main.ts` during `yuzuko run --watch-hmr` re-evaluates that module and leaves `src/window.ts` unevaluated, so the window stays.

The `2d` template calls `getContext("2d")` on that window's surface and scales the context by `devicePixelRatio`.

A missing 2d context throws `Error` with `The 2d context is unavailable.` It requests one animation frame with `requestAnimationFrame` on that window. That frame fills `#141820` and draws `Hello, Yuzuko!` in `#f4f0e6`.

When `main.ts` is re-evaluated, the animation callback from the previous evaluation is removed, and the new evaluation requests another frame on the same 2d context.

`main_test.ts` imports the window from `src/window.ts` before `paint` from `main.ts`, closes the window, paints an `OffscreenCanvas` of 720 by 420 with `paint`, and fails the `Yuzuko.test` named `paint` when the corner pixel is not red 20, green 24, blue 32, alpha 255.

The `webgl` template calls `getContext("webgl")` on that window's surface. A missing WebGL context throws `Error` with `The webgl context is unavailable.` `src/triangle.ts` imports `src/triangle.vert.glsl` and `src/triangle.frag.glsl` with `{ type: "text" }` and does not import `src/window.ts`. `src/shaders.d.ts` declares those files as string default exports.

Before the animation frame, `main.ts` calls `prepare` from `src/triangle.ts`. That function compiles the shaders, links the program, and uploads the triangle. `main.ts` requests one animation frame. That frame calls `paint`, which clears black and draws the white triangle.

`main_test.ts` imports the window from `src/window.ts` before `prepare` and `paint` from `src/triangle.ts`, closes the window, prepares and paints an `OffscreenCanvas` of 16 by 16, and fails the `Yuzuko.test` named `paint` when the pixel at (0, 0) is not black or the pixel at (8, 8) is not white.

The `webgpu` template calls `getContext("webgpu")` on that window's surface. A missing WebGPU context throws `Error` with `The webgpu context is unavailable.` `src/triangle.ts` imports `src/triangle.wgsl` with `{ type: "text" }` and does not import `src/window.ts`. `src/shaders.d.ts` declares that file as a string default export.

Before the animation frame, `main.ts` requests an adapter and a device, configures the context, and calls `prepare` from `src/triangle.ts`. A missing adapter throws `Error` with `A WebGPU adapter is unavailable.` `prepare` creates the shader module and the render pipeline. `main.ts` requests one animation frame. That frame calls `paint`, which clears black and draws the white triangle.

`main_test.ts` imports the window from `src/window.ts` before `prepare` and `paint` from `src/triangle.ts`. It does not import `main.ts`. It closes the window, configures an `OffscreenCanvas` of 16 by 16, and fails the `Yuzuko.test` named `paint` when that paint does not leave (0, 0) black and (8, 8) white. When `requestAdapter` returns null, that test returns without failing.

### Library templates

In the `three` and `pixi` templates, `src/renderer.ts` creates the library's `WebGLRenderer` on that window's surface at the window's CSS size and `devicePixelRatio`. Saving `main.ts` during `yuzuko run --watch-hmr` leaves `src/renderer.ts` unevaluated, so the renderer stays. `main.ts` requests one animation frame on that window, and that frame renders what `prepare` returned.

In the `three` template, `prepare` in `src/scene.ts` returns a scene and a camera. The scene has a `#141820` background and a lit `#f4f0e6` cube.

In the `pixi` template, `prepare` in `src/stage.ts` returns a container that fills `#141820` and draws `Hello, Yuzuko!` in `#f4f0e6`. `src/pixi.js` exports `node_modules/pixi.js/dist/webworker.mjs`, because the `pixi.js` entry imports CommonJS packages. `src/pixi.d.ts` gives it the types of `pixi.js`. `src/pixi.js` also sets `Ticker.system.autoStart` to false, because the main global has no `requestAnimationFrame`, and the animation frame in `main.ts` updates that ticker.

`main_test.ts` closes the window and renders `prepare` with a new `WebGLRenderer` on an `OffscreenCanvas`. It does not import `main.ts` or `src/renderer.ts`. The `Yuzuko.test` named `render` fails when the corner pixel is not red 20, green 24, blue 32, alpha 255, or when the cube or the text is absent.

The command prints the template title, `npm install`, `npm start`, `npm run dev`, and `npm test`. When the directory is not the current directory, it also prints `cd` for that directory.

### npm publishing authentication

The workflow's npm input publishes the npm packages above, including `create-yuzuko`. The input is enabled by default. Publishing authenticates with GitHub Actions OpenID Connect. The release job allows `id-token: write` and does not set `NODE_AUTH_TOKEN`.

Each package names `.github/workflows/release.yml` in `petamoriken/yuzuko` as a trusted publisher and allows `npm publish`. npm accepts that publisher when `release.yml` is on the default branch. npm attaches provenance from that identity. A trusted publisher can be saved only after the package exists.

### Placeholder package version

Version `0.0.0` of `@yuzuko/cli`, `@yuzuko/types`, and each `@yuzuko/cli-*` package is a placeholder published so that the package exists. Its tarball contains a readme and no binary, command, or types. The dist-tag is `placeholder`.

The registry also keeps `latest` on `0.0.0` until a later version is published, and it rejects deleting that tag. `0.0.0` is deprecated. The Release workflow does not publish `0.0.0`.

### Published package versions

The repository `package.json` files leave `version` unset, and each optional dependency range is an empty string. Publishing writes the Cargo workspace `version` into every package `version` and into each optional dependency range, then publishes each `@yuzuko/cli-*` package, then `@yuzuko/types`, then `@yuzuko/cli`, then `create-yuzuko`.

The npm packages and this workflow are taken from the commit selected when the workflow starts. That commit's workspace version must equal the tag. The binaries and `yuzuko.d.ts` are taken from the tag.

## Architecture

```text
main thread
  winit event loop (N windows)     headless timer
         |                                |
         +------------ LoopDriver --------+
                        |
                   yuzuko_core
                   V8 isolate + cppgc
                   task queue, timers, microtasks
                        |
         +--------------+--------------+
         |              |              |
   yuzuko_window   yuzuko_canvas   yuzuko_webgpu   yuzuko_webgl
   Window           vello_gpu/cpu   wgpu WebGPU     WebGL on wgpu
   pointer/key/IME       \          /               (own device)
                          wgpu Device
```

The main realm's isolate stays on the main thread. A dedicated worker runs on its own thread and enters only its own isolate. winit stays on the main thread. A wgpu device is used from the thread that created it, except that pipelines may compile on the host pool. Other background completions are posted to a task queue and wake that realm's event loop. Only the main thread touches winit.

There is one V8 platform per process. Posting a foreground task always hits the waker. Timer delays do not spawn an OS thread per timer.

Asynchronous file, socket, DNS, TLS, child-process, and HTTP server calls share one process-wide pool of up to 512 threads. The pool starts a thread when none is idle, and an idle thread exits after 10 seconds. Waiting for a child to exit runs on its own thread and does not hold a pool thread, so a write to that child's standard input can run while the child is still alive.

A TCP or TLS read, write, or accept, an HTTP accept or response write, or a datagram send or receive that has nothing to do yet returns its pool thread and tries again about 50 ms later. That wait does not occupy a pool thread, so other file, DNS, and socket work still runs.

A connect, a TLS handshake, a DNS lookup, a file call, and any other call that blocks in the operating system holds its pool thread until it returns. Further calls wait only while 512 threads are busy. The promise still settles on that realm's event loop. A call the pool cannot accept rejects, and its work does not run.

`watchFs`, workers, and image decoding keep their own threads.

Crates:

| Crate | Role |
| --- | --- |
| `yuzuko` | CLI. `run`, `test`, `package`, and `repl`. Calls each enabled extension's `install`. Links a feature crate only when that Cargo feature is on |
| `yuzuko_core` | Isolate, platform, event loop, module loader (`oxc_resolver`, oxc type erasure), extension trait, timers, console, exception conversion. The `fs` feature compiles the `Yuzuko` file system. The `udp` feature compiles `Yuzuko.listenDatagram`. The `tcp` feature compiles `Yuzuko.listenTcp` and `Yuzuko.connectTcp`. The `http` feature compiles `Yuzuko.listenHttp`. The `signal` feature compiles `Yuzuko.addSignalListener`. The `child` feature compiles `Yuzuko.spawn`. The `ffi` feature compiles `Yuzuko.dlopen` |
| `yuzuko_dom` | `EventTarget`, event classes, `AbortController`, and DOM geometry (`DOMPoint`, `DOMRect`, `DOMQuad`, `DOMMatrix`, and the CSS `<transform-list>` parser those matrices use). The `window` feature installs pointer and key events. The `fetch` feature installs `EventSource`. The `socket` feature installs `WebSocket`, `WebSocketStream`, and `WebTransport` |
| `yuzuko_winter` | URL, encoding, Blob, crypto, streams. The `fetch` feature compiles the HTTP client. The `socket` feature compiles `WebSocket` and `WebTransport` |
| `yuzuko_window` | `Yuzuko.Window`, winit, input mapping, IME, pointer lock, keyboard lock, fullscreen. Compiled with the `window` feature. The `accessibility` feature compiles virtual and computed accessibility nodes and links AccessKit |
| `yuzuko_image` | Decoders and `ImageBitmap` / `createImageBitmap`. Compiled with the `image` feature |
| `yuzuko_canvas` | Canvas 2D and `bitmaprenderer`. Compiled with the `canvas` feature. `OffscreenCanvas` itself is installed by `yuzuko_window` |
| `yuzuko_webgpu` | WebGPU. Compiled with the `webgpu` feature |
| `yuzuko_webgl` | WebGL and WebGL2. Compiled with the `webgl` feature |
| `yuzuko_audio` | Web Audio. Compiled with the `audio` feature |
| `yuzuko_codec` | WebCodecs and `Yuzuko.demux`. Compiled with the `codec` feature |
| `yuzuko_otel` | OpenTelemetry traces, metrics, and logs. Compiled with the `otel` feature. The pipeline and the OTLP client live here. `yuzuko_core` keeps the hooks and does not link this crate unless `otel` is on |

`yuzuko_core` does not depend on winit or wgpu. Feature crates depend on core, and the binary assembles the feature crates.

Host objects are allocated with cppgc so V8 owns their lifetime. GPU resources that have `destroy()` are destroyed explicitly and do not wait for GC.

### Decoder and network libraries

- Image decoders are pure Rust.
- TLS uses rustls with the aws-lc-rs provider.
- The HTTP client uses hyper for HTTP/1.1 and HTTP/2. The `Yuzuko.listenHttp` server parses HTTP/1 with httparse and uses h2 for HTTP/2.
- HTTP/3 uses quinn and h3.

`https:` offers ALPN `h2` and `http/1.1` on TCP. `http:` stays HTTP/1.1.

An `https` origin uses HTTP/3 when a DNS HTTPS or SVCB record offers `h3`, or when a cached `Alt-Svc` `h3` advertisement is still valid, if that target's host and port are granted. Requests share that QUIC connection. A denied target is not contacted.

### Dependency version pins

Versions are pinned in `Cargo.lock`. The oxc crates used for resolution and erasure stay on one version. A `v8` upgrade, and an oxc upgrade, are each their own change.

A wgpu upgrade moves wgpu, naga, vello_gpu, and vello_cpu together. The limits that follow from wgpu 30 are the wgpu 30 row in `docs/deviations.md`.

## Risks

- A level A path or text operation that the rasterizer cannot draw throws `NotSupportedError` on both the GPU and CPU renderers. Do not switch that operation to a second 2D library. The render target stays sRGB unorm8. A `display-p3` or `float16` backing store is not a rasterizer target.
- winit IME differs by OS by more than the specification describes. Split event-sequence tests by OS.
- The WebGPU surface is the list in this file. Behavior outside that list is not implied.
