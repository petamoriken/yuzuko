# Specification deviations

Intentional divergences from the web platform and WinterTC. When an implementation differs from a specification, add an entry under the section for that area in the same change. An unimplemented API must not succeed as a no-op. Leave it absent, or throw `NotSupportedError`.

## Document and realm

### Document

There is no `document`, DOM tree, or `HTMLCanvasElement`. Drawing uses `OffscreenCanvas`.

### Contexts

- `getContext("webgl")` and `getContext("webgl2")` return a context when the runtime is built with `webgl`, and `null` when it is not.
- An unknown kind throws `TypeError`.
- See WebGL.

### Namespaces

- Web standards and WinterTC live on `globalThis`.
- Runtime-specific APIs live on `Yuzuko`.
- There is no global `Window` constructor.
- `window` is absent in every realm.
- HTML defines that property as the same object as the global object.

### `console`

- `console.table` prints like `log` and does not draw a grid.
- `dir` and `dirxml` print like `log`.
- `groupCollapsed` does not hide the following lines.
- Object text is the inspector in `docs/spec.md`.
- `timeStamp` prints a stdout marker because there is no performance panel, and the Console Standard does not define `timeStamp`.

### `Object.prototype.__proto__`

- The Annex B accessor is deleted before user code runs, in the main realm, a dedicated worker, and an `AudioWorklet` processor realm.
- `{ __proto__: null }` in an object literal still sets [[Prototype]].
- `Object.getPrototypeOf` and `Object.setPrototypeOf` still work.
- Reading or assigning `obj.__proto__` uses an own property when one exists, and an assignment creates one, so `Object.assign` of `JSON.parse('{"__proto__": null}')` leaves [[Prototype]] unchanged.
- There is no flag that restores the accessor.

### Idle callbacks

- `requestIdleCallback`, `cancelIdleCallback`, and `IdleDeadline` are own properties of the main `globalThis`, not inherited from a `Window` prototype.
- Dedicated workers do not have them.
- There is no document, so a hidden window does not throttle idle periods.
- An idle period waits while the next timer, host task, or window frame is under 5ms away.

### `navigator.userAgent`

`Yuzuko/<version>`

### High-resolution time

`performance.now()`, `WorkletPerformance.now()`, and event `timeStamp` are not coarsened to 100 µs or 5 µs. This process is not a cross-origin browser context.

### User timing

- `PerformanceEntry.navigationId` is `0`.
- There is no document, so the queue algorithm's document branch does not run.
- The other branch stores null, which `unsigned long long` cannot return.

### `PerformanceObserver`

When one registered observer's buffer is empty, later observers in the same task still run. The algorithm's inline "If entries is empty, return" would stop the task.

### Resource timing

- DNS, connection, TLS, redirect, worker, and interim-response timestamps are 0.
- `requestStart` equals `fetchStart`.
- `finalResponseHeadersStart` equals `responseStart`.
- `encodedBodySize` and `transferSize` are `Content-Length` when that header is present, and `decodedBodySize` otherwise.
- There is no header-size allowance.
- `serverTiming` is a frozen empty array.
- `deliveryType` is `""`.
- `renderBlockingStatus` is `"non-blocking"`.
- A `file:`, `blob:`, or `data:` body is complete when the response is created.
- The buffer starts at 250.
- `clearResourceTimings` does not set that size to 0.
- Only `fetch` and `XMLHttpRequest` record an entry.
- A failure before a response does not add an entry.
- A body that fails after the headers still adds an entry.

### Navigation timing

- There is no document.
- One `PerformanceNavigationTiming` is created the first time the timeline is read.
- `name` is the realm entry URL.
- `startTime` and `duration` are 0.
- `type` is `"navigate"`.
- Redirect, unload, DOM, and load timestamps are 0.
- Inherited resource fields are 0 or empty, except `initiatorType` `"navigation"`.
- `Performance.navigation` and `Performance.timing` are absent.
- A buffered observer registered after the entry exists receives it once.
- `observe` creates the entry before that observer is registered.
- A dedicated worker gets the same entry.

### Event timing

- `startTime` equals `processingStart`.
- There is no separate input timestamp.
- `target` is null.
- `interactionId` is a new positive integer for `pointerdown`, `keydown`, and `click`, and 0 otherwise.
- `interactionCount` counts those interactions even when the entry is not stored.
- The counted types are the list in `docs/spec.md`.
- `first-input` is absent.
- An entry is stored against the smallest `durationThreshold` of the `"event"` observers registered then, or 104 when none are.
- Each observer is notified only at its own threshold.
- A later observer with a lower threshold does not see an event that was not stored.
- A buffered `entryTypes` observer does not apply its threshold again to entries already stored.
- `eventCounts` iterators walk a snapshot.

### Threads

- A dedicated worker runs on its own thread and enters only its own V8 isolate.
- winit stays on the main thread.
- A wgpu device is used from the thread that created it. Pipelines may compile on the host pool.
- Other background work posts completions to a task queue and does not call V8.

### Permissions

- Host read, write, net, env, run, and ffi access follows Permissions in `docs/spec.md`.
- The status is a plain `{ state }` object on `Yuzuko.permissions`.
- `yuzuko run` asks on a terminal when the grant is missing and `--no-prompt` is absent.
- `yuzuko repl` installs the same permission sandbox and does not ask, and it does not read `yuzuko.json`.
- `yuzuko test` installs the same permission sandbox and does not ask, and it does not read `permissions` from `yuzuko.json`.
- A packaged application with a `permissions` object does not ask, and an omitted name is denied.
- A packaged application that omits the key, and a process that never installs a policy, allows every check.
- A denied call throws `Yuzuko.errors.NotCapable`, an `Error` and not a `DOMException`.
- Operating-system permissions still apply, and a packaged application cannot modify its bundle.
- Signals, `args`, `cwd`, and `exit` are not checked.
- A JavaScript, TypeScript, or WebAssembly evaluation import is not a read check when every resolved form is that kind of file.
- An evaluation import of any other file does not read it and throws `TypeError`.
- An import with type text, bytes, or json requires read, except a file in a module graph recorded before evaluation when that file is inside the entry's directory.
- A `file:` worker script and a `file:` `importScripts` load require read.
- A worker URL for `127.0.0.1`, `localhost`, or `web-platform.test` loads the entry-directory file for that path and requires the same read, including the canonical target of a symlink.
- A path check also includes the file the operating system opens when `..` follows a symlink, so a directory grant does not cover that file.
- `stat`, `lstat`, and `remove` name the directory entry and do not require the final symlink's target.
- `stat` still reports that target.
- `remove` with `recursive: true` is denied when a descendant is denied.
- The denial names the requested path, and an import rejection names the path the importer wrote.
- `data:` and `blob:` worker scripts are not a read check.
- Each redirect that `fetch`, `XMLHttpRequest`, or `importScripts` follows is checked again, and a denied hop throws `NotCapable`.
- Starting a child process requires env access for the whole environment.
- A bare run rule matches only a bare command name, and only the executable that name had on `PATH` when the policy was installed.
- A command with no separator does not match a path rule.
- A path run rule matches the file the operating system would execute.
- A prompt answer for a command that contains a separator stores the absolute path resolved when the answer is read, and a later check uses that stored path.
- Starting a child process rejects an `LD_` or `DYLD_` variable unless `run` is granted as a whole.
- A rule for the collapsed path does not match when `..` follows a symlink and would run a different file.
- A grant of a symlink does not run a different target.
- A relative program is resolved from `options.cwd` when that option is set.
- `cwd` is checked before the operating system reports whether the directory exists.
- `Yuzuko.autoUpdate` keeps its own feed client and checks the net permission before it connects.

### Build features

- Optional surfaces are chosen when the runtime, including a packaged application's, is built.
- The default build enables `fetch`, `fs`, `socket`, `udp`, `tcp`, `http`, `signal`, `child`, `ffi`, `window`, `accessibility`, `image`, `canvas`, `webgpu`, `webgl`, `audio`, `codec`, and `otel`.
- `cargo build -p yuzuko --no-default-features` is the JavaScript runtime: `AbortController`, events, URL, encoding, `Blob`, streams, `FormData`, `crypto`, workers, and timers stay.
- The `Yuzuko` object stays, and the feature surfaces are absent on the main global and in a dedicated worker.
- `--no-default-features --features name` selects a subset.
- `fetch` and `socket` are independent.
- `image`, `canvas`, `webgpu`, `webgl`, `codec`, and `accessibility` enable `window`.

### `Yuzuko.test`

- Installed only for `yuzuko test`.
- Absent during `yuzuko run`.
- There is no op or resource sanitizer.

### `Yuzuko.build`

- Present on the main realm and in a dedicated worker in every build, including `yuzuko run`, `yuzuko repl`, `yuzuko test`, and a packaged application.
- The object is frozen.
- `os` is `darwin` on macOS.
- `standalone` is `true` for a packaged application and `false` for `yuzuko run`, `yuzuko repl`, `yuzuko test`, and `yuzuko package`.
- An `AudioWorklet` processor context does not have `Yuzuko`.

### `Yuzuko.version`

- Present on the main realm and in a dedicated worker in every build.
- The object is frozen.
- The own enumerable names are `yuzuko` and `v8`.
- There is no `typescript` field.

### `Yuzuko.pid` and `Yuzuko.ppid`

`Yuzuko.pid` and `Yuzuko.ppid` are writable data properties captured when the realm starts.

### `Yuzuko.memoryUsage`, `Yuzuko.noColor`, `Yuzuko.refTimer`, `Yuzuko.unrefTimer`

- These names are on `Yuzuko` in the main realm and in a dedicated worker in every build.
- There is no `Deno` global.
- `memoryUsage` returns a new object whose own enumerable names are `rss`, `heapTotal`, `heapUsed`, and `external`.
- `rss` is the process resident set.
- The heap figures are the isolate running the call, so a dedicated worker reports its own heap.
- `noColor` is the process-start `NO_COLOR` snapshot: a non-empty value is `true`, and an absent or empty value is `false`.
- `FORCE_COLOR` does not change it.
- A later `Yuzuko.env.set` or `Yuzuko.env.delete` of `NO_COLOR` does not change a later read.
- `refTimer` and `unrefTimer` take the number `setTimeout` or `setInterval` returned.
- Deno also accepts a `Timeout` object.
- An unknown id, a non-positive id, or a value that does not convert with ToInt32 does nothing and does not throw.
- An unreferenced timer does not keep the process alive, including one whose delay has already elapsed.
- It still runs when something else does, including a dedicated worker that has not closed.
- That worker's next wait includes the deadline.
- `clearTimeout` and `clearInterval` still cancel it.
- A new timer starts referenced.

### Event handlers

- An `on*` attribute stores a function and registers it as a bubbling listener.
- `null`, `undefined`, and any other non-function value store `null`, including an object with `handleEvent`.
- HTML keeps that object and does not invoke it.
- The main realm's `onerror` is the five-argument handler.
- A dedicated worker's `onerror` receives the `ErrorEvent`.
- `languagechange`, `online`, and `offline` fire on the realm.
- There is no `onlanguagechange`.
- `onoffline` and `ononline` on a dedicated worker stay `null`, and the main realm does not have those attributes.

### `setImmediate` and `clearImmediate`

- They are globals, as in Node.js and Deno, and no web standard has them.
- `setImmediate` returns a number, not an object, and takes a function only.

## Window and input

### `matchMedia`

- `Yuzuko.Window.matchMedia` follows this window's CSS size and `devicePixelRatio`.
- `media` is the query text passed in.
- `pointer` is `fine`.
- On macOS, `color-gamut` is `p3` when the main display can represent Display P3, otherwise `srgb`.
- `rec2020` does not match.
- `prefers-color-scheme` follows the window theme.
- `prefers-reduced-motion: reduce` follows Accessibility's Reduce Motion setting.
- `prefers-contrast` is `more` when Increase Contrast is on, and `no-preference` otherwise.
- `less` and `custom` do not match.
- On Windows, `prefers-reduced-motion: reduce` matches when Animation effects is off (`SPI_GETCLIENTAREAANIMATION`), `prefers-contrast` is `more` while a contrast theme is on (`HCF_HIGHCONTRASTON`), and before a window reports its theme the scheme is the apps mode (`AppsUseLightTheme`).
- There is no `forced-colors` feature.
- Windows and Linux report `srgb`.
- Linux reports `no-preference` for motion and contrast and the winit theme when a window exists.
- There is no `hover`, `any-pointer`, or `scripting` feature.
- Workers have no `matchMedia`.

### Windows

- `new Yuzuko.Window(options)` extends `EventTarget`.
- `surface` is a `Yuzuko.WindowSurface`, not an `OffscreenCanvas`.
- Its bitmap does not follow later resizes.
- `transferControlToOffscreen()` hands an `OffscreenCanvas` to a worker; the surface itself cannot be transferred.
- `objectFit` is `none`, `contain`, `cover`, `fill`, or `scale-down` (default `scale-down`); the window outside that rectangle is black.
- `imageRendering` is `auto` (default), `smooth`, `crisp-edges`, or `pixelated`.
- `auto` and `smooth` are bilinear.
- `crisp-edges` is nearest-neighbor.
- `pixelated` uses nearest-neighbor to the nearest integer scale, then bilinear to the final size.
- An unrecognized `objectFit`, `imageRendering`, or `cursor` value is ignored, and those keywords are case-insensitive.
- `resizable` defaults to `false` and assigning it updates the live window.
- Startup creates no implicit window.
- `x` and `y` place the frame origin in CSS pixels; omitting both centers it on the primary monitor, or uses `0, 0` when no monitor exists.
- Setting only one of `x` or `y` uses `0` for the other.
- `screenX` and `screenY`, with aliases `screenLeft` and `screenTop`, and `innerX` and `innerY`, are the client origin.
- `outerX` and `outerY` are the frame origin.
- `innerWidth` and `innerHeight` are the viewport.
- `outerWidth` and `outerHeight` are the frame size, including the title bar and borders.
- `moveTo` and `moveBy` move that frame.
- `resizeTo` and `resizeBy` change the viewport.
- `show`, `hide`, and `visible` control OS visibility and do not by themselves change occlusion `visibilityState`.
- `focus` focuses the window.
- `alwaysOnTop` can change after creation.
- `decorations` and `active` default to `true` and are creation-only.
- `active: false` skips the initial focus; it is not a separate non-activating panel.
- `visible` defaults to `true`.
- `maximized` defaults to `false` and is not fullscreen.
- `minWidth`, `minHeight`, `maxWidth`, and `maxHeight` are optional viewport limits.
- An omitted maximum edge is unset in script; when only one maximum is set, the OS limit for the other edge is 100000 CSS pixels.
- `resizeTo` and `resizeBy` clamp to those limits.
- `transparent` defaults to `false` and is creation-only.
- It asks the OS to composite alpha.
- macOS clears the window background.
- Windows uses Desktop Window Manager.
- Wayland and X11 need a compositor.
- Unpainted pixels are clear.
- A fitted bitmap's uncovered area is clear instead of black.
- The swapchain uses premultiplied alpha when the surface offers it.
- There is no `reload`.

### Screen

- `Screen` is on the main global when `window` is enabled.
- `Yuzuko.Window.screen` returns the screen for that window, and reading it returns the same object.
- There is no global `screen` binding, and the attribute is not replaceable.
- CSSOM View puts a replaceable `screen` on the `Window` global.
- `Screen()` and `new Screen()` throw `TypeError` with `Illegal constructor`.
- A headless window, a closed window, and a window whose monitor cannot be read report `width`, `height`, `availWidth`, and `availHeight` as 0, and `colorDepth` and `pixelDepth` as 24.
- On Linux the available size equals the full size.
- `orientation` is absent.

### Frames

- `requestAnimationFrame` on a `Yuzuko.Window` is per window.
- The main global has no `requestAnimationFrame`.
- A dedicated worker has `requestAnimationFrame` and `cancelAnimationFrame`; after those callbacks, each transferred window canvas is copied into the window that owns it.
- The rendering update presents that surface.
- Frames are not throttled while `visibilityState` is `"hidden"`.
- After the window is closed, `requestAnimationFrame` returns `0` and does not queue the callback.
- HTML returns a new handle and stores the callback.
- A dedicated worker's frame period is the slowest refresh rate among the open windows whose canvas that worker holds, or 60 Hz when it holds none.
- HTML uses the owner document's rendering opportunity.
- A reported monitor rate below 10 Hz or above 1000 Hz is treated as 60 Hz.
- A visible window starts its frame on the macOS display link, the Windows vertical blank, or a Wayland frame callback.
- An X11 window has no refresh signal and starts its frame one monitor period after the frame that queued it.
- A Canvas 2D change, a `bitmaprenderer` update, a bitmap copied from a worker frame, and a change to `objectFit` or `imageRendering` are presented on the next event-loop turn, including while the surface is hidden.
- That present does not queue an animation frame.
- HTML waits for a rendering opportunity and does not paint a hidden document.

### `visibilityState`

- `WindowSurface.visibilityState` is `"visible"` or `"hidden"`.
- It follows winit occlusion, so a minimized or fully covered window is `"hidden"`.
- Focus loss does not change it.
- Platforms without `WindowEvent::Occluded` stay `"visible"` until the window closes.
- There is no `document.hidden` or `document.visibilityState`.

### Input

