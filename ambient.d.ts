/**
 * Editor types for asset imports in examples and tests, and for
 * `Yuzuko.__test`. Programs on the runtime use `yuzuko.d.ts`. This file is
 * not published.
 */

declare module "*.wasm" {
  const mod: any;
  export default mod;
  export const add: any;
  export const answer: any;
  export const quad: any;
  export const run: any;
}

declare module "*.txt" {
  const value: any;
  export default value;
  export { value };
}

declare module "*.bin" {
  const value: any;
  export default value;
  export { value };
}

declare module "*/empty" {
  const value: any;
  export default value;
}

declare namespace Yuzuko {
  /**
   * Input injection for `yuzuko test`, and swapchain readback for a window
   * launch.
   *
   * The injection members are installed only when `yuzuko test` runs with
   * `YUZUKO_TEST_INPUT=1`. They are absent from `yuzuko run`, `yuzuko repl`,
   * and `yuzuko test` otherwise.
   *
   * `swapchainPixel` is installed when `YUZUKO_PRESENT_READBACK=1`, including
   * on `yuzuko run`.
   */
  namespace __test {
    /**
     * Delivers events to `window` and flushes that window's input.
     *
     * `events` is an array of records. `kind` is `"pointer"`, `"key"`,
     * `"ime"`, `"wheel"`, `"focus"`, `"blur"`, `"resize"`, `"visibility"`,
     * or `"trayclick"`.
     *
     * @throws {@link TypeError} When `window` is not a {@link Window} or
     * `events` is not an array of objects.
     * @throws {@link DOMException} `InvalidStateError` when the window is closed.
     */
    function inject(
      window: Window,
      events: readonly Record<string, unknown>[],
    ): void;

    /**
     * Replaces the gamepad snapshot used by `yuzuko test`.
     * `pose`, `touches`, `hand`, and `triggerRumble` set that snapshot.
     * An omitted field on `update` stays as it was.
     */
    function gamepad(devices: unknown): void;

    /**
     * Runs a full collection of the JavaScript and host-object heaps.
     */
    function collectGarbage(): void;

    /**
     * The number of `MediaQueryList` objects that `window` still holds and
     * that have not been collected.
     *
     * @throws {@link TypeError} When `window` is not a {@link Window}.
     */
    function mediaListCount(window: Window): number;

    /**
     * The number of `MessagePort` objects this realm still tracks.
     *
     * A port script has dropped is removed once it has no `message` or
     * `messageerror` listener and no queued message or message error.
     */
    function messagePortCount(): number;

    /**
     * The number of `AccessibleNode` objects whose weak handles this realm
     * still holds.
     */
    function accessibleNodeCount(): number;

    /**
     * The number of window accessibility records still stored.
     */
    function accessibleWindowCount(): number;

    /**
     * The center pixel of `window`'s latest swapchain present, as RGBA
     * unorm8.
     *
     * `null` when that present was not copied. Installed when
     * `YUZUKO_PRESENT_READBACK=1`.
     *
     * @throws {@link TypeError} When `window` is not a {@link Window}.
     */
    function swapchainPixel(window: Window): Uint8Array | null;
  }
}
