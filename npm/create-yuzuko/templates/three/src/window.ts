export const window = new Yuzuko.Window({
  title: "Yuzuko",
  width: 720,
  height: 420,
});

window.addEventListener("keydown", (event) => {
  if (event.code === "Escape") {
    window.close();
  }
});
