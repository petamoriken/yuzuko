Yuzuko.test("text encoder and decoder", () => {
  const encoder = new TextEncoder();
  if (encoder.encoding !== "utf-8") {
    throw new Error(encoder.encoding);
  }
  const bytes = encoder.encode("hi");
  if (bytes.length !== 2 || bytes[0] !== 104 || bytes[1] !== 105) {
    throw new Error("encode");
  }
  const destination = new Uint8Array(1);
  const into = encoder.encodeInto("hi", destination);
  if (into.read !== 1 || into.written !== 1 || destination[0] !== 104) {
    throw new Error("encodeInto");
  }
  const decoder = new TextDecoder("utf-8");
  if (decoder.encoding !== "utf-8") {
    throw new Error("decoder encoding " + decoder.encoding);
  }
  if (decoder.fatal || decoder.ignoreBOM) {
    throw new Error("decoder flags");
  }
  if (decoder.decode(bytes) !== "hi") {
    throw new Error("decode");
  }
  let name = "";
  try {
    new TextDecoder("not-an-encoding");
  } catch (error) {
    // @ts-expect-error A thrown value is unknown.
    name = error.name;
  }
  if (name !== "RangeError") {
    throw new Error(name);
  }
  if (!(encoder instanceof TextEncoder)) {
    throw new Error("instanceof");
  }
});

Yuzuko.test("text decoders reject the replacement encoding", () => {
  const labels = [
    "replacement",
    "REPLACEMENT",
    " replacement ",
    "csiso2022kr",
    "hz-gb-2312",
    "iso-2022-cn",
    "iso-2022-cn-ext",
    "iso-2022-kr",
  ];
  for (const label of labels) {
    let decoder = "";
    try {
      new TextDecoder(label);
    } catch (error) {
      // @ts-expect-error A thrown value is unknown.
      decoder = error.name;
    }
    if (decoder !== "RangeError") {
      throw new Error("TextDecoder " + label + " " + decoder);
    }
    let stream = "";
    try {
      new TextDecoderStream(label);
    } catch (error) {
      // @ts-expect-error A thrown value is unknown.
      stream = error.name;
    }
    if (stream !== "RangeError") {
      throw new Error("TextDecoderStream " + label + " " + stream);
    }
  }
  const decoded = new TextDecoderStream("shift_jis");
  if (decoded.encoding !== "shift_jis") {
    throw new Error(decoded.encoding);
  }
});