- Pointer events and the mouse events derived from them target `WindowSurface` and propagate through `Window`.
- `stopPropagation` and `stopImmediatePropagation` follow that path.
- Key, IME, wheel, focus, blur, resize, and close target the `Window` only.
- `focus` and `blur` are `FocusEvent`s and do not bubble.
- `pointerId` is per window.
- `pointerrawupdate` is dispatched for each pointer move, including motion reported while the pointer is locked, before the `pointermove` for those samples.
- It bubbles and is not cancelable.
- `getCoalescedEvents()` on it returns one `pointerrawupdate`.
- There is no non-secure context, so the event is not suppressed and `onpointerrawupdate` is present on `Window` and `WindowSurface`.
- Upstream tests that need a document, an element tree, or `test_driver` stay ignored.
- `Touch`, `TouchList`, and `TouchEvent` can be constructed.
- `new Touch` accepts a host `EventTarget`, including a host subclass, and rejects `globalThis`.
- A synthetic `TouchEvent` is not cancelable unless `cancelable` is true.
- A host touch dispatches a trusted `TouchEvent` on that surface as well as the `PointerEvent`.
- `targetTouches` equals `touches` because every contact targets that one surface.
- `pageX` and `pageY` equal `clientX` and `clientY`.
- `radiusX`, `radiusY`, and `rotationAngle` stay 0.
- `altitudeAngle` is `Math.PI / 2`, `azimuthAngle` is 0, and `touchType` is `""`.
- There is no `touch-action`.
- Touch dispatch does not add `pointerover`, `pointerenter`, or `mouseover`.
- `identifier` is the pointer id, and an operating-system touch uses `2 + (winit id % 1_000_000)`.
- Mouse compatibility events still fire unless that `touchstart`, `touchmove`, or `touchend` was cancelled.
- A mouse or pen pointer does not dispatch a `TouchEvent`.
- `layerX` and `layerY` match `offsetX` and `offsetY`.
- There is no stacking context.
- A host `wheel` event has `momentum` false.
- The runtime does not synthesize scroll inertia.
- `DragEvent` can be constructed and does not start an HTML drag-and-drop session.
- `navigator.maxTouchPoints` counts connected touch screens and does not count a trackpad.
- A touch screen that does not report a maximum counts as 1.
- Pointer Events returns 0 when that maximum is unknown.
- Host keyboard and pointer events do not report modifier lock state.
- A constructed event honors the modifier init fields.

### Touch orientation

- An omitted `Touch` `altitudeAngle` is `Math.PI / 2` and an omitted `touchType` is `""`.
- Touch Events defaults those to 0 and `"direct"`.
- An omitted `azimuthAngle` is 0, which matches Touch Events.
- A host touch uses the omitted defaults and does not report a pen angle.

### Legacy event initializers

- `initEvent`, `initUIEvent`, `initMouseEvent`, `initKeyboardEvent`, `initCompositionEvent`, `initCustomEvent`, and `initMessageEvent` replace only the fields named for that call.
- They do not clear `stopPropagation`, `stopImmediatePropagation`, or `defaultPrevented`, and they do not set `isTrusted` to false or `target` to null.
- DOM's initialize operation does both.
- `initMessageEvent` accepts a `MessagePort`, null, or the main realm's global as `source`.
- That global is the `WindowProxy`.
- A dedicated worker's global is not a `WindowProxy` and throws `TypeError`.
- There is no `ServiceWorker`.

### Size

- `Window` `width` and `height` are device pixels and track the drawable.
- `innerWidth` and `innerHeight` are the viewport in CSS pixels and stay at the last size after close.
- `outerWidth` and `outerHeight` are the frame in CSS pixels, including the title bar and borders.
- A headless window reports the viewport for that frame.
- A closed window reports 0.
- CSSOM View uses `long` and returns 0 when the viewport or the client window is missing.
- These four lengths are not rounded to integers.
- `Yuzuko.Window` has no `clientWidth` or `clientHeight`.

### IME

IME is disabled by default. `setImeAllowed` and `setCompositionCaret` are `Window` methods.

### Pointer lock

`requestPointerLock` and `exitPointerLock` belong to `Window`, and so do the change events.

### Keyboard lock

- `navigator.keyboard.lock` and `unlock` are on the main global when `window` is enabled.
- A dedicated worker does not have `keyboard` or `Keyboard`.
- There is no document, permission prompt, or secure-context gate.
- `lock` settles in the same turn and does not reject an earlier call with `AbortError`.
- Fullscreen is not required.
- Escape held for two seconds does not show an overlay and does not leave fullscreen.
- A code is accepted when this runtime can report it as `KeyboardEvent.code`.
- A headless process stores the reservation and does not change operating-system shortcuts.
- macOS uses `PushSymbolicHotKeyMode(kHIHotKeyModeAllDisabled)` only when the list is empty or contains Escape, Tab, Space, MetaLeft, or MetaRight.
- Command-Tab and Command-Option-Escape stay with the system, and the mode does not change without assistive access.
- Windows uses a `WH_KEYBOARD_LL` hook that swallows a reserved key only while this process's window is foreground, then posts the key to that window.
- Ctrl+Alt+Delete is not visible to the hook.
- Linux calls `XGrabKeyboard` only for an empty list on X11.
- Wayland does not grab.
- Blur drops the inhibitor and keeps the reservation.
- Closing the focused window unlocks.

### Keyboard map

- `getLayoutMap` is on `navigator.keyboard` when `window` is enabled.
- There is no secure-context gate.
- The promise settles in the same turn.
- Named keys use UI Events key values, so `Enter` is `"Enter"` and `Space` is `" "`.
- Writing keys are letters, digits, punctuation, `IntlBackslash`, and the numpad.
- A key the operating system does not translate uses a US QWERTY character.
- If the layout cannot be read, every writing key uses that map.
- A dead key is `"Dead"`.
- macOS reads the keyboard layout input source, not the IME, so an input-mode change does not fire `layoutchange`.
- Linux compiles the process XKB keymap and reads it at most once a second.
- A desktop layout switch that does not change that keymap does not fire `layoutchange`.
- The first observation of a layout does not fire the event.
- Codes outside that set, including `IntlYen` and `IntlRo`, are absent.

### Fullscreen

`requestFullscreen` and `exitFullscreen` belong to `Window`.

### Title and cursor

- The constructor `title` sets the initial OS window title.
- `WindowSurface.title` reads and writes it.
- `Window` has no `title` attribute.
- There is no `document`, so there is no `document.title`.
- The default is `"yuzuko"`.
- `cursor` is a `Window` attribute.

### Gamepad

- `navigator.getGamepads()` and `gamepadconnected` / `gamepaddisconnected` are on `globalThis`.
- There is no secure-context gate, permissions policy, or document, so a disconnected document does not suppress the list and a hidden document does not stop haptics.
- An already-connected device is exposed without waiting for a button press.
- A pad with no motion sample keeps `pose` null, `touches` empty, and `hand` `""`.
- A Joy-Con reports `hand` `"left"` or `"right"` for that side.
- DualShock 4 and DualSense touches are normalized to [-1, 1], and `surfaceDimensions` is 1920 by 942 or 1920 by 1080.
- `pose` stays null until a motion sample.
- A physical pad reports no position, so `hasPosition` is false and `position` and `linearVelocity` are null.
- Orientation is the device frame.
- Angular velocity and linear acceleration come from the gyro and the accelerometer.
- Angular acceleration appears after a second sample.
- The scales are 1024 LSB per degree per second and 8192 LSB per g, and calibration is not applied.
- `effects` lists `"dual-rumble"` when that device can play force feedback, then `"trigger-rumble"` when that pad can play it.
- A DualSense lists `"trigger-rumble"` when its trigger output can be written.
- A DualShock 4 does not.
- Trigger magnitudes are not sent to the dual-rumble motors.
- Trigger motors start when `playEffect` is called; the promise still waits for `startDelay` plus `duration`, then the motors stop.
- Two controllers with the same vendor and product follow device-path order.
- Motion and touches update on later polls while a window is open.
- `playEffect` rejects `InvalidStateError` when the gamepad is disconnected, before parameter checks.
- `duration` and `startDelay` use WebIDL `unsigned long long` conversion, and their sum is capped at 5000 ms.
- gilrs plays motors in 50 ms ticks; the promise settles on the capped timeline and then stops the effect.
- Disconnecting a gamepad stops a playing effect and resolves that promise with `"preempted"`.
- `reset` resolves `"complete"` while the gamepad is connected.

### Clipboard

- `navigator.clipboard` `read` / `readText` / `write` / `writeText` require a pointer or key press on the focused `Window` within five seconds.
- There is no permission prompt and no secure-context gate.
- `ClipboardItem` stores any MIME type and any `web ` custom format.
- `supports` reports `text/html`, `text/uri-list`, `image/svg+xml`, and web custom formats.
- `write` stores every representation `supports` accepts.
- An item with none of them rejects `NotSupportedError`.
- macOS publishes those representations in one pasteboard update.
- Windows and Linux publish `text/html` with optional `text/plain` when there is no decodable `image/png`, and otherwise publish `text/plain` and then `image/png`, so the OS pasteboard keeps the image when both are present.
- `text/uri-list`, `image/svg+xml`, and web custom formats stay in the process cache on Windows and Linux.
- Text is published to the OS pasteboard.
- `image/png` is stored as the written bytes and also published as an image when the PNG decodes.
- `copy`, `cut`, and `paste` are `ClipboardEvent`s on the focused surface for Ctrl/Cmd+C, X, and V.
- Host `copy` and `cut` carry an empty read/write `DataTransfer`.
- Host `paste` carries a read-only `DataTransfer` whose `text/plain` entry is the same cache as `readText`, including `""`, and is absent when that cache has no text.
- The paste store does not expose `text/html` or `image/png`.
- A cancelled host `copy` or `cut` publishes `text/plain` only, including `""`, and leaves the pasteboard unchanged when that entry is absent.
- Other `setData` formats stay on the event.
- A script-constructed `ClipboardEvent` does not write the pasteboard.
- `items` and `files` are present.
- `DataTransferItemList` implements `[Symbol.iterator]` as the intrinsic `Array.prototype.values`.
- HTML does not define that iterator.
- `setDragImage` is absent.
- A file added during `copy` or `cut` is not written to the operating system.
- The store stays readable after the event.
- `ClipboardChangeEvent` fires for a successful `write` or `writeText`, and on macOS and Windows when the OS pasteboard changes.
- `types` lists `text/plain`, `text/html`, and `image/png` only, in that order.
- On Windows a DIB is reported as `image/png`.
- `changeId` is the pasteboard sequence on macOS and Windows, and a process-local counter on Linux.
- Linux does not observe other applications' clipboard changes.
- A change while no window is focused is delivered once after the next `focus`.
- WPT files that need `test_driver`, a document, an iframe, a permission prompt, or a permissions policy fail as a file.

### Screen Wake Lock

- `navigator.wakeLock` is on the main global when the `window` feature is enabled.
- A dedicated worker does not have `wakeLock` or `WakeLock`.
- There is no document, permission prompt, permissions policy, or secure-context gate.
- Hiding a window does not release a sentinel.
- Every sentinel shares one platform assertion.
- macOS uses `IOPMAssertionCreateWithName` with type `PreventUserIdleDisplaySleep` and name `Yuzuko`.
- Windows uses `SetThreadExecutionState` with `ES_CONTINUOUS | ES_DISPLAY_REQUIRED`, restored to `ES_CONTINUOUS` when the last sentinel releases.
- Linux spawns `systemd-inhibit --what=idle:sleep --who=Yuzuko --why=screen wake lock --mode=block cat` reading a pipe from the runtime, and closes that pipe and kills the child on the last release, so the lock also ends when the process dies.
- If that program cannot start, or exits without taking the lock because logind is not running, `request()` rejects `NotAllowedError` with `The platform refused the screen wake lock`.
- A sentinel that is never released keeps the assertion until the realm shuts down.
- `test_driver.set_permission` throws, so upstream files that call it fail.
- `wakelock-insecure-context.any.js` expects the constructor to be absent.
- `wakelock-screen-type-on-worker.https.worker.js` expects `NotCapable` from `navigator.wakeLock.request("screen")`.
- Files that need a document or a permissions policy stay ignored or fail as recorded.

### Dialogs

- `Yuzuko.Window.alert`, `confirm`, and `prompt` are native modal dialogs for that window.
- They are not global `alert`, `confirm`, or `prompt`, and there is no `<dialog>`.
- A headless process throws `NotSupportedError`.
- Button labels start as OK, Cancel, Open, Save, and Select.
- `Yuzuko.setDialogLabels` replaces the labels the runtime draws and does not open a dialog.
- A dedicated worker does not have it.
- macOS alert, confirm, and prompt use `ok` and `cancel`.
- The Windows prompt uses them.
- Linux alert, confirm, prompt, and the file chooser use the configured labels instead of GTK stock buttons.
- Windows alert and confirm stay on `MessageBox` in the operating-system language.
- macOS and Windows file and directory dialogs keep the system buttons.
- The message and the title are not translated.
- `prompt` returns `null` when cancelled and `""` when the field is cleared and accepted.
- Linux uses GTK 3 and does not parent the dialog to the winit window.
- `pickFiles` is the only file dialog.
- `mode` is `"open"`, `"save"`, or `"directory"`, and an omitted mode is `"open"`.
- It is synchronous and returns absolute paths, or `null` when cancelled or the selection is empty.
- `"open"` with `multiple: false`, `"save"`, and `"directory"` each return a one-element array.
- There is no `pickSaveFile` and no `pickDirectory`.
- The Linux chooser is unparented.
- A headless process throws `NotSupportedError`.
- `"directory"` can create a directory.
- macOS uses `NSOpenPanel` and selects directories only.
- Linux uses an unparented GTK 3 `SelectFolder` chooser.
- Windows uses `SHBrowseForFolder`, parented to the window, with `BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX`, and sets the caption to the window title.
- There is no File System Access API.
- For `pickFiles` `filters`, macOS applies the union of the extensions and does not show a separate choice for each filter `name`.
- A filter whose extensions contain `*` may sit beside other filters.
- Windows and Linux show that filter as its own choice.
- If any filter is `*` or `filters` is omitted, macOS allows every file.

### File drop

- `dragenter`, `dragover`, `dragleave`, and `drop` target `WindowSurface` and bubble to `Window`.
- They are not delivered to `Yuzuko`.
- `dragleave` is not cancelable.
- The other three are.
- None are composed.
- Coordinates are 0.
- One hover batch dispatches one `dragenter` and one `dragover`.
- `preventDefault` does not reject the operating-system drop.
- Each event has its own `DataTransfer`.
- The events before `drop` are protected, so `files` is empty and `getAsFile` returns null.
- `drop` is read-only.
- `setDragImage` is absent.
- `DataTransferItem.webkitGetAsEntry` is absent.
- There is no drag image and no element hit testing.
- There is no `filehover`, `filehovercancel`, or `filedrop` event.
- Reading a dropped `File` does not check read permission and does not store a grant.
- Dropped file paths are made absolute and are not canonicalized.
- A directory or a missing path is an empty `File`.
- Consecutive files from one hover or one drop become one event of each kind.
- Wayland does not report file drops.
- macOS, Windows, and X11 do.
- A headless window receives the events only through `Yuzuko.__test.inject`.

### Menu bar

- `Yuzuko` is an `EventTarget`.
- `Yuzuko.Menu` and `Yuzuko.setMenu(menu)` install one application menu.
- A selection dispatches `menuclick` on `Yuzuko` and the event's `action` is that item's string.
- On macOS the menu is the app menu.
- On Windows the same menu is attached to the focused window with `muda`.
- On Linux `setMenu` installs a GTK menu bar in a utility window when the process is not headless, and throws `NotSupportedError` when GTK cannot start.
- `Window.setContextMenu` stores a menu that may contain top-level actions.
- An uncancelled `contextmenu` shows that stored menu.
- `showContextMenu(menu, x, y)` shows the menu argument and does not replace the stored menu.
- `menuclick` for either menu is dispatched on the window.
- On Linux `showContextMenu` opens a GTK popup at the client point when the window reports a screen position, and at the pointer otherwise.
- A popup with no window throws `NotSupportedError`.
- `setContextMenu` does not show a menu.
- A headless `showContextMenu` throws `NotSupportedError`, and the `contextmenu` default action does not throw.

### Tray and dock

- `Yuzuko.Tray` is a status item.
- `bounds` uses the main screen scale when one exists, and is `null` when the icon rectangle is unavailable, including the Linux AppIndicator backend.
- `setTooltip` throws `NotSupportedError` on Linux.
- `template: true` throws `NotSupportedError` except on macOS.
- Replacing or clearing a tray menu throws `NotSupportedError` on Linux.
- `Yuzuko.dock.setBadge`, `setVisible`, and `setMenu` are macOS Dock operations and throw `NotSupportedError` on Windows and Linux.
- `bounce()` uses `NSApp.requestUserAttention` on macOS.
- On Windows and Linux it requests attention for an open window and throws `NotSupportedError` when none is open.
- `reopen` is delivered only on macOS.
- There is no WebView tray panel.

## Drawing

### Canvas 2D execution

- `CanvasRenderingContext2D.lang` defaults to `"inherit"`.
- There is no document and no `<canvas>` element, so `"inherit"` and `""` both shape with an unknown language.
- `direction` defaults to `"inherit"` and, with no document, is shaped left to right.
- `small-caps` in the `font` shorthand is serialized and selects the `smcp` feature when that feature changes the glyphs.
- Otherwise lowercase letters are shaped at 0.7 of the font size.
- `cursive` and `fantasy` are shaping families, mapped to the platform cursive and fantasy fonts.
- A tag the text stack cannot parse is stored and shaped as unknown.
- The rasterizer paints sRGB unorm8.
- `Yuzuko.canvasRenderer` is `"gpu"` or `"cpu"`.
- `YUZUKO_CANVAS` can pin it.
- `getContext` and `ImageDataSettings` reject `"srgb-linear"` and `"display-p3-linear"` with `TypeError`.
- `toneMapping.mode` is stored and returned as `"standard"` or `"extended"`.
- `toneMapping.mode` `"extended"` does not select the swapchain.
- A float16 store uses an extended swapchain color space when the surface advertises that pair.
- Otherwise presentation quantizes to the sRGB unorm8 swapchain, so `"extended"` does not raise output headroom on that surface.
- `display-p3` and `float16` stores keep `putImageData` and matching `drawImage` samples.
- An opaque axis-aligned solid `fillRect` on a float16 store is written in that store's color space at float16 precision, including encoded components outside 0..1.
- Other path, text, and gradient paints are converted from that sRGB unorm8 result.
- `getImageData` throws `TypeError` when the source rectangle exceeds the bitmap limit.
- The HTML `getImageData` steps define `IndexSizeError` for a zero width or height.
- `imageSmoothingEnabled: false` samples nearest.
- `"low"` samples bilinear.
- `"medium"` samples bicubic.
- `"high"` prefilters a scaled `drawImage` with Lanczos-3 when the axis-aligned scale is outside about 2% of 1:1, then paints that bitmap bilinearly.
- That 1:1 case uses bilinear sampling for every quality.
- A pattern has no destination size when it is recorded, so `"medium"` and `"high"` both sample bicubic.
- A layer bitmap stays nearest.
- Float16 images and resample targets whose edge exceeds 8192 or whose area exceeds 8 million pixels fall back to bicubic.
- A `font` family list uses the first family that resolves: a loaded family from that realm's `FontFaceSet` (`Yuzuko.fonts` on the main global, `self.fonts` in a worker), or `sans-serif`, `serif`, `monospace`, `cursive`, or `fantasy`.
- A `font` value that names only an unregistered family is stored and shaped as `sans-serif`.
- A plain SVG `drawImage` stays vector and ignores `imageSmoothingEnabled`.
- A filter, a shadow, or another composite operator rasterizes that draw once.

