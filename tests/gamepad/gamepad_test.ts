function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

// A `let` binding is narrowed to the literal just written. The type argument keeps the wider type.
function read<T>(value: T): T {
  return value;
}

function connected(): Gamepad[] {
  return navigator.getGamepads().filter((pad): pad is Gamepad => pad !== null);
}

function disconnectAll(): void {
  const pads = navigator.getGamepads();
  for (let index = pads.length - 1; index >= 0; index -= 1) {
    if (pads[index]) {
      Yuzuko.__test.gamepad({ type: "disconnect", index });
    }
  }
}

async function rejectionName(run: () => Promise<unknown>): Promise<string> {
  try {
    await run();
    return "";
  } catch (error) {
    if (error instanceof DOMException || error instanceof TypeError) {
      return error.name;
    }
    return "";
  }
}

Yuzuko.test("gamepads connect, update, and disconnect on globalThis", () => {
  assert(typeof navigator.getGamepads === "function", "getGamepads");
  assert(navigator instanceof Navigator, "instanceof Navigator");
  assert(
    typeof navigator.userAgent === "string"
      && navigator.userAgent.startsWith("Yuzuko/"),
    "userAgent",
  );
  disconnectAll();
  assert(navigator.getGamepads().length === 0, "empty");

  const events: string[] = [];
  const onConnect = (event: Event) => {
    assert(event instanceof GamepadEvent, "event class");
    const gamepad = event.gamepad;
    events.push(
      `connect:${gamepad.index}:${gamepad.id}:${gamepad.connected}:${gamepad.mapping}`,
    );
    assert(
      navigator.getGamepads()[gamepad.index] === gamepad,
      "same object during connect",
    );
  };
  self.addEventListener("gamepadconnected", onConnect);
  const disconnected: string[] = [];
  const onDisconnect = (event: Event) => {
    // @ts-expect-error The disconnect listener receives a GamepadEvent.
    const disconnect: GamepadEvent = event;
    const gamepad = disconnect.gamepad;
    disconnected.push(
      `${gamepad.index}:${gamepad.connected}:${
        navigator.getGamepads()[gamepad.index] === gamepad
      }`,
    );
  };
  self.addEventListener("gamepaddisconnected", onDisconnect);
  let viaHandler = 0;
  globalThis.ongamepadconnected = () => {
    viaHandler += 1;
  };
  try {
    Yuzuko.__test.gamepad({
      type: "connect",
      id: "Pad A",
      axes: [0.25, -1, 0, 0.5],
      buttons: [{ pressed: true, touched: true, value: 1 }],
    });
    assert(events.length === 1, "one connect");
    assert(events[0] === "connect:0:Pad A:true:standard", events[0]!);
    assert(viaHandler === 1, "ongamepadconnected");
    const pad = navigator.getGamepads()[0]!;
    assert(pad !== null, "slot 0");
    assert(pad.buttons.length === 17, "standard buttons");
    assert(pad.buttons[0]!.pressed && pad.buttons[0]!.touched, "pressed");
    assert(pad.buttons[0]!.value === 1, "value");
    assert(pad.buttons[1]!.pressed === false, "other button");
    assert(pad.axes[0] === 0.25 && pad.axes[1] === -1, "axes");
    assert(pad.axes.length === 4, "axis count");
    assert(Object.isFrozen(pad.axes) && Object.isFrozen(pad.buttons), "frozen");
    assert(pad.touches.length === 0, "touches");
    assert(pad.hand === "" && pad.pose === null, "extensions");
    assert(pad.vibrationActuator.effects.length === 0, "effects");
    assert(
      pad.vibrationActuator.effects === pad.vibrationActuator.effects,
      "same effects",
    );
    assert(pad.vibrationActuator === pad.vibrationActuator, "same actuator");

    const before = pad.timestamp;
    Yuzuko.__test.gamepad({ type: "update", index: 0, axes: [1, 0, 0, 0] });
    assert(events.length === 1, "update does not fire");
    let axis: number = read<number>(pad.axes[0]);
    assert(axis === 1, "updated axis");
    assert(pad.timestamp >= before, "timestamp");

    Yuzuko.__test.gamepad({ type: "connect", id: "Pad B", mapping: "" });
    assert(navigator.getGamepads()[1]?.id === "Pad B", "second id");
    assert(navigator.getGamepads()[1]?.mapping === "", "unmapped");
    assert(navigator.getGamepads()[1]?.buttons.length === 0, "no buttons");

    Yuzuko.__test.gamepad({ type: "disconnect", index: 0 });
    assert(disconnected[0] === "0:false:true", disconnected[0]!);
    assert(navigator.getGamepads()[0] === null, "slot cleared");
    assert(navigator.getGamepads()[1]?.id === "Pad B", "second remains");
    assert(pad.connected === false, "saved object");

    Yuzuko.__test.gamepad({ type: "connect", id: "Pad C" });
    assert(navigator.getGamepads()[0]?.id === "Pad C", "reused index");
    assert(navigator.getGamepads()[0] !== pad, "new object");
  } finally {
    globalThis.ongamepadconnected = null;
    self.removeEventListener("gamepadconnected", onConnect);
    self.removeEventListener("gamepaddisconnected", onDisconnect);
    disconnectAll();
  }
});

