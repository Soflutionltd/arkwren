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

Refusals: `unauthorized`, `malformed`, `version`, `too-large`, `too-fast`
(more than 30 requests in 10 seconds; the connection ends), `out-of-scope`
(a rule the service does not run), `unknown-plan` (plans belong to one
connection; at most 4 are held), `token` (empty selection, unknown item,
expired, already used, or not issued by this service), `failed`.

## What the service will not do

- Take a path from a client. It builds the plan itself from rule ids, and
  every check of the cleaning door is replayed when a selection runs.
- Run a rule outside its own list.
- Delete for good or seal a threat: both stay in the person's session.
- Act after a scheduled scan. A scheduled scan reports.

## Who it accepts

The transport fills the client's identity from what the kernel and the
system say of the connection, never from what the client sends.

- macOS and Windows: a client whose program carries a valid signature of
  the expected team, under an expected identifier. A remote client of a
  named pipe is refused.
- Linux: a local user that polkit authorized for the service's action.
- Development build only (`dev` feature, never in a published build): an
  unsigned client of the same user, without elevated rights.

An identity the transport could not establish is a refusal.
