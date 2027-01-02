# Fluxy user guide

This is the manual for the desktop app. It assumes Fluxy is installed (see
[PACKAGING.md](PACKAGING.md) for installers) and that both devices are on the
same local network.

## First run

Fluxy keeps everything on the device. On first launch it creates an identity
(an Ed25519 key pair and a self-signed certificate) under the app data directory -
`%APPDATA%/com.thep0y.fluxy` on Windows, `~/Library/Application Support/com.thep0y.fluxy` on
macOS, `~/.local/share/com.thep0y.fluxy` on Linux - and starts three things:

1. A QUIC listener on a system-assigned UDP port.
2. mDNS advertising under `_fluxy._udp.local.`.
3. A UDP gateway/broadcast fallback for networks that filter multicast.

The window opens hidden-aware: a login start stays in the tray, a normal start
shows the window. The device page shows this device's id, listening port, and
discovery state.

## Pairing

Pairing is the only way to create trust, and it is mutual and explicit:

1. The other device appears under **Nearby**. Select it and choose **Pair**.
2. Both devices show the same six-digit code (SAS). Compare them and confirm on
   both. If the codes differ, cancel: that is a machine-in-the-middle.
3. Both sides store the peer's public key and certificate fingerprint. Future
   connections reuse that pin and do not ask again.

A peer whose certificate changes is refused and must be paired again; Fluxy never
accepts a new certificate silently.

## Chat

Chat is scoped to the devices you selected rather than to every trusted peer: the
device page opens a conversation with one peer, and text is delivered over the
same encrypted session as everything else. Right-click (or hold on a
touchscreen) a text message on a computer for **Copy**, **Forward**, **Select
text** and **Delete**; a phone opens the same actions by long-pressing the
bubble. Messages are kept in memory only - they are not written to disk, they
are cleared on exit, and a failed message can be retried from the row without
re-pairing.

## Clipboard

Clipboard sharing is manual by default. **Share clipboard** offers the current text
(up to 1 MiB) to one device; the receiver sees a prompt unless it has opted into
auto-apply for that device.

Fluxy classifies clipboard text locally before sending. Recognised sensitive
content includes private keys, JWTs, API keys, credential URLs, secret
assignments, bank card numbers (including 12-digit Maestro forms with a known
issuer prefix; a contiguous 12-digit number also needs nearby card wording —
`card`, `cards`, `mastercard`, `maestro`, `debit`, `credit`, or the Chinese
labels `银行卡`/`卡号`/`信用卡`/`借记卡` — while the printed 4-4-4 grouping is
accepted directly), IBANs, Chinese resident ID numbers, Indian Aadhaar numbers
(a contiguous 12-digit number needs nearby `aadhaar`, `aadhaars`, `aadhar`,
`uidai`, `uid`, `uids`, or `आधार`; the 4-4-4 grouping is accepted directly),
Brazilian CPF numbers, and verification codes with context. ASCII context words
are matched as whole words; the Chinese and Hindi labels are substring matches.
IBANs are checked against the 89-country ISO 13616 length table and mod-97,
Aadhaar against its Verhoeff check digit, and CPF against both mod-11 check
digits (a bare 11-digit CPF additionally needs nearby `cpf` context). Detection also reads platform source markers left by the
copying app: `x-kde-passwordManagerHint=secret` on Linux X11,
`org.nspasteboard.ConcealedType` (or its legacy spelling) on macOS, the
clipboard history/cloud exclusion formats on Windows, and `EXTRA_IS_SENSITIVE`
on Android. A marked value is treated as confidential as a whole: content
rules keep their specific masks and the remaining text is masked as a password.
These markers are best effort; apps that do not set them fall back to the
content rules, and `fluxy clipboard` cannot read them.

**Detect high-entropy tokens** is an opt-in switch under **Clipboard →
Sensitive content**, off by default. When on, it flags prefixless tokens of 24–128 characters total (including up to
two trailing `=` padding bytes) whose other characters are from
`A-Za-z0-9+_-`, that contain both letters and digits and have an entropy of at
least 4.0 bits per character, and hides them completely. A `/` splits tokens and
is not part of one (use a custom rule for slash-containing base64). It excludes
pure hexadecimal hashes, canonical UUIDs, URL/path/e-mail context (URL context
still applies across commas, semicolons and CJK punctuation when a URL scheme or
`www.` precedes the token in the same whitespace-delimited run), and ordinary
words, and it runs after built-in and custom rules so stronger matches
win. Like the other switches it has no effect while sensitive-content detection
is off. Because this is a low-confidence heuristic, ordinary random-looking
strings can be reported as sensitive; use **Report false positive** when that
happens.

