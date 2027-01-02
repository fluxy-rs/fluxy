# Fluxy — agent notes

## Running the desktop app

Never launch `target/debug/fluxy.exe` on its own. A debug build resolves its UI
through `devUrl` (`http://localhost:8563`), so without the Vite dev server the
window opens blank and every UI observation is wrong.

| Goal | Command |
| --- | --- |
| Develop, hot reload, real UI | `bun run dev` |
| A standalone app with the UI embedded | `bun run build` (then `target/release/fluxy.exe`) |
| Only the frontend dev server | `bun run start` |

If a debug binary is already running and the UI is blank, the dev server is
missing or dead — start `bun run dev` and restart the app.

## Android

```powershell
bun run android:keystore                  # once, for release builds
bun run android:build                     # debug APK, arm64
bun run android:build -- --release        # signed release (needs the keystore)
bun run android:build -- --release --legacy-css   # the same app for old WebViews
```

The normal APK ships Tailwind's stylesheet as written. `--legacy-css` builds a
second APK whose stylesheet has been rewritten for engines that never update
(car head units on Chrome 95: no `@layer`, no range media queries, no
`oklch()`/`color-mix()`, no `dvh`, no individual `translate`/`rotate`/`scale`).
It is a separate artefact on purpose - the lowering is a rewrite, and a
current WebView should get the original. The release workflow attaches both
and the notes tell users to fall back to `-legacy` when the normal APK looks
wrong. The **Build** row in Help → Environment ends in `legacy css` when that
variant is the one running.

Keep `cargo check --target …` away from the target directory that
`tauri android build` uses, or the native crypto build scripts (ring and
aws-lc-sys) can cache incompatible state and the APK dies at startup with a
missing native symbol (for example `ring_core_…_vaes_avx2`). Use
`--target-dir target/check-android` for hand-run checks.

### Never `android:build` to verify something on the phone

**`bun tauri android dev` is the only way to check a change on the device.**
It rebuilds the Rust side, installs, and hot reloads the frontend. `bun run
android:build` is for one thing only: producing an APK to hand to someone else,
or to measure transfer performance on a release build. It is never how an agent
verifies its own work.

This has been got wrong four times. Each time it cost 5-10 minutes to build,
another install step, and a window where the device ran stale code. The rule is
not advisory:

| You want to | Run |
| --- | --- |
| See a UI change on the phone | `bun tauri android dev` (already running? just edit - it hot reloads) |
| See a Rust change on the phone | restart `bun tauri android dev` - it rebuilds and installs |
| Hand someone an installable app | `bun run android:build -- --target aarch64` |
| Measure throughput on a release profile | `bun run android:build -- --release` |

If `tauri android dev` is already running in a background job, **do not start a
second one and do not build an APK**. Restart that job, wait for the device to
come back, then look at it.
### Builds for UI work on the phone

A debug APK still embeds the frontend. `bun run android:build` is a *build*, not
a dev server hookup, so the WebView loads `http://tauri.localhost/assets/...`
from inside the APK - check logcat and you will see it. A UI edit therefore needs
a rebuild in debug just as much as in release:

```powershell
bun run android:build -- --target aarch64      # debug: faster, unsigned
adb -s <device> install -r -t <debug apk>
```

Dev-server loading only happens under `tauri android dev`, and that path **does work** -
logcat shows the WebView loading `http://tauri.localhost/src/pages/...` from the dev
server. An earlier note here claimed it was blocked; it was tried once, failed,
and the conclusion stuck long after it stopped being true. Prefer it for UI work:
`bun tauri android dev` rebuilds the native side and then hot-reloads frontend edits.

**Debug and release APKs have different signatures.** `adb install -r` between
them fails with `INSTALL_FAILED_UPDATE_INCOMPATIBLE: signatures do not match`,
and the failure is easy to miss because `install` returning nothing still looks
like success in a piped command. Uninstall first, and check
`dumpsys package <id> | grep DEBUGGABLE` afterwards to confirm which one is
actually installed. Note that uninstalling wipes the address book.

`--host` exists for mobile dev (`bun tauri android dev --host <addr>`) and is
the documented way to tell the dev server which address the phone should use.
It fails before it gets there on adb 37.0.1: the CLI probes the device with a
bare `adb -s <serial>`, which prints help and exits 1.

### The barcode scanner plugin is vendored, and for good reason

