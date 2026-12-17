// Starts a release: tags the current commit as v<version> and pushes the tag. The push starts the
// Release workflow (.github/workflows/release.yml), which builds the Windows, Linux and macOS
// versions and strata-cli and publishes them as a GitHub release.
//
//   npm run release                check everything, then tag and push
//   npm run release -- --dry-run   check everything, change nothing
//   node scripts/release.mjs version
//                                  print the version (the workflow uses this)
//
// The version comes from package.json, src-tauri/Cargo.toml and src-tauri/tauri.conf.json, which
// must agree. Written in Node rather than PowerShell or bash so it runs the same from any shell.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const VERSION_FILES = ["package.json", "src-tauri/Cargo.toml", "src-tauri/tauri.conf.json"];
const SEMVER = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$/;

class Stop extends Error {}
const stop = (message) => {
  throw new Stop(message);
};

function read(file) {
  return readFileSync(join(root, file), "utf8");
}

/** The `version` of the `[workspace.package]` section of Cargo.toml, which every crate takes. */
function cargoVersion(toml) {
  let inPackage = false;
  for (const line of toml.split(/\r?\n/)) {
    const section = /^\s*\[([^\]]+)\]/.exec(line);
    if (section) inPackage = section[1].trim() === "workspace.package";
    const version = inPackage && /^\s*version\s*=\s*"([^"]+)"/.exec(line);
    if (version) return version[1];
  }
  return undefined;
}

/** The release version, after checking every file that holds it agrees. */
function version() {
  const found = {
    "package.json": JSON.parse(read("package.json")).version,
    "src-tauri/Cargo.toml": cargoVersion(read("src-tauri/Cargo.toml")),
    "src-tauri/tauri.conf.json": JSON.parse(read("src-tauri/tauri.conf.json")).version,
  };
  const values = new Set(Object.values(found));
  if (values.size !== 1 || !found["package.json"]) {
    const list = VERSION_FILES.map((f) => `  ${f}: ${found[f] ?? "(none)"}`).join("\n");
    stop(`The version numbers don't match. Set the same version in each file:\n${list}`);
  }
  const v = found["package.json"];
  if (!SEMVER.test(v)) stop(`"${v}" is not a version number like 1.2.3.`);
  return v;
}

function git(...args) {
  return execFileSync("git", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

function gitOrEmpty(...args) {
  try {
    return git(...args);
  } catch {
    return "";
  }
}

/** The commit a tag points at, from `git ls-remote` output (annotated tags list a peeled `^{}` line). */
function remoteTagCommit(lsRemote, tag) {
  const lines = lsRemote.split("\n").filter(Boolean).map((l) => l.split(/\s+/));
  const peeled = lines.find(([, ref]) => ref === `refs/tags/${tag}^{}`);
  const plain = lines.find(([, ref]) => ref === `refs/tags/${tag}`);
  return (peeled ?? plain)?.[0] ?? "";
}

/** "owner/repo" from a GitHub remote URL. */
function githubRepo(url) {
  return /github\.com[:/]([^/]+\/[^/]+?)(\.git)?\/?$/.exec(url)?.[1];
}

function release(dryRun) {
  const v = version();
  const tag = `v${v}`;
  console.log(`Version ${v} (package.json, Cargo.toml and tauri.conf.json agree).`);

  if (git("status", "--porcelain")) stop("There are uncommitted changes. Commit them first, so the release is built from what you see.");

  const head = git("rev-parse", "HEAD");
  const branch = git("rev-parse", "--abbrev-ref", "HEAD");
  if (branch === "HEAD") stop("You're not on a branch. Check out the branch to release from first.");
  const remoteUrl = gitOrEmpty("remote", "get-url", "origin");
  if (!remoteUrl) stop('There is no "origin" remote to push the tag to.');

  let remoteHeads;
  try {
    remoteHeads = git("ls-remote", "origin", `refs/heads/${branch}`);
  } catch (e) {
    stop(`Couldn't reach origin (${remoteUrl}):\n${e.stderr || e.message}`);
  }
  const remoteHead = remoteHeads.split(/\s+/)[0] ?? "";
  if (remoteHead !== head) {
    stop(
      remoteHead
        ? `origin/${branch} isn't at this commit. Push or pull first, so GitHub has the commit being released.`
        : `${branch} isn't on GitHub yet. Push it first: git push -u origin ${branch}`,
    );
  }

  const localTag = gitOrEmpty("rev-parse", "-q", "--verify", `refs/tags/${tag}^{commit}`);
  const remoteTag = remoteTagCommit(git("ls-remote", "--tags", "origin", `refs/tags/${tag}`, `refs/tags/${tag}^{}`), tag);
  for (const [where, commit] of [
    ["here", localTag],
    ["on GitHub", remoteTag],
  ]) {
    if (commit && commit !== head) {
      stop(`${tag} already exists ${where}, on another commit. Raise the version in ${VERSION_FILES.join(", ")} to make a new release.`);
    }
  }
  if (remoteTag) stop(`${tag} is already on GitHub at this commit. Its release is built from that push; see the Actions tab.`);

  const repo = githubRepo(remoteUrl);
  const actions = repo ? `https://github.com/${repo}/actions/workflows/release.yml` : "the repository's Actions tab";
  const short = head.slice(0, 7);
  if (dryRun) {
    console.log(
      localTag
        ? `Ready: would push the existing tag ${tag} (${branch} at ${short}) to origin.`
        : `Ready: would tag ${branch} at ${short} as ${tag} and push the tag to origin.`,
    );
    console.log(`The Release workflow would then build and publish it: ${actions}`);
    return;
  }

  if (!localTag) {
    git("tag", "-a", tag, "-m", `Strata ${v}`);
    console.log(`Tagged ${short} as ${tag}.`);
  }
  try {
    execFileSync("git", ["push", "origin", `refs/tags/${tag}`], { cwd: root, stdio: "inherit" });
  } catch {
    stop(`Pushing ${tag} failed. The tag is still here; run this again to retry the push.`);
  }
  console.log(`Pushed ${tag}. The Release workflow is building it now: ${actions}`);
}

try {
  const args = process.argv.slice(2);
  if (args[0] === "version") console.log(version());
  else if (args.every((a) => a === "--dry-run")) release(args.includes("--dry-run"));
  else stop(`Unknown arguments: ${args.join(" ")}\nUse: npm run release [-- --dry-run]`);
} catch (e) {
  if (!(e instanceof Stop)) throw e;
  console.error(e.message);
  process.exit(1);
}
