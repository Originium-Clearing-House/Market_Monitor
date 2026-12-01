/**
 * WebView layout + DPR acceptance check (verification tool, not shipped logic).
 *
 * This is NOT a native DPI test. It holds the window's logical viewport and
 * varies Chromium's deviceScaleFactor, which exercises CSS layout at 1x/1.25x/
 * 1.5x/2x but cannot prove how Windows sizes the real window, nor how the native
 * WebView2 backing store behaves. Native 100/125/150/200 % remains an
 * unexecuted manual check (see docs/TEST_PLAN.md §11.1).
 *
 * Usage (app started with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222):
 *   node tools/check-webview-layout.mjs 9222 [out.json]
 *   node tools/check-webview-layout.mjs 9222 --inject-failure
 *
 * Exit codes: 0 = every assertion passed, 1 = at least one assertion failed,
 * 2 = the debug target could not be reached.
 */

const port = process.argv[2] ?? "9222";
const injectFailure = process.argv.includes("--inject-failure");
const outPath = process.argv.slice(3).find((arg) => !arg.startsWith("--")) ?? "";

const SCALES = [1, 1.25, 1.5, 2];
const MODES = ["A", "D", "B"];
const REQUIRED = {
  A: [".compact", ".compact__list"],
  D: [".detail", ".detail__chart-wrap"],
  B: [".pro", ".pro__head", ".pro__body"],
};

let targets;
try {
  targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
} catch (error) {
  console.error(`debug target unreachable on 127.0.0.1:${port}: ${error?.message ?? error}`);
  process.exit(2);
}
const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
if (!page) {
  console.error("no page target found (is the app running with the debug port?)");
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
  const clicked = await evaluate(`
    (() => {
      const button = [...document.querySelectorAll('.mode-switch__button')]
        .find((el) => el.textContent.trim() === ${JSON.stringify(mode)});
      if (button) button.click();
      return Boolean(button);
    })()
  `);
  await wait(1100);
  return clicked;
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
      clipsX: overflowX > 1 && style.overflowX !== 'visible'
    };
  });
  // A number that is clipped is a wrong number, unlike a name with an ellipsis.
  const clippedNumbers = [...document.querySelectorAll('.pro__num')]
    .filter((el) => el.scrollWidth > el.clientWidth + 1)
    .slice(0, 20)
    .map((el) => el.textContent.trim().slice(0, 16));
  const doc = document.documentElement;
  const probe = document.querySelector('.compact__cn') || document.querySelector('.detail__title');
  return {
    dpr: window.devicePixelRatio,
    innerW: window.innerWidth,
    innerH: window.innerHeight,
    docOverflowX: doc.scrollWidth - doc.clientWidth,
    docOverflowY: doc.scrollHeight - doc.clientHeight,
    fontProbe: probe ? getComputedStyle(probe).fontSize : null,
    clippedNumbers,
    boxes
  };
})()
`;

const report = { checkedAt: new Date().toISOString(), kind: "webview-layout", scales: [] };
const failures = [];

for (const scale of SCALES) {
  for (const mode of MODES) {
    const clicked = await setMode(mode);
    if (!clicked) {
      failures.push(`${scale}x ${mode}: mode button not found`);
    }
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

    const present = new Set(measured.boxes.filter((b) => !b.missing).map((b) => b.sel));
    const missingRequired = (REQUIRED[mode] ?? []).filter((sel) => !present.has(sel));
    const overflowScroll = measured.boxes.filter((box) => !box.missing && box.clipsX);
    const overflowsNoClip = measured.boxes.filter(
      (box) => !box.missing && box.overflowX > 1 && !box.clipsX
    );
    const outOfViewport = measured.boxes.filter(
      (box) => !box.missing && (box.right > measured.innerW + 1 || box.bottom > measured.innerH + 1)
    );
    const dprOk = Math.abs(measured.dpr - scale) < 0.01;
    const docOverflowOk = measured.docOverflowX <= 1;

    if (!dprOk) {
      failures.push(`${scale}x ${mode}: devicePixelRatio=${measured.dpr}, expected ${scale}`);
    }
    if (!docOverflowOk) {
      failures.push(`${scale}x ${mode}: document overflows horizontally by ${measured.docOverflowX}px`);
    }
    if (missingRequired.length > 0) {
      failures.push(`${scale}x ${mode}: missing required nodes ${missingRequired.join(",")}`);
    }
    if (overflowScroll.length > 0) {
      failures.push(
        `${scale}x ${mode}: clipped content ${overflowScroll.map((b) => `${b.sel}(${b.overflowX}px)`).join(",")}`
      );
    }
    if (outOfViewport.length > 0) {
      failures.push(
        `${scale}x ${mode}: outside viewport ${outOfViewport.map((b) => `${b.sel}(${b.right}x${b.bottom})`).join(",")}`
      );
    }
    if (measured.clippedNumbers.length > 0) {
      failures.push(
        `${scale}x ${mode}: clipped numbers ${JSON.stringify(measured.clippedNumbers)}`
      );
    }

    report.scales.push({
      scale,
      mode,
      dpr: measured.dpr,
      dprOk,
      viewport: `${measured.innerW}x${measured.innerH}`,
      fontProbe: measured.fontProbe,
      docOverflowX: measured.docOverflowX,
      docOverflowY: measured.docOverflowY,
      missingRequired,
      scrollsX: overflowScroll.map((b) => `${b.sel}(${b.overflowX}px)`),
      decorationOverflow: overflowsNoClip.map((b) => `${b.sel}(${b.overflowX}px)`),
      outOfViewport: outOfViewport.map((b) => `${b.sel}(${b.right}x${b.bottom})`),
      clippedNumbers: measured.clippedNumbers,
      boxes: measured.boxes.filter((b) => !b.missing),
    });
    console.log(
      `${scale}x ${mode}: dpr=${Number(measured.dpr).toFixed(2)} ${dprOk ? "ok" : "DPR-MISMATCH"} ` +
        `viewport=${measured.innerW}x${measured.innerH} docOverflowX=${measured.docOverflowX} ` +
        `scrollsX=[${overflowScroll.map((b) => b.sel).join(",")}] ` +
        `outOfViewport=[${outOfViewport.map((b) => b.sel).join(",")}] ` +
        `clippedNumbers=${measured.clippedNumbers.length}`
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

// A deliberate failure path: proves the guard can go red instead of staying
// green because every assertion is vacuous.
if (injectFailure) {
  failures.push("injected failure (--inject-failure)");
}

report.assertions = {
  total: SCALES.length * MODES.length,
  failures,
  passed: failures.length === 0,
};

if (outPath) {
  const { writeFileSync } = await import("node:fs");
  writeFileSync(outPath, JSON.stringify(report, null, 2));
  console.log(`saved ${outPath}`);
}

ws.close();

if (failures.length > 0) {
  console.error(`\n${failures.length} layout assertion(s) failed:`);
  for (const failure of failures) console.error(` - ${failure}`);
  process.exit(1);
}
console.log(`\nall ${report.assertions.total} layout checks passed`);
process.exit(0);