### Presentation

- Present uses an explicit `SurfaceColorSpace`, never `Auto`.
- An sRGB unorm8 canvas uses `Srgb` with `Bgra8Unorm` or `Rgba8Unorm` when that format lists `Srgb`, otherwise another unorm8 format that lists it.
- A Display P3 unorm8 canvas uses `DisplayP3` with `Bgra8Unorm` or `Rgba8Unorm` when that pair is listed, and is converted to the sRGB unorm8 swapchain otherwise.
- An `*Srgb` format is not used for Display P3, because that format applies the sRGB transfer on write and the canvas samples are already encoded.
- A float16 canvas uses `Rgba16Float` with `ExtendedDisplayP3` or `ExtendedSrgb` when that pair is listed.
- Otherwise it is quantized to the sRGB unorm8 swapchain.
- The rasterizer still paints path, text, and gradient samples as sRGB unorm8.

### WebGPU device

- One process `wgpu::Device` is shared with Canvas 2D.
- A dedicated worker's `navigator.gpu` creates a separate device on that worker's thread.
- The device is created with every WebGPU feature the adapter supports, wgpu timestamp writes inside encoders and passes, wgpu external textures, and wgpu's 16-bit normalized formats when `rg11b10ufloat-renderable` is also supported.
- That pair is advertised as `texture-formats-tier1`.
- Device creation tries that set, then keeps timestamps and adds each remaining feature the device accepts.
- `requestDevice` rejects a feature the shared device does not have, and rejects `requiredLimits` the shared device cannot satisfy.
- `GPUAdapter.features` and `GPUAdapter.limits` are that device's features and limits.
- `subgroups` is listed when the shared device supports subgroup operations.
- A device that lists it accepts `enable subgroups;` in WGSL.
- That enable is replaced with spaces of the same length before compilation, because the shader compiler rejects the directive, and `getCompilationInfo` offsets still address the original source.
- `subgroupBarrier` also needs the adapter's subgroup-barrier capability.
- A device that supports subgroup operations without that capability, which is typical on Direct3D 12, still lists `subgroups`, and a shader that calls `subgroupBarrier` fails pipeline creation.
- A subgroup built-in used without `enable subgroups;` still compiles when the process device supports subgroups, including on a compatibility device that did not request the feature.
- `subgroup-size-control` is absent: the enable directive and `@subgroup_size` are rejected.
- `atomic-vec2u-min-max` is absent: the enable directive and atomic min and max on `atomic<vec2u>` are rejected.
- `texture-formats-tier2` is absent: read-write storage for those formats is unavailable.
- `texture-component-swizzle` is absent: a `swizzle` other than `"rgba"` throws `NotSupportedError`.
- `texture-compression-unaligned` is absent: a compressed texture whose width or height is not a multiple of the block size is rejected.
- `destroy` loses that JavaScript device only.
- `GPUDevice.lost` resolves from `destroy`, not from garbage collection.
- `wgslLanguageFeatures` contains `readonly_and_readwrite_storage_textures`, `packed_4x8_integer_dot_product`, and `pointer_composite_access`.
- `GPUAdapter.limits` and a `GPUDevice` without `requiredLimits` publish the WebGPU core defaults when the shared device meets them.
- `maxBindGroupsPlusVertexBuffers` is that device's wgpu limit.
- It is 24 for the wgpu defaults and can be lower on a downlevel adapter.
- A downlevel adapter that cannot meet those defaults, such as the GL driver in WSLg with two color attachments, gets a process device with the adapter's own limits, and those are published.
- `core-features-and-limits` is absent in that case, and the limits are not replaced with the WebGPU compatibility defaults.
- A buffer larger than the reported `maxBufferSize` records a validation error even when the shared device could allocate it.
- `requiredLimits` reads only the object's own properties.
- A requested limit that is worse than the published default does not lower it.
- An uncaptured error is dispatched as `uncapturederror` on every live JavaScript `GPUDevice` on that thread.
- Devices on one thread share that thread's wgpu device.
- A dedicated worker's device is separate from the process device.
- An out-of-range copy can dispatch one event from the command encoder and another from `queue.submit`.
- When no wrapper is alive the error is printed.
- A resource used with another JavaScript `GPUDevice` records a validation error on the caller, even though those devices share one wgpu device.
- `GPUAdapterInfo` is an illegal constructor.
- `adapter.info` and `device.adapterInfo` are different objects, and each access returns the same object.
- A subgroup size the adapter reports as 0 reads as `undefined`.

### WebGPU canvas

- `getCurrentTexture` returns the same `GPUTexture` until that surface's rendering update.
- An `OffscreenCanvas` that is not a window's `surface` has no frame, so the texture stays until `unconfigure`, resize, or disposal.
- Canvas textures also get `TEXTURE_BINDING`, `COPY_SRC`, and `RENDER_ATTACHMENT` so the present blit and readback can use them.
- `alphaMode` `"opaque"` presents with output alpha 1.
- `"premultiplied"` blits the stored texels, and the OS composites them when the swapchain alpha is premultiplied.
- `display-p3` is accepted and `copyExternalImageToTexture` converts into `"srgb"` or `"display-p3"`.
- Present uses `DisplayP3` when the surface lists that pair for a non-sRGB unorm8 format, and converts to sRGB otherwise.
- `GPUCanvasContext.label` stays `""`.
- `getConfiguration` returns that stored configuration.
- `toneMapping.mode` `"extended"` throws `NotSupportedError`.

### WebGPU copy

- `copyExternalImageToTexture` copies an `ImageBitmap`, an `ImageData`, an `OffscreenCanvas`, or a `VideoFrame`.
- There is no `HTMLImageElement`, `HTMLCanvasElement`, or `HTMLVideoElement`.
- `getMappedRange` returns a copy of the mapped bytes.
- `unmap` writes a write-only mapping back and detaches that `ArrayBuffer`.
- A mapping that sets both read and write is mapped for reading, and `unmap` writes it back with `queue.writeBuffer`, so that buffer also needs `COPY_DST`.
- `destroy` detaches without writing back.

### WebGPU subset

- Blend state and alpha to coverage are applied.
- `unclippedDepth: true` requires `depth-clip-control` and otherwise throws `NotSupportedError`.
- `depth32float-stencil8` works when that feature is enabled and otherwise throws `NotSupportedError`.
- `externalTexture` and `importExternalTexture` copy a `VideoFrame` into an RGBA external texture when the process device supports wgpu external textures, and otherwise throw `NotSupportedError`.
- There is no `HTMLVideoElement`.
- A `src1` blend factor throws `NotSupportedError` without `dual-source-blending`.
- Multisample `count` is 1 or 4, and a color attachment may set `resolveTarget`.
- Storage texture `access` may be `read-only`, `read-write`, or `atomic`; an access the format does not allow is a validation error.
- `setViewport` and `setScissorRect` are on the render pass.
- `pushDebugGroup`, `popDebugGroup`, and `insertDebugMarker` are on the command encoder, the render pass, and the compute pass.
- An empty `popDebugGroup` is reported when `finish()` encodes the command buffer, including a pop recorded on a pass.
- A render bundle encoder's `pushDebugGroup`, `popDebugGroup`, `insertDebugMarker`, `setViewport`, and `setScissorRect` throw `NotSupportedError`.
- wgpu's `RenderBundleEncoder` does not record them.
- `createPipelineLayout` with more than 8 bind group layouts records a validation error and returns an empty layout, because wgpu panics on a longer list.
- `compilationHints` are validated and do not specialize the shader.
- `xrCompatible: true` resolves `null`.
- A compatibility-defaulting device enforces the host compatibility checks and not the shader checks: `sample_mask`, `sample_index`, linear and flat-first interpolation, `textureLoad` of a depth texture, a non-comparison sampler on a depth texture, `dpdxFine`, `dpdyFine`, `fwidthFine`, inter-stage variable limits, texture-builtin pairing limits, and shader binding matching.
- A core-defaulting device that lacks `core-features-and-limits` does not apply those host checks either.
- A render pass that exceeds `maxDrawCount` records an out-of-range scissor when the pass ends, so the validation error names the scissor.
- A query set with count 0 reports 0.
- The allocation contains one query, because wgpu rejects an empty set.
- `GPUQuerySet.destroy` releases the query set.
- A later `resolveQuerySet` is recorded one index past the end, because wgpu's deferred resolve panics when it copies a destroyed set, and that records a validation error.
- `writeTimestamp` on a destroyed query set records an index one past the end for the same reason.
- An index outside the set is a validation error.
- The inside-encoder and inside-pass timestamp capabilities are wgpu features and are not listed in `GPUDevice.features`.
- `onSubmittedWorkDone` and `mapAsync` resolve from a poll about every millisecond, on the thread that created the device.
- A lost device resolves `undefined`.
- `copyBufferToTexture` copies into the requested mip, origin, and extent.
- A `"timestamp"` query set throws `NotSupportedError` when `timestamp-query` is not enabled.
- The binding is handwritten rather than generated.
- A valid `createTexture` allocates the requested dimension, mip count, and array layers.
- An invalid descriptor or an estimated size above 2 GiB records the error and the GPU resource is the 1×1 `rgba8unorm` stand-in.
- Getters report the requested `depthOrArrayLayers`, `dimension`, and `mipLevelCount`.
- `createView` checks dimension, mip levels, and array layers against that request, including a cube whose width and height differ.
- A view of an allocated texture uses that range.
- A view of the stand-in that does not fit is a default 2D view.
- A zero size, a zero mip count, a zero usage, a usage the format does not allow, a size past the device limit, a mip count the size cannot hold, a sample count other than 1 or 4, a multisampled format that cannot be sampled, a 1D render attachment, a transient attachment that is not 2D or whose mip count or layer count is not 1, a dimension the format cannot use, or a format whose feature is not enabled records a validation error.
- Optional compressed formats and `texture-formats-tier1` formats are recognized, and a missing feature records a validation error.
- With `texture-formats-tier1`, validation accepts the tier-1 render, multisample, blend, resolve, and read-only or write-only storage usages.
- wgpu's WebGPU table does not list every one of those.
- The allocated texture keeps only that table's usages and drops a sample count the table cannot sample.
- A bind group layout or pipeline whose read-only or write-only storage format is outside wgpu's guaranteed table records a validation error.
- The format is not rewritten.
- `read-write` that the format does not allow is a validation error.
- A zero-length vertex or index binding is not passed to wgpu (issue 3170).
- An offset of 0 and a size of 0 unsets the vertex slot.
- A size of 0 at a non-zero offset leaves the slot unchanged.
- `GPUVertexFormat` `"snorm10-10-10-2"` throws `NotSupportedError`.
- A render pipeline with no fragment state and no depth-stencil state is a validation error, because wgpu requires a render target.
- `queue.writeTexture` writes the requested mip, origin, aspect, and extent.
- A `swizzle` other than `"rgba"` throws `NotSupportedError`.
- `depthSlice` selects one slice of a 3D color view.
- A slice on a view that is not 3D, a missing slice on a 3D view, or a slice past that mip level's depth is a validation error.
- `draw` and `drawIndexed`, on a pass or a bundle, make that pass or bundle invalid when `firstVertex + vertexCount`, `firstIndex + indexCount`, or `firstInstance + instanceCount` is larger than 4294967295, because wgpu takes those ranges as `u32`.
- WebGPU checks those sums only against bound buffers.
- A depth or stencil texture is not cleared.
- A color texture that is not `COPY_DST` and not a 2D render attachment is not cleared.

### Images

- `createImageBitmap` uses the first frame of an animated image.
- `ImageDecoder` returns each frame of an animated PNG, WebP, JPEG XL, or GIF, with `timestamp` and `duration` in microseconds, and does not advance those frames.
- A GIF with one frame is still: `animated` is false, `repetitionCount` is 0, and `duration` is null.
- Two or more frames are animated.
- A delay below 2 centiseconds is 100 ms.
- A Netscape loop count of 0, and a file with no loop block, set `repetitionCount` to `Infinity`.
- A count of `n` greater than 0 sets it to `n - 1`.
- Disposal `background` clears that rectangle to transparent, not to the GIF background color.
- Disposal `previous` restores the canvas from before the frame.
- A transparent sample does not replace the pixel under it.
- BMP is one still sRGB frame: headers of 40, 108, or 124 bytes, an 8-bit palette, 24-bit BGR, opaque 32-bit `BI_RGB`, and 32-bit `BI_BITFIELDS`, bottom-up or top-down.
- RLE and other compression are rejected.
- A 32-bit `BI_RGB` alpha byte is ignored.
- Stored color spaces are `"srgb"` and `"display-p3"`.
- Any other source profile is converted to sRGB.
- Sample formats are unorm8 and float16.
- Limits are a longer edge of 16384 and 100 million pixels.
- `ImageDecoder` decodes every frame of an animation when it reads the file, not when a frame is asked for, so the frames of one animation together are limited to 268435456 pixels, and a larger animation rejects with `The image is too large`.
- `resizeQuality` `"pixelated"` and `"low"` are nearest-neighbor.
- `"medium"` and `"high"` use a triangle filter.
- `premultiplyAlpha: "default"` leaves samples unpremultiplied.
- JPEG XL orientation is applied by the decoder before `flipY`.
- An AVIF color item is profiles 0–2 at 8, 10, or 12 bits, including 4:2:0, 4:2:2, 4:4:4, and monochrome.
- `ImageDecoder` returns that picture as a YUV `VideoFrame`, and monochrome is stored as 4:2:0 with neutral chroma.
- An `nclx` colour property on the primary item replaces the sequence header color.
- When that property is absent, the sequence header color is stored.
- `drawImage`, `createPattern`, `createImageBitmap`, and `copyExternalImageToTexture` use an unorm8 sRGB image: matrices 5 and 6 use BT.601, identity reads the Y plane as G, the U plane as B, and the V plane as R, after range expansion, and any other matrix uses BT.709.
- Full and limited range follow the header.
- PQ and HLG transfers are not applied.
- An alpha item is composited into that display image, and the frame format stays the color format.
- `ImageDecoder` reads a progressive `avis` sequence as its own track when a still primary is also present.
- Frame duration is the media sample delta over the media timescale.
- A fragmented image sequence is not read.
- A separate alpha track on that sequence is not composited.
- Rotation, clean aperture, and ICC are not applied.
- An SVG `Blob` is decoded only when `canvas` is enabled.
- `ImageDecoder.isTypeSupported("image/svg+xml")` stays false, and `ImageDecoder` does not decode SVG.
- SVG filters, masks, non-normal blend modes, `foreignObject`, animation, and scripts are dropped.
- Filter children are still drawn.
- A pattern paint is skipped.
- Group opacity multiplies each shape and does not isolate the group.
- `resizeQuality` does not resample an SVG.
- `imageSmoothingEnabled` does not apply to a vector `drawImage`.
- `createPattern`, `transferFromImageBitmap`, `new VideoFrame`, and `copyExternalImageToTexture` rasterize an SVG bitmap at its bitmap size.
- An SVG does not use that realm's `FontFaceSet` unless `Yuzuko.svgUseLoadedFonts` is true.
- A resource that is not a `data:` URL or a fragment rejects the image.
- SVG 2 auto-wrapped text is a horizontal `<text>` with `inline-size`.
- `shape-inside`, `shape-subtract`, `shape-margin`, `text-orientation`, `text-combine-upright`, `text-autospace`, `text-emphasis`, `hanging-punctuation`, `text-transform`, and `unicode-bidi` other than the default are not applied.
- `vertical-lr` is drawn as `vertical-rl`.
- A `<textPath>` stays on the unwrapped layout when `inline-size` is also set.
- Extra `x`, `y`, `dx`, `dy`, and `rotate` values on a wrapped element are ignored.
- Wrapped `text-decoration` is a solid underline, overline, or line-through and does not skip ink.
- A wrapped `<text>` in a clip path, or in a nested SVG image, keeps the unwrapped outlines.
- An `@media` rule is not applied.
- A descendant `direction` does not open a bidi embedding.
- A geometry length `usvg` can already parse, including a plain `em`, `ex`, or percentage, is left on that resolver.
- Its default font size is 12px, so `x="2em"` is 24px when no font size is set.
- The same unit inside `calc()` uses the CSS font size, initially 16px.

### `colorSpaceConversion`

- `"none"` keeps an sRGB or Display P3 source in that space.
- HTML says `"none"` ignores the profile.
- `"default"` keeps those two spaces as well, and drawing converts into the destination canvas.
- A profile that is neither is converted to sRGB for either setting.

### JPEG XL encoding

- `convertToBlob` encodes `image/jxl` with a pure-Rust modular encoder and does not link `libjxl`.
- The file is sRGB.
- `quality` 1 is lossless.
- A lower `quality` quantizes color and keeps alpha exact.
- A fully transparent pixel is stored as RGB 0.
- WebP encoding is lossless, so `quality` does not change those bytes.

### Canvas 2D