`plugins/tauri-plugin-barcode-scanner` is a local copy. The upstream 2.5.3 build
does not work on a device without Google Play Services, and it fails silently in
several different ways. Five separate defects, all upstream:

1. It depended on `play-services-mlkit-barcode-scanning` (unbundled). Without a GMS
   dynamite module the log says `No acceptable module ...vision.dynamite found` and
   the camera opens but never decodes. Fixed by depending on
   `com.google.mlkit:barcode-scanning` in **the plugin's own** gradle - doing the swap
   in the app module instead drops `vision-interfaces` and the app dies with
   `Failed resolution of: ...BarcodeScannerOptions$Builder`.
2. `mapFormats` allocated an array and skipped the QR entry, leaving a literal `0`
   where a `Barcode.FORMAT_*` belongs. MLKit then filtered out every code and
   reported no error.
3. `setBarcodeFormats(Barcode.FORMAT_ALL_FORMATS)` throws: `-1` is not a valid
   format, and "all formats" is expressed by not calling the method at all.
4. `analyze()` called `scanner?.process(...)`; when scanner was null the whole
   chain short-circuited, including `image.close()`. One unclosed frame stalls
   `STRATEGY_KEEP_ONLY_LATEST` forever, so the camera looked frozen with no logs.
5. `configureCamera()` threw when the preview was null, and `windowed: true` puts
   the preview *behind* the WebView and makes the WebView transparent - unusable
   when the page paints an opaque background. Scanning is full-screen now.

Diagnostics live under the `FluxyScan` log tag: one line per analysed frame, one per
MLKit result. Use `adb logcat -s FluxyScan` before guessing.

### Hardware identification is a crate, not a plugin

`crates/fluxy-sysinfo` answers brand / model / OS version for the pairing list.
It is a plain crate rather than a Tauri plugin because the values have to reach
`fluxy-net`: they travel in the mDNS TXT record and in the handshake, and a
plugin is not reachable from the network layer.

Per platform: the registry (`HARDWARE\\DESCRIPTION\\System\\BIOS` plus
`Windows NT\\CurrentVersion`) on Windows, `/sys/class/dmi/id/*` and
`/etc/os-release` on Linux, `__system_property_get` (`ro.product.*`,
`ro.build.version.*`) on Android, `sw_vers`/`sysctl` on macOS.

Three things to keep in mind:

- The extra Hello/HelloAck fields (10-12) are **outside** the signed transcript.
  `hello_transcript` lists its fields explicitly, so adding them cannot break an
  older peer's signature check, and protobuf drops unknown fields on the way in.
- The UDP gateway packet has a fixed byte layout; its `PeerAdvertisement` carries
  empty hints. Only mDNS transports them.
- Vendor strings are trimmed of NULs and whitespace before use;
  empty means "unknown" and the UI must degrade rather than print a blank row.

### A Rust change is not in effect until the APK is rebuilt

`cargo check`, `clippy` and `cargo test` all compile for the **host**. The phone
only ever runs `libfluxy_lib.so` from inside the APK, so **every** Rust edit that
matters on the device needs:

```powershell
bun run android:build -- --target aarch64        # rebuild
adb -s <device> install -r -t <apk>              # install
```

When the desktop app is running, `cargo test` cannot link: it fails with
`failed to remove target/debug/fluxy.exe (os error 5)` and the run reports
`passed=0 failed=0`, which reads like a passing suite if only the counts are
checked. Either stop the desktop first or run with
`--target-dir target/verify`.

Before drawing any conclusion from a phone test, compare the APK's mtime with the
file you edited. A green build proves the code compiles, never that the device is
running it. This has been the cause of five wasted verification rounds.

The desktop equivalent is `bun run build`; if it fails with
`拒绝访问 (os error 5)`, a previous `fluxy.exe` is still running and must be
stopped first.

### Debugging a release profile

The dev server must be up **before** the app, because both flavours load their
frontend from it:

```powershell
bun run dev:web                    # binds 0.0.0.0 so the phone can reach it
bun run tauri dev --release        # desktop, release Rust + dev UI
bun run tauri android dev --release # phone, release Rust, debug signing
```

Do not start the app first: it will open a blank window (desktop) or fail to
fetch the page (phone). `bun run dev:web` is idempotent — it reuses a server that
is already listening.

### Drive the phone yourself

Verification is the agent's job, not the user's. Everything reachable through
`adb` should be done through `adb`: `am start` to launch or deliver a share
intent, `input tap`/`input text` to drive the UI, `content query` to resolve a
MediaStore URI, `logcat` to read the result.

