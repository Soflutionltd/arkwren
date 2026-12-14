# The `arkwren` command line

```
arkwren scan    [--rule RULE]... [--vault]
arkwren clean   [--rule RULE]... [--item ITEM]... [--all] [--vault]
                [--apply [--plan PLAN [--yes]]]
arkwren restore ITEM [--origin PATH --destination PATH]
arkwren history [--limit N]
arkwren size    PATH [--top N]
arkwren rules   list [--all-systems] | show RULE
arkwren config  show | set KEY VALUE
```

Every command accepts `--json` and `--lang fr|en`.

## Language

`--lang`, then the `language` setting, then `LC_ALL`, `LC_MESSAGES` and
`LANG` (French when the first one set starts with `fr`, English otherwise).

## Cleaning is shown, then confirmed

- `scan` lists what can be cleaned and the plan fingerprint. Nothing is
  touched.
- `clean` without `--apply` simulates: it prints what would move and moves
  nothing.
- `clean --apply` in a terminal prints every selected item (code, size,
  rule, path), the count, size and destination, then asks for the first six characters of the plan fingerprint. Any other
  answer, an empty line or a closed input cancels.
- Without a terminal, `clean --apply` needs `--plan` with at least the first
  12 characters of a fingerprint shown by `scan`, and `--yes`. The program
  scans again: if anything changed (an item, its size, date, identity,
  rule data, destination or the `trash` setting), the clean is refused and
  nothing moves.
- With no `--item`, `--rule` or `--all`, only suggested items are taken.
  Items run by a separate tool (Docker, package managers) are never taken by
  `clean`.
- Items go to the trash, or to the vault with `--vault` or the `disposal`
  setting. Permanent deletion is not offered by the command line.
- Items of rules that need an app closed are kept until the program can tell
  whether the app is open.
- Ctrl+C finishes and records the item in progress, then stops. The other
  items are not touched.

An item is named by the start of its code (at least 8 characters), shown in
the `ITEM` column of `scan` and as `item` in JSON. The code stays the same
from one scan to the next for the same rule and path. `restore` and `history`
use the receipt id of each action instead.

## Measuring a folder

`size PATH` prints the space the folder takes, as `du` counts it (allocated
bytes), then its largest subfolders (`--top`, 10 by default). It only reads:
no setting, journal or file is written. Symbolic links are not followed, a
file with several hard links counts once, and a folder on another disk is
named but not entered. APFS clones are counted in full and reported, since
part of their space may be shared. Ctrl+C stops the measure (exit code 130).

## Settings

| Key              | Values                  | Default |
| ---------------- | ----------------------- | ------- |
| `language`       | `auto`, `fr`, `en`      | `auto`  |
| `disposal`       | `trash`, `vault`        | `trash` |
| `trash`          | `system`, `folder`      | `system`|
| `retention-days` | 1 to 3650               | 30      |

`trash = folder` uses the program's own trash folder instead of the system
trash.

## Exit codes

| Code | Meaning                                                         |
| ---- | --------------------------------------------------------------- |
| 0    | Done.                                                           |
| 1    | Error (unreadable file, journal, restore that failed, or a clean stopped by an item that could not be finished). |
| 2    | Usage error (unknown command, option, rule, item or setting).   |
| 3    | Refused: cancelled, no confirmation, plan changed, would overwrite. |
| 4    | Partial: some items were kept (in a simulation: would be kept). |
| 130  | Interrupted by Ctrl+C.                                          |

## JSON (format version 1)

With `--json`, the program prints one JSON object on standard output and
nothing else there. The confirmation question, if any, goes to standard
error. Every object has:

```json
{ "formatVersion": 1, "command": "scan", "ok": true }
```

On failure, `ok` is `false` and `error` holds `kind` (`error`, `usage` or
`refused`) and `message`. Usage errors found by the argument parser are
printed as text, not JSON.

Fields by command:

- `scan`: `planId`, `expiresAt` (Unix seconds), `totalBytes`, `candidates`
  (each with `item`, `rule`, `ruleName`, `path` or `tool`, `bytes`,
  `directory`, `suggested`, `risk`, `category`, `disposal`,
  `requiresClosed`).
- `clean`: `planId`, `destination`, `interrupted`, `stopped`, `entries`
  (each with `id`, `rule`, `ruleName`, `path`, `bytes`, `result`, `reason`,
  `destination`). `result` is `simulated`, `moved`, `kept` or `aborted`.
- `restore`: `id`, `path`, `result`, `reason`.
- `history`: `entries` (each with `at`, `id`, `rule`, `path`, `bytes`,
  `disposal`, `result`, `reason`, `destination`). Simulations leave no line.
- `size`: `interrupted`, `path`, `allocated`, `files`, `folders`,
  `looseFiles`, `hardLinks`, `clones`, `cloneBytes`, `unreadable`,
  `otherDevices`, `subfolders` (every one, largest first, each with `path`,
  `allocated`, `files`).
- `rules list`: `rules` (each with `id`, `name`, `platform`, `category`,
  `status`). `rules show`: `rule` (the full rule) and `name`.
- `config show`: `settings`, `settingsFile`, `dataDir`. `config set`: `key`,
  `value`.

A field is only added in version 1. Removing a field or changing its meaning
raises the version.