- A recognized `globalCompositeOperation`, including `clear` and the blend modes, is stored with the canvas state and restored by `save`, `restore`, `reset`, and `endLayer`.
- Painting uses that operator inside the current clip.
- `lighter` adds the premultiplied colors and saturates.
- `shadowBlur`, `shadowColor`, `shadowOffsetX`, and `shadowOffsetY` are stored the same way.
- Invalid values are ignored.
- Entering a layer resets those shadow attributes and the composite operation.
- A shadow is painted when the color alpha is nonzero and the blur or an offset is nonzero.
- It is an offset Gaussian of the shape alpha, including parts outside the canvas and outside the clip, with σ = `shadowBlur` / 2.
- σ above 128 is blurred on a downsampled plane and sampled back, up to 4096.
- The shadow bitmap still extends 384 canvas pixels, and samples outside that margin are clipped.
- A filter `blur()` uses the same downsample on its whole bitmap.
- The shadow is colored by `shadowColor` and composited before the shape.
- Offsets are canvas pixels and are not transformed.
- `clearRect` and `putImageData` ignore the operator and the shadow.
- A command list that is not plain `source-over` is rasterized on the CPU.
- A `filter` is applied to the drawing on a separate premultiplied bitmap.
- Filter lengths are canvas pixels and are not scaled by the current transform.
- `em` and `rem` use the canvas font size, whose default is 10px.
- `ex` and `ch` are half that size, `cap` is 0.7 of it, `ic` equals it, and `lh` and `rlh` are 1.2 times it.
- Viewport and container units use the canvas bitmap, with horizontal writing assumed: width for `vw`, `vi`, `cqi`, and the dynamic, small, and large variants; height for `vh`, `vb`, `cqb`, and those variants; the smaller side for `vmin`; the larger side for `vmax`.
- Absolute units use 96 CSS pixels per inch.
- A `url()` function clears the ink.
- When a filter is set, the shadow is included in the filtered bitmap and composited once.
- `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, and `color-mix()` convert to sRGB and serialize as `color(srgb ...)`, so the function name is not round-tripped.
- `color(display-p3 ...)` still round-trips.
- `color(srgb-linear ...)` is encoded and serialized as `color(srgb ...)`.
- `light-dark()` always uses the light color.
- Relative colors (`from` an origin color, then components) are computed in the destination space and serialize the same way.
- `lch()` percentage chroma uses 150 as `100%`.
- `color-mix()` accepts `srgb`, `srgb-linear`, `display-p3`, `lab`, `oklab`, `lch`, `oklch`, `hsl`, `hwb`, `xyz`, `xyz-d50`, and `xyz-d65`.
- `xyz` is `xyz-d65`.
- `color()` accepts `xyz`, `xyz-d50`, and `xyz-d65` as well.
- Those mixes and `color(xyz ...)` still serialize as `color(srgb ...)`.
- A hue method is accepted only in a polar space.
- Color components accept `calc()`.
- Filter lengths do not.
- A `beginLayer` filter string that does not parse throws `TypeError`; the tentative layer tests treat some of those strings as omitted.
- HTML removed `CanvasFilter` in August 2022 ([whatwg/html#7874](https://github.com/whatwg/html/pull/7874)) for lack of multi-implementer agreement.
- A filter dictionary throws `TypeError` because that interface is not in the specification.
- `actualBoundingBox*` is glyph-outline ink from skrifa bounds, relative to `textAlign` and `textBaseline`, and is not rasterized coverage.
- An empty outline reports zeros.
- `CanvasPattern.setTransform` throws `TypeError` when a component and its alias disagree, and the pattern is still painted with the identity transform.

### Canvas 2D line dashes

- A stroke whose dash list would cut the path into more than 1,000,000 dashes is drawn solid, as Chromium's Skia does.
- Stroked text estimates its outline as 16 em per glyph for that count.
- HTML does not limit the number of dashes.

### WebGL

- `WebGL2RenderingContext` does not inherit `WebGLRenderingContext`.
- There is no `HTMLCanvasElement`.
- The drawing buffer is read with `readPixels`.
- `antialias` is reported false.
- `powerPreference` is ignored and reported `"default"`.
- `lineWidth` is stored and the raster width stays 1.
- Dither and sample coverage are stored and do not change fragments.
- `polygonOffset` units are truncated toward zero to a signed 32-bit integer, and a magnitude outside that range saturates.
- `hint` is stored and does not change mipmap or derivative quality.
- Multisampled rendering is a color resolve.
- `MAX_SAMPLES` is 4, and a request from 1 to 4 allocates 4 samples.
- The default framebuffer stays single-sample because `antialias` is false, so its `SAMPLE_BUFFERS` and `SAMPLES` stay 0.
- A multisampled color blit resolves only when both rectangles cover the whole attachment, through wgpu's whole-texture resolve.
- Depth and stencil are not copied: a mask of only those bits records `INVALID_OPERATION`, and a mask that also includes color copies the color and then records `INVALID_OPERATION`.
- `readPixels` of a multisampled attachment records `INVALID_OPERATION`.
- A GLSL ES 1.00 or 3.00 shader is rewritten to desktop GLSL 450 and compiled with naga.
- A constant matrix chosen with `?:` is the sum of both choices weighted by the condition, so an infinite or NaN element in the other choice makes that element NaN.
- Samplers are a separate texture and sampler.
- A sampler-array index that is not a constant integer fails to compile.
- Loose uniforms are one std140 block.
- `MAX_VERTEX_ATTRIBS` is at most 8.
- Texture-unit counts follow the device and stop at 32, so a device with fewer than 16 sampled textures or samplers per stage is below the WebGL 2 minimum.
- `CONSTANT_ALPHA` uses the same blend factor as `CONSTANT_COLOR`.
- Attaching a second shader of the same stage is `INVALID_OPERATION`.
- `RGBA4`, `RGB565`, and `RGB5_A1` renderbuffers are stored as RGBA8.
- `STENCIL_INDEX8` is stored as a depth-24-plus-stencil format.
- `getRenderbufferParameter` reports those stored sizes, so a depth component is 24 bits.
- An integer uniform read by `getUniform` is that stored number.
- `bufferData` rejects a size above 256MB.
- `drawArrays` and `drawArraysInstanced` record `OUT_OF_MEMORY` when the vertex count or the instance count is above 16777216, and do not build that index list.
- `texImage2D`, `texSubImage2D`, `texImage3D`, and `texSubImage3D` accept an `OffscreenCanvas`, a `Yuzuko.WindowSurface`, an `ImageData`, an `ImageBitmap`, or a `VideoFrame`, and upload it as unsigned byte `RGBA`, `RGB`, `ALPHA`, `LUMINANCE`, or `LUMINANCE_ALPHA`.
- Another type or format records `INVALID_OPERATION`, so a half-float or float upload from those sources is not converted.
- There is no image or video element source. Any other value throws `TypeError`.
- `getExtension` on a WebGL 1 context returns an object for:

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
- It also returns `OES_texture_float` and `OES_texture_float_linear` when the device supports `float32-filterable`, `EXT_float_blend` when it supports `float32-blendable`, the BC extensions when it supports `texture-compression-bc`, `WEBGL_compressed_texture_etc` and `WEBGL_compressed_texture_etc1` when it supports `texture-compression-etc2`, `WEBGL_compressed_texture_astc` when it supports `texture-compression-astc`, and `EXT_texture_filter_anisotropic` when anisotropic filtering is available.
- On WebGL 2, `getSupportedExtensions` lists `EXT_color_buffer_float`, `KHR_parallel_shader_compile`, `WEBGL_debug_renderer_info`, `WEBGL_debug_shaders`, `WEBGL_lose_context`, and `WEBGL_multi_draw`, plus the device-dependent names above except `OES_texture_float` when the device has the feature.
- `getExtension` returns null for the names the specification moved into core, including `EXT_sRGB`, `EXT_color_buffer_half_float`, `OES_texture_float`, `OES_texture_half_float`, `OES_texture_half_float_linear`, and `WEBGL_depth_texture`, and for `WEBGL_color_buffer_float`.
- Those features work without the call.
- `getExtension` returns null for any other name.
- 32-bit float upload is `INVALID_OPERATION` when the device lacks `float32-filterable`, because sampling stays filterable.
- `OES_texture_float_linear` and `EXT_float_blend` are absent in that case, and `EXT_float_blend` is also absent without `float32-blendable`.
- A depth texture is sampled as binary16 `(d, d, d, 1)` because wgpu forbids a copy into a depth format.
- A shadow sampler reads the 32-bit depth image instead.
- The attachment is `depth32float`, or `depth32float-stencil8` when that feature is enabled.
- The stencil plane of `UNSIGNED_INT_24_8` stays 0.
- WebGL 2 defines a depth image, including `DEPTH32F_STENCIL8`, on `TEXTURE_2D`, `TEXTURE_CUBE_MAP`, and `TEXTURE_2D_ARRAY`.
- A texture stores one format, so `texImage*` that changes the format of a mutable color texture drops its levels in the old format.
- A sized color format with fewer than four channels is stored with four.
- `R11F_G11F_B10F` and `RGB10_A2` are stored as binary16, and `RGB10_A2UI` as 16-bit unsigned integers.
- Compressed formats need the adapter feature and are not color-renderable.
- `generateMipmap` does not build a compressed or depth chain.
- `texStorage2D` of an enabled compressed format allocates that image.
- A pixel-unpack buffer offset stays `INVALID_OPERATION`.
- `TEXTURE_3D` compressed image data is `INVALID_OPERATION` unless the device enabled the matching sliced-3D feature.
- ETC2 has no 3D image.
- A transform-feedback capture whose generated compute shader fails to compile records `INVALID_OPERATION` on the draw.
- `drawingBufferToneMapping` mode `"extended"` does not change rasterization or `readPixels`.
- PVRTC, mirror-clamp, 16-bit normalized formats, dual-source blending, and multiview stay absent.
- Anisotropy is 16 only when the downlevel flag exists, and the sampler applies it only when min is `LINEAR_MIPMAP_LINEAR` and mag is `LINEAR`.
- `getTranslatedShaderSource` returns the GLSL 450 rewrite.
- `COMPLETION_STATUS_KHR` is true because compile and link are synchronous.
- `readPixels` of a half-float or 32-bit float color buffer stays `INVALID_OPERATION`.
- An `RGB10_A2` buffer reads with `RGBA` and `UNSIGNED_BYTE`.
- `#extension` recognizes `GL_OES_standard_derivatives`, `GL_EXT_shader_texture_lod`, `GL_EXT_frag_depth`, and `GL_EXT_draw_buffers`. For any other name, `require` fails to compile and `enable`, `warn`, and `disable` are ignored.
- A WebGL 1 context keeps those caps off until `getExtension` enables them.
- A WebGL 1 vertex array from `OES_vertex_array_object` is a `WebGLVertexArrayObjectOES`.
- `webglcontextlost` and `webglcontextrestored` run on the calling stack.
- A listener that does not cancel `webglcontextlost` is followed by `webglcontextrestored` before `loseContext` returns.
- `getShaderInfoLog` and `getProgramInfoLog` return an empty string when the object is missing or invalid.
- A device poll waits at most 5 seconds.
- A `readPixels` map that does not finish records `INVALID_OPERATION`.
- An occlusion-query resolve that does not finish, which only a `QUERY_RESULT` read before the result is available waits for, adds no samples.
- A transform-feedback readback that does not finish records `INVALID_OPERATION` on the draw.
- `getQueryParameter` of `QUERY_RESULT_AVAILABLE` does not poll the device.
- `copyTexImage2D` into a half-float, float, depth, or compressed texture is `INVALID_OPERATION`, and so are `copyTexSubImage2D` and `copyTexSubImage3D`.
- Stencil compare and operations are per face.
- When both faces are rasterized, the front reference and the front read and write masks are used for both.
- Changing `drawingBufferColorSpace` clears the drawing buffer color and leaves depth and stencil.
- An unsigned-byte upload converts from `unpackColorSpace` into the drawing-buffer color space unless `UNPACK_COLORSPACE_CONVERSION_WEBGL` is `NONE`.
- An sRGB texture stores sRGB bytes.
- Premultiplication runs before that conversion.
- A float literal that does not fit in f32, such as `1E100`, is rewritten to `1e37`.
- A shader identifier that starts with `_yzk_` fails to compile, because the rewrite uses that prefix for its own names.
- A uniform, an attribute, a varying, a uniform block, a struct, or a struct field named with a GLSL 450 keyword or type name that GLSL ES allows, such as `buffer`, `shared`, or in GLSL ES 1.00 `sample` and `uint`, fails to compile.
- A variable, a parameter, or a function with that name compiles.
- Loose uniforms of both stages share one block, so a struct that a uniform of one stage stores cannot be declared as a different type with the same name in the other stage, even when that stage does not use the uniform; the program fails to link.
- A shader whose brackets, unbraced statements, assignments, or prefix operators nest more than 256 levels deep fails to compile.
- A shader also fails to compile when, after the rewrite to GLSL 4.50, those levels plus the binary operators still pending in one statement or bracket exceed 512, as an unsplit chain of more than about 500 operators inside a call does.
- `drawingBufferFormat` is `RGB8` when `alpha` is false, and the drawing buffer is still stored as RGBA8.
- `drawingBufferStorage` accepts only `RGBA8`.
- `alpha: false` is `INVALID_OPERATION`.
- `SRGB8_ALPHA8` and `RGBA16F` are `INVALID_ENUM`, and the drawing buffer stays RGBA8.
- `framebufferTextureLayer` attaches one layer of a 2D-array texture, including a depth layer, or one color slice of a 3D texture.
- `getInternalformatParameter` for `SAMPLES` returns the counts among 4, 3, 2, and 1 that the device supports, and `DEPTH_STENCIL` returns an empty array.
- A stage that declares a uniform block references it for `getActiveUniformBlockParameter`, whether or not the stage reads a member.
- A row-major uniform block member whose struct holds a matrix fails to compile.
- A struct defined in a function that holds a `mat2`, `mat3x2`, or `mat4x2` field, or an array field, fails to compile when its name is also used outside the block that defines it, as when it shadows a global struct of the same name.
- On Direct3D 12, a `gl_PointSize` write goes to a variable that is not an output, so the point is one pixel, and `gl_PointCoord` reads as the center of the pixel.
- Metal and Vulkan keep both builtins.
- A stencil `clearBufferiv`, `clearBufferuiv`, or `clearBufferfi` uses the front stencil write mask for both faces.
- A shadow or integer sampler uniform links, and `getActiveUniform` reports that type.
- A shadow sampler with no complete depth texture bound samples a one-texel placeholder of that kind.
- The placeholder holds depth 1 and compares with `LEQUAL`, so a lookup whose reference is in [0, 1] returns 1.
- `texture` and `textureLod` on an integer sampler read the nearest texel of the chosen level, and an integer cube clamps to the edge of its face instead of crossing to the next face.

### wgpu 30

- Workspace wgpu is 30.
- naga is 30.
- vello_gpu and vello_cpu are 0.5, and they require this wgpu major, so a bump moves the four together.
- The Drawing entries above are what a caller observes.
- This entry names, for each limit a newer wgpu or naga can remove, the check that must pass first.
- Leave the limit as an error or an absence until that check passes.
- `TextureFormat::guaranteed_format_features` is the usage table `createTexture` allocates.
- `r16unorm`, `r16snorm`, `rg16unorm`, `rg16snorm`, `rgba16unorm`, and `rgba16snorm` allow copy, sample, and storage, and omit `RENDER_ATTACHMENT`.
- A 3D color attachment of those formats reads back as zero in unenrolled `3d_texture_slices`.
- `r8unorm`, `r8uint`, `r8sint`, `rg8unorm`, `rg8uint`, `rg8sint`, `r16uint`, `r16sint`, `r16float`, `rg16uint`, `rg16sint`, `rg16float`, `rgb10a2uint`, `rgb10a2unorm`, and `rg11b10ufloat` allow a render attachment and omit storage.
- `r8snorm` and `rg8snorm` allow copy and sample only.
- `texture-formats-tier1` accepts render attachments on the 16-bit normalized formats and read-only or write-only storage on the second list.
- JavaScript validation follows the feature.
- The allocation keeps the table.
- A storage format outside the table records a validation error on the bind group layout or the pipeline.
- `Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` would publish the adapter's own caps.
- On Metal those 16-bit normalized formats are color attachments.
- That feature changes every format, and those caps are not the Vulkan or Direct3D 12 caps, so it stays off.
- With it off, sample count 4 is rejected for `r32uint`, `r32sint`, `rg32uint`, `rg32sint`, `rg32float`, `rgba32uint`, `rgba32sint`, and `rgba32float`.
- The guaranteed table allows one sample.
- After the guaranteed table grows, re-run the six `3d_texture_slices` formats and `api,validation,compute_pipeline:storage_texture,format`.
- An enrolled `false` row stays `false` until the same case passes on the operating systems that row covers.
- naga 30 rejects `enable subgroups;` before it lowers subgroup built-ins.
- The runtime replaces that directive with spaces of the same length, so `getCompilationInfo` offsets still address the original source.
- `subgroup-size-control` and `atomic-vec2u-min-max` stay absent.
- Re-enable them when naga accepts the directives.
- An adapter can list `subgroups` without `subgroupBarrier`, which is typical on Direct3D 12.
- `"snorm10-10-10-2"` throws `NotSupportedError` because wgpu 30 has no packed signed 10-10-10-2 vertex format.
- A texture view `swizzle` other than `"rgba"` throws `NotSupportedError`.
- A render bundle encoder's `setViewport`, `setScissorRect`, `pushDebugGroup`, `popDebugGroup`, and `insertDebugMarker` throw `NotSupportedError` because `RenderBundleEncoder` does not record them.
- More than 8 bind group layouts records a validation error because wgpu panics on a longer `createPipelineLayout`.
- `maxColorAttachmentBytesPerSample` stays the device limit.
- The core default is 32, so a transient attachment of 40 bytes per sample is rejected.
- A query set of count 0 allocates one query because wgpu rejects an empty set.
- `GPUCanvasContext` `toneMapping.mode` `"extended"` throws `NotSupportedError`.
- Canvas 2D stores the mode and uses an extended swapchain color space when the surface lists that pair.
- WebGL `lineWidth` is stored and the raster width stays 1 because `PrimitiveState` has no line width.
- `polygonOffset` units truncate toward zero into `DepthBiasState.constant` (`i32`) and apply to triangles.
- `depthRange` is the viewport depth of a draw.
- The clear pass stays at `[0, 1]` because naga converts OpenGL clip z and the clear shader writes the clear depth as clip z.
- PVRTC has no texture format.
- Sampler addressing is clamp-to-edge, repeat, and mirror-repeat, so mirror-clamp-to-edge stays absent.
- `OVR_multiview2` stays absent.
- `Features::MULTIVIEW` is not requested, and a 3D texture is not attached as a 2D color image.
- On Direct3D 12, HLSL rejects `gl_PointSize` and `gl_PointCoord`, so a point-size write goes to a variable that is not an output and the coordinate reads as the pixel center.
- Metal and Vulkan keep both builtins.
- A depth image is sampled as binary16 `(d, d, d, 1)` because a copy into a depth format is rejected.
- Unenrolled `textureSample`, `textureSampleBias`, `textureSampleGrad`, `textureSampleLevel`, `textureGather`, `textureSampleCompare`, and `textureSampleCompareLevel` cases fail with texel mismatches.
- Re-run that family after the bump.
- Those queries stay off the enrolled list.
- naga 30 allows one `var<immediate>` per module.
- `ImmediateSlots::size_for_module` measures only the first, and every immediate global's slots are recorded at offset 0.
- A render pass or render bundle whose vertex stage uses a later immediate variable can finish when that variable's bytes were not set.
- Sampling one aspect of a depth-stencil attachment while the other aspect is written in the same render pass is valid WebGPU and is rejected: wgpu 30 records one `DEPTH_STENCIL_WRITE` usage for both aspects.
- A bind group in a later render pass, a view of a different mip level or array layer, and a sample while both aspects are read-only stay valid.
- Re-run `resource_usages,texture,in_render_common:subresources,depth_stencil_attachment_and_bind_group` when the tracker splits the aspects.
- wgpu 30's Metal render pipeline does not set the multisample mask.
- A mask of 0 still passes occlusion queries.
- Re-run `occlusion_query,sample_mask` after the backend stores that mask.

