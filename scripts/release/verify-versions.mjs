// Version consistency check (M5-06).
//
// A release is tagged once, but the version lives in four places. This script
// reads all of them and fails if they disagree, so a tag cannot ship a binary
// whose about box reports a different version.

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

function readJson(file) {
  return JSON.parse(readFileSync(file, "utf8"));
}

const cargo = readFileSync("Cargo.toml", "utf8");
const workspaceVersion = /\[workspace\.package\][\s\S]*?version = "([^"]+)"/.exec(cargo)?.[1];
// Every workspace dependency that names a path also has to name a version:
// cargo-deny reads the path-only form as a wildcard. They all have to match the
// workspace version, so the check derives its list from the file rather than
// naming the crates and missing the next one that is added.
// The vendored barcode scanner is the exception: its Rust crate has to match
// the upstream npm package Tauri compares it against (2.5.3), not the app.
const internal = [
  ...cargo.matchAll(/^([a-z0-9-]+) = \{ path = "[^"]+", version = "([^"]+)" \}/gm),
].filter((match) => match[1] !== "tauri-plugin-barcode-scanner");
const packageJson = readJson("package.json").version;
const tauriConf = readJson("src-tauri/tauri.conf.json");
// Tauri 2 treats `version` as a JSON file path when that path exists relative to
// tauri.conf.json, and as a semver string otherwise. Mirror that lookup so the
// check compares the version Tauri will bundle and does not mistake a valid
// semver that happens to end in "package.json" for a path.
const tauriVersionPath =
  typeof tauriConf.version === "string" ? resolve("src-tauri", tauriConf.version) : null;
const tauri =
  tauriVersionPath && existsSync(tauriVersionPath)
    ? readJson(tauriVersionPath).version
    : tauriConf.version;

const seen = {
  "Cargo.toml workspace.package": workspaceVersion,
  "package.json": packageJson,
  "src-tauri/tauri.conf.json": tauri,
};
// One key per crate. A single shared key kept only the last entry, so a partial
// bump of an earlier dependency was never compared.
for (const [, name, version] of internal) {
  seen[`Cargo.toml internal ${name}`] = version;
}

const values = [...new Set(Object.values(seen))];
if (values.length !== 1 || !values[0]) {
  console.error("version mismatch:");
  for (const [where, version] of Object.entries(seen)) {
    console.error(`  ${where}: ${version}`);
  }
  process.exit(1);
}

console.log(
  `version ${values[0]} consistent across ${Object.keys(seen).length} declarations (${internal.length} internal dependencies)`,
);