For such content the offer's preview is masked and labelled
("Sensitive content · type") and only the masked preview is shown by default;
the receiver can click **Show** to reveal the raw preview (up to 160 characters,
or 161 in the desktop app where a trailing ellipsis marks truncation) and
**Hide** to mask it again. Ordinary text still shows its first 160 characters,
plus a trailing ellipsis in the desktop app when truncated. Anything beyond the
preview is only transmitted after acceptance.

The offer preview can contain the whole text when the value is 160 characters
or fewer. If that text was classified as sensitive, it is masked unless revealed;
if it was not recognised as sensitive, the preview is still the first 160
characters in full.

**Sensitive content detection and preview masking** is on by default and applies
to this device. Turning it off stops all local classification, masking, labels
and report recording, restoring plain previews for every offer. Send-time
redaction also has no effect while detection is off: the original text is sent
even if the redaction switch remains on. While detection is on, a received
preview is classified locally even if the sender's own detection is off; while
it is off, incoming previews are shown as sent (a sender that already redacted
its content stays masked).

**Redact sensitive content when sending** is a global switch and off by default.
When it is on, the sender replaces sensitive spans in both the preview and the
transmitted text before sending, so the receiver can never receive the original
value and **Show** is not available. The receiver is told the sender redacted it.
Redaction only masks spans the detector recognised: content it does not
recognise, such as a standalone `123456` with no OTP context, can still be sent
unchanged even with redaction on.

