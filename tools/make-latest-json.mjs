/**
 * Builds the updater manifest (`latest.json`) for a GitHub Release.
 *
 * Tauri signs the installer and writes a `.sig` next to it, but it does not
 * assemble the manifest; this script does, so a release cannot accidentally ship
 * with a URL that points at a local path.
 *
 * Usage:
 *   node tools/make-latest-json.mjs --version 1.3.0 --tag v1.3.0 \
 *     [--repo OWNER/REPO] [--notes "..." ] [--dir src-tauri/target/release/bundle/nsis]
 *
 * Exit codes: 0 = written, 1 = missing artifact or bad arguments.
 */

import { readFileSync, writeFileSync, existsSync, readdirSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
const option = (name, fallback = "") => {
  const index = args.indexOf(`--${name}`);
  return index >= 0 && args[index + 1] ? args[index + 1] : fallback;
};

const version = option("version");
const tag = option("tag", version ? `v${version}` : "");
const repo = option("repo", "Originium-Clearing-House/Market_Monitor");
const notes = option("notes", `BT Market Monitor ${version}`);
const dir = option("dir", "src-tauri/target/release/bundle/nsis");

if (!version || !tag) {
  console.error("usage: make-latest-json.mjs --version 1.3.0 --tag v1.3.0 [--repo OWNER/REPO]");
  process.exit(1);
}

const prefix = `BT Market Monitor_${version}_x64-setup`;
const installer = join(dir, `${prefix}.exe`);
const signature = `${installer}.sig`;

for (const file of [installer, signature]) {
  if (!existsSync(file)) {
    const available = existsSync(dir) ? readdirSync(dir).join(", ") : "(no bundle directory)";
    console.error(`missing ${file}\n  available: ${available}`);
    process.exit(1);
  }
}

// GitHub rewrites spaces in uploaded asset names to dots, so the manifest must
// point at the sanitised name or the download will 404.
const asset = `${prefix}.exe`.replace(/ /g, ".");
const url = `https://github.com/${repo}/releases/download/${tag}/${asset}`;

const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: readFileSync(signature, "utf8").trim(),
      url,
    },
  },
};

const out = join(dir, "latest.json");
writeFileSync(out, `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`wrote ${out}`);
console.log(`  version ${version}`);
console.log(`  url     ${url}`);
