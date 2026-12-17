//   npm run build -- [--target <triple>] [other tauri build options]
//
// tauri.bundle-cli.conf.json lists strata-cli as an external binary, which Tauri takes from
// src-tauri/binaries/strata-cli-<target triple> and will not build without; keeping it out of
// tauri.conf.json lets `npm run dev` and the Rust tests skip strata-cli. A universal macOS build
// needs the program for each architecture as well as the two joined with lipo.

import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const tauriDir = join(root, "src-tauri");
const args = process.argv.slice(2);

function run(cmd, cmdArgs) {
  const r = spawnSync(cmd, cmdArgs, { stdio: "inherit", cwd: root });
  if (r.status !== 0) process.exit(r.status ?? 1);
}

function targetArg() {
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--target" || args[i] === "-t") return args[i + 1];
    if (args[i].startsWith("--target=")) return args[i].slice("--target=".length);
  }
  return null;
}

const host = spawnSync("rustc", ["-vV"], { encoding: "utf8" }).stdout?.match(/^host: (\S+)/m)?.[1];
if (!host) {
  console.error("rustc was not found. Install Rust (see docs/development.md).");
  process.exit(1);
}
const target = targetArg() ?? host;
const exe = target.includes("windows") ? ".exe" : "";
const binaries = join(tauriDir, "binaries");
mkdirSync(binaries, { recursive: true });

function buildCli(triple) {
  run("cargo", ["build", "--release", "-p", "strata-cli", "--manifest-path", join(tauriDir, "Cargo.toml"), ...(triple === host ? [] : ["--target", triple])]);
  const built = join(tauriDir, "target", ...(triple === host ? [] : [triple]), "release", `strata-cli${exe}`);
  const placed = join(binaries, `strata-cli-${triple}${exe}`);
  copyFileSync(built, placed);
  return placed;
}

if (target === "universal-apple-darwin") {
  const thin = ["aarch64-apple-darwin", "x86_64-apple-darwin"].map(buildCli);
  run("lipo", ["-create", "-output", join(binaries, "strata-cli-universal-apple-darwin"), ...thin]);
} else {
  buildCli(target);
}

run(process.execPath, [join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), "build", "--config", join(tauriDir, "tauri.bundle-cli.conf.json"), ...args]);