Pick every tap coordinate from a **fresh screenshot**, never from a hard-coded
value — the layout shifts as lists reorder, and a tap that lands one row off has
repeatedly produced wrong conclusions. Take the screenshot, read the pixel
position of the target, then tap.

Ask the user only for what `adb` cannot do: unlocking the device, pairing by
scanning a code, or judging a subjective result.

### Drive the desktop too (WebView2 debug port)

The desktop UI has no accessibility driver, but the WebView2 port gives the same
reach as `adb` does for the phone. Start the app with the port enabled:

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
bun run dev -- --release
```

Then `http://127.0.0.1:9222/json` lists the page and its
`webSocketDebuggerUrl`. Connect, send `Runtime.evaluate` with
`awaitPromise: true, returnByValue: true`, and the Tauri commands are reachable
through the bridge the bindings use internally:

```js
window.__TAURI_INTERNALS__.invoke("start_transfers", { deviceId, fileIds })
```

Two things to know. Command names are **snake_case** (`state_snapshot`,
`register_file`, `start_transfers`), not the camelCase keys in
`src/bindings.ts`. And `window.__TAURI__` does not exist - only
`__TAURI_INTERNALS__` does. For a quick smoke check:

```js
window.__TAURI_INTERNALS__.invoke("state_snapshot").then(s => s.status.device_name)
```

This is how the desktop-to-phone transfer in the T-M02 run was driven without a
human at the keyboard.

### The generated Android project is not tracked

`src-tauri/gen/android` is produced by `tauri android init` and has never been
committed (`git status` shows it as untracked, not ignored). Anything edited
there survives until the project is regenerated, then disappears without a
warning. Two things had already been hand-written into
`app/src/main/AndroidManifest.xml` this way: `android:roundIcon` and the
`TransferService` `<service>` entry.

Put Android manifest changes in
`plugins/tauri-plugin-fluxy-mobile/android/src/main/AndroidManifest.xml`
instead. Gradle merges it into the app manifest at build time, so it survives
regeneration. Verify the merge rather than the source file:

```powershell
adb -s <device> shell dumpsys package com.thep0y.fluxy | Select-String WAKE_LOCK
```

### Known bug: a Rust mutex destroyed while another thread locks it

Seen once, on 2026-11-03 at 21:55:08, in the Android build:

```text
F libc: FORTIFY: pthread_mutex_lock called on a destroyed mutex (0x7d98d1ce58)
```

Two threads hit it within the same millisecond and the process died. It has not
reproduced since: four rounds of background/foreground cycling and three full
transfers on the same build were clean, and the crash buffer had already been
cleared, so there is no stack.

This is a use-after-free in Rust, not a Kotlin problem. It is a plausible
explanation for two other mysteries - a transfer that stops mid-write, and a
chat session that ends on its own after roughly 40 s in the background - so if
either shows up again, suspect this first. Do not guess at a fix: get a stack
first. `adb logcat -b crash` only has the JVM side; a native abort needs
`/data/tombstones` (root) or `adb bugreport`.

### A foreground service that dies 7 ms after starting

`TransferService.onStartCommand` logged `startForeground` and the process was
killed anyway, with `ForegroundServiceDidNotStartInTimeException`. The
`startForeground` call had succeeded; the crash came from the next line,
`wakeLock.acquire()`, which throws `SecurityException` when
`android.permission.WAKE_LOCK` is not in the manifest. An exception thrown out
of `onStartCommand` makes the system conclude the service never entered the
foreground.

So: a `ForegroundServiceDidNotStartInTimeException` does not always mean slow
startup. Read what `onStartCommand` does *after* `startForeground` - any
uncaught exception there produces the same message.

## Updater release index

Version discovery and downloads follow the same regional choice. Outside
`Asia/Shanghai`, the updater asks GitHub's release list
(`api.github.com/repos/fluxy-rs/fluxy/releases`) and downloads from GitHub. An
`Asia/Shanghai` machine reads GitCode's `releases.json` at
`https://raw.gitcode.com/fluxy-rs/fluxy-releases/raw/main/releases.json` and
downloads from the GitCode mirror. The `mirror-gitcode.yml` workflow republishes
the index on the default branch of `fluxy-rs/fluxy-releases` from the mirrored
releases that carry a signed `latest.json`; entries are `{tag, version}` sorted
newest first. Selection lives in `src-tauri/src/update/mod.rs` for both lists:
stable builds only take stable releases, prerelease builds move within their own
major.minor.patch base and take a newer stable when it lands, and build metadata
never counts. Manifests are signed and verified.

