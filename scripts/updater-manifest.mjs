// Prints latest.json for a release: what the app's updater reads from the latest GitHub release
// (`plugins.updater` in src-tauri/tauri.conf.json) to learn the newest version, what it changes,
// and for each system the file to install and its signature. The Release workflow runs it.
//
//   node scripts/updater-manifest.mjs <version> <download address> <signatures folder> [CHANGELOG.md]
//
// The folder holds a `<file>.sig` from `tauri signer sign` for each file of the release, which is
// downloaded from `<download address>/<file>`. The .exe is the Windows installer; the .app.tar.gz
// holds the macOS app, one build for both Apple Silicon and Intel, so it is listed for both. The
// notes are the changelog from the version's `**x.y.z**` line down, so a copy that skipped releases
// can show what each of them changed.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const [version, base, folder, changelogFile] = process.argv.slice(2);
if (!folder) {
  console.error("Use: node scripts/updater-manifest.mjs <version> <download address> <signatures folder> [CHANGELOG.md]");
  process.exit(1);
}

const signed = readdirSync(folder).filter((f) => f.endsWith(".sig"));
const update = (ext) => {
  const sig = signed.find((f) => f.slice(0, -4).endsWith(ext));
  return sig && { url: `${base}/${encodeURIComponent(sig.slice(0, -4))}`, signature: readFileSync(join(folder, sig), "utf8").trim() };
};
const exe = update(".exe");
const appimage = update(".AppImage");
const deb = update(".deb");
const mac = update(".app.tar.gz");

// The updater looks for "<os>-<arch>-<bundle>" first, then "<os>-<arch>".
const platforms = Object.fromEntries(
  Object.entries({
    "windows-x86_64": exe,
    "windows-x86_64-nsis": exe,
    "linux-x86_64": appimage,
    "linux-x86_64-appimage": appimage,
    "linux-x86_64-deb": deb,
    "darwin-aarch64": mac,
    "darwin-aarch64-app": mac,
    "darwin-x86_64": mac,
    "darwin-x86_64-app": mac,
  }).filter(([, u]) => u),
);
if (!Object.keys(platforms).length) {
  console.error(`No .exe, .AppImage, .deb or .app.tar.gz signature in ${folder}.`);
  process.exit(1);
}

const changelog = changelogFile ? readFileSync(changelogFile, "utf8").split(/\r?\n/) : [];
const start = changelog.findIndex((l) => l.trim() === `**${version}**`);
if (changelogFile && start < 0) console.error(`${changelogFile} has no **${version}** section, so the update shows no notes.`);
const notes = start < 0 ? "" : changelog.slice(start).join("\n").trim();
const manifest = { version, notes, pub_date: new Date().toISOString().replace(/\.\d+Z$/, "Z"), platforms };
console.log(JSON.stringify(manifest, null, 2));
