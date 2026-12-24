# Background service

The service runs scheduled scans that only report, and the few operations
that need elevated rights. It listens on a local socket (Unix) or a named
pipe (Windows), never on a network port.

## Protocol, version 1

One JSON message per frame. A frame is a 4-byte big-endian length, then
that many bytes, at most 64 KB. A longer frame is refused before its body
is read and the connection ends.

Request: `{"v": 1, "id": <number>, "request": {"type": ...}}`. Any unknown
field makes the message malformed. No request has a field for a path.

| Request | Fields | Reply |
|---|---|---|
| `hello` | | `welcome`: version, and whether this is a development build |
| `plan` | `rules`: 1 to 256 rule ids | `planned`: plan id, expiry, items (id, rule, bytes, path to show, restorable) |
| `select` | `plan`, `items` | `token`: lets this selection run once |
| `execute` | `plan`, `token`, `items`, `simulate` | `done`: one result per item |
| `report` | | `report`: when the last scheduled scan ran, items and bytes found |
| `task` | `task`, `simulate` | `task-done`: what would run, or what the program printed |

Refusals: `unauthorized`, `malformed`, `version`, `too-large`, `too-fast`
(more than 30 requests in 10 seconds; the connection ends), `out-of-scope`
(a rule the service does not run), `unknown-plan` (plans belong to one
connection; at most 4 are held), `token` (empty selection, unknown item,
expired, already used, or not issued by this service), `failed`.

## The program

- `arkwren-service serve` listens on the socket and answers one client
  after the other. A client silent for 30 seconds is dropped. Published
  build: `/var/run/com.soflution.arkwren.sock`, open to local users, each
  judged by its signature. Development build: `service.sock` in the
  person's data folder, owner only.
- `arkwren-service scan` is the scheduled scan. It runs as the person,
  inventories the same reviewable items as the app and never moves files.
  The latest report replaces `scheduled-report.json` atomically in the
  local data folder. It includes the date, totals, rule groups, paths and
  sizes. On Unix the report is created with owner-only permissions.
  It stores no file contents, selections or action tokens. Older reports
  without details still show their summary. Only a live plan can authorize
  a preview and subsequent confirmed move to Trash.
- Tasks (closed list): `dns-flush` on macOS, `/usr/bin/dscacheutil
  -flushcache`. No cleaning rule needs elevated rights today, so the
  published service's rule list is empty.
- `arkwren service status` says whether the service answers and shows the
  last scheduled scan. Without the service everything else works; only
  the tasks that need administrator rights are unavailable, and the
  program says so.

## What the service will not do

- Take a path from a client. It builds the plan itself from rule ids, and
  every check of the cleaning door is replayed when a selection runs.
- Run a rule outside its own list.
- Delete for good or seal a threat: both stay in the person's session.
- Act after a scheduled scan. A scheduled scan reports.

## Who it accepts

The transport fills the client's identity from what the kernel and the
system say of the connection, never from what the client sends.

- macOS (done): the kernel gives the user and an audit token for the
  connection; the system checks, on the program that token names, the
  requirement "Apple's chain, team `TB8CC687M3`, identifier
  `com.soflution.arkwren`". A process number is never used.
- Windows (not written yet): a valid signature of the expected publisher;
  a remote client of the named pipe is refused.
- Linux (not written yet): a local user that polkit authorized for the
  service's action. Until then no identity is established there, so the
  service refuses every client.
- Development build only (`dev` feature, never in a published build): an
  unsigned client of the same user, without elevated rights.

An identity the transport could not establish is a refusal.
