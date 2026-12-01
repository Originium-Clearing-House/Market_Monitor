/**
 * Captures the three window modes through CDP (verification tool).
 *
 * Why: the real layout can only be judged on the actual WebView, not on a
 * standalone HTML mock. This script drives the running debug build, so it also
 * doubles as a quick visual regression check after a UI change.
 *
 * Usage (debug build started with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
 * and BTMM_DATA_DIR pointing at a throwaway directory):
 *   node tools/capture-modes.mjs 9222 docs/screenshots
 *
 * Exit codes: 0 = all captures written, 1 = at least one capture failed,
 * 2 = the debug target could not be reached.
 */

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const port = process.argv[2] ?? "9222";
const outDir = process.argv[3] ?? "docs/screenshots";
const MODES = ["A", "D", "B"];

let targets;
try {
  targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
} catch (error) {
  console.error(`debug target unreachable on 127.0.0.1:${port}: ${error?.message ?? error}`);
  process.exit(2);
}
const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
if (!page) {
  console.error("no page target found");
  process.exit(2);
}

const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve, { once: true });
  ws.addEventListener("error", reject, { once: true });
});

let nextId = 1;
const pending = new Map();
ws.addEventListener("message", (event) => {
  const data = JSON.parse(event.data);
  if (data.id && pending.has(data.id)) {
    const { resolve, reject } = pending.get(data.id);
    pending.delete(data.id);
    if (data.error) reject(new Error(JSON.stringify(data.error)));
    else resolve(data.result);
  }
});

function send(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    setTimeout(() => {
      if (pending.has(id)) {
        pending.delete(id);
        reject(new Error(`timeout: ${method}`));
      }
    }, 20_000);
  });
}

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function evaluate(expression) {
  const result = await send("Runtime.evaluate", {
    expression,
    returnByValue: true,
    awaitPromise: true,
  });
  if (result.exceptionDetails) {
    throw new Error(result.exceptionDetails.text ?? "evaluation failed");
  }
  return result.result.value;
}

async function setMode(mode) {
  const clicked = await evaluate(`
    (() => {
      const button = [...document.querySelectorAll('.mode-switch__button')]
        .find((el) => el.textContent.trim() === ${JSON.stringify(mode)});
      if (button) button.click();
      return Boolean(button);
    })()
  `);
  await wait(1400);
  return clicked;
}

mkdirSync(outDir, { recursive: true });
const failures = [];

for (const mode of MODES) {
  if (!(await setMode(mode))) {
    failures.push(`${mode}: mode button not found`);
    continue;
  }
  // Give a lazy chart bundle time to mount before the shot.
  await wait(mode === "B" ? 1800 : 400);
  const shot = await send("Page.captureScreenshot", { format: "png", fromSurface: true });
  const file = join(outDir, `mode-${mode}.png`);
  writeFileSync(file, Buffer.from(shot.data, "base64"));
  const size = await evaluate("({ w: window.innerWidth, h: window.innerHeight, dpr: window.devicePixelRatio })");
  console.log(`${mode}: ${size.w}x${size.h} @${size.dpr} -> ${file}`);
}

ws.close();

if (failures.length > 0) {
  for (const failure of failures) console.error(` - ${failure}`);
  process.exit(1);
}
process.exit(0);