### Fonts

- `sans-serif`, `serif`, `monospace`, `cursive`, and `fantasy` always work.
- `FontFace` is on `globalThis`.
- On the main global the `FontFaceSet` is `Yuzuko.fonts` and `globalThis.fonts` is absent.
- On a dedicated worker, `self.fonts` and `globalThis.fonts` are that worker's `FontFaceSet`.
- A face added to one set is not visible in the other.
- A face that has finished `load()` and is in that realm's set can be named from the Canvas 2D `font` property.
- `add` returns the set.
- `forEach`, `keys`, `values`, `entries`, and `@@iterator` walk insertion order and skip a face removed before it is reached.
- `check` throws `SyntaxError` when the shorthand does not parse, and returns true when no face in the set would be used, including an unknown family or a `unicode-range` that misses the sample.
- `bolder` and `lighter` resolve against weight 400.
- Matching keeps the closest stretch, then style, then weight.
- A descriptor range that contains the request has distance zero.
- Generic families and the system keywords `caption`, `icon`, `menu`, `message-box`, `small-caption`, and `status-bar` are already available.
- `loading`, `loadingdone`, and `loadingerror` run in the turn that changes the set status, before the face promise settles, with `loadingdone` before `loadingerror`.
- The specification queues those events as tasks.
- `ready` starts fulfilled.
- There is no document, so the set does not wait for a stylesheet or for layout.
- There is no `document`.
- CSS `@font-face` is not implemented.
- A WOFF2 `glyf` or `loca` preprocessing transform is rejected.
- A string source that contains `url(` or `local(` is parsed when `load()` runs.
- An unparsable list rejects `SyntaxError` there.
- The CSS Font Loading constructor would reject that string immediately.
- `tech()` is parsed and ignored, so a supported format is still fetched when a technology keyword is present.
- `local()` matches the PostScript name, the full name, name ID 1, and name ID 16.
- CSS Fonts defines `local()` as a font family name.
- A face fontique does not enumerate is absent.
- `queryLocalFonts` and `FontData` are on `globalThis` in the main realm and in a dedicated worker.
- The Local Font Access API exposes them on `Window` only.
- There is no permission prompt, no transient activation check, no secure-context gate, and no `SecurityError`.
- Name strings prefer `en-US`, then `en`, then the first localization, and do not follow a user-language preference.
- `blob()` rejects `NotReadableError` when the file cannot be read.
- `FontFace.variant` parses the `font-variant` keywords and stores the serialization.
- A function is `SyntaxError`.
- The value does not change matching or shaping.
- WPT files that need a document or a stylesheet are ignored.

### Deeply nested SVG and long WGSL expressions are refused

- An SVG file whose elements nest more than 1024 deep is rejected by `createImageBitmap`.
- `createShaderModule` throws `NotSupportedError` for a chain longer than 1024. A chain counts the binary operators, member accesses, and stacked unary operators between two of `;`, `{`, and `}`, plus the `else` arms of the enclosing `if` statements.

The specifications set no such limit. The parsers recurse once per level, and an overflowed stack would end the process.

## Network

### `EventSource`

- `withCredentials` is stored and does not change the request.
- There is no cookie jar and no CORS check.
- A scheme other than `http` or `https` throws `SyntaxError`.
- A line or the data of one event longer than 16777216 bytes closes the source: `readyState` becomes `CLOSED` and `error` fires once, with no reconnect.

### `WebSocket`

- `extensions` stays empty.
- There is no permessage-deflate.
- `wss:` trusts the webpki root set, so the WPT server certificate fails.
- The second constructor argument follows the open `WebSocketInit` dictionary proposal: a string, a sequence, or `{ protocols, targetAddressSpace }`.
- `targetAddressSpace` must match the connected address exactly (`loopback`, `local`, or `public`).
- `WebSocketStream` uses that connection as streams.
- Binary chunks are `Uint8Array` values, not `Blob`s.
- An `AbortSignal` aborts only the handshake.
- A handshake failure rejects both `opened` and `closed`, and those rejections are marked handled so a caller that observes only one of them does not also get an unhandled rejection.

### `WebTransport`

- `WebTransport` is on `globalThis` in the main realm and in a dedicated worker.
- It is not an `EventTarget`.
- The URL must be `https` and must not have a fragment.
- A failed handshake rejects `ready` and `closed`, and those rejections are marked handled.
- `closed` resolves `{ closeCode, reason }`.
- `datagrams` is a plain `{ readable, writable }`.
- `createBidirectionalStream` resolves `{ readable, writable }`.
- `createUnidirectionalStream` resolves a `WritableStream`.
- Incoming streams are `ReadableStream`s of those values.
- Streams are `ReadableStream` and `WritableStream`, not `WebTransportReceiveStream` or `WebTransportSendStream`.
- Any `datagramsReadableType` other than `"bytes"` throws `TypeError`.
- A non-empty `protocols` list throws `NotSupportedError`.
- An empty list is accepted.
- A `Headers` object throws `NotSupportedError`, including an empty one.
- A non-empty header sequence or record throws `NotSupportedError`.
- An empty sequence or record is accepted.
- `serverCertificateHashes` replaces the webpki roots when the list is non-empty, including when every algorithm is unknown.
- Unknown hash algorithms are ignored.
- `allowPooling: true` with a non-empty hash list throws `NotSupportedError`.
- Pooling is otherwise ignored.
- `requireUnreliable` rejects `ready` and `closed` when the session cannot carry datagrams.
- The 14-day certificate limit and the RSA prohibition are not enforced.
- `congestionControl` is `default`, `throughput`, or `low-latency`.
- `reliability` is `pending`, then `supports-unreliable` or `reliable-only`.
- `getStats`, `exportKeyingMaterial`, `createSendGroup`, `draining`, `responseHeaders`, `protocol`, `supportsReliableOnly`, and the `anticipatedConcurrentIncomingUnidirectionalStreams` and `anticipatedConcurrentIncomingBidirectionalStreams` attributes are absent.
- An anticipated incoming-stream hint must be `null` or an integer from 0 through 65535.
- Any other value throws `TypeError`.
- An in-range hint is ignored.
- Incoming streams are accepted immediately and queued without a high-water mark.
- `createBidirectionalStream` and `createUnidirectionalStream` wait for flow-control credit.
- `sendOrder` and `waitUntilAvailable` are ignored.
- A non-null `sendGroup` throws `NotSupportedError`.
- Sessions are not pooled with each other or with fetch HTTP/3.
- An open stream errors with `WebTransportError` whose `source` is `session` when the session ends.

### `XMLHttpRequest`

- An asynchronous `send` loads on another thread. When the response has ended, one task dispatches `loadstart`, then `progress` when the body length is not 0, then `load` or `error`, then `loadend`.
- HTML fires `loadstart` synchronously inside `send`.
- `onloadstart`, `onprogress`, `onload`, `onerror`, and `onloadend` are event-handler attributes and run during that dispatch with `addEventListener` listeners.
- Each event is a trusted `ProgressEvent`, does not bubble, and is not cancelable.
- `target` is the request.
- `currentTarget` is the request while a listener runs.
- `loadstart` reports `loaded` 0 and the same `total` and `lengthComputable` as the terminal event.
- `progress`, `load`, and `loadend` for a successful body share that terminal event's counts.
- An empty body skips `progress`.
- An error skips `progress`.
- `open` dispatches `readystatechange` synchronously when `readyState` changes to `OPENED`.
- A second `open` while the state is already `OPENED` does not.
- The completion task sets `readyState` to `DONE` before `readystatechange`, so `responseText` is visible during that task's `loadstart`.
- HTML dispatches `loadstart` inside `send` while `readyState` is still `OPENED`, and dispatches `readystatechange` for `DONE` after `progress` and before `load`.
- `abort()` in the `OPENED` window after `send` and before the task dispatches `readystatechange`, `abort`, and `loadend`, then sets `readyState` to `UNSENT` with no `readystatechange`.
- It does not dispatch `loadstart`, and the task does not run.
- `abort()` in `UNSENT`, or in `OPENED` before `send`, does nothing.
- `abort()` in `DONE` sets `UNSENT` and clears the response without an event.
- `timeout` is milliseconds and starts at 0.
- 0 does not time out.
- A non-zero timeout is measured from the start of `send`.
- If collecting the body exceeds it, the task dispatches `timeout` instead of `load` or `error`, with `loadstart` and zero counts.
- Assigning a non-zero `timeout` in that `OPENED` window, once the elapsed time already exceeds it, dispatches `readystatechange`, `timeout`, and `loadend` immediately, leaves `readyState` at `DONE`, and does not dispatch `loadstart`.
- The living standard applies that deadline only while the fetch is still running.
- A fetch that finishes inside the timeout still loads when the task runs later.
- The request does not enter `HEADERS_RECEIVED` or `LOADING`.
- `responseURL`, `responseXML`, `withCredentials`, and upload progress are absent.
- `responseType` ignores `"document"`.
- `file:` is not loaded.
- `open(method, url, async, username, password)` parses the URL at `open`.
- An omitted `async` is true and an explicit `undefined` is false.
- `CONNECT`, `TRACE`, and `TRACK` throw `SecurityError`.
- A non-null username or password is stored when the URL has a host.
- `data:` and `file:` ignore them.
- An empty password is not stored.
- A URL that includes credentials sends `Authorization: Basic` unless the author set `Authorization`.
- `fetch` rejects a URL that contains credentials.
- `send` accepts a string, `Blob`, `BufferSource`, `FormData`, `URLSearchParams`, or `null`.
- There is no `Document`.
- `GET` and `HEAD` ignore the body.
- A string is UTF-8 `text/plain;charset=UTF-8`.
- `URLSearchParams` is `application/x-www-form-urlencoded;charset=UTF-8`.
- A `Blob` uses its type and `FormData` is `multipart/form-data`.
- Those types are set only when the author did not set `Content-Type`.
- A string or `URLSearchParams` rewrites an author charset that is not UTF-8.
- A synchronous `send` does not dispatch `loadstart` or `progress`.
- A load dispatches `readystatechange`, `load`, and `loadend` before `send` returns.
- A synchronous network error throws `NetworkError` and a synchronous timeout throws `TimeoutError`, with no event.
- This realm is not a `Window`, so a synchronous request does not throw `InvalidAccessError`.
- An XML response with no charset is decoded as UTF-8, with no encoding prescan.

### Fetch posture

- `fetch`, `XMLHttpRequest`, `WebSocket`, `WebSocketStream`, `EventSource`, and `WebTransport` throw `NotCapable` when the net permission for that host is not granted.
- An HTTP/3 target from `Alt-Svc` or a DNS HTTPS record that is not granted is not contacted, and that request continues on HTTP/2 or HTTP/1.1.
- Each redirect hop is checked the same way. A denied hop rejects `fetch` with `NotCapable`, makes `importScripts` and a synchronous `XMLHttpRequest.send` throw it, and dispatches `error` on an asynchronous `XMLHttpRequest`.
- `file:` fetch throws `NotCapable` when the read permission is not granted, and it still stays under the entry directory.
- The runtime uses the unrestricted fetch posture from the WinterTC fetch workstream.
- Forbidden request headers, forbidden response headers, CORS, `no-cors`, and request `mode` / `credentials` / `referrer` / `referrerPolicy` / `destination` / `keepalive` / navigation flags are not enforced.
- The exception is HTTP/1.1 framing: a caller's `Content-Length`, `Transfer-Encoding`, `Connection`, and `Keep-Alive` are dropped there, and the client writes `Content-Length` for the body it sends and `Connection: close`.
- Because a caller can set `Cookie`, `Proxy-Authorization`, and `Host`, a redirect to another origin removes them along with `Authorization`.
- The next request sends `Host` for the redirect URL.
- Fetch itself removes only `Authorization`.
- `fetch` does not enforce forbidden methods.
- `XMLHttpRequest.open` throws `SecurityError` for `CONNECT`, `TRACE`, and `TRACK`.
- `Request` reports `mode`, `credentials`, `referrer`, `referrerPolicy`, and `keepalive` as given, and they do not change what is sent. It has no `destination` or navigation-flag getters.
- There is no HTTP cache, so `cache` changes nothing.
- With `integrity`, `fetch` settles once the whole body has arrived and matched, and the body is limited to the size `importScripts` accepts.
- `redirect: "manual"` returns the redirect response with its status and headers.
- `Response.type` for `fetch` and `new Response()` is `"default"`.
- A `file:` body is not read until it is pulled.
- A file-backed `Blob` detects a change by the identity, size, and modification time of the file. A rewrite within the resolution of the modification time that keeps the size is read.
- A file-backed `Blob` of size 0 reads as empty without opening the file.
- `Blob.textStream()` of a file delivers one chunk after the whole file is read.
- A `Blob` keeps shared chunks or a file span and does not concatenate them until `text()`, `arrayBuffer()`, `bytes()`, or a blob URL snapshot.
- `https:` negotiates HTTP/2 by ALPN and also offers HTTP/1.1.
- `http:` stays HTTP/1.1, including a request whose header names or values the `http` crate rejects, and there is no cleartext HTTP/2.
- The first `https:` request uses HTTP/3 when a DNS HTTPS or SVCB record offers ALPN `h3`.
- A later request uses HTTP/3 when a cached `Alt-Svc` `h3` advertisement is still valid.
- The DNS record and the advertisement stay in process memory and are dropped when the process exits.
- Browsers reload a persisted `Alt-Svc` cache.
- The client does not race the QUIC handshake with TCP.
- The handshake does not send 0-RTT.
- A connect failure, or response headers that do not arrive within 10 seconds, suppresses that alternative and uses HTTP/2 or HTTP/1.1.
- The body is outside that budget.
- A response that references the QPACK dynamic table ends that HTTP/3 attempt and continues on HTTP/2 or HTTP/1.1.
- An HTTP/3 `421` opens one new connection and retries once.

### Caches

- `caches` is in-memory `CacheStorage` for the realm and is cleared when the realm drops.
- A `Vary` header other than `*` does not partition entries.
- One GET URL is one entry.
- `ignoreVary` does not change matching.
- `match` resolves `undefined` when nothing matches.

### DNS

- `Yuzuko.resolveDns` is installed when `tcp` or `udp` is enabled.
- `"A"` and `"AAAA"` return address strings from `getaddrinfo`.
- `"CNAME"`, `"NS"`, `"PTR"`, `"MX"`, `"TXT"`, `"SRV"`, `"SOA"`, `"CAA"`, and `"NAPTR"` return arrays of records from the system resolver.
- A `CNAME` in the answer is not followed into another type.
- A name that exists and has no records of that type resolves an empty array.
- An unresolvable name, including a resolver timeout, rejects `Error` with `The host could not be resolved.`

### TLS

- `Yuzuko.connectTls` and `Yuzuko.startTls` are installed when `tcp` is enabled.
- The handshake finishes before the promise resolves and does not use the short poll timeout.
- `caCerts` are trusted in addition to the web PKI roots.
- Certificate verification is not skipped.
- `startTls` takes the open `TcpConn` without shutting the socket down.
- A denial leaves that connection open.

## Media and workers

### Workers

