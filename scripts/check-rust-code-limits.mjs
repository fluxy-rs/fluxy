#!/usr/bin/env node
// A size ratchet for the Rust source tree.
//
// The review found several 1,000-3,800 line modules with mixed responsibilities
// and no structural gate preventing further growth. This does not claim a line
// count is a design review: it freezes today's offenders so a new feature cannot
// make them longer without an explicit decision. New Rust files must stay under
// the limit; the baseline may only shrink (run --update after a split).

import { readFile, readdir, writeFile } from "node:fs/promises";
import { join, relative, sep } from "node:path";
import { pathToFileURL } from "node:url";

const LIMITS = 1200;
const ROOTS = ["crates", "src-tauri", "plugins", "tools"];
const BASELINE = "scripts/rust-code-limits-baseline.json";

async function loadBaseline(root) {
  const path = join(root, BASELINE);
  let source;
  try {
    source = await readFile(path, "utf8");
  } catch (error) {
    if (error && error.code === "ENOENT") return {};
    throw new Error(
      "could not read " + path + ": " + (error instanceof Error ? error.message : String(error)),
      { cause: error },
    );
  }
  try {
    const baseline = JSON.parse(source);
    if (baseline === null || typeof baseline !== "object" || Array.isArray(baseline)) {
      throw new Error("baseline must be a JSON object");
    }
    return baseline;
  } catch (error) {
    throw new Error(
      "could not parse " + path + ": " + (error instanceof Error ? error.message : String(error)),
      { cause: error },
    );
  }
}

function toPosix(path) {
  return path.split(sep).join("/");
}

async function walk(dir, out = []) {
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "target" || entry.name === ".git") continue;
      await walk(path, out);
    } else if (entry.name.endsWith(".rs")) {
      out.push(path);
    }
  }
  return out;
}

function lineCount(source) {
  const lines = source.split("\n");
  return lines[lines.length - 1] === "" ? lines.length - 1 : lines.length;
}

function isTestFile(file) {
  return /(^|\/)tests?\//.test(file) || /_tests?\.rs$/.test(file);
}

async function measure(root) {
  const files = [];
  for (const dir of ROOTS) {
    for (const path of await walk(join(root, dir))) files.push(toPosix(relative(root, path)));
  }
  files.sort();
  const results = [];
  for (const file of files) {
    if (isTestFile(file)) continue;
    const source = await readFile(join(root, file), "utf8");
    results.push({ file, lines: lineCount(source) });
  }
  return results;
}

async function main() {
  const args = new Set(process.argv.slice(2));
  const root = process.cwd();
  const results = await measure(root);

  if (args.has("--update")) {
    const existing = await loadBaseline(root);
    const baseline = {};
    const violations = [];
    for (const result of results) {
      if (result.lines <= LIMITS) continue;
      const allowance = existing[result.file]?.lines || 0;
      const allowed = Math.max(LIMITS, allowance);
      if (result.lines > allowed) {
        violations.push({
          ...result,
          allowed,
          note: allowance ? "already over; it may not grow" : "new file",
        });
      } else {
        baseline[result.file] = { lines: result.lines };
      }
    }
    if (violations.length > 0) {
      for (const item of violations) {
        console.error(
          item.file + "  lines  " + item.lines + " > " + item.allowed + "  " + item.note,
        );
      }
      console.error("\n--update may only shrink the baseline; split the file first.");
      process.exit(1);
    }
    await writeFile(join(root, BASELINE), JSON.stringify(baseline, null, 2) + "\n");
    console.log(
      "rust code limits: baseline rewritten with " + Object.keys(baseline).length + " file(s)",
    );
    return;
  }

  const baseline = await loadBaseline(root);

  const violations = [];
  for (const result of results) {
    const allowance = baseline[result.file]?.lines || 0;
    const allowed = Math.max(LIMITS, allowance);
    if (result.lines > allowed) {
      violations.push({
        ...result,
        allowed,
        note: allowance ? "already over; it may not grow" : "new file",
      });
    }
  }

  if (violations.length > 0) {
    for (const item of violations) {
      console.error(item.file + "  lines  " + item.lines + " > " + item.allowed + "  " + item.note);
    }
    console.error("\nSplit the file, or use --update after the split shrinks the baseline.");
    process.exit(1);
  }

  console.log(
    "rust code limits: " +
      results.length +
      " files, limit " +
      LIMITS +
      ", " +
      Object.keys(baseline).length +
      " grandfathered",
  );
}

const invoked = process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url;
if (invoked) await main();
