/**
 * DPI / device-pixel-ratio acceptance check (verification tool, not shipped logic).
 *
 * Why this exists: changing the system scale factor needs an HKLM write plus a
 * sign-out, which a headless session cannot do. A per-monitor DPI change keeps
 * the window's *logical* size and only changes how many device pixels it gets,
 * which is exactly what CDP's `deviceScaleFactor` emulates. So we hold the
 * viewport at the window's logical size and vary the scale factor: any layout
 * that overflows at 200 % would also overflow on a real 200 % display.
 *
 * Usage (app started with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222):
 *   node tools/check-dpi.mjs 9222
 *   node tools/check-dpi.mjs 9222 out.json
 */

const port = process.argv[2] ?? "9222";
const outPath = process.argv[3] ?? "";

const SCALES = [1, 1.25, 1.5, 2];
const MODES = ["A", "D", "B"];

const list = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
const page = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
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

/** Switches the window mode by clicking the title-bar button. */
async function setMode(mode) {
  await evaluate(`
    (() => {
      const button = [...document.querySelectorAll('.mode-switch__button')]
        .find((el) => el.textContent.trim() === ${JSON.stringify(mode)});
      if (button) button.click();
      return Boolean(button);
    })()
  `);
  await wait(1100);
}

const MEASURE = `
(() => {
  const selectors = [
    '.shell__content', '.compact', '.compact__list', '.compact__row',
    '.glass', '.glass__list', '.glass__row',
    '.detail', '.detail__main', '.detail__chart-wrap', '.chart', '.pro',
    '.pro__head', '.pro__body', '.detail__facts', '.panel-layer__card'
  ];
  const boxes = selectors.map((sel) => {
    const el = document.querySelector(sel);
    if (!el) return { sel, missing: true };
    const rect = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    const overflowX = el.scrollWidth - el.clientWidth;
    return {
      sel,
      w: Math.round(rect.width),
      h: Math.round(rect.height),
      right: Math.round(rect.right),
      bottom: Math.round(rect.bottom),
      scrollW: el.scrollWidth,
      clientW: el.clientWidth,
      overflowX,
      overflowY: el.scrollHeight - el.clientHeight,
      // Overflow on a container with overflow:visible is decoration (the chart
      // glow uses ::before with negative insets) and cannot clip anything;
      // only a clipping/scrolling container can actually hide content.
      clipsX: overflowX > 1 && style.overflowX !== 'visible'
    };
  });
  const doc = document.documentElement;
  const probe = document.querySelector('.compact__cn') || document.querySelector('.detail__title');
  return {
    dpr: window.devicePixelRatio,
    innerW: window.innerWidth,
    innerH: window.innerHeight,
    docOverflowX: doc.scrollWidth - doc.clientWidth,
    docOverflowY: doc.scrollHeight - doc.clientHeight,
    fontProbe: probe ? getComputedStyle(probe).fontSize : null,
    boxes
  };
})()
`;

const report = { checkedAt: new Date().toISOString(), scales: [] };

for (const scale of SCALES) {
  for (const mode of MODES) {
    await setMode(mode);
    const size = await evaluate("({ w: window.innerWidth, h: window.innerHeight })");
    await send("Emulation.setDeviceMetricsOverride", {
      width: size.w,
      height: size.h,
      deviceScaleFactor: scale,
      mobile: false,
    });
    await wait(450);
    const measured = await evaluate(MEASURE);
    await send("Emulation.clearDeviceMetricsOverride");
    await wait(200);

    const overflowScroll = measured.boxes.filter((box) => !box.missing && box.clipsX);
    const overflowsNoClip = measured.boxes.filter(
      (box) => !box.missing && box.overflowX > 1 && !box.clipsX
    );
    const outOfViewport = measured.boxes.filter(
      (box) => !box.missing && (box.right > measured.innerW + 1 || box.bottom > measured.innerH + 1)
    );

    report.scales.push({
      scale,
      mode,
      dpr: measured.dpr,
      viewport: `${measured.innerW}x${measured.innerH}`,
      fontProbe: measured.fontProbe,
      docOverflowX: measured.docOverflowX,
      docOverflowY: measured.docOverflowY,
      scrollsX: overflowScroll.map((b) => `${b.sel}(${b.overflowX}px)`),
      decorationOverflow: overflowsNoClip.map((b) => `${b.sel}(${b.overflowX}px)`),
      outOfViewport: outOfViewport.map((b) => `${b.sel}(${b.right}x${b.bottom})`),
      boxes: measured.boxes.filter((b) => !b.missing),
    });
    console.log(
      `${scale}x ${mode}: dpr=${Number(measured.dpr).toFixed(2)} viewport=${measured.innerW}x${measured.innerH} ` +
        `docOverflowX=${measured.docOverflowX} scrollsX=[${overflowScroll.map((b) => b.sel).join(",")}] ` +
        `decorationOverflow=[${overflowsNoClip.map((b) => b.sel).join(",")}] ` +
        `outOfViewport=[${outOfViewport.map((b) => b.sel).join(",")}]`
    );
  }
}

// Leave the page at its natural scale and the A mode geometry state untouched.
await send("Emulation.setDeviceMetricsOverride", {
  width: 0,
  height: 0,
  deviceScaleFactor: 0,
  mobile: false,
}).catch(() => undefined);
await send("Emulation.clearDeviceMetricsOverride").catch(() => undefined);

if (outPath) {
  const { writeFileSync } = await import("node:fs");
  writeFileSync(outPath, JSON.stringify(report, null, 2));
  console.log(`saved ${outPath}`);
}

ws.close();
process.exit(0);
