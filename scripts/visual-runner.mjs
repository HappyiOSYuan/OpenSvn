// Runs inside Electron (started by scripts/visual-snapshots.mjs): screenshots the demo app and compares.
import { app, BrowserWindow, nativeImage } from "electron";
import { readFileSync, writeFileSync, existsSync, mkdirSync, copyFileSync } from "node:fs";
import path from "node:path";

const cfg = JSON.parse(readFileSync(process.argv[2], "utf8"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const CHANNEL_TOLERANCE = 12; // per colour channel, 0..255

app.commandLine.appendSwitch("force-device-scale-factor", "1");
app.disableHardwareAcceleration();

let win = null;

// Offscreen frames per second; VISUAL_FRAME_RATE=1 imitates a machine that draws very slowly (CI).
const FRAME_RATE = Number(process.env.VISUAL_FRAME_RATE) || 10;
const SETTLE_TIMEOUT = 10000;

// Vue <Transition> removes the old content only two animation frames after the change. On a slow
// machine a fixed delay ends before that, and two captures of the same stale frame look "stable".
// So wait in the page until no element is in transition, and it stays so for two more frames.
// The limit is a timer because requestAnimationFrame may never fire. Resolves false on timeout.
const settled = () =>
  win.webContents.executeJavaScript(`new Promise((resolve) => {
    const moving = /-(enter-from|enter-active|leave-from|leave-active|move)$/;
    let clean = 0;
    let done = false;
    const finish = (ok) => {
      done = true;
      clearTimeout(timer);
      resolve(ok);
    };
    const timer = setTimeout(() => finish(false), ${SETTLE_TIMEOUT});
    const tick = () => {
      if (done) return;
      const busy = [...document.querySelectorAll("[class]")].some((el) => [...el.classList].some((c) => moving.test(c)));
      clean = busy ? 0 : clean + 1;
      if (clean >= 3) finish(true);
      else requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  })`);

async function capture(shot) {
  if (!win) {
    win = new BrowserWindow({
      width: shot.width,
      height: shot.height,
      useContentSize: true,
      show: false,
      frame: false,
      // A partition without the "persist:" prefix lives in memory only: no state from earlier runs.
      webPreferences: { offscreen: true, backgroundThrottling: false, contextIsolation: true, partition: "visual" },
    });
    win.webContents.setFrameRate(FRAME_RATE);
  }
  win.setContentSize(shot.width, shot.height);
  // Every scenario starts from a clean slate (the app keeps view state in localStorage).
  await win.loadURL("about:blank");
  await win.webContents.session.clearStorageData();
  await win.webContents.session.clearCache();
  // ?rm = reduced motion, ?solid = no translucency: the screenshot must not depend on the machine's speed or GPU.
  const query = { scenario: shot.name, theme: shot.theme, rm: "1", solid: "1", visual: "1" };
  for (let attempt = 0; ; attempt++) {
    try {
      await win.loadFile(path.join(cfg.dist, "index.html"), { query });
      break;
    } catch (e) {
      if (attempt >= 2) throw e;
      await sleep(500);
    }
  }
  await win.webContents.insertCSS("*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important;scroll-behavior:auto!important}");
  const deadline = Date.now() + 20000;
  while (Date.now() < deadline && !(await win.webContents.executeJavaScript("document.documentElement.dataset.mockReady === '1'"))) await sleep(100);
  await sleep(700); // scenarios drive themselves with timers
  let ready = await settled();
  // Take frames until two in a row are identical (async fonts, late layout).
  let prev = null;
  let stable = false;
  let image = null;
  for (let i = 0; i < 8; i++) {
    win.webContents.invalidate();
    image = await win.webContents.capturePage();
    if (!ready) break; // never settled: keep this frame and report it as unstable
    const bmp = image.toBitmap();
    if (prev && prev.equals(bmp)) {
      stable = true;
      break;
    }
    prev = bmp;
    await sleep(300);
    ready = await settled(); // also makes sure the next capture is not the same frame again
  }
  return { image, stable };
}

function compare(base, cur, w, h) {
  const a = base.toBitmap();
  const b = cur.toBitmap();
  const out = Buffer.alloc(b.length);
  let diff = 0;
  for (let i = 0; i < b.length; i += 4) {
    const d = Math.max(Math.abs(a[i] - b[i]), Math.abs(a[i + 1] - b[i + 1]), Math.abs(a[i + 2] - b[i + 2]));
    if (d > CHANNEL_TOLERANCE) {
      diff++;
      out[i] = 0;
      out[i + 1] = 0;
      out[i + 2] = 255; // BGRA: red
      out[i + 3] = 255;
    } else {
      out[i] = 255 - ((255 - b[i]) >> 2);
      out[i + 1] = 255 - ((255 - b[i + 1]) >> 2);
      out[i + 2] = 255 - ((255 - b[i + 2]) >> 2);
      out[i + 3] = 255;
    }
  }
  return { diff, ratio: diff / (w * h), image: nativeImage.createFromBitmap(out, { width: w, height: h }) };
}

const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

function writeReport(rows, summary) {
  const body = rows
    .map((r) => {
      const imgs = r.kind === "changed" ? ["base", "cur", "diff"] : r.kind === "new" ? ["cur"] : r.kind === "size" ? ["base", "cur"] : ["base"];
      const label = { base: "基线", cur: "当前", diff: "差异" };
      return `<section><h2>${esc(r.shot.name)} <small>${r.shot.theme} ${r.shot.width}x${r.shot.height}</small> <b class="${r.kind}">${esc(r.note)}</b></h2><div class="row">${imgs
        .map((k) => `<figure><figcaption>${label[k]}</figcaption><a href="img/${r.stem}.${k}.png"><img loading="lazy" src="img/${r.stem}.${k}.png"></a></figure>`)
        .join("")}</div></section>`;
    })
    .join("\n");
  const html = `<!doctype html><meta charset="utf-8"><title>OpenSvn 截图对比</title><style>
body{font:14px/1.5 -apple-system,"Segoe UI",sans-serif;margin:24px;background:#f4f4f6;color:#1d1d1f}
h1{font-size:20px}h2{font-size:15px;margin:28px 0 8px}small{color:#6b6b70;font-weight:400}
b{font-weight:600;padding:1px 8px;border-radius:9px;font-size:12px;background:#ffe3e0;color:#9a1b10}b.new{background:#e1f0ff;color:#0a4a8a}b.unstable{background:#fff1cc;color:#7a5200}
.row{display:flex;gap:12px;align-items:flex-start}figure{margin:0;flex:1;min-width:0}figcaption{font-size:12px;color:#6b6b70;margin-bottom:4px}
img{width:100%;display:block;border:1px solid #d0d0d5;background:#fff}
</style><h1>截图对比：${esc(summary)}</h1>${rows.length ? body : "<p>没有差异。</p>"}`;
  mkdirSync(cfg.reportDir, { recursive: true });
  writeFileSync(path.join(cfg.reportDir, "index.html"), html);
}

async function main() {
  const update = cfg.mode === "update";
  const rows = [];
  let same = 0;
  const unstable = [];
  for (const shot of cfg.shots) {
    const { image, stable } = await capture(shot);
    const size = image.getSize();
    if (size.width !== shot.width || size.height !== shot.height) console.error(`warning: ${shot.file} is ${size.width}x${size.height}, expected ${shot.width}x${shot.height}`);
    if (!stable) unstable.push(shot.file);
    const png = image.toPNG();
    if (update) {
      writeFileSync(path.join(cfg.baselineDir, shot.file), png);
      console.log(`baseline ${shot.file}${stable ? "" : " (not stable)"}`);
      continue;
    }
    writeFileSync(path.join(cfg.currentDir, shot.file), png);
    const basePath = path.join(cfg.baselineDir, shot.file);
    const stem = shot.file.replace(/\.png$/, "");
    const imgDir = path.join(cfg.reportDir, "img");
    const put = (k, buf) => {
      mkdirSync(imgDir, { recursive: true });
      writeFileSync(path.join(imgDir, `${stem}.${k}.png`), buf);
    };
    if (!existsSync(basePath)) {
      put("cur", png);
      rows.push({ shot, stem, kind: "new", note: "没有基线" });
      continue;
    }
    const base = nativeImage.createFromPath(basePath);
    const bs = base.getSize();
    if (bs.width !== size.width || bs.height !== size.height) {
      put("base", base.toPNG());
      put("cur", png);
      rows.push({ shot, stem, kind: "size", note: `尺寸变了 ${bs.width}x${bs.height} -> ${size.width}x${size.height}` });
      continue;
    }
    const r = compare(base, image, size.width, size.height);
    if (r.ratio > cfg.threshold) {
      put("base", base.toPNG());
      put("cur", png);
      put("diff", r.image.toPNG());
      rows.push({ shot, stem, kind: "changed", note: `${r.diff} 像素不同（${(r.ratio * 100).toFixed(2)}%）` });
    } else same++;
  }

  if (update) {
    console.log(`\nbaseline written: ${cfg.shots.length} screenshots in ${cfg.baselineDir}`);
    if (unstable.length) console.log(`not stable between frames (may flicker in compare): ${unstable.join(", ")}`);
  } else {
    for (const f of unstable) rows.push({ shot: cfg.shots.find((s) => s.file === f), stem: "", kind: "unstable", note: "两帧之间不稳定（计时器或动画）" });
    const changed = rows.filter((r) => r.kind === "changed" || r.kind === "size");
    const fresh = rows.filter((r) => r.kind === "new");
    const summary = `${cfg.shots.length} 张，${same} 张一致，${changed.length} 张有差异，${fresh.length} 张没有基线${unstable.length ? `，${unstable.length} 张不稳定` : ""}`;
    writeReport(rows.filter((r) => r.kind !== "unstable"), summary);
    console.log(`\n${summary}`);
    for (const r of rows) console.log(`  ${r.kind.padEnd(8)} ${r.shot.file}  ${r.note}`);
    if (changed.length || fresh.length) console.log(`report: ${path.join(cfg.reportDir, "index.html")}`);
    if (process.env.GITHUB_ACTIONS && changed.length) console.log(`::warning title=界面截图有差异::${changed.length} 张截图与基线不同，见 visual-report 产物`);
  }
  // Differences fail the run (exit code 1); the report is already written. CI decides whether that blocks (.github/workflows/visual.yml).
  app.exit(!update && rows.some((r) => r.kind === "changed" || r.kind === "size") ? 1 : 0);
}

// No top-level await: Electron would not emit `ready` until the entry module finished evaluating.
app.whenReady().then(main).catch((e) => {
  console.error(e);
  app.exit(1);
});