## Branching: never commit to main

`main` is protected by convention, not by GitHub settings. Nobody - human or
agent - pushes to it directly. Every change, however small, goes through a
branch and a pull request.

```powershell
git switch main
git pull --ff-only
git switch -c fix/transfer-offer-dismiss
# ...edit, run the gates below, commit...
git push -u origin fix/transfer-offer-dismiss
gh pr create --base main --fill
```

Names say what the branch does: `fix/`, `feat/`, `docs/`, `chore/`, followed by
a few words about the change. Avoid `wip`, `test`, or a person's name.

Three things this protects against, all of which have bitten this project:

- A broken commit on `main` cannot be verified against the release build.
- Force-pushes to a shared branch erase other people's work with no review step.
- The gates in the next section are a checklist for a pull request, not for a
  push nobody reads.

Running the gates on the branch before opening the PR is part of the job, not
something the reviewer does.

## Commits: conventional, and saying why

Every commit message follows Conventional Commits, no exceptions:

```text
<type>(<scope>): <what changed>

<why it was needed>
```

The subject is imperative, lower case, no trailing full stop, and fits in 72
characters. `fix(ci): stop the workflow failing before it tests anything` -
not `Fixed CI`, not `update ci.yml`.

| Type | Use it for |
| --- | --- |
| `feat` | a capability a user can see |
| `fix` | behaviour that was wrong |
| `perf` | measurably faster or lighter |
| `refactor` | same behaviour, different shape |
| `test` | tests and fixtures only |
| `docs` | prose, comments, this file |
| `build` | dependencies, packaging, release plumbing |
| `ci` | workflows, gates, tooling |
| `chore` | anything else that touches no product code |

The scope names the area in lower case: `ci`, `net`, `transfer`, `desktop`,
`test`, or a crate. It is optional; the type is not.

**The body is not optional.** It states why the change exists — what was broken,
what it cost, what was ruled out. "Update the file" is not a reason: the diff
already shows the file changed. A reader six months from now has the code and
the diff, and neither explains motive.

```text
fix(net): recognise lo0 as loopback

macOS reports no interface type through getifaddrs, so lo0 arrives as
InterfaceKind::Other. is_loopback only accepted the kind or the name "lo",
which is the Linux spelling, so the macOS job failed on "every machine has a
loopback interface".
```

Three habits this rules out, all of them already in this repository's history:

- A subject with no prefix, which makes `git log --oneline` useless for
  scanning.
- A body that restates the diff: it costs a line and buys nothing.
- One commit holding several unrelated changes. Split them so a reviewer can
  reject one without unpicking the others.

`.githooks/commit-msg` enforces the shape. Enable it once per clone:

```powershell
git config core.hooksPath .githooks
```

## Pull requests: one purpose, split into commits

A pull request answers exactly one question. The test is to write its
description first, in one sentence, without "and". If the sentence needs a
second clause starting with "also", it is two pull requests.

```text
make CI green                       one thing
add file-type icons to transfers    one thing
make CI green and add file icons    two things
```

"It touches three files" is not a reason to split. "It fixes three unrelated
problems" is. The unit is the reason, not the diff size.

**Inside that one purpose, commits are steps.** A reviewer reads them one at a
time and should be able to follow the argument: this was broken, here is the
proof, here is the repair. One commit that changes forty files is not a step,
it is a cliff — there is nowhere to stop and agree.

Split by what can be understood and reverted on its own. A refactor that makes
the fix possible is its own commit, ahead of the fix. A test that proves a bug
comes before the repair that makes it pass, so the failing run stays in the
history rather than being described in prose.

### When something unrelated turns up mid-task

Another branch, another pull request. Not a convenience commit tacked onto the
current one, and not "I was already in the file". The cost of the extra PR is a
few minutes; the cost of a mixed one is a reviewer who cannot reject half of it.

A batch of review findings is not one purpose either. One review can produce a
checkpoint fix, a protocol diagnostic and a CI change; those are three pull
requests, split by the concern each finding belongs to, even though a single
review produced them. This is about findings outside this diff's purpose: a
finding inside it is fixed here. A finding that belongs to another concern is
answered with a link to the pull request that fixes it, and this review is clean
once the re-run accepts that answer.

