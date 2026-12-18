#!/usr/bin/env node
// Guards the one visual rule a machine can check: a surface colour must come
// from a theme token, never from a hard-coded utility.
//
// The bug this exists for: a dialog from @neut/ui paints itself with a fixed
// light colour plus a dark variant. This app's own Tailwind pass also emitted a
// plain white-background utility - pulled in by unrelated code - into a layer
// that comes after the library sheet, so by source order it won every dialog's
// background and the dark theme showed white text on white.
//
// Two things are therefore enforced:
//
//   1. No component spells a bare light or dark surface utility. The QR panel
//      needs paper, so it uses the named qr-paper rule instead.
//   2. The app's dialog wrapper carries the token-painted surface class, so the
//      library's fixed colour can never decide the theme again.

import { readFile, readdir } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const failures = [];

/** Utilities that hard-code a surface and so cannot follow the theme. */
const FORBIDDEN = [
  [
    /(?:^|[^\w-])bg-white(?![\w/-])/,
    "a bare white background (use a token, or qr-paper for paper)",
  ],
  [/(?:^|[^\w-])text-black(?![\w/-])/, "a bare black text colour (use text-foreground)"],
  [/(?:^|[^\w-])bg-black(?![\w/-])/, "a bare black background (use a token)"],
  [/(?:^|[^\w-])text-white(?![\w/-])/, "a bare white text colour (use a token)"],
  // An arbitrary value is a hard-coded colour too, and the three rules above
  // could not see it: the message menu shipped a fixed grey panel and a
  // pastel red that failed contrast on it, and this gate passed.
  [/(?:^|[^\w-])(?:bg|text|border|ring|fill|stroke)-\[#/, "a hard-coded hex colour (use a token)"],
];

/** Files that legitimately contain the words above, with the reason. */
const ALLOWED = new Set([
  // Carries the words only inside the copy of a translation string.
  "src/i18n/index.tsx",
  // Generated.
  "src/bindings.ts",
]);

async function walk(dir, out = []) {
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.name === "node_modules" || entry.name === "dist") continue;
    if (entry.isDirectory()) await walk(path, out);
    else if (/\.(tsx?|css)$/.test(entry.name)) out.push(path);
  }
  return out;
}

const files = await walk(join(root, "src"));
for (const file of files) {
  const relative = file.slice(root.length).split("\\").join("/");
  if (ALLOWED.has(relative)) continue;
  // A comment may describe the problem; only class strings matter.
  const source = await readFile(file, "utf8");
  const stripped = source.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "");
  for (const [pattern, why] of FORBIDDEN) {
    if (pattern.test(stripped)) failures.push(relative + ": uses " + why);
  }
}

const dialog = await readFile(join(root, "src/ui/app/Dialog.tsx"), "utf8");
if (!dialog.includes("fx-dialog")) {
  failures.push(
    "src/ui/app/Dialog.tsx: the dialog surface must carry fx-dialog, so the theme tokens decide its colour",
  );
}

// The surface rule has to stay OUT of @layer utilities. An @utility lands in the
// same layer as the library's classes and then wins or loses on Tailwind's sort
// order - which is exactly the flakiness that made this bug reappear. Unlayered
// CSS beats every layer; layered CSS does not.
const styles = await readFile(join(root, "src/styles.css"), "utf8");
for (const rule of ["fx-dialog", "qr-paper"]) {
  const utility = new RegExp("@utility\\s+" + rule + "\\s*\\{");
  const plain = styles.includes("." + rule + " {");
  if (utility.test(styles)) {
    failures.push(
      "src/styles.css: " +
        rule +
        " must be unlayered CSS, not @utility (layer order is not reliable)",
    );
  } else if (!plain) {
    failures.push("src/styles.css: missing the unlayered ." + rule + " rule");
  }
}

if (failures.length > 0) {
  console.error("theme surface check failed:");
  for (const failure of failures) console.error("  " + failure);
  process.exit(1);
}
console.log("theme surface check passed: no hard-coded surfaces, dialog is token-painted.");
