// Minimal Electron main for the long-chat bench: one window, no preload, so the
// bench can install a fake `window.archductor` (see fakeBridge.js) and load the
// real built renderer (dist/index.html) into the real Electron binary.
const { app, BrowserWindow } = require("electron");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
// A fresh profile per run: the renderer remembers the workspace and thread it
// was last on, and a leftover profile makes one chat open empty.
app.setPath("userData", fs.mkdtempSync(path.join(os.tmpdir(), "archductor-bench-")));
app.commandLine.appendSwitch("js-flags", "--expose-gc");
app.whenReady().then(() => {
  // ARCHDUCTOR_BENCH_OFFSCREEN=1 keeps the window off the side of the display:
  // the renderer still paints and screenshots still work, but a smoke run does
  // not throw a window over whatever the person is doing.
  const offscreen = process.env.ARCHDUCTOR_BENCH_OFFSCREEN === "1";
  const win = new BrowserWindow({
    width: 1440,
    height: 900,
    ...(offscreen ? { x: -6000, y: 0, skipTaskbar: true } : {}),
    show: true,
    webPreferences: { contextIsolation: false, sandbox: false, backgroundThrottling: false },
  });
  win.loadURL("about:blank");
});
app.on("window-all-closed", () => app.quit());