### When the second change depends on the first

Stack them rather than merging the two purposes:

```powershell
git switch -c feat/the-second-thing feat/the-first-thing
# ...edit...
git push -u origin feat/the-second-thing
gh pr create --base feat/the-first-thing
```

The second pull request shows only its own diff. Once the first lands and its
branch is deleted, GitHub retargets the second at `main` on its own.

## Every pull request is reviewed by an agent that did not write it

CI proves the tree compiles and that the tests which already existed still pass.
It cannot see that the change does something other than what its author thinks.
The author is the worst reader for that: they know what they meant, so they read
it that way. Every pull request therefore gets a review from a fresh agent with
none of the author's context, and it merges only when that review is clean.

### The rule

1. After `gh pr create`, dispatch the reviewer with `subagent`. Never
   `subagent_fork`: a fork inherits this conversation, and with it exactly the
   assumptions the review exists to test.
2. Any commit pushed afterwards invalidates the review, and so does any answer
   to a finding: a refutation is an argument, and the next review has to accept
   it. Run the review again against the complete diff at the new head - a later
   commit can change what an earlier one means, so the delta alone is not a
   review.
3. Merge only when the latest review reports no blocker or should-fix finding; a
   nit-only verdict counts as clean. A finding is settled when it is fixed in a
   commit, or when the re-run accepts the reply that refutes it; the author
   cannot settle it alone. Green CI and a clean verdict are both required;
   neither replaces the other.
4. Existing review comments are part of the input. Read every one, decide
   whether it is right, and fix it if it is. A comment that is wrong is answered
   with the code that shows why, in a reply - not ignored, and never resolved
   without an answer on the thread.
5. As the author, post the verdict and its findings as a comment on the pull
   request, and post the answer to each finding there too. The review is a merge
   gate, so the record of it has to outlive this session: a later reader must be
   able to see what was found and what was done about it.
6. Reviews written on the pull request by anyone other than the author - humans and
   automated reviewers such as CodeRabbit alike - outrank the subagent review.
   Read every one (inline threads, review summaries and bot comments) before
   merging; a clean subagent verdict does not cancel them. For each finding,
   either fix it and link the commit, or answer it where it was written: reply on
   the thread, or post a PR comment linking the review body or bot comment when it
   has no thread, with the code-based reason it does not apply. Do not merge while
   an external review is still arriving or while a valid finding is unanswered. A
   bot comment marked "nit" is still a finding that is owed an answer.

### The brief

The reviewer shares no context, so the brief has to stand alone: repository path,
pull request number, base and head, and these instructions.

- Read the whole diff (`gh pr diff N`) and the code around every hunk, not just
  the changed lines. Follow the call chain far enough to know who is affected.
- Treat the pull request description and the commit messages as claims to check,
  not as facts.
- Verify before reporting. Open the file, read the function, run the targeted
  test or command. A finding that cannot be pointed at a file:line is not a
  finding, and a suspicion that dissolves on inspection is dropped, not hedged.
- Look for the failure classes this repository keeps producing: a resource
  acquired and never released, a state that can move backwards, an error that is
  swallowed, a path that races, an event emitted per item instead of per change,
  a test that asserts on timing rather than on an outcome.
- Do not edit, commit, push or comment. Report back.
- End with a verdict: `clean`, or findings numbered by severity (blocker /
  should-fix / nit), each with file:line, the evidence and the smallest fix.
- When the review runs again, give it the previous findings and the replies to
  them. A refutation is an argument it has to be able to check, not something it
  should have to rediscover.

At the depth limit a subagent cannot dispatch another one. If you wrote the pull
request as a subagent, say so in your report and ask the delegating agent to
dispatch the reviewer; the review still has to happen before merge.

### Answering a finding

Every finding is answered in the pull request: fixed in a commit, or refuted
with the line that proves it does not apply, and the answer is posted as a reply
on the pull request. Then the review runs again on the new head, with the
previous findings and replies in its brief, because the fix is code too.

## Solid 2 and @neut/ui

