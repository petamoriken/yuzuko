function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

Yuzuko.test("dialogs belong to the window and are absent when headless", () => {
  assert(
    // @ts-expect-error alert is not a global.
    typeof globalThis.alert === "undefined",
    "no global alert",
  );
  const win = new Yuzuko.Window({ title: "dialogs", width: 80, height: 60 });
  let text = "";
  const value = {
    toString() {
      text = "stringified";
      return "hello";
    },
  };
  let name = "";
  try {
    win.alert(value);
  } catch (error) {
    name = error instanceof DOMException ? error.name : "";
  }
  assert(text === "stringified", text);
  assert(name === "NotSupportedError", `alert: ${name}`);

  name = "";
  try {
    win.confirm("Discard?");
  } catch (error) {
    name = error instanceof DOMException ? error.name : "";
  }
  assert(name === "NotSupportedError", `confirm: ${name}`);

  name = "";
  try {
    win.prompt("Name:", "Ada");
  } catch (error) {
    name = error instanceof DOMException ? error.name : "";
  }
  assert(name === "NotSupportedError", `prompt: ${name}`);

  win.close();
  name = "";
  try {
    win.alert("closed");
  } catch (error) {
    name = error instanceof DOMException ? error.name : "";
  }
  assert(name === "InvalidStateError", `closed: ${name}`);
});

function thrown(run: () => void): unknown {
  try {
    run();
    return undefined;
  } catch (error) {
    return error;
  }
}

async function rejected(run: () => Promise<unknown>): Promise<unknown> {
  // The call itself does not throw.
  const promise = run();
  return await promise.then(() => undefined, (error: unknown) => error);
}

function errorName(error: unknown): string {
  if (error instanceof DOMException || error instanceof Error) {
    return error.name;
  }
  return "";
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "";
}

