#!/usr/bin/env node
// Drives the running desktop app over the WebView2 debugging port.
//
// AGENTS.md documents the port and the snake_case command names; this is the
// script form of that, so a UI change can be checked against the real WebView
// instead of jsdom. It evaluates an expression in the page and prints the
// result, with console errors and exceptions collected for the whole run.
//
//   node scripts/cdp-probe.mjs "location.hash"
//   node scripts/cdp-probe.mjs --script steps.json
//
// Exits non-zero if the page reported an error/warning worth blocking on.

import { readFileSync } from "node:fs";

const HOST = process.env.CDP_HOST ?? "127.0.0.1:9222";

async function targets() {
  const res = await fetch(`http://${HOST}/json`);
  if (!res.ok) throw new Error(`CDP list failed: ${res.status}`);
  return (await res.json()).filter((t) => t.type === "page");
}

function connect(url) {
  const ws = new WebSocket(url);
  const pending = new Map();
  const events = [];
  let nextId = 1;

  const ready = new Promise((resolve, reject) => {
    ws.addEventListener("open", () => resolve());
    ws.addEventListener("error", (e) => reject(new Error("ws error: " + e.message)));
  });

  ws.addEventListener("message", (message) => {
    const data = JSON.parse(message.data);
    if (data.id !== undefined) {
      const entry = pending.get(data.id);
      if (!entry) return;
      pending.delete(data.id);
      if (data.error) entry.reject(new Error(data.error.message));
      else entry.resolve(data.result);
      return;
    }
    events.push(data);
  });

  function send(method, params = {}) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
  }

  return { ready, send, events, close: () => ws.close() };
}

async function evaluate(session, expression) {
  const result = await session.send("Runtime.evaluate", {
    expression,
    awaitPromise: true,
    returnByValue: true,
    allowUnsafeEvalBlockedByCSP: false,
  });
  if (result.exceptionDetails) {
    throw new Error(
      "page threw: " +
        (result.exceptionDetails.exception?.description ?? result.exceptionDetails.text),
    );
  }
  return result.result.value;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const [, , ...args] = process.argv;
if (args.length === 0) {
  console.error("usage: node scripts/cdp-probe.mjs <expression> | --file <path>");
  process.exit(2);
}
// A page-driving expression contains quotes, backticks and newlines; passing it
// through a shell mangles all three, so the file form is the reliable one.
const expression = args[0] === "--file" ? readFileSync(args[1], "utf8") : args.join(" ");

const page = (await targets())[0];
if (!page) {
  console.error("no page target; is the app running with the debug port?");
  process.exit(1);
}

const session = connect(page.webSocketDebuggerUrl);
await session.ready;
await session.send("Runtime.enable");
await session.send("Log.enable");
await session.send("Page.enable");

await sleep(400);
const value = await evaluate(session, expression);
const errors = session.events
  .filter(
    (e) =>
      e.method === "Runtime.exceptionThrown" ||
      (e.method === "Log.entryAdded" && ["error", "warning"].includes(e.params.entry.level)),
  )
  .map((e) =>
    e.method === "Runtime.exceptionThrown"
      ? "exception: " +
        (e.params.exceptionDetails.exception?.description ?? e.params.exceptionDetails.text)
      : `${e.params.entry.level}: ${e.params.entry.text}`,
  );

console.log(JSON.stringify({ value, errors }, null, 2));
session.close();
process.exit(errors.length > 0 ? 1 : 0);
