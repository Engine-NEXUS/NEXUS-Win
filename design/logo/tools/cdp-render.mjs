// Renders the NEXUS intro animation to PNG frames and the logo SVGs to PNG icons,
// using headless Microsoft Edge over the DevTools protocol (no npm packages needed).
//   node cdp-render.mjs frames <theme> <fps> <outDir>
//   node cdp-render.mjs icons <outDir>
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const logoDir = path.resolve(here, "..");
const EDGE = "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe";
const PORT = 9333 + Math.floor(Math.random() * 500);
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "nexus-edge-"));

const edge = spawn(EDGE, [
  "--headless=new", `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`,
  "--hide-scrollbars", "--force-device-scale-factor=1", "--disable-gpu-vsync", "about:blank",
], { stdio: "ignore" });

async function targetWs() {
  for (let i = 0; i < 100; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
      const page = list.find(t => t.type === "page");
      if (page) return page.webSocketDebuggerUrl;
    } catch {}
    await new Promise(r => setTimeout(r, 150));
  }
  throw new Error("Edge did not start");
}

const ws = new WebSocket(await targetWs());
await new Promise(r => ws.addEventListener("open", r, { once: true }));
let seq = 0; const pending = new Map(); const waiters = [];
ws.addEventListener("message", ev => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { const { res, rej } = pending.get(m.id); pending.delete(m.id); m.error ? rej(new Error(m.error.message)) : res(m.result); }
  else if (m.method) for (const w of [...waiters]) if (w.method === m.method) { waiters.splice(waiters.indexOf(w), 1); w.res(m.params); }
});
const send = (method, params = {}) => new Promise((res, rej) => { const id = ++seq; pending.set(id, { res, rej }); ws.send(JSON.stringify({ id, method, params })); });
const once = method => new Promise(res => waiters.push({ method, res }));
const evaluate = async expr => (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result.value;
async function goto(url) { const loaded = once("Page.loadEventFired"); await send("Page.navigate", { url }); await loaded; }
async function shot(file, clip) {
  const { data } = await send("Page.captureScreenshot", { format: "png", ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
  fs.writeFileSync(file, Buffer.from(data, "base64"));
}

await send("Page.enable");
const [mode, ...args] = process.argv.slice(2);
try {
  if (mode === "frames") {
    const [theme, fpsArg, outDir] = args; const fps = Number(fpsArg);
    fs.mkdirSync(outDir, { recursive: true });
    await send("Emulation.setDeviceMetricsOverride", { width: 1920, height: 1080, deviceScaleFactor: 1, mobile: false });
    const url = pathToFileURL(path.join(logoDir, "animation", "nexus-intro.html")).href + `?capture&theme=${theme}`;
    await goto(url);
    await evaluate("document.fonts.ready.then(() => true)");
    const duration = await evaluate("NEXUS_INTRO.DURATION");
    const total = Math.round(duration * fps) + 1;
    for (let f = 0; f < total; f++) {
      await evaluate(`NEXUS_INTRO.render(${f / fps}); new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))`);
      await shot(path.join(outDir, `f${String(f).padStart(4, "0")}.png`));
    }
    console.log(`frames ${total} -> ${outDir}`);
  } else if (mode === "icons") {
    const [outDir] = args; fs.mkdirSync(outDir, { recursive: true });
    await send("Emulation.setDeviceMetricsOverride", { width: 1100, height: 1100, deviceScaleFactor: 1, mobile: false });
    await send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
    const jobs = JSON.parse(fs.readFileSync(path.join(here, "icon-jobs.json"), "utf8"));
    for (const job of jobs) {
      const svg = fs.readFileSync(path.join(logoDir, "svg", job.svg), "utf8");
      const uri = "data:image/svg+xml;base64," + Buffer.from(svg).toString("base64");
      const pad = job.pad ?? 0;
      const html = `<html><body style="margin:0;background:transparent"><img id="i" src="${uri}" style="display:block;position:absolute;left:${pad}px;top:${pad}px;width:${job.size - 2 * pad}px;height:${job.size - 2 * pad}px"></body></html>`;
      await goto("data:text/html;base64," + Buffer.from(html).toString("base64"));
      await evaluate("document.getElementById('i').decode().then(() => true)");
      await shot(path.join(outDir, job.out), { x: 0, y: 0, width: job.size, height: job.size });
    }
    console.log(`icons ${jobs.length} -> ${outDir}`);
  }
} finally {
  ws.close(); edge.kill();
  setTimeout(() => { try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} process.exit(0); }, 400);
}
