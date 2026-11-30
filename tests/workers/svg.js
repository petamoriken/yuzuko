onmessage = async (event) => {
  const { svg, font, enabled } = event.data;
  const before = Yuzuko.svgUseLoadedFonts;
  try {
    if (enabled) {
      Yuzuko.svgUseLoadedFonts = true;
      const face = new FontFace("YuzukoSvg", font);
      self.fonts.add(await face.load());
    }
    const bitmap = await createImageBitmap(new Blob([svg]));
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const context = canvas.getContext("2d");
    context.drawImage(bitmap, 0, 0);
    const data = context.getImageData(0, 0, bitmap.width, bitmap.height).data;
    let ink = 0;
    for (let index = 3; index < data.length; index += 4) {
      if (data[index] > 128) {
        ink += 1;
      }
    }
    postMessage({
      before,
      flag: Yuzuko.svgUseLoadedFonts,
      fontsOnYuzuko: Object.hasOwn(Yuzuko, "fonts"),
      fontsOnSelf: self.fonts instanceof FontFaceSet,
      ink,
    });
  } catch (error) {
    postMessage({ error: String(error) });
  }
};