Yuzuko.test(
  "dialog labels and file picker options are checked before the dialog",
  async () => {
    assert(typeof Yuzuko.setDialogLabels === "function", "setDialogLabels");
    assert(Yuzuko.setDialogLabels.length === 0, "setDialogLabels length");

    let error = thrown(() => {
      // @ts-expect-error null is not dialog labels.
      Yuzuko.setDialogLabels(null);
    });
    assert(errorName(error) === "TypeError", errorName(error));
    assert(
      errorMessage(error) === "The dialog labels must be an object.",
      errorMessage(error),
    );

    error = thrown(() => {
      // @ts-expect-error A string is not dialog labels.
      Yuzuko.setDialogLabels("OK");
    });
    assert(
      errorMessage(error) === "The dialog labels must be an object.",
      errorMessage(error),
    );

    error = thrown(() => {
      // @ts-expect-error ok must be a string.
      Yuzuko.setDialogLabels({ ok: 1 });
    });
    assert(errorMessage(error) === "ok must be a string.", errorMessage(error));

    error = thrown(() => {
      // @ts-expect-error open must be a string.
      Yuzuko.setDialogLabels({ open: false });
    });
    assert(
      errorMessage(error) === "open must be a string.",
      errorMessage(error),
    );

    error = thrown(() => {
      // @ts-expect-error select must be a string.
      Yuzuko.setDialogLabels({ select: null });
    });
    assert(
      errorMessage(error) === "select must be a string.",
      errorMessage(error),
    );

    error = thrown(() => {
      Yuzuko.setDialogLabels({ ok: "" });
    });
    assert(errorMessage(error) === "ok must be text.", errorMessage(error));

    error = thrown(() => {
      Yuzuko.setDialogLabels({ save: "" });
    });
    assert(errorMessage(error) === "save must be text.", errorMessage(error));

    error = thrown(() => {
      Yuzuko.setDialogLabels({ cancel: "a\0b" });
    });
    assert(errorMessage(error) === "cancel must be text.", errorMessage(error));

    error = thrown(() => {
      Yuzuko.setDialogLabels({
        // @ts-expect-error ok must be a string.
        get ok() {
          throw new TypeError("ok getter");
        },
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "ok getter", errorMessage(error));

    let later = false;
    error = thrown(() => {
      Yuzuko.setDialogLabels({
        ok: "",
        get cancel() {
          later = true;
          return "Cancel";
        },
      });
    });
    assert(later === false, "later label");
    assert(errorMessage(error) === "ok must be text.", errorMessage(error));

    let seen = false;
    Yuzuko.setDialogLabels({
      // @ts-expect-error title is not a dialog label.
      get title() {
        seen = true;
        throw new TypeError("title");
      },
    });
    assert(seen === false, "unknown label");

    Yuzuko.setDialogLabels();
    Yuzuko.setDialogLabels(undefined);
    Yuzuko.setDialogLabels({});
    // @ts-expect-error An array is not dialog labels.
    Yuzuko.setDialogLabels([]);
    Yuzuko.setDialogLabels({ ok: "はい", cancel: "いいえ" });
    Yuzuko.setDialogLabels({ open: "開く", save: "保存", select: "選択" });
    Yuzuko.setDialogLabels({
      ok: "OK",
      cancel: "Cancel",
      open: "Open",
      save: "Save",
      select: "Select",
    });

    const win = new Yuzuko.Window({ title: "picker", width: 80, height: 60 });
    assert(win.pickFiles.length === 0, "pickFiles length");
    assert(
      // @ts-expect-error pickSaveFile is not a window method.
      win.pickSaveFile === undefined,
      "no pickSaveFile",
    );
    assert(
      // @ts-expect-error pickDirectory is not a window method.
      win.pickDirectory === undefined,
      "no pickDirectory",
    );

    error = await rejected(() => {
      // @ts-expect-error null is not file picker options.
      return win.pickFiles(null);
    });
    assert(errorName(error) === "TypeError", errorName(error));
    assert(
      errorMessage(error) === "The file picker options must be an object.",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error multiple must be a boolean.
      return win.pickFiles({ multiple: 1 });
    });
    assert(
      errorMessage(error) === "multiple must be a boolean.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        // @ts-expect-error multiple must be a boolean.
        get multiple() {
          throw new TypeError("multiple getter");
        },
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "multiple getter", errorMessage(error));

    error = await rejected(() => {
      // @ts-expect-error filters must be an array.
      return win.pickFiles({ filters: { extensions: ["txt"] } });
    });
    assert(
      errorMessage(error) === "filters must be an array.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        // @ts-expect-error filters must be an array.
        get filters() {
          throw new TypeError("filters getter");
        },
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "filters getter", errorMessage(error));

    error = await rejected(() => {
      // @ts-expect-error A file filter must be an object.
      return win.pickFiles({ filters: ["txt"] });
    });
    assert(
      errorMessage(error) === "A file filter must be an object.",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error extensions is required.
      return win.pickFiles({ filters: [{ name: "Text" }] });
    });
    assert(
      errorMessage(error) === "extensions must be an array of extensions.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ filters: [{ extensions: [] }] });
    });
    assert(
      errorMessage(error) === "extensions must be an array of extensions.",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error extensions must be an array.
      return win.pickFiles({ filters: [{ extensions: "txt" }] });
    });
    assert(
      errorMessage(error) === "extensions must be an array of extensions.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ filters: [{ extensions: ["a/b"] }] });
    });
    assert(
      errorMessage(error) === "A file extension has no separator.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ filters: [{ extensions: ["a*"] }] });
    });
    assert(
      errorMessage(error) === "A file extension has no separator.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "save", suggestedName: "" });
    });
    assert(
      errorMessage(error) === "suggestedName must be a file name.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "save", suggestedName: "a/b.txt" });
    });
    assert(
      errorMessage(error) === "suggestedName must be a file name.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        mode: "save",
        // @ts-expect-error suggestedName must be a string.
        suggestedName: {
          toString() {
            throw new TypeError("name hook");
          },
        },
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "name hook", errorMessage(error));

    error = await rejected(() => {
      return win.pickFiles({
        mode: "save",
        filters: [{ name: "Text\0", extensions: ["txt"] }],
      });
    });
    assert(
      errorMessage(error) === "A file filter name must be text.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        filters: [
          {
            // @ts-expect-error A filter name must be a string.
            name: {
              toString() {
                throw new TypeError("filter name");
              },
            },
            extensions: ["txt"],
          },
        ],
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "filter name", errorMessage(error));

    error = await rejected(() => {
      return win.pickFiles({ filters: [{ extensions: ["*"] }] });
    });
    assert(errorName(error) === "NotSupportedError", errorName(error));
    assert(
      errorMessage(error) === "This process has no dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        filters: [{ extensions: ["txt"] }, { extensions: ["*"] }],
      });
    });
    assert(errorName(error) === "NotSupportedError", errorName(error));

    error = await rejected(() => {
      return win.pickFiles({ filters: [{ extensions: ["txt", "*"] }] });
    });
    assert(errorName(error) === "NotSupportedError", errorName(error));

    const inherited = Object.create({
      filters: [{ name: "Text", extensions: ["txt", "md"] }],
    });
    error = await rejected(() => {
      return win.pickFiles(inherited);
    });
    assert(errorName(error) === "NotSupportedError", errorName(error));

    error = await rejected(() => {
      return win.pickFiles({
        multiple: false,
        filters: [{ name: "Text", extensions: ["txt", "md"] }],
      });
    });
    assert(errorName(error) === "NotSupportedError", errorName(error));

    error = await rejected(() => {
      return win.pickFiles({ mode: "save", suggestedName: "note.txt" });
    });
    assert(errorName(error) === "NotSupportedError", errorMessage(error));

    error = await rejected(() => {
      return win.pickFiles({ mode: "save", suggestedName: "." });
    });
    assert(errorName(error) === "NotSupportedError", errorMessage(error));

    error = await rejected(() => {
      return win.pickFiles({
        // @ts-expect-error mode must be a dialog kind.
        get mode() {
          throw new TypeError("mode getter");
        },
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "mode getter", errorMessage(error));

    error = await rejected(() => {
      // @ts-expect-error mode and multiple are not file picker options.
      return win.pickFiles({ mode: "nope", multiple: 1 });
    });
    assert(
      errorMessage(error)
        === "mode must be \"open\", \"save\", or \"directory\".",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error mode must be a dialog kind.
      return win.pickFiles({ mode: 1 });
    });
    assert(
      errorMessage(error)
        === "mode must be \"open\", \"save\", or \"directory\".",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "open", suggestedName: "note.txt" });
    });
    assert(
      errorMessage(error) === "suggestedName applies only to a save dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "save", multiple: false });
    });
    assert(
      errorMessage(error) === "multiple applies only to an open dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        mode: "directory",
        multiple: true,
        filters: [{ extensions: ["txt"] }],
      });
    });
    assert(
      errorMessage(error) === "multiple applies only to an open dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        mode: "directory",
        filters: [{ extensions: ["txt"] }],
      });
    });
    assert(
      errorMessage(error) === "filters apply only to a file dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        mode: "directory",
        // @ts-expect-error filters must be an array.
        get filters() {
          throw new TypeError("directory filters");
        },
      });
    });
    assert(error instanceof TypeError, errorName(error));
    assert(errorMessage(error) === "directory filters", errorMessage(error));

    error = await rejected(() => {
      return win.pickFiles({ mode: "directory", suggestedName: "docs" });
    });
    assert(
      errorMessage(error) === "suggestedName applies only to a save dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({
        mode: "directory",
        // @ts-expect-error title is not a file picker option.
        get title() {
          throw new TypeError("title");
        },
      });
    });
    assert(errorName(error) === "NotSupportedError", errorName(error));
    assert(
      errorMessage(error) === "This process has no dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "directory" });
    });
    assert(errorName(error) === "NotSupportedError", errorMessage(error));

    error = await rejected(() => {
      return win.pickFiles({ mode: "open" });
    });
    assert(errorName(error) === "NotSupportedError", errorMessage(error));

    win.close();
    error = await rejected(() => {
      return win.pickFiles();
    });
    assert(
      errorName(error) === "InvalidStateError",
      `closed: ${errorName(error)}`,
    );
    assert(
      errorMessage(error) === "The surface is closed.",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error null is not file picker options.
      return win.pickFiles(null);
    });
    assert(
      errorName(error) === "TypeError",
      `closed null: ${errorName(error)}`,
    );
    assert(
      errorMessage(error) === "The file picker options must be an object.",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error filters must be an array.
      return win.pickFiles({ filters: "txt" });
    });
    assert(
      errorName(error) === "TypeError",
      `closed filters: ${errorName(error)}`,
    );
    assert(
      errorMessage(error) === "filters must be an array.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "save", suggestedName: "a\\b" });
    });
    assert(
      errorMessage(error) === "suggestedName must be a file name.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "directory" });
    });
    assert(
      errorName(error) === "InvalidStateError",
      `closed dir: ${errorName(error)}`,
    );
    assert(
      errorMessage(error) === "The surface is closed.",
      errorMessage(error),
    );

    error = await rejected(() => {
      return win.pickFiles({ mode: "directory", multiple: false });
    });
    assert(
      errorMessage(error) === "multiple applies only to an open dialog.",
      errorMessage(error),
    );

    error = await rejected(() => {
      // @ts-expect-error mode must be a dialog kind.
      return win.pickFiles({ mode: "nope" });
    });
    assert(
      errorMessage(error)
        === "mode must be \"open\", \"save\", or \"directory\".",
      errorMessage(error),
    );
  },
);