Yuzuko.test("haptic effects reject and GamepadEvent can be constructed", async () => {
  disconnectAll();
  Yuzuko.__test.gamepad({ type: "connect", id: "Haptic" });
  const pad = connected()[0];
  assert(pad !== undefined, "pad");
  let name = "";
  try {
    await pad.vibrationActuator.playEffect("dual-rumble");
  } catch (error) {
    name = error instanceof DOMException ? error.name : "";
  }
  assert(name === "NotSupportedError", name);
  assert(!("pulse" in pad.vibrationActuator), "pulse");
  assert(await pad.vibrationActuator.reset() === "complete", "reset");
  const event = new GamepadEvent("gamepadconnected", { gamepad: pad });
  assert(event.type === "gamepadconnected", "type");
  assert(event.gamepad === pad, "init gamepad");
  assert(event instanceof Event, "inherits Event");
  assert(new GamepadEvent("gamepadconnected").gamepad === null, "default null");
  let illegal = false;
  try {
    new Gamepad();
  } catch (error) {
    illegal = error instanceof TypeError;
  }
  assert(illegal, "Gamepad is not constructable");
  Yuzuko.__test.gamepad({ type: "disconnect", index: pad.index });
  let disconnectedName = "";
  try {
    await pad.vibrationActuator.playEffect("dual-rumble");
  } catch (error) {
    disconnectedName = error instanceof DOMException ? error.name : "";
  }
  assert(disconnectedName === "InvalidStateError", disconnectedName);
  disconnectAll();
});

Yuzuko.test("dual-rumble completes, preempts, and resets", async () => {
  disconnectAll();
  Yuzuko.__test.gamepad({ type: "connect", id: "Rumble", vibration: true });
  const pad = connected()[0];
  assert(pad !== undefined, "pad");
  const actuator = pad.vibrationActuator;
  try {
    assert(actuator.effects.length === 1, "effects");
    assert(actuator.effects[0] === "dual-rumble", String(actuator.effects[0]));
    assert(Object.isFrozen(actuator.effects), "frozen");
    assert(actuator.effects === actuator.effects, "same effects");

    assert(
      (await rejectionName(() =>
        actuator.playEffect("dual-rumble", { strongMagnitude: 2 })
      )) === "TypeError",
      "magnitude",
    );
    assert(
      (await rejectionName(() => {
        // @ts-expect-error nope is not a haptic effect type.
        return actuator.playEffect("nope");
      })) === "TypeError",
      "type",
    );
    assert(
      (await rejectionName(() =>
        actuator.playEffect("trigger-rumble", { leftTrigger: 2 })
      )) === "TypeError",
      "trigger magnitude",
    );
    assert(
      (await rejectionName(() => actuator.playEffect("trigger-rumble")))
        === "NotSupportedError",
      "trigger",
    );
    assert(!("pulse" in actuator), "pulse");

    const kept = actuator.playEffect("dual-rumble", {
      duration: 80,
      strongMagnitude: 1,
      weakMagnitude: 0,
    });
    assert(
      (await rejectionName(() =>
        actuator.playEffect("dual-rumble", { weakMagnitude: 1.2 })
      )) === "TypeError",
      "invalid parameters do not preempt",
    );
    assert((await kept) === "complete", "kept");

    const replaced = actuator.playEffect("dual-rumble", {
      duration: 250,
      strongMagnitude: 0.5,
      weakMagnitude: 0.25,
    });
    const next = actuator.playEffect("dual-rumble", {
      duration: 30,
      strongMagnitude: 0.1,
      weakMagnitude: 0.1,
    });
    assert((await replaced) === "preempted", "preempted");
    assert((await next) === "complete", "replacement");

    const playing = actuator.playEffect("dual-rumble", {
      duration: 400,
      strongMagnitude: 1,
      weakMagnitude: 1,
    });
    assert((await actuator.reset()) === "complete", "reset");
    assert((await playing) === "preempted", "reset preempts");

    const started = performance.now();
    assert(
      (await actuator.playEffect("dual-rumble", {
        duration: 20,
        startDelay: 40,
        strongMagnitude: 0.3,
        weakMagnitude: 0.3,
      })) === "complete",
      "delayed",
    );
    const elapsed = performance.now() - started;
    assert(elapsed >= 50, "startDelay " + elapsed);

    assert(
      (await actuator.playEffect("dual-rumble", {
        duration: 0,
        strongMagnitude: 1,
      })) === "complete",
      "zero duration",
    );

    const hanging = actuator.playEffect("dual-rumble", {
      duration: 500,
      strongMagnitude: 1,
      weakMagnitude: 1,
    });
    Yuzuko.__test.gamepad({ type: "disconnect", index: pad.index });
    assert((await hanging) === "preempted", "disconnect preempts");
    assert(
      (await rejectionName(() => actuator.playEffect("dual-rumble")))
        === "InvalidStateError",
      "disconnected",
    );
  } finally {
    disconnectAll();
  }
});

