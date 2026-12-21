// Run by the Linux-only `context_menu` test with `yuzuko run`.
// setMenu installs a GTK menu bar. showContextMenu waits until the popup
// closes, so this script does not open one.

const menu = new Yuzuko.Menu([
  { label: "File", submenu: [{ label: "Save", action: "file.save" }] },
]);
Yuzuko.setMenu(menu);
const win = new Yuzuko.Window({
  width: 80,
  height: 60,
  title: "context",
});
win.setContextMenu(new Yuzuko.Menu([{ label: "Save", action: "ctx.save" }]));
console.log("installed");
win.close();