The frontend runs on **Solid 2** (`solid-js` 2.0.4, `@solidjs/web` 2.0.4,
`@solidjs/vite-plugin` 3, `@solidjs/router` 2). The component library is
**`@neut/ui`** (the same author's `E:\Develpment\neut\ui`), imported by subpath -
`@neut/ui/components/button` - not from `src/ui/`. `src/ui/index.ts` is the one
path the app imports controls from. A component gets a file under `src/ui/app/`
only when it adds something: `Dialog` supplies `title`/`footer`/`dismissible`,
`Toast` configures the outlet, `Progress` adds a label. Everything else is a
re-export in the barrel - `Button`, `Input`, `Textarea` are the library's own
components, because a wrapper that only forwards props is a file to maintain for
nothing. There is no `variant="danger"`: the library says `destructive`.

The dependency is a **published version**: `"@neut/ui": "^0.1.1"`. It was a
`link:` to `../neut/ui` while the Solid 2 release was unpublished, which meant a
fresh clone could not install at all; 0.1.1 went to npm on 2026-12-08, so the
link is gone and CI needs nothing special. When changing the library, work in
`../neut/ui`, publish, and bump the range here - do not reintroduce `bun link`,
because a leftover junction in `~/.bun/install/global` silently makes
`bun install` re-adopt the checkout and every local run then tests stale `dist`
instead of the release.

### A "node" export condition breaks every test that renders a component

v0.1.0 shipped with `exports["."].node` pointing at `dist/server`, a second
build whose components call `ssrElement` instead of producing DOM. Vitest runs
test files through the **SSR** pipeline, so it resolves the `node` condition,
and jsdom received components that render nothing: `MessageScroller` produced an
empty div, children vanished, and 5 chat tests failed with "unable to find the
text report.bin". Nothing threw, which is what made it expensive.

Upstream reverted that packaging (neut `a92f317e`, "撤回误加回构建的 SSR 打包")
because a package that publishes both builds must guarantee the client one wins
in a browser context, and the condition order did not. So: neut ships one build.
If a second ever arrives, the fix belongs in its exports map (a `browser`
condition ahead of `node`), not in this repo's vitest config - the workaround
tried here redirected `dist/server` to `dist` and had to be deleted.

A local checkout of `../neut/ui` is now only for reading and for producing the
next release. Testing an unpublished library change end-to-end still needs a
temporary `bun link` plus `bun run build` there (fluxy consumes `dist/`), but
undo it before committing: `bun install` re-adopts a leftover junction without
warning, and the app then runs a stale `dist` that looks like the release.

### Solid 2 rules that bite

- **`createEffect` has two phases**: `createEffect(compute, apply)`.
  `compute` only reads reactively and returns a value; `apply` runs untracked and
  may write signals. Writing in `compute` throws `REACTIVE_WRITE_IN_OWNED_SCOPE`
  in dev, and a one-argument `createEffect` throws `MISSING_EFFECT_FN`.
  A cleanup is the *return value* of `apply`, not `onCleanup`.
- **`onMount` is gone**: use `onSettled`, and return its cleanup. Calling
  `onCleanup` inside an `onSettled` body throws `CLEANUP_IN_FORBIDDEN_SCOPE`.
- **`on()` is gone**: the dependency becomes the `compute` function;
  `{ defer: true }` moves to the third options argument.
- **`classList` is gone**: `class` takes a string, a `{ name: boolean }` record,
  or a nested array of those (`class={["base", { "is-active": x() }]}`).
- **`Context` is the provider**: `<Ctx value={...}>`. `createContext<T>()` with
  no default throws when a provider is missing - an *optional* context must be
  created as `createContext<T | null>(null)` and checked at the read site
  (`src/state/update.tsx` is the example).
- **`solid-js/web` and `solid-js/store` do not exist**; use `@solidjs/web` and
  the store primitives re-exported from `solid-js`.
- **ARIA states are strings**: `aria-pressed={boolean}` is a type error. Use
  `ariaBoolean()` from `src/lib/aria.ts`.
- **`@solidjs/router` 2 has no components**: the tree is
  `createRouter({ routes, history: hashHistory() })` and the instance is the
  provider (`<Router>{(props) => ...}</Router>`); links are plain `<a href="#/...">`;
  `<Navigate>` is a `useNavigate()` call in setup.

### Tests

Signal writes are batched onto the microtask queue, so a DOM read right after an
interaction would see the previous frame. `src/test/setup.ts` wraps
`fireEvent` with `flush()` for exactly that reason - do not add `flush()` after
every click, but do call `settle()` (from `src/test/render.tsx`) before touching
controls that register in `onSettled`/ref callbacks. Fake timers freeze the
queue, so a test that advances them must `flush()` before asserting.

### Styles

`src/styles.css` imports `@neut/ui/ui.css` (the library ships one compiled
stylesheet). The app's own theme tokens stay in `src/styles.css` and win because
they come later.

**That ordering is a trap for any surface colour.** Because the app's utilities
are generated after the library's, a plain light-surface utility written
anywhere in this app outranks the library's own `dark:` variant on the same
element. The device sheet shipped white-on-white in the dark theme exactly this
way: a white-background utility came in from unrelated code, and it beat the
library's dark dialog background by source order alone.

So a surface colour comes from a token, never from a hard-coded utility:

- Dialogs use the app's `fx-dialog` class (`src/ui/app/Dialog.tsx`), which paints
  `--popover`/`--popover-foreground`. The library's fixed colour never decides.
- The QR panel is the one deliberate exception: a camera needs dark-on-light, so
  it uses the named `qr-paper` rule rather than a white-background utility.
- Both rules are **plain unlayered CSS, not `@utility`**. An `@utility` lands in
  the same cascade layer as the library's classes, so it beats them only when
  Tailwind happens to sort it later - and that sort order changed between an
  edit and a restart, which made the fixed bug come straight back. Unlayered
  declarations win regardless of layer, order or specificity.
- `bun run check:theme` (part of `bun run check`) fails on a bare white, black or
  hard-coded surface in any component, on a dialog that lost `fx-dialog`, and on
  either surface rule being written as an `@utility` again.

Two further consequences worth knowing. Tailwind scans **comments and scratch
files** for class candidates just like source, so a utility named in a note or a
probe script is compiled into the app - `.tmp` and `.soak` are excluded via
`@source not`, and no comment should spell out a utility it does not use. And a
standalone `@tailwindcss/cli` build is not proof of what the dev server serves:
restart `bun run dev` before concluding a stylesheet change had no effect.

## Frontend files: one reason to change

The complaint this section answers is real: `ChatWorkspace.tsx` reached 1,200
lines by accumulating a timeline, a context menu, three dialogs and a forward
picker. Nothing below is about tidiness for its own sake - it is about a reader
being able to name what a file does before opening it.

### Shape

```text
src/
  pages/            a route: composition, no business state
  components/       one directory per component
    ChatWorkspace/
      index.ts            exports only
      ChatWorkspace.tsx   JSX and child composition
      useChatWorkspace.ts state, derived values, handlers, effects
      ChatWorkspace.types.ts
      ChatWorkspace.utils.ts   pure functions
      ChatWorkspace.consts.ts  constants and literal tables
      ChatWorkspace.test.tsx   tests sit next to the code
  state/            providers and the engine bridge
  api/              typed wrappers over the generated bindings
  lib/              framework-free helpers
  ui/app/           this app's wrappers over @neut/ui, not upstream components
```

The split into seven files is a **ceiling, not a template**. A presentational
component with no state needs `index.ts` and `<Name>.tsx` and nothing else;
create `use<Name>.ts` when there is state, `.utils.ts` when there is a pure
helper worth testing alone. Empty files that exist to match a diagram are the
same cost as a 1,000-line one, just spread out.

### Rules

1. **One exported component per file**, named after the file.
2. **`.tsx` renders and composes.** No business decisions, no `fetch`/`invoke`,
   no cross-module side effects. Local UI state is allowed until rule 3 says
   otherwise; a hover flag does not need a hook.
3. **Extract a hook when either is true**: the component exceeds 120 lines, or
   it owns three or more pieces of state. Below that, splitting teaches a
   reader to jump between files for nothing.
4. **Props are never destructured** - Solid props are a reactive proxy and
   destructuring freezes them. Read `props.x` in JSX and inside hooks.
5. **A controlled prop is read, not copied.** `const value = () => props.value
   ?? internal()` - never `createEffect` that writes a prop into a signal; that
   costs a frame, fights the user, and can loop.
6. **Derived values use `createMemo`**, not `createEffect` plus a signal.
7. **Handlers are named** and returned from the hook, so a test can call them
   without simulating a pointer.
8. **Dependencies point one way**: `pages -> components -> hooks/lib`. A
   component never imports a page, and no directory reaches into another
   feature's internals.
9. **Copy comes from the catalogue** and styles from Tailwind tokens +
   `.styles.ts`; no literal Chinese in components, no hex colours.
10. **Async surfaces ship all three states**: loading, error with a retry, empty.

### Hard limits, and why they are ratcheted

| metric | limit |
| --- | --- |
| `.tsx` file | 250 lines |
| `.ts` file | 300 lines |
| one function body | 120 lines |
| nested JSX elements | 10 |

Line counts are a proxy, and a crude one - 200 lines of flat JSX read better
than 140 lines of nested ternaries. They are used because they are the one
property a machine can hold honestly, and because they catch the failure that
actually happened here: a component growing every time someone needed one more
thing. The judgement stays with the reviewer under the heading above.

`bun run check` enforces them through `scripts/check-code-limits.mjs`, which
measures with a real parser (Babel), not by counting lines of text:

```powershell
bun run check:limits          # what CI runs
bun run check:limits --update # regenerate the baseline after a split
```

Files already over the limit are listed in `scripts/code-limits-baseline.json`
at their current size. **The baseline may only shrink**: a listed file cannot
grow, a file that is not listed must fit, and splitting a file by hand removes
its entry the next time someone runs `--update`. Without that ratchet the rule
would freeze the repository on the day it landed; with it, the number only
goes down.

Two files are outside the count, and the reason is stated in the script:
`src/i18n/index.tsx` is a translation table, and `src/bindings.ts` is generated.
`src/ui/app/**` holds only the wrappers that add behaviour; the rest of the
control surface is re-exported from `@neut/ui` in `src/ui/index.ts`. The library
itself is a dependency, so there is no vendored copy to keep in step.

## Rust functions: 100-line maximum

A Rust function body must not exceed 100 lines. Count every physical line from
the line containing the opening brace through the line containing the closing
brace, inclusive, including comments, blank lines, and nested closures. The limit
covers every Rust function, tests included.

The limit applies to new functions and to existing functions whose bodies are
edited. Functions that already exceed 100 lines are grandfathered until their
bodies are edited: they need neither a split nor an exception comment before
then.

When a function would exceed the limit, split it by responsibility: extract
distinct phases, validation, state transitions, or I/O into named helpers and
leave the caller as a readable outline. Do not split it into arbitrary chunks
just to satisfy the count; each extracted helper must have a coherent job of its
own.

Only a function that genuinely cannot be split without making the code worse may
exceed 100 lines. Such a function must have a comment immediately above it
stating the concrete reason it cannot be split and why extraction would hurt
correctness or clarity - for example, a single state machine whose phases share
too much mutable state, or an allocation-sensitive hot path. "Too long to split"
or "cannot be split" is not a reason. The comment records the exception; it does
not approve it - a reviewer may still require the function to be split.

No script currently measures Rust function bodies, so this limit is enforced in
review; `scripts/check-rust-code-limits.mjs` ratchets file sizes only.

## A release is gated by CI's cargo deny, not the local one

`release.yml` runs `cargo deny check` in preflight and refuses to build on a
failure. Running the same command locally is not the same check: this machine
reads the crates.io index through `rsproxy`, which does not carry **yank**
state, so a dependency that crates.io has yanked passes locally and fails on the
runner. `0.2.0-alpha.8` was held up exactly this way - `serde` 1.0.229 had been
yanked, the local advisory database was current, and only the CI run saw it.

Advisories themselves are not the problem: the RustSec database under
`~/.cargo/advisory-dbs/` does update (`cargo deny fetch`, or the `git` in that
directory), so a real vulnerability does fail here. It is the yanked-crate
signal that is missing.

So: run `cargo deny check` before a release, but treat `advisories ok` as
necessary and not sufficient. The preflight job is the authority; if it fails,
read its log rather than re-running the local check and concluding it is fine.

## Gates before calling something done

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude udp-chaos
bun run check
bun run test:frontend
bun run check:security
bun run check:docs
bun run check:versions
bunx biome ci .
```

`udp-chaos` is left out of the workspace run because its fault-injection cases
are timer-driven and flake under load. CI runs the three outcome-based ones in
their own job, twice, and keeps the other two ignored: the p95 chat latency
budget needs an idle host, and the 10 GiB benchmark needs a `FLUXY_BENCH_FILE` of
at least that size. Run
`cargo test -p udp-chaos --test transfer_faults` alone when you touch the
transport.

Bindings come from `FLUXY_EXPORT_BINDINGS=1 cargo run -q -p fluxy`; never edit
`src/bindings.ts` by hand. UI copy lives in `src/i18n/index.tsx` only, with zh and
en kept in step.
