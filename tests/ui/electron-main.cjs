// Minimal Electron main process for the UI tests: loads the demo (mock) build, nothing else.
const { app, BrowserWindow } = require("electron");
const path = require("node:path");

const dist = process.env.UITEST_DIST;
const query = JSON.parse(process.env.UITEST_QUERY || "{}");

app.commandLine.appendSwitch("force-device-scale-factor", "1");
app.disableHardwareAcceleration();

app.whenReady().then(async () => {
  const win = new BrowserWindow({
    width: 1280,
    height: 800,
    useContentSize: true,
    show: false,
    // A partition without the "persist:" prefix lives in memory only: every run starts clean.
    webPreferences: { contextIsolation: true, backgroundThrottling: false, partition: "uitest" },
  });
  await win.loadFile(path.join(dist, "index.html"), { query });
});

app.on("window-all-closed", () => app.quit());