- Dedicated workers only.
- `new Worker(url)` and `{ type: "module" }` start a dedicated-worker global (`self === globalThis`) with the WinterTC subset, `postMessage`, `onmessage`, `onmessageerror`, `importScripts`, `navigator`, `location`, `close`, `onerror`, `btoa`, `atob`, and the timers.
- There is no `Yuzuko.Window`, no `document`, and no `SharedWorker`.
- `Yuzuko.AccessibleNode` and `Yuzuko.ComputedAccessibleNode` are present on the main realm when `accessibility` is enabled and are absent in a dedicated worker.
- Classic worker scripts and `importScripts` run.
- An `http:` or `https:` `importScripts` body longer than 67108864 bytes throws `NetworkError`.
- The application entry stays an ES module.
- `postMessage` carries values `structuredClone` can carry, including a `WebAssembly.Module`, a transferred `ArrayBuffer`, `MessagePort`, `OffscreenCanvas`, `ImageBitmap`, `AudioData`, `VideoFrame`, `ReadableStream`, `WritableStream`, or `TransformStream`, and a cloned `ImageData`, `EncodedAudioChunk`, or `EncodedVideoChunk`.
- An `OffscreenCanvas`, a `ReadableStream`, a `WritableStream`, or a `TransformStream` that is listed for transfer but not reachable from the value stays usable.
- A `MessagePort` in that position stays usable for `structuredClone` and for `postMessage` on the main global.
- HTML neuters every object in the transfer list.
- The worker keeps running while the owner is busy.
- `self.fonts` and `globalThis.fonts` are that worker's `FontFaceSet`.
- The main realm keeps `Yuzuko.fonts` and has no `globalThis.fonts`.
- In a worker, `DOMMatrix` and `DOMMatrixReadOnly` have no Window stringifier, no CSS-string constructor, and no `setMatrixValue`.
- On the main global the stringifier stays `"matrix(1, 0, 0, 1, 0, 0)"` for an identity matrix.
- `WebKitCSSMatrix` is absent in both realms.
- An `OffscreenCanvas` can be transferred into a worker and a `"2d"` context can draw; the sender is detached.
- A `Yuzuko.Window` cannot be transferred.
- A WebGPU device stays on the thread that created it; using it or transferring it from another thread fails.
- Shared workers, service workers, worklets other than `AudioWorklet`, `.sub.` substitution, and a document stay out.
- IndexedDB and `BroadcastChannel` stay absent.
- `WebSocket`, `WebSocketStream`, and `WebTransport` are present when the binary includes the `socket` feature.
- `EventSource` is present when it includes `fetch`.
- The file system is present when it includes `fs`.
- `Yuzuko.listenDatagram` and `Yuzuko.Datagram` are present when it includes `udp`.
- `Yuzuko.listen`, `Yuzuko.connect`, `Yuzuko.TcpListener`, and `Yuzuko.TcpConn` are present when it includes `tcp`.
- `Yuzuko.serve` is present when it includes `http`, and `Yuzuko.upgradeWebSocket` when it also includes `socket`.
- `Yuzuko.addSignalListener` and `Yuzuko.removeSignalListener` are present when it includes `signal`.
- `Yuzuko.Command` and `Yuzuko.ChildProcess` are present when it includes `child`.
- `Yuzuko.dlopen` and `Yuzuko.Library` are present when it includes `ffi`.
- `OffscreenCanvas` is present when it includes `window`.
- Canvas 2D, `FontFace`, and `DOMMatrix` are present when it includes `canvas`.
- WebGPU is present when it includes `webgpu`.
- `createImageBitmap` is present when it includes `image`.
- WebCodecs are present when it includes `codec`.
- Each of those names is absent otherwise.
- WPT that needs an absent feature, or a document, stays ignored or a named expected failure.

### Web Audio

- `AudioContext` and `OfflineAudioContext` are on `globalThis`.
- There is no `Window` and no secure-context gate, so `audioWorklet` is available in this realm.
- WAV, FLAC, MP3, Ogg Vorbis, and Ogg Opus are decoded in pure Rust.
- Ogg Opus always yields 48000 Hz, including when `OpusHead` records a different original input rate.
- `decodeAudioData` does not resample to the context rate: the `AudioBuffer` keeps the file's rate.
- It rejects with `EncodingError` a file whose channel count, sample rate, or length `AudioBuffer` would not accept, or that holds more than 160000000 samples.
- Offline rendering keeps the rendered `AudioBuffer` as the signal.
- `startRendering` rounds a chunk up to the render quantum and then trims it so the slices of a finite length add up to that length.
- The draft rounds after trimming, which would return a final buffer longer than `length`.
- Realtime `currentTime` stays 0 until a source starts or an `AudioWorkletNode` is created, and then until the output device is open.
- While the context is running it increases with elapsed time, including between playback turns, and it does not step by the playback buffer.
- `start` and `stop` on `AudioScheduledSourceNode` use that clock.
- A `when` later than `currentTime` stays on that clock, so slices scheduled while the render head is paused still meet.
- While rendering lags and `when` is at or before `currentTime`, the time is measured from the rendered sample position, so a start at `currentTime` plays on the sample being rendered.
- `suspend` and `close` park it on the rendered sample position.
- `resume` continues from that position.
- Realtime playback opens the output device named by a string `sinkId`, including the default device when `sinkId` is `""`, fills a 100 ms buffer, and keeps rendering until `suspend` or `close`, which also keeps the process alive.
- The device callback only copies that buffer.
- `outputLatency` is 100 ms while the device is open, and 0 when playback is advancing on a timer because the device could not be opened.
- Linux playback links ALSA.
- Realtime `renderSizeHint: "hardware"` is visible at construction.
- On macOS it is the default output device's current Core Audio buffer size in frames when that size is inside 1 through floor(6 × sampleRate), and 128 when the query fails.
- Windows and Linux use 128.
- It is not 0.
- The size query does not open a playback stream.
- Offline `"hardware"` is 128.
- `baseLatency` is `renderQuantumSize / sampleRate`.
- There is no autoplay gate, so a new `AudioContext` starts `"running"`.
- `AudioParam` automation runs on the context timeline.
- The `value` getter is the computed value at `currentTime` and does not include audio-rate inputs.
- Assigning `value` sets the intrinsic value and inserts `setValueAtTime` at `currentTime`.
- `value`, `defaultValue`, `minValue`, and `maxValue` are single-precision floats.
- `NaN` is ignored.
- A ramp that follows an in-progress `setTargetAtTime` uses that event's start time.
- The output index passed to `connect` contributes samples to an `AudioParam`.
- Those samples are summed into one channel and are not divided by the channel count.
- A k-rate parameter holds the value at the start of the quantum.
- `sinkId` is a host output-device name or an object `{ type: "none" }`.
- `""` is the default device and does not require a device to exist.
- `{ type: "none" }` does not open an output device.
- Each read of that object form returns a new object.
- `setSinkId` returns a promise.
- An unknown device name rejects `NotFoundError` and leaves the previous sink.
- A `type` other than `"none"` rejects `TypeError`.
- After `close()`, `setSinkId` rejects `InvalidStateError`.
- Selecting the current sink again resolves.
- An unknown name at construction still throws `NotFoundError`.
- A context that has already opened a device keeps that device; `setSinkId` changes the sink a later open uses.
- There is no `mediaDevices.enumerateDevices`.
- `panningModel` `"HRTF"` delays the far ear by an azimuth-dependent number of samples and lowers its gain.
- It does not convolve a head-related impulse response, so the result does not match a browser HRIR catalog.
- It reads the panner and listener positions and orientations once per render quantum, even when a parameter is `"a-rate"`.
- `WaveShaperNode` oversampling linearly interpolates, shapes, and averages back down; it does not use the specification's half-band filter.
- `DynamicsCompressorNode` does not add look-ahead delay.
- Its soft knee is a cubic Hermite that matches value and slope at the threshold and at the end of the knee, and the region above the knee continues that slope from the threshold.
- The detector follows the loudest channel and reaches the attenuation in one sample.
- `reduction` is the last sample of that quantum, in decibels, and includes makeup gain.
- A `ConvolverNode` whose buffer rate differs from the context is linearly resampled after the normalize scale is measured on the original samples.
- Setting a buffer whose resampled length would exceed 20000000 frames throws `NotSupportedError`.
- Changing `normalize` does not rescale until `buffer` is set again.
- The cone points from the source toward the listener.
- An `AnalyserNode` that is not upstream of the destination is still rendered each quantum, and its time-domain data is a speakers down-mix to mono.
- Assigning an unrecognized `channelCountMode` leaves the previous value.
- Web IDL would throw `TypeError` for that assignment.
- A constructor dictionary still throws `TypeError`.
- Assigning an unrecognized `BiquadFilterNode` `type` or `WaveShaperNode` `oversample` leaves the previous value.
- Web IDL would throw `TypeError` for those assignments.
- A constructor dictionary still throws `TypeError`.
- `Yuzuko.audioOutputDevices` returns a promise for the host output names `sinkId` accepts, plus the default output device's name when the host does not enumerate it (the ALSA `default` PCM on Linux).
- `MessagePort.postMessage` shares a `SharedArrayBuffer` with a same-agent peer even when the page is not cross-origin isolated.
- `structuredClone` and `processorOptions` still reject it.
- `MediaStreamAudioSourceNode` and `MediaStreamAudioDestinationNode` share a pipe of planar `f32` samples.
- There is no `getUserMedia` and no `MediaStreamTrackAudioSourceNode`.
- `MediaElementAudioSourceNode` and `ScriptProcessorNode` stay absent.
- The destination rejects `channelCountMode` `"max"` with `NotSupportedError`.
- The source selects the audio track with the lexicographically smallest `id` and keeps that track after `removeTrack`.
- `stop()` and `enabled` false output silence and do not dispatch `ended`.
- `addtrack` and `removetrack` are not dispatched.
- `applyConstraints`, `getCapabilities`, `getConstraints`, and `getSettings` are absent.
- A destination that is not upstream of the pulling node is rendered in the same quantum after that pull, so the source hears the previous quantum.
- A different sample rate is linearly resampled.
- WPT files that need a document, an HTML media element, a `MediaStreamTrackAudioSourceNode`, a permissions policy, `ScriptProcessorNode`, a sink-id page or `requestAnimationFrame` on the main global stay ignored.
- `getOutputTimestamp` returns a new object.
- `contextTime` is `currentTime`.
- `performanceTime` is `performance.now()`.
- `outputLatency` is not subtracted.
- The call does not open a device.
- The upstream cross-realm `getOutputTimestamp` file needs a document and is ignored.
- An `AudioWorklet` module graph has no import maps.
- Import attributes are ignored.
- `import source` is rejected.
- Dynamic `import()`, `import.defer()`, and `import.source()` reject with `TypeError` and are not loaded or recorded on the application module map.
- A module graph that contains top-level `await` rejects `addModule` with `SyntaxError` and is not evaluated.
- HTML runs that module and resolves `addModule` without waiting for the evaluation promise.
- `WorkletOptions` are ignored.
- The module URL is the `addModule` argument.
- A redirect does not retarget it.

### WebCodecs