Yuzuko.test("pose, hand, touches, and trigger-rumble", async () => {
  disconnectAll();
  Yuzuko.__test.gamepad({
    type: "connect",
    id: "Sense",
    hand: "left",
    vibration: true,
    triggerRumble: true,
    pose: {
      orientation: [0, 0, 0, 1],
      angularVelocity: [0, 1, 0],
      linearAcceleration: [0, 0, 8],
      angularAcceleration: [1, 0, 0],
    },
    touches: [{
      touchId: 3,
      position: [0.5, -0.25],
      surface: [1920, 1080],
    }],
  });
  const pad = connected()[0];
  assert(pad !== undefined, "pad");
  const pose = pad.pose;
  try {
    assert(pad.hand === "left", "hand");
    assert(pose !== null, "pose");
    assert(pad.pose === pose, "same pose");
    assert(pose.hasOrientation === true, "hasOrientation");
    assert(pose.hasPosition === false, "hasPosition");
    assert(
      pose.position === null && pose.linearVelocity === null,
      "no position",
    );
    assert(pose.orientation?.[3] === 1, "quat");
    assert(pose.angularVelocity?.[1] === 1, "gyro");
    assert(pose.linearAcceleration?.[2] === 8, "accel");
    assert(pose.angularAcceleration?.[0] === 1, "alpha");
    assert(pad.touches.length === 1, "one touch");
    const touch = pad.touches[0]!;
    assert(touch.touchId === 3, "touchId");
    assert(touch.surfaceId === 0, "surfaceId");
    assert(touch.position[0] === 0.5 && touch.position[1] === -0.25, "point");
    assert(touch.surfaceDimensions instanceof DOMRectReadOnly, "rect");
    assert(touch.surfaceDimensions.width === 1920, "width");
    assert(touch.surfaceDimensions.height === 1080, "height");
    const effects = pad.vibrationActuator.effects;
    assert(effects.length === 2, "two effects");
    assert(
      effects[0] === "dual-rumble" && effects[1] === "trigger-rumble",
      "order",
    );
    assert(
      Object.isFrozen(effects) && effects === pad.vibrationActuator.effects,
      "frozen",
    );
    assert(
      (await pad.vibrationActuator.playEffect("trigger-rumble", {
        duration: 20,
        leftTrigger: 0.5,
        rightTrigger: 0.25,
      })) === "complete",
      "trigger complete",
    );
    assert(
      (await rejectionName(() =>
        pad.vibrationActuator.playEffect("trigger-rumble", { leftTrigger: 2 })
      )) === "TypeError",
      "trigger magnitude",
    );

    Yuzuko.__test.gamepad({ type: "update", index: pad.index, touches: [] });
    assert(read<number>(pad.touches.length) === 0, "touches cleared");
    assert(pad.hand === "left", "hand kept");
    assert(pad.pose === pose, "pose kept");

    Yuzuko.__test.gamepad({
      type: "update",
      index: pad.index,
      pose: null,
      hand: "right",
    });
    assert(pad.pose === null, "pose cleared");
    assert(read<GamepadHand>(pad.hand) === "right", "hand updated");
    assert(
      read<boolean>(pose.hasOrientation) === false,
      "old orientation flag",
    );
    assert(pose.orientation === null, "old orientation");

    Yuzuko.__test.gamepad({
      type: "connect",
      id: "Trigger",
      triggerRumble: true,
    });
    const only = connected().find((item) => item.id === "Trigger");
    assert(only !== undefined, "trigger pad");
    assert(
      only.vibrationActuator.effects.length === 1
        && only.vibrationActuator.effects[0] === "trigger-rumble",
      "only trigger",
    );
    assert(
      only.pose === null && only.touches.length === 0 && only.hand === "",
      "defaults",
    );
    assert(
      (await rejectionName(() =>
        only.vibrationActuator.playEffect("dual-rumble")
      ))
        === "NotSupportedError",
      "no dual",
    );
    let constructed = "";
    try {
      new GamepadTouch();
    } catch (error) {
      constructed = error instanceof TypeError ? error.name : "";
    }
    assert(constructed === "TypeError", "touch constructor");
  } finally {
    disconnectAll();
  }
});
