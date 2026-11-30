/**
 * Minimal CDP probe for the packaged app (verification tool, not shipped logic).
 *
 * Start the app with:
 *   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'
 *
 * Then:
 *   node tools/probe-ui.mjs 9222 eval "document.title"
 *   node tools/probe-ui.mjs 9222 click ".onboarding .primary-button"
 *   node tools/probe-ui.mjs 9222 shot out.png
 */

const port = process.argv[2] ?? "9222";
const command = process.argv[3] ?? "eval";
const argument = process.argv[4] ?? "document.title";

const list = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
const page = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
if (!page) {
  console.error("no page target found");
  process.exit(2);
}

const ws = new WebSocket(page.webSocketDebuggerUrl);
let nextId = 1;
const pending = new Map();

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

ws.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  if (message.id && pending.has(message.id)) {
    const { resolve, reject } = pending.get(message.id);
    pending.delete(message.id);
    if (message.error) reject(new Error(JSON.stringify(message.error)));
    else resolve(message.result);
  }
});

await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve, { once: true });
  ws.addEventListener("error", reject, { once: true });
});

try {
  if (command === "eval") {
    const result = await send("Runtime.evaluate", {
      expression: argument,
      returnByValue: true,
      awaitPromise: true,
    });
    console.log(JSON.stringify(result.result?.value ?? result.result, null, 2));
  } else if (command === "click") {
    const expression = `(() => {
      const el = document.querySelector(${JSON.stringify(argument)});
      if (!el) return "NOT_FOUND";
      el.scrollIntoView({ block: "center" });
      el.click();
      return "CLICKED:" + (el.textContent || el.tagName).trim().slice(0, 40);
    })()`;
    const result = await send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    console.log(JSON.stringify(result.result?.value ?? result.result));
  } else if (command === "shot") {
    const shot = await send("Page.captureScreenshot", { format: "png" });
    const { writeFileSync } = await import("node:fs");
    writeFileSync(argument, Buffer.from(shot.data, "base64"));
    console.log(`saved ${argument}`);
  } else if (command === "text") {
    const result = await send("Runtime.evaluate", {
      expression: "document.body.innerText",
      returnByValue: true,
    });
    console.log(result.result?.value ?? "");
  } else {
    console.error(`unknown command: ${command}`);
    process.exit(2);
  }
} catch (error) {
  console.error(String(error));
  process.exit(1);
} finally {
  ws.close();
  // The WebSocket keeps the event loop alive; the probe is one-shot.
  setTimeout(() => process.exit(0), 50);
}