- `VideoDecoder`, `EncodedVideoChunk`, `VideoFrame`, `AudioDecoder`, `EncodedAudioChunk`, and `AudioData` are on `globalThis`.
- There is no `HTMLVideoElement` and no media presentation clock.
- `Yuzuko.demux` reads a progressive or fragmented MP4 file, or a WebM or Matroska file, and does not advance frames.
- A branded `FsFile` is indexed by random access for Fast Start MP4 and for WebM or Matroska, and is otherwise copied.
- `FsFile` methods are not called.
- `Yuzuko.demux` returns the first supported track of each type.
- `read` returns a `ReadableStream` that copies one sample when the consumer reads it.
- An MP4 file returns `avc1`, `avc3`, `av01`, and `mp4a`.
- A WebM or Matroska file returns VP9, AV1, Opus, and Vorbis.
- Laced blocks are not read.
- VP8 and H.264 in Matroska are not read.
- One edit-list entry with media rate 1 shifts MP4 timestamps.
- Any other edit list is ignored.
- H.264 (`avc1`, `avc3`), AV1 (`av01`, profiles 0–2 at 8, 10, and 12 bits), VP9 (`vp09`, profiles 0–3 at 8, 10, and 12 bits when the chroma subsampling matches the profile), AAC (`mp4a`), Opus (`opus`), and Vorbis (`vorbis`) are the codecs.
- H.264, AV1, VP9, Opus, and Vorbis are selected on every target triple, not only through a macOS decoder.
- AAC is the platform decoder on Darwin and Windows and is not decoded on Linux.
- H.264 is hardware-only: VideoToolbox on Darwin with `kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder`, the Media Foundation H.264 transform with a Direct3D 11 device manager (DXVA) on Windows, and VA-API on Linux.
- The Linux path parses the `avcC` and slice header, submits `VAPictureParameterBufferH264`, an IQ matrix, and slice buffers through `vaBeginPicture` / `vaRenderPicture` / `vaEndPicture`, then maps the surface with `vaDeriveImage` or `vaGetImage`.
- The Windows path requires the `H264_VLD_NOFGT` decoder profile on a Direct3D 11 device, rewrites the `avcC` and each length-prefixed sample as Annex B with the parameter sets before each IDR, and locks each DXGI output sample into a `Raster`.
- A sample that is not a DXGI surface means the transform fell back to software, and that decode fails with `NotSupportedError`.
- A missing decoder, a rejected config, or a sample that cannot be locked fails the decode.
- There is no software H.264 decoder, including when `hardwareAcceleration` is `"prefer-software"`.
- AV1 uses rav1d without assembly and without 16-bit samples when the hardware decoder is missing or rejects the configuration.
- Darwin uses VideoToolbox with `kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder` when `VTIsHardwareDecodeSupported` reports `av01` and the `av1C` record can form a format description.
- VideoToolbox rejects the 16×16 test file on an M3, and that configuration uses rav1d.
- A 256×256 8-bit 4:2:0 file uses the hardware decoder on that machine and returns BGRA pixels tagged sRGB.
- GitHub-hosted macOS 15.8 reports `VTIsHardwareDecodeSupported` for `av01` and still rejects that 256×256 session, so the file uses rav1d there.
- Windows uses the Media Foundation AV1 transform when a Direct3D 11 device offers `AV1_VLD_PROFILE0` and a synchronous D3D11-aware transform is registered.
- The same profile covers 8-bit and 10-bit 4:2:0, and a 10-bit output may be P010.
- Output samples that are not DXGI surfaces fail the decode.
- The Windows AV1 hardware path was not executed.
- Linux uses VA-API when `VAProfileAV1Profile0` is present.
- That profile covers 8-bit and 10-bit 4:2:0.
- A 10-bit stream uses `VA_RT_FORMAT_YUV420_10` and is read back from P010 into the same unorm8 sRGB picture.
- The runtime parses the sequence and frame headers and submits `VADecPictureParameterBufferAV1` and one tile buffer per tile.
- A missing library or profile selects rav1d.
- The header parser is unit-tested.
- AV1 hardware decode was not executed on a VA-API device: the Linux hosts used here, including WSL, expose none.
- `hardwareAcceleration: "prefer-software"` selects rav1d and does not select a software H.264 decoder.
- A frame the selected AV1 decoder rejects fails that decode and does not switch decoders.
- A corrupt AV1 bitstream that rav1d decodes can abort the process. rav1d 1.1.0 unwraps a missing value inside a C ABI function, which cannot unwind, so the runtime cannot turn it into an exception. This affects AVIF images and `VideoDecoder`. The runtime does not patch rav1d and expects an upstream fix.
- AVIF stays on rav1d at profiles 0–2 and 8, 10, and 12 bits, including 4:2:0, 4:2:2, 4:4:4, and monochrome.
- `configure` accepts AV1 profiles 0, 1, and 2 at 8, 10, and 12 bits, including monochrome, 4:2:2, and 4:4:4.
- Hardware AV1 is profile 0 at 8-bit or 10-bit 4:2:0, not monochrome, when that session opens.
- A 10-bit bitstream still produces an unorm8 sRGB picture.
- 12-bit, 4:2:2, 4:4:4, monochrome, and a rejected session use rav1d.
- VP9 (`vp09`) uses rusty_vp9, or the platform hardware decoder for profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0 when that session opens.
- Profile 0 is 8-bit 4:2:0, profile 1 is 8-bit 4:2:2 or 4:4:4, profile 2 is 10-bit or 12-bit 4:2:0, and profile 3 is 10-bit or 12-bit 4:2:2 or 4:4:4.
- An omitted description is a raw frame.
- A `vpcC` must match the codec string on profile and bit depth, and on chroma when the string includes it.
- `00` and `01` are both 4:2:0.
- The record is not prepended to a chunk.
- Hardware VP9 is profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0, with a non-zero coded size: VideoToolbox on Darwin after `VTRegisterSupplementalVideoDecoderIfAvailable` registers `vp09` on macOS 11 or later, when `VTIsHardwareDecodeSupported` reports it and a version-1 `vpcC` box is accepted, the Media Foundation transform on Windows when a Direct3D 11 device offers `VP9_VLD_PROFILE0` or `VP9_VLD_10BIT_PROFILE2`, and VA-API `VAProfileVP9Profile0` or `VAProfileVP9Profile2` on Linux.
- A 10-bit surface is read back from P010 into an unorm8 sRGB picture.
- An omitted description is a `vpcC` built from the codec string.
- A rejected session uses rusty_vp9.
- `"prefer-software"` selects rusty_vp9.
- 12-bit, 4:2:2, and 4:4:4 stay on rusty_vp9.
- A rejected frame does not switch decoders.
- The Linux header parser is unit-tested and was not executed on a VA-API device.
- A rav1d picture is `I420`, `I420P10`, `I420P12`, `I422`, `I422P10`, `I422P12`, `I444`, `I444P10`, or `I444P12`.
- Monochrome is stored as 4:2:0 with neutral chroma.
- 10-bit and 12-bit samples are little-endian.
- Identity matrix is stored as `rgb` and does not fail `decode`.
- Film grain is applied.
- `drawImage` converts those planes to unorm8 sRGB.
- Matrices 5 and 6 use BT.601.
- Identity reads the Y plane as G, the U plane as B, and the V plane as R.
- Any other matrix, including unspecified and BT.2020, is converted as BT.709.
- A hardware picture stays unorm8 sRGB.
- Full range and limited range follow the sequence header.
- On Windows and Linux a VP9 or AV1 hardware picture converts with the matrix and range the bitstream signals, the same rule as rav1d and rusty_vp9, and an H.264 hardware picture converts as limited-range BT.601.
- `copyTo` to an RGB format uses the matrix and range of the frame `colorSpace`, the same conversion as `drawImage`.
- H.264 picture output is verified with VideoToolbox on a Mac and with DXVA on Windows 11 (NVIDIA).
- The H.264 VA-API path was not executed: WSL exposes no VA-API device.
- Where no hardware H.264 decoder exists, the picture tests are ignored.
- AAC is AudioToolbox on Darwin and the Media Foundation AAC transform on Windows.
- A present description is an AudioSpecificConfig and the chunks are raw frames.
- An omitted description is ADTS: the first header builds the AudioSpecificConfig and each header is removed.
- Linux has no platform AAC decoder, so an AAC string resolves `supported` false and `configure` reports `NotSupportedError`.
- There is no software AAC decoder.
- Opus uses ruopus on raw packets.
- Vorbis is the exact string `vorbis`.
- `configure` requires a `description` of the identification (`0x01`), comment (`0x03`), and setup (`0x05`) headers.
- That `description` may be Xiph extradata, a count of lace bytes and those laces, or the headers each behind a 16-bit length. The last two are not the Xiph extradata a WebCodecs description names.
- The identification header's sample rate and channel count replace the configured values.
- Output is planar `f32`.
- The first packet after `configure` or `flush` produces no audio.
- The next samples use that packet's timestamp, and a negative one increases by half of the short block.
- Later packets copy their chunk timestamp.
- `flush` clears the overlap window.
- An empty or malformed description closes the decoder with `NotSupportedError`.
- `isConfigSupported` is true for `vorbis` without a description.
- A bad packet reports `EncodingError`.
- `vp8`, `flac`, `mp3`, and every other codec string besides H.264, AV1, VP9, AAC, Opus, and Vorbis close the decoder and report `NotSupportedError` to `error`.
- `configure` does not throw that exception.
- `decodeAudioData` also decodes Ogg Opus.
- WebCodecs `opus` decodes one or two channels.
- More than two channels resolves `isConfigSupported` true and `configure` reports `NotSupportedError`, including when `description` is a valid OpusHead.
- Output is 48000 Hz.
- Pre-skip drops samples.
- A negative timestamp advances by the discarded duration.
- A non-negative timestamp does not.
- `VideoEncoder` and `AudioEncoder` are absent.
- `ImageDecoder` decodes `image/png`, `image/jpeg`, `image/webp`, `image/jxl`, `image/avif`, `image/gif`, and `image/bmp`.
- An unsupported type does not throw from the constructor; `completed`, `tracks.ready`, and `decode()` reject `NotSupportedError`.
- `ImageDecoder` frame timing and playback follow [Images](#images).
- `animated` is true, `frameCount` is the frame count, and `repetitionCount` is the extra plays after the first (`0` plays once, `Infinity` loops forever).
- A BMP file is one still frame.
- A major brand of `avif` is one still frame from the primary item.
- A major brand of `avis` exposes that still primary and the `av01` sequence as two tracks.
- Frame duration follows the media sample table.
- `four-colors-flip.avif` is 10000 microseconds per frame.
- Rotation, clean aperture, and ICC are not applied.
- PQ and HLG transfers are not applied.
- An alpha item is composited, and a premultiplied alpha item stays premultiplied.
- A still image keeps `animated` false, `frameCount` 1, and `repetitionCount` 0.
- `desiredWidth` and `desiredHeight` scale with the triangle filter.
- One dimension preserves aspect ratio by rounding the other edge up.
- `preferAnimation` true selects the animated AVIF sequence when the file also has a still primary.
- Other image types still have one track.
- A truncated buffer that cannot be decoded rejects `completed` and `tracks.ready` with `EncodingError` instead of publishing partial track metadata.
- `ReadableStream` bytes are pulled with `getReader()`.
- `colorSpaceConversion` follows `createImageBitmap`.
- `structuredClone` and `postMessage` copy a `VideoFrame` or an `AudioData`, and a transfer list closes the source.
- `EncodedVideoChunk` and `EncodedAudioChunk` clone and are not transferable.
- The `AudioWorklet` global does not expose those constructors.
- The platform would throw `DataCloneError` when deserializing into that realm.
- A message on the worklet port is cloned in the sender realm, so the processor receives the object and its methods run.
- `VideoFrame.colorSpace` returns a new `VideoColorSpace`.
- sRGB is primaries `bt709`, transfer `iec61966-2-1`, matrix `rgb`, and `fullRange` true.
- Display P3 uses primaries `smpte432` with the same transfer, matrix, and range.
- The constructor accepts the WebCodecs enum strings, including values outside the TypeScript DOM aliases.
- `new VideoFrame()` throws `TypeError` when an argument is missing or invalid.
- The constructor stores `RGBA`, `BGRA`, `RGBX`, `BGRX`, `I420`, `I420A`, `I422`, `I444`, `NV12`, `I420P10`, `I420P12`, `I422P10`, `I422P12`, `I444P10`, and `I444P12`.
- `I422A`, `I444A`, and the 10-bit and 12-bit alpha formats throw `NotSupportedError`.
- `rotation` is the exact residue modulo 360, rounded to the nearest multiple of 90 with ties toward positive infinity.
- `flip` mirrors after that rotation.
- `copyTo` keeps the coded samples.
- `drawImage`, `createImageBitmap`, and `copyExternalImageToTexture` sample the oriented visible pixels.
- An explicit `displayWidth` and `displayHeight` do not scale that draw.
- `AudioData` accepts at most 32 channels and 16,777,216 frames.
- `transfer` copies the bytes and does not detach the listed buffers.
- `isConfigSupported` does not open a decoder.
- A codec string `configure` accepts, including `avc1.42001E`, `av01.0.04M.08`, `vp09.00.10.08`, and `opus`, resolves `supported` true.
- `mp4a.40.2` resolves `supported` true on Darwin and Windows and false on Linux.
- `avc1.FF000b`, `avc1.4D401D`, and `mp4a.FF.9` resolve `supported` false.
- `av01.0.05M.10`, `av01.1.05M.08`, and `av01.2.05M.12` resolve `supported` true.
- A malformed `av1C` resolves `supported` false.
- `vp9`, `vp09.99.99.08`, and any other string resolve `supported` false.
- Encoded chunk `duration` truncates toward 0, is kept across structured clone, and `copyTo` copies the bytes.
- `webcodecs/image-decoder.https.any.js` stays a harness error: a truncated PNG rejects both `tracks.ready` and `completed`, and the promise the test does not observe rejects with `The source image could not be decoded`.
- JPEG and WebP YUV checks fail because `VideoFrame.format` is `"RGBA"`.
- ImageDecoder tests that need a document, an iframe, or a canvas stay ignored.
- `VideoDecoder.decode` enqueues chunks.
- `VideoDecoder` is an `EventTarget`.
- Each decrease of `decodeQueueSize` dispatches one trusted `dequeue` event immediately.
- The event does not bubble and is not cancelable.
- `ondequeue` and `addEventListener("dequeue")` observe it.
- Dropping a non-empty queue from `reset` or `close`, or from `VideoDecoder.configure`, dispatches one event after the size becomes 0.
- `VideoDecoder.configure` drops queued chunks. The specification queues the configuration behind them, as `AudioDecoder.configure` here does.
- The platform queues one coalesced `dequeue` task instead.
- A delta chunk while a key chunk is required throws `DataError`.
- `flush` sets that requirement synchronously, before its promise settles, and chunks already queued stay queued.
- `flush` rejects `InvalidStateError` when the decoder is not configured, `AbortError` when `reset` or `close` runs first, and `EncodingError` when a sample is rejected.
- `AudioDecoder` is an `EventTarget`.
- `decodeQueueSize` counts queued chunks, and each decrease dispatches one trusted `dequeue` event immediately.
- `flush` settles after those chunks.
- `reset` and `close` reject an in-flight `flush` with `AbortError`.
- `AudioDecoder` does not throw `DataError`.
- Annex B does not keep an SPS or a PPS from an earlier access unit: the unit that opens the session has to contain both.
- A present `description` is never treated as Annex B, including when its bytes begin with a start code.
- On Darwin, VideoToolbox's hardware H.264 decoder rejects an MBAFF interlaced `avcC` while creating the decompression session.
- `error` receives `NotSupportedError` and the message includes VideoToolbox status -12911 (`kVTVideoDecoderMalfunctionErr`).
- `configure` does not throw.
- The same parameter sets decode when the hardware requirement is removed, and that software path is not used.
- No frame is produced.
- `VideoFrame.metadata()` returns a new empty object.
- Constructor `metadata` is not stored.
- The platform copies VideoFrame Metadata Registry members, including `rtpTimestamp`.

### ImageDecoder transfer

- A buffer that cannot be detached throws `DataCloneError`, and no entry in that list is detached.
- `DetachArrayBuffer` throws `TypeError` and has already detached each earlier entry.
- `transfer` accepts an array of `ArrayBuffer`s.
- A Web IDL sequence that is not an array throws `TypeError`.

### Streams

- A `ReadableStream`, `WritableStream`, or `TransformStream` listed for transfer but not reachable from the value stays unlocked.
- HTML neuters every object in the transfer list.
- An `AudioWorklet` port clones the stream in the sender realm.
- The worklet realm has no stream constructors.
- An owning readable stream transfers `ArrayBuffer`, `MessagePort`, `ImageBitmap`, `AudioData`, and `VideoFrame`.
- An `ArrayBuffer` view in that list throws `DataCloneError`.

### `postMessage` on the main global

- The main global `postMessage` dispatches `message` on `globalThis`.
- `MessageEvent.source` is null on a constructed event and on a posted message.
- There is no `ServiceWorker`, and there is no `onmessage` or `onmessageerror` attribute.

## Host services

### File system

- The `fs` names live on `Yuzuko` in the main realm and in a dedicated worker, and are absent when the feature is off.
- An `AudioWorklet` processor realm does not have them.
- A sandboxed process throws `NotCapable` before the operating-system call when the read or write permission is not granted.
- Operating-system permissions still apply.
- `chmod`, `chown`, `umask`, `link`, `symlink`, `readLink`, `utime`, `watchFs`, and `FsFile` `lock`, `tryLock`, `unlock`, `utime`, `setRaw`, `isTerminal`, `readable`, and `writable` are present.
- Windows accepts at most 60 watch paths.
- `chown` throws `NotSupported` on Windows without touching the file system.
- Windows `chmod` changes only the read-only attribute from the owner write bit.
- Windows `umask` returns 0.
- Unix `umask` with no argument briefly sets the mask to 0.
- A symbolic link's `type` is ignored on Unix.
- Advisory locks are per process on Unix.
- Unlocking a file that is not locked throws a plain `Error` on Windows.
- A pull of `readable` reads at most 16384 bytes.
- An abort while `readFile` or `writeFile` runs rejects when the call ends. It does not stop the read or the write.
- `signal` is not observed.
- Synchronous methods block the calling thread.
- A relative path uses the process current directory, not the entry directory.
- A string is not parsed as a file URL.
- `mode` on `open`, `writeFile`, and `mkdir` is applied on Unix, where the process umask still applies, and is ignored on Windows.
- `chmod` ignores the umask.
- On macOS the stored mode keeps 16 bits.
- On Windows, `FileInfo` `mode`, `dev`, `ino`, `nlink`, `uid`, `gid`, `blksize`, and `blocks` are 0, and `isBlockDevice`, `isCharDevice`, `isFifo`, and `isSocket` are false.
- Failures are `Yuzuko.errors` classes or a plain `Error`, not `DOMException`.
- Non-UTF-8 path bytes and unpaired surrogates become U+FFFD.
- `readFile` has no byte-size limit.
- A buffer longer than 2147483647 bytes is rejected.
- A packaged application cannot modify its bundle.
- Writes, truncation, `chmod`, `chown`, `utime`, and a `copyFile` destination follow the final symlink.
- `remove`, `rename`, `link`, `mkdir`, a new symbolic link, and temporary paths keep the directory entry, so a symlink that lives outside the bundle can be removed when its target is inside.
- `..` is applied after the symlink is followed.
- `stat`, `lstat`, and `remove` do not follow a final symlink when checking the grant.
- `stat` still reports the target.
- `remove` with `recursive: true` is denied when a descendant path is denied.
- `mkdir` creates the resolved path, so an intermediate directory that exists only to be cancelled by `..` is not created.
- `file:` fetch stays limited to the entry directory.
- On macOS the opened-file check uses `F_GETPATH`, which can name another hard link to the same file, so a grant of the path that was opened can be rejected.

### Standard streams

- `Yuzuko.stdin`, `Yuzuko.stdout`, and `Yuzuko.stderr` are duplicates of the process standard descriptors when `fs` is enabled.
- `close` closes that duplicate and does not close the process descriptor.
- Deno closes the resource that owns the process descriptor.
- These handles are not checked against a path grant.
- The duplicate shares the file offset with the process stream.

### Signals

- `Yuzuko.addSignalListener` and `Yuzuko.removeSignalListener` are on `Yuzuko` when the `signal` feature is enabled, on the main realm and in a dedicated worker.
- An `AudioWorklet` processor realm does not have them.
- There is no permission prompt.
- Listeners do not keep the process alive.
- On macOS and Linux the catchable set is `SIGHUP`, `SIGINT`, `SIGQUIT`, `SIGPIPE`, `SIGALRM`, `SIGTERM`, `SIGUSR1`, `SIGUSR2`, `SIGCHLD`, `SIGCONT`, `SIGTSTP`, `SIGTTIN`, `SIGTTOU`, `SIGURG`, `SIGXCPU`, `SIGXFSZ`, `SIGVTALRM`, `SIGPROF`, `SIGWINCH`, and `SIGIO`, plus `SIGPWR` and `SIGSTKFLT` on Linux and `SIGINFO` and `SIGEMT` on macOS.
- `SIGKILL` and `SIGSTOP` cannot be caught.
- `SIGILL`, `SIGTRAP`, `SIGABRT`, `SIGBUS`, `SIGFPE`, `SIGSEGV`, and `SIGSYS` are not caught.
- On Windows, `SIGTERM` is `CTRL_BREAK_EVENT` because the platform has no `SIGTERM`, and `SIGINT` is `CTRL_C_EVENT`.
- Any other name from that Unix list throws `NotSupported`.
- A process without a console does not observe those events.
- `Yuzuko.raiseSignal` exists only during `yuzuko test`.
- On Windows that call signals the console process group.

### Child processes

- `Yuzuko.Command` and `Yuzuko.ChildProcess` are on `Yuzuko` when the `child` feature is enabled, on the main realm and in a dedicated worker.
- An `AudioWorklet` processor realm does not have them.
- There is no shell.
- A sandboxed process throws `NotCapable` when the program, the working directory, an environment overlay, or env access for the whole environment is not granted.
- The child inherits every variable the overlay does not replace, including when `env` is omitted.
- A bare run rule matches only a bare command name.
- On Windows a bare `git` matches a bare `git.exe`.
- A command that contains `/` or `\` matches only a path rule for that normalized path.
- Standard input defaults to closed.
- Standard output and standard error default to collected, each up to 1048576 bytes.
- `null`, `inherit`, and `piped` select the other modes.
- Piped streams are web streams and have no byte cap.
- `env` overlays the inherited environment, and `cwd` is a directory or a `file:` URL.
- A running child keeps the event loop alive until it exits.
- If a pipe fills, or standard input stays open while the child reads to the end, the child blocks until the caller reads, closes input, or kills it.
- Dropping the object does not kill the process; it closes a piped standard input.
- `clearEnv: true` starts from an empty environment and does not require access to the whole environment.
- `uid` and `gid` are accepted on Unix and throw `NotSupported` on Windows.
- An `AbortSignal` that is already aborted throws `AbortError` before the process is created.
- Aborting it later terminates the child.
- On Unix, `kill()` with no argument sends `SIGKILL`, and `kill(signal)` can also send a catchable signal, `SIGSTOP`, or `SIGABRT`.
- `signal` on the status is that number or `null`.
- On Windows, `signal` is always `null`.
- `kill()` with no argument, `"SIGKILL"`, or `"SIGTERM"` calls `TerminateProcess` with exit code 1.
- Any other signal name throws `NotSupported`.

### Foreign functions

- `Yuzuko.dlopen` and `Yuzuko.Library` are on `Yuzuko` when the `ffi` feature is enabled, on the main realm and in a dedicated worker.
- An `AudioWorklet` processor realm does not have them.
- A sandboxed process throws `NotCapable` when the library path is not granted.
- A `dlopen` path with no `/` or `\` is granted only when `ffi` is allowed as a whole.
- A directory grant does not cover that name, because the loader searches for it.
- There is no `libffi`.
- On Unix the loader is `dlopen` with `RTLD_NOW` and `RTLD_LOCAL`, then `dlsym` and `dlclose`.
- The C name has no Mach-O underscore.
- On Windows a path with no separator is `LoadLibraryW`.
- A path that contains a separator is opened with `LoadLibraryExW` and `LOAD_WITH_ALTERED_SEARCH_PATH` at the absolute path from the check.
- `GetProcAddress` and `FreeLibrary` follow.
- Only the `extern "C"` shapes in the spec are called.
- Integer-class arguments travel in pointer-sized registers, and an `i32` uses the low 32 bits.
- A buffer or C-string pointer is valid only for that call.
- A pointer result is a bigint, and the null pointer is `0n`.
- A missing symbol unloads the library and throws `Error` `The library could not be opened.`
- Dropping the `Library` unloads it.
- An open library does not keep the process alive.

### Virtual accessibility nodes

- `Yuzuko.AccessibleNode` is the draft Accessibility Object Model Phase 3 virtual node.
- There is no document and no canvas element, so `attachAccessibleRoot` is on `Yuzuko.WindowSurface`.
- `firstChild`, `lastChild`, `previousSibling`, and `nextSibling` are the authored tree.
- Offsets accept only a finite number or a `px` length.
- Assistive-technology actions are delivered as events, which reveals that an assistive technology is in use, and there is no permission prompt.
- A headless process builds the tree and does not create a platform adapter.
- Linux uses `accesskit_unix` with its default `async-io` executor.
- AccessKit indexes are zero-based, so a published row, column, level, or `posInSet` is the ARIA value minus 1.
- A stored 0 stays 0.
- A negative value is omitted.
- `name` is the accessible name and there is no `label`.
- A negative count is stored and omitted.
- `setSize` is written on the author node even though AccessKit documents that property on the container.

### Computed accessibility tree

- `Yuzuko.ComputedAccessibleNode` reads the published tree.
- There is no element, so `getComputedAccessibleNode` is on `Yuzuko.Window` and takes an `AccessibleNode`.
- It is not on `globalThis`.
- The promise settles on a queued task.
- Reads keep that snapshot until `ensureUpToDate` or another `getComputedAccessibleNode` for the same window.
- The synthetic window node is included and is not an `AccessibleNode`.
- `role` is the published token: `img` is `image`, `directory` is `list`, an unknown token is `unknown`, and `generic`, `none`, `presentation`, an omitted role, and `""` are `generic`.
- Indexes are the published zero-based values.
- Offsets are local CSS pixel strings, and a missing or non-finite length is `0px`.
- Flags that are omitted when false are `null`.
- There is no `children` list, `atomic`, `autocomplete`, `keyShortcuts`, `placeholder`, or `label`.

### `serve` over HTTP/3

`Deno.serve` has no HTTP/3. `http3: true` adds it to `Yuzuko.serve`.

When a client cancels one HTTP/3 request and keeps the connection, `request.signal` is not aborted until the response is written.

## OpenTelemetry

### Enable

- `OTEL_YUZUKO` is read once at process start.
- `true`, `1`, and `yes` enable export.
- A later `Yuzuko.env.set` does not.
- Unset, empty, `false`, and `0` leave export off and do not register the OpenTelemetry JavaScript globals.
- There is no `Yuzuko.telemetry`.
- Any other value exits 1.
- `OTEL_DENO` is not read.

### Packages

- `npm:` does not resolve.
- A program installs `@opentelemetry/api` and `@opentelemetry/api-logs` and imports those bare specifiers.
- The globals are registered only while export is on.
- `@opentelemetry/api` with a minor version above 10 does not delegate to the registered global.

### Export

- The OTLP client opens its own TCP connection.
- It does not use `fetch`, does not check the net permission, and does not prompt.
- `OTEL_EXPORTER_OTLP_PROTOCOL=console` is the stderr exporter.
- `grpc` and any other protocol exit 1 with `The OpenTelemetry protocol is not supported.`
- There is no HTTP/2 export.

### Client spans

- `fetch` of `http:` and `https:` records one client span per call.
- The span ends when response headers arrive, before the promise resolves.
- The status attribute is `http.status_code`.
- `file:`, `data:`, and `blob:` are not traced.
- `XMLHttpRequest`, `EventSource`, and `importScripts` are not traced.

### Server spans

- `Yuzuko.serve` records a server span.
- It ends when `respond` has accepted the response and is about to write, not when the body write finishes.
- A request dropped without a response ends it with `error.type` `dropped`.
- `url.full` uses the bound address, not the `Host` header.
- `http.route` is not set.
- HTTP/2 records `network.protocol.version` `2`.
- `url.scheme` is `https` when `tls` is set and `http` for cleartext HTTP/2.

### Active span after `accept`

- `await server.accept()` restores the context captured at the `await`, including when that context was empty.
- A later `startSpan` or `fetch` is not a child of the server span.
- The server span is still exported.
- A permission audit after that `await` uses the restored context.

### Worker context

A dedicated worker copies the parent's trace context at `new Worker()` and publishes that copy before the worker script runs. A context that becomes active on the parent after the constructor is not copied.

### Propagators

- `OTEL_PROPAGATORS` selects `tracecontext` and `baggage`.
- Unset or empty enables both.
- `none` enables neither.
- `b3`, `jaeger`, and any other name exit 1 while export is on.
- The variable is not read while export is off.
- `baggage` is an opaque string on a V8 API symbol.
- `Symbol.for` does not reveal it, and the package's `Symbol.for("OpenTelemetry Baggage Key")` is not read.
- Automatic `fetch` injects `traceparent` when `tracecontext` is on and does not inject `baggage`.

### Permission audit

- `YUZUKO_AUDIT_PERMISSIONS=otel` emits one INFO log per check with `yuzuko.permission.type`, `yuzuko.permission.value`, and `yuzuko.permission.stack`.
- The names are not `deno.permission.*`.
- `OTEL_DENO` and `DENO_AUDIT_PERMISSIONS` are not read.
- A file path appends JSONL schema version 1 even when export is off.
- `otel` emits nothing when export is off or the logs exporter is `none`.
- `query` is not a check.
- A descriptor re-check is not a second record.
- `YUZUKO_TRACE_PERMISSIONS=1` adds the stack.
- Any other value does not.
- A thread with no JavaScript scope omits the stack.
- `OTEL_YUZUKO_CONSOLE=ignore` does not suppress the audit.

### Runtime logs

- A rejected evaluation and an unhandled rejection that fails the process are exported at ERROR even when `OTEL_YUZUKO_CONSOLE` is `ignore`.
- A console call exports `exception.type`, `exception.message`, and `exception.stacktrace` only when its single argument is a native error.
- There is no `Downloading` log.

### V8 metrics

- The recommended `v8js` instruments are recorded when the metrics exporter is not `none`.
- `v8js.gc.type` `minor_mark_sweep` is V8's minor mark-sweep; `minor` stays scavenge.
- `v8js.resource.type` is only `Timeout` for referenced user timers.
- Node's `Immediate`, `TCPWrap`, `TCPServerWrap`, and `TTYWrap` are not reported.

### Metrics

- Observable callbacks run on the realm thread.
- `yuzuko run`, `yuzuko test`, and a dedicated worker flush them before the realm is torn down.
- A classic REPL session does not.
- Sync instruments still export on process exit.

### Omitted telemetry and fixed resource attributes

There is no cron instrumentation, no gRPC exporter, and no HTTP/2 export. `telemetry.sdk.name`, `telemetry.sdk.language`, `telemetry.sdk.version`, `process.runtime.name`, and `process.runtime.version` are not replaced by `OTEL_RESOURCE_ATTRIBUTES`.

## Language, modules, and shipping

### REPL

- `yuzuko repl` installs the same permission sandbox as `yuzuko run` and does not ask.
- It does not read `yuzuko.json`.
- A missing grant throws `NotCapable`.
- It evaluates each chunk as a classic script, not an ES module.
- A static `import` or `export` is a syntax error.
- A top-level `let`, `const`, `class`, `function`, or `var` binding is copied onto the global object so the next chunk can read it, and a later declaration of the same name replaces that property.
- Top-level `await` runs inside an async function, and the printed value is the value that function returns.
- Dynamic `import()` resolves relative to the current directory.
- On a Unix terminal and a Windows console the event loop runs while the editor waits for a key, so timers and open windows keep going.
- A Windows pipe is read a line at a time, so the loop does not run until that line arrives.
- A zero-delay timer that schedules itself again runs once for the chunk that found it already due, so the prompt is not held for that chain.
- On a Unix terminal and a Windows console the editor follows the Node.js readline emacs bindings for character and word motion, line start and end, history, and Ctrl-U, Ctrl-K, and Ctrl-Y.
- A console host without virtual terminal input falls back to reading a line at a time without those keys.

### Packaging and updates

- `yuzuko package` reads `yuzuko.json` or `yuzuko.jsonc`.
- The checked bundle is an ad-hoc-signed macOS `.app` for `aarch64-apple-darwin`.
- Windows output is a directory that stores the identifier in `AppUserModelID` and copies the `.ico`.
- Its executable is the runtime with the PE subsystem set to GUI and the `.ico` written in as its `RT_GROUP_ICON` 1 resource with the Windows resource API, so a double click opens no console, and it sets that AppUserModelID and the `.ico` window icon at launch.
- Linux output is a directory whose `<identifier>.desktop` is the application id with `StartupWMClass`, and that copies the PNG.
- Its windows carry the identifier as `WM_CLASS` and `app_id` and the widest PNG as the window icon; Wayland compositors ignore a client window icon.
- Both layouts were launched on Windows 11 and on Ubuntu 20.04 in WSL.
- Neither is installed into the Start menu or an applications directory.
- There is no Authenticode signature, notarization, `.dmg`, `.msi`, `.deb`, `.rpm`, or `.AppImage`.
- There is no `exports`, `backend`, `deepLinks`, or `errorReporting` key.
- The entry is the path given to `yuzuko package`.
- Window options stay on `new Yuzuko.Window()`.
- The feed URL is the `url` string or `URL` passed to `Yuzuko.autoUpdate`.
- There is no `release` config key, and `yuzuko package` does not fetch an update.
- `Yuzuko.appVersion` is the packaged manifest version, and `null` for `yuzuko run`, `yuzuko repl`, and `yuzuko test`.
- `Yuzuko.autoUpdate` checks the packaged feed and stages a newer payload.
- Both are on the main global and absent in a dedicated worker.
- There is no `apply()`, and the running process is not replaced.
- A successful update replaces the `app/` tree and the manifest `version` and `entry` on the next launch.
- The trust anchor is the `publicKey` string passed to `Yuzuko.autoUpdate`.
- There is no `yuzuko.update-key` file.
- The key that verified a staged payload is stored as `Updates/public-key` and used on the next launch, then deleted with the stage.
- It does not replace the executable, `Info.plist`, or icons, and it does not refresh the macOS ad-hoc signature.
- The loopback `http:` update was run on macOS.
- `https:` uses rustls and the webpki roots and has not been run against a successful server.
- Windows and Linux directory bundles use the same apply code, and the loopback update test passes on Windows 11 and on Ubuntu 20.04 in WSL.

### SubtleCrypto algorithms

- SHA3-256, SHA3-384, SHA3-512, SHAKE128, SHAKE256, cSHAKE128, cSHAKE256, TurboSHAKE128, TurboSHAKE256, KT128, KT256, KMAC128, KMAC256, Argon2d, Argon2i, Argon2id, AES-OCB, ChaCha20-Poly1305, ML-KEM-512, ML-KEM-768, ML-KEM-1024, ML-DSA-44, ML-DSA-65, ML-DSA-87, SLH-DSA-SHA2-128f, MLKEM768-P256, MLKEM768-X25519, and MLKEM1024-P384 are implemented, as are Ed448 and X448.
- cSHAKE throws `NotSupportedError` for an `outputLength` that is not a multiple of 8.
- Every SLH-DSA parameter set other than SLH-DSA-SHA2-128f throw `NotSupportedError`.
- AES-OCB throws `OperationError` for a nonce shorter than 6 bytes and for a 16-byte nonce.
- Argon2 throws `OperationError` when associated data is longer than 32 bytes, the salt is shorter than 8 bytes, or `memory` is more than 2097152 KiB (2 GiB).
- `SubtleCrypto.supports` returns false for an unknown algorithm or operation and does not throw `NotSupportedError`.
- `SubtleCrypto.getPublicKey` derives a public key from a private key.
- The Web Cryptography API does not define that method.
- The algorithms above use it.

### AES-CTR counter

- `encrypt` and `decrypt` throw `OperationError` when the input has more 16-byte blocks than the `length` counter bits can count, so a keystream block would repeat.
- The Web Cryptography API does not define that check.
- Chromium and Firefox make it.

### WebAssembly surface

- This V8 build has no `WebAssembly.Function`, no `type()` on `Global`, `Memory`, `Table`, or `Tag`, and no `minimum` on memory or table descriptors.
- Those members stay absent.
- `compileStreaming` and `instantiateStreaming` do not reject a `no-cors` response: `Response.type` stays `"default"` under the fetch posture, so the body can be read.
- `compileStreaming` and `instantiateStreaming` ignore a compile-options argument.

### Wasm ESM `v128`

A `v128` global export is `undefined` after evaluation. A JavaScript source-text module cannot leave that binding in the temporal dead zone.

### Module reload

- `yuzuko run --watch` starts a new isolate when a loaded module file changes.
- `yuzuko run --watch-hmr` keeps the isolate and re-evaluates a module when its file changes or it statically imports a re-evaluated module.
- The module map key includes a generation, so a re-evaluated specifier is a new record, and `import.meta.url` stays the canonical `file:` URL.
- Records from earlier generations of those specifiers are dropped.
- A module that is not re-evaluated stays.
- HTML keeps an append-only module map for the life of the realm.
- This is not a live edit of source that is already running, and there is no `import.meta.hot`.
- Own properties of `globalThis` survive a hot reload.
- A `Yuzuko.Window` or `AudioContext` created by a module that is not re-evaluated stays, including its listeners, animation callbacks, pointer lock, queued input, accessible tree, and playback.
- Listeners, timers, and animation callbacks registered by a re-evaluated module are removed before it runs again.
- A window or realtime context created by a re-evaluated module is closed after the new evaluation when this evaluation did not create a replacement and it is not reachable from `globalThis` through own enumerable data properties.
- That walk does not call getters or read function captures.
- A source started by a re-evaluated module mixes with sources already in a context that stayed.
- `getContext("2d")` on a surface that stayed is the same context.
- `getContext("webgpu")` is the same context.
- A GPU device created by a re-evaluated module is lost and `configure` takes a new device.
- A device created by a module that stayed is still that device.
- Calling `attachAccessibleRoot` again on a window whose creating module stayed throws `AlreadyAttached`.
- Dedicated workers and GPU devices of a re-evaluated module are dropped.
- Fonts are cleared only when no previously evaluated module stays.
- Files, sockets, and host jobs are not closed per module.
- A changed module reached only by dynamic `import()` is re-evaluated and the previous namespace is left as it was.
- An idle event loop does not exit the watch.
- `Yuzuko.exit` ends the watch with that status.

### Modules

- The application entry and its imports are ES modules.
- There is no CommonJS evaluation.
- A dedicated worker may run a classic script and `importScripts`, and may also be `{ type: "module" }`.
- TypeScript types are blanked in place and are not typechecked.
- `enum` and the other TypeScript syntax with runtime code fail to load without `--transform-types` on the command line or in `flags` of `yuzuko.json`.
- `.tsx` and JSX do not load.
- A file that is not JavaScript, TypeScript, JSON, or WebAssembly is not evaluated as a script.
- A symlink is evaluated only when the canonical target is that same kind of module.
- `node:` does not resolve.
- `import()` of a graph that is already loaded evaluates it before the call returns. HTML evaluates it in a later task.
- Dynamic imports complete in the order they were called, not the order their files arrive.
- `import source` of JavaScript or TypeScript returns a `ModuleSource`.
- `import(moduleSource)` does not evaluate that source: V8 converts the specifier to a string before the host callback.
- `new Worker(moduleSource)` runs the module.
- One URL in a module-map generation shares one `ModuleSource` object.
- `import.meta.resolve` uses the module loader and returns the absolute `file:` URL `import()` would load.
- A relative or bare specifier that does not resolve throws `TypeError`, and so does `node:` or an `https:` URL.
- HTML returns a URL for `./x` and returns an `https:` URL without loading it.
- A `file:` specifier is normalized even when the file is absent.
- A second argument is the parent module `file:` URL; HTML ignores it.
- An omitted second argument or `undefined` uses the module that defined `resolve`.
- `import.meta.filename` is the file-system path of `import.meta.url`, and `import.meta.dirname` is that path's directory.
- HTML does not define them.
- A module whose URL is not `file:` leaves both unset.
- The packager recognizes `import.meta.resolve` of a specifier in source text.

## Observed on one operating system

Record observed per-OS differences, such as `keydown` ordering around IME, below.

| OS | Observed | Chosen behavior |
| --- | --- | --- |
| Windows | A console delivers a character outside the Basic Multilingual Plane as Alt key-up records, one per surrogate, instead of key-down records | The REPL editor also reads text from an Alt key-up record |
| Windows | The only H.264 Media Foundation transform on Windows 11 is the Microsoft decoder, which decodes in software unless it is given a Direct3D 11 device. It ignores the `avcC` sequence header and wants Annex B input | The decoder gets a Direct3D 11 device manager, only DXGI output samples are accepted, and each IDR carries its SPS and PPS in band |
| Windows | `std::fs::canonicalize` returns `\\?\C:\...`, while a `file:` URL converts back to `C:\...` | Canonical paths drop the verbatim prefix before the `file:` sandbox compares them |
| Windows | gilrs joins its input thread when it drops, and a thread-local destructor at exit runs after Windows has ended that thread | The gamepad context lives for the process |
| Windows | A socket duplicated with `try_clone` (`WSADuplicateSocket`) does not keep non-blocking mode, so a blocking `accept` on it never sees the listener close | The TCP and HTTP listeners set non-blocking mode again on the clone they accept from |
| Windows | `SetFileTime` needs `FILE_WRITE_ATTRIBUTES`, which a file opened for reading lacks | `utime` on an open file retries through `ReOpenFile` with that right, as `futimens` works on a read-only descriptor |
| Windows | `NUL`, `CON`, and the other device names are reserved with any extension, and Git refuses such a path | Test fixtures avoid those names. `.gitattributes` keeps the byte-compared text fixtures from CRLF conversion |
| Linux | ALSA without a sound server does not enumerate its `default` PCM, which is the default output device | `Yuzuko.audioOutputDevices()` lists that device's name, and `sinkId` accepts it |
| Linux | A closed pipe polls as `POLLHUP` without `POLLIN` while lines remain in the `Stdin` buffer | The REPL treats `POLLHUP` as readable and stops at the read that returns EOF |
| Linux (WSLg) | The GL adapter offers two color attachments, below wgpu's default limits. lavapipe in Mesa 21 advertises `VK_EXT_debug_utils` without its label functions | The device takes the adapter's limits. WebGL reports that count as `MAX_COLOR_ATTACHMENTS` and `MAX_DRAW_BUFFERS`, which can be 2. Canvas 2D uses vello_gpu when that renderer can be created on the device, and the CPU renderer when it cannot. Debug labels are off unless `WGPU_DEBUG` is set |
| Linux | lavapipe in Mesa 21 reports `maxFragmentCombinedOutputResources` of 8. wgpu keeps the sum of per-stage storage textures, storage buffers, and color attachments at or below that limit, so the process device publishes limits below the WebGPU compatibility defaults | `requestAdapter({ featureLevel: "compatibility" })` resolves `null` |
| Linux (WSLg) | There is no VA-API device and no StatusNotifier host | A present H.264 `description` closes the decoder and `error` receives `NotSupportedError`. An empty description configures, and `decode` then fails with `EncodingError`. A tray icon is created but is not shown |
