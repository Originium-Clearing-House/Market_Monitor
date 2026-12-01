/**
 * Signed self-update bridge (Tauri updater + process plugins).
 *
 * The update endpoint is the project's GitHub Releases `latest.json`; every
 * artifact is verified against the public key embedded in `tauri.conf.json`, so
 * a compromised mirror cannot push a binary. Nothing here runs automatically
 * without the user's consent: the app may *check* in the background, but the
 * download/install only starts from the settings panel.
 */

import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

export interface AvailableUpdate {
  version: string;
  notes: string | null;
  date: string | null;
}

let pending: Update | null = null;

function describe(update: Update): AvailableUpdate {
  return {
    version: update.version,
    notes: update.body ?? null,
    date: update.date ?? null,
  };
}

/** Returns the pending update, or null when this build is already current. */
export async function checkForUpdate(): Promise<AvailableUpdate | null> {
  const update = await check();
  pending = update ?? null;
  return update ? describe(update) : null;
}

/**
 * Downloads and installs the pending update, then relaunches. The updater plugin
 * verifies the signature before the installer runs; a failed verification throws
 * and leaves the installed version untouched.
 */
export async function installPendingUpdate(
  onProgress?: (percent: number) => void
): Promise<void> {
  const update = pending ?? (await check());
  if (!update) {
    throw new Error("没有可安装的更新");
  }
  let total = 0;
  let downloaded = 0;
  await update.downloadAndInstall((event) => {
    if (event.event === "Started") {
      total = event.data.contentLength ?? 0;
    } else if (event.event === "Progress") {
      downloaded += event.data.chunkLength;
      if (total > 0) onProgress?.(Math.min(100, Math.round((downloaded / total) * 100)));
    } else if (event.event === "Finished") {
      onProgress?.(100);
    }
  });
  await relaunch();
}