You can override detection. In the send section, **Mark clipboard sensitive**
and **Mark clipboard not sensitive** apply to the current clipboard text
(matched by exact content) for the rest of the session, before later manual or
automatic sends. Marking a secret as sensitive masks its preview as a whole and,
when send-time redaction is on, masks the whole payload; marking a false
positive as not sensitive suppresses redaction for that text. On any preview,
**Mark as sensitive** / **Mark as not sensitive** changes that share's local
preview and report label only: it cannot un-redact content the sender already
redacted and does not alter an offer that was already exchanged. A redacted
share cannot be marked not sensitive, but marking it sensitive hides any
remaining partial mask (for example a card's last four digits). Both kinds of
manual mark require sensitive-content detection to be on.

**Custom rules** are managed under **Clipboard → Sensitive content → Custom
rules**. Each rule has a name, a pattern, a match mode, a sensitivity kind, a
mask, an enabled switch, and a priority. **Keyword** matches the pattern as
literal text and has a case-sensitivity switch; **Regex** uses Rust regular
expression syntax (lookaround and backreferences are unsupported) with no
separate case switch. A pattern that can match empty or zero-width text (for
example `a*` or `\b` alone) is rejected; boundary assertions inside a consuming
pattern such as `^foo` are allowed. **Hide completely** masks the whole match;
**Keep ends** keeps 0–8 characters at the start and end (not both zero) and
fully hides text no longer than those two lengths combined, even if a
higher-priority span splits the match; for a longer split match, only the
original start and end fragments keep their reveal and the rest stays hidden. Higher priority (from
-100 to 100) runs first, ties keep their saved order, and built-in rules always
win overlapping text; platform source markers still mask every byte no rule
claimed. Rules take effect only while sensitive-content detection is on, apply
to new sends and to local classification of received previews, and feed
send-time redaction, false-positive report spans, and `fluxy clipboard`, which
also reads the same saved rules. They do not rewrite existing history or offers
already exchanged. Local rules run on this device; a preview a peer marked
sensitive (or already redacted) is trusted as sent and is not re-classified with
yours, while an older sender or a peer reporting Normal is classified locally
with your rules. A rule can overmatch, and a keep-ends mask deliberately reveals
the characters you selected for that match.

The list is stored only in your local `config.json` and is never synced or
uploaded. **Import** accepts pasted exported JSON (the versioned
`{"version":1,"rules":[...]}` envelope or a bare array) and replaces the whole
list; invalid JSON or an unsupported version is rejected without changing the
rules already saved. Missing or duplicate ids are filled with local ids and
names are trimmed. **Export** opens the versioned JSON in a dialog; select
**Copy** to put it on the clipboard. Because the JSON contains the patterns,
review it before sharing. **Copy** writes through Fluxy, which tells Auto send
clipboard to ignore that copy for as long as it stays on the clipboard; the copy
is not treated as received content, so you can still share it manually. Once
the clipboard moves to other content and you copy the JSON yourself, it counts
as ordinary clipboard text and Auto send clipboard can share it. A failed or
timed-out Copy can leave that JSON conservatively ignored for the session,
because its queued write might still land. Limits are 64 rules, 48 characters for a name, 256
characters for a pattern, and 1 MiB of compiled regex memory per rule. A rule
that matches more than 4096 times hides the remaining bytes not already covered
by built-in or earlier custom-rule spans, even when the rule uses keep ends;
those spans keep their own masks. A malformed or invalid rule in `config.json`
is dropped when the app starts, while other settings and valid rules are kept.

When a masked item is actually not sensitive, use **Report false positive** on
the item. This appends one entry to
`clipboard-sensitivity-reports.jsonl` in the application data directory. Open
**Clipboard → Sensitive content → False-positive reports** to see the path,
open the file (a desktop action), or clear it; the section explains that the
file may contain clipboard content. The app never uploads it: review the file,
remove anything sensitive, and attach it to an issue manually. Each JSON line
uses report schema 2 and records the share's sensitivity kinds, the spans found
by re-classifying the stored preview with the built-in rules, currently enabled
custom rules and the high-entropy heuristic when enabled (so marker-only or
manually marked spans can be absent), the platform, and `source_mark` /
`manual_mark` when classification used one.

| Per-device policy | Behaviour |
| --- | --- |
| Ask (default) | The receiver is prompted before the clipboard changes |
| Auto | The value is applied immediately, with a notification |
| Reject | Offers from this device are declined |

**Auto send clipboard** is a separate switch and off by default. When it is on,
the app reads the clipboard every 300 ms, waits for a stable value, and offers it
to online trusted devices. It never offers a value that arrived from a peer, never
offers the same value twice, and turning the switch on records whatever is already
on the clipboard instead of sending it. The same preview masking and the global
redaction switch apply to auto-sent offers; sensitive content is still sent to
every online trusted device unless redaction is on. Platform source markers and
a session manual mark for the same text are applied to auto-sent offers when
present, but a manual mark cannot beat the debounce for an unprefixed secret
copied while auto send is already on; turn auto send off before copying if you
need to mark it.

## Files and folders

Three ways to send: drag a file or folder onto the window, use **Send file**, or
use **Send folder**. A confirmation shows what will travel and to which device.

- Files are sent one transfer per file, up to 100 per batch and with a
  configurable number of them active at once (1-4).
- A folder is a batch: the receiver recreates the tree, empty directories
  included, and each file keeps its own progress, checkpoint, and retry.
- Symbolic links are refused rather than followed, a batch is capped at 10,000
  entries, and any relative path that would escape the receive folder is
  rejected before anything is written.
- Received files land in the receive directory, which is configurable in settings
  and defaults to `received/` under the app data directory. A transfer already
  writing keeps its file; the new directory applies to the next one. A name that
  already exists is never overwritten silently.

### The transfer center

Every transfer shows progress, speed, remaining time, and a state. Per transfer
you can pause, resume, cancel, or retry; a failed transfer shows a localized
reason and its stable error code. Folder batches appear as one collapsible row
with batch-wide pause, resume, and cancel.

Transfers survive interruptions: a pause writes a checkpoint, a restart resumes
from the missing blocks, and a source file that changed after the transfer began
is refused with code 3002 rather than sending inconsistent bytes.

## Settings

| Section | What it controls |
| --- | --- |
| Appearance | Light, dark, or follow the system |
| Language | Chinese (default) or English; the tray and notifications follow it |
| Device name | The name peers see; changing it restarts discovery |
| Notifications | Desktop notifications for messages, clipboard, and transfers |
| Start at login | A per-user login item that launches hidden into the tray |
| Network adapters | Show virtual/VPN adapters (hidden by default) and read the facts about the current listener |
| Received files | Where incoming files land, with a folder picker and a reset to the default |
| Trusted devices | Revoke trust and set the per-device clipboard policy |
| Diagnostics | Copy a support payload; rotate the identity if it was compromised |

### Choosing a network interface

The **Local network** trigger at the bottom of the **Devices** list shows the
adapter and IP address this device is listening on. Click it to open the
chooser: pick **Automatic** to follow the
automatic pick, or pick one of the listed adapter addresses to pin that
address. The list also marks the adapter in use, the
recommended one, the default route, and adapters that are down. Virtual and VPN
adapters are hidden by default because they cannot carry a LAN transfer; turn on
**Show virtual and VPN adapters** under **Settings → Connection** if you need one.
Changing the choice and applying it drops current sessions and pauses transfers
in flight, which resume from their checkpoint; the chooser states that before you
confirm.

Automatic selection has an address-family preference: **IPv4 first** by default or
**IPv6 first**, set under **Settings → Connection**. The adapter is chosen first
by the default-route rules below; within that adapter the picker uses an address
from the preferred family when there is one and falls back to the other family
otherwise; dialling another device follows the same preference.
Link-local addresses (169.254/16 and fe80::/10) are never offered or selected:
they need a scope and rarely carry a LAN transfer. The IPv4-only UDP gateway
fallback is off while an IPv6 listener is selected; mDNS discovery still runs.

Automatic selection prefers a real adapter over a VPN or hypervisor adapter,
then a LAN-capable kind (Ethernet/Wi-Fi before other or point-to-point adapters),
then the default-route adapter, re-checking every two seconds so a moved cable
is followed. A manual pick pins one adapter and address for the current run only: it
is not saved to `config.json`, so a restart goes back to automatic selection. If
the chosen address disappears - DHCP hands out a new one, or you move to another
Wi-Fi - Fluxy falls back to the automatic pick and rebinds instead of waiting for
an address that is gone. Only when no automatic candidate exists either does the
network trigger turn into a warning with error 2003 and recovery steps; the
chooser still offers the other addresses. When the platform cannot pin the socket
to the adapter, **Settings → Connection** says so, because traffic may still
leave through a VPN.

## Tray and background

Closing the window hides Fluxy to the tray; the process keeps receiving. The tray
menu opens the window, toggles **Auto send clipboard** and **Start at login**,
opens **Help and firewall**, and **Quit** - the only action that stops the
listener.

## Help and troubleshooting

The in-app **Help and firewall** page shows the live ports, copyable
per-platform firewall commands, and a short FAQ; [FIREWALL.md](FIREWALL.md) is the
standalone version.

| Symptom | Likely cause | What to try |
| --- | --- | --- |
| No device appears nearby | mDNS filtered, different subnets, or AP isolation | Allow UDP discovery, put both devices on the same Wi-Fi, or rely on the gateway fallback |
| A device appears but pairing or transfers fail | Inbound UDP blocked for the transfer port | Allow the program, or the shown port, in the firewall |
| Works at home, fails on a corporate LAN | Client isolation or NAC | Ask IT, or use a hotspot |
| Devices lose each other behind a VPN | The VPN captured the route | Pick the LAN adapter manually under **Devices → Local network** |
| A transfer fails with 3002 | The source file changed | Do not edit the file while it is being sent |
| A transfer fails with 3004 | The receiver is out of disk | Free space; the transfer can be retried |
| "Peer is busy" (2002) | The peer is already running its maximum transfers | Wait for one to finish |

## Privacy

Fluxy has no server, no account, and no telemetry. Traffic stays on the local
network and is encrypted with TLS 1.3 using keys exchanged during pairing.
Interface names, addresses, and peer names are local data; the interface list never
travels over the protocol. Logs do not contain message or clipboard bodies, but
startup diagnostics may include local data paths. The support payload is what you
copy yourself: copied log text has paths replaced, but the diagnostics payload
itself can include the local data directory and other local paths. Nothing is
uploaded.
