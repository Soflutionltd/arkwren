# The `arkwren` command line

```
arkwren scan    [--rule RULE]... [--vault]
arkwren clean   [--rule RULE]... [--item ITEM]... [--all] [--vault]
                [--apply [--plan PLAN [--yes]]]
arkwren restore ITEM [--origin PATH --destination PATH]
arkwren history [--limit N]
arkwren size    PATH [--top N] [--files N] [--old DAYS] [--save]
arkwren duplicates PATH... [--min-size BYTES] [--groups N]
                [--keep newest|oldest [--apply [--plan PLAN [--yes]]]]
arkwren sweep   artifacts|installers|trash|traces [PATH]... [--item ITEM]... [--all]
                [--apply [--plan PLAN [--yes]]] [--for-good]
arkwren apps    list [--unused DAYS]
arkwren apps    remove|reset APP [selection]
arkwren apps    leftovers BUNDLE_ID [--name NAME] [selection]
arkwren apps    orphans [selection]
arkwren startup list | disable [selection]
arkwren processes list [--limit N] | end PID --started TIME [--yes]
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

- `--files N` lists the N largest files; a file with several links is listed
  once.
- `--old DAYS` lists the largest files not modified for DAYS days (`--top`
  of them).
- `--save` writes the map of folder totals (no file names) to the data
  folder, `indexes/<blake3 of the path>.json`, keeps the one it replaces as
  `.previous.json`, and prints the folders whose size changed since then,
  largest change first. A folder inside one that appeared or vanished is not
  listed again.

## Identical files

`duplicates` compares files by size, then by the BLAKE3 hash of their first
64 KiB, then by the hash of their whole content. A second hard link to a file
is another name of the same file, never a copy. Files not downloaded from a
cloud drive are not opened. Without `--keep`, nothing is touched.

`--keep newest` or `--keep oldest` selects every copy but one in each group
and simulates; `--apply` then works like `clean --apply`. A plan never lets
every copy of a group be selected. Right before moving a copy, its content is
hashed again, and another copy outside the selection must still hold the same
bytes; if not, the copy is kept (`no-copy-left`). Copies inside `.git`, in an
excluded folder or in a sensitive place stay as copies and are never
selected.

## Build folders, installers, trash

`sweep` lists and selects nothing by default; pick with `--item` or `--all`,
then it simulates, and `--apply` works like `clean --apply`.

- `artifacts PATH...`: build folders next to their project file (`target`
  beside `Cargo.toml`, `node_modules` beside `package.json`, and others), or
  any folder carrying a `CACHEDIR.TAG`. A folder is never listed when its git
  repository tracks anything inside it, or when the repository index cannot
  be read (the index is read directly, versions 2 to 4; a split index counts
  as unreadable). Hidden folders and `Library`, `AppData`, `Applications` at
  the top are not searched.
- `installers [PATH...]`: disk images, packages and setup programs directly
  in the folders given, `Downloads` and `Desktop` by default.
- `traces`: browser history files in each profile of Chrome, Chromium, Edge,
  Brave and Vivaldi (history, visited links, top sites, shortcuts, predictor)
  and Firefox form history. Cookies, saved passwords, card data, bookmarks
  and sessions are never listed. Each needs its browser closed; a Firefox
  form history with a `-wal` file beside it is skipped.
- `trash`: the items in the trash (macOS, Linux). They are deleted for good:
  `--apply` also needs `--for-good`. On Windows the recycle bin is left to the
  system.

## Apps (macOS)

`selection` is `--item`, `--all`, `--apply`, `--plan`, `--yes`, as for
`sweep`. Elsewhere, `apps` is refused: the system's own uninstaller is used.

- `list`: the apps in `/Applications`, `~/Applications`,
  `/Applications/Utilities` and `/System/Applications`, with version,
  identifier and the last opening Spotlight recorded. `--unused DAYS` keeps
  the apps, not Apple's, known to be unopened for that long.
- `remove APP`: the bundle, by name or identifier, to the trash. Only a
  bundle directly in `/Applications` or `~/Applications`, never an Apple
  app, and the app must be closed.
- `leftovers BUNDLE_ID`: once the app is proven gone (no installed app with
  this identifier or of the same maker, and Spotlight knows none), its files
  in `~/Library` by exact identifier, selected; with `--name`, folders named
  after the app, marked uncertain and not selected. If Spotlight cannot
  answer, nothing is proposed.
- `orphans`: identifiers in `~/Library` that no installed app has and
  Spotlight does not know. None is selected: an app kept on another disk can
  escape both tests.
- `reset APP`: the files of an installed app by its identifier, the app
  closed first.

## Startup and processes

- `startup list`: macOS launch agents (`~/Library/LaunchAgents`, and
  `/Library/LaunchAgents` and `/Library/LaunchDaemons`, listed only), Linux
  `~/.config/autostart` entries, the Windows Startup folder. An item whose
  program is an absolute path that no longer exists is marked broken.
- `startup disable`: moves your own items to the vault, so they no longer
  start at the next session; restore them from the history. Broken items
  are selected. An agent already running keeps running until you log out.
- `processes list`: the busiest processes, with their start time.
- `processes end PID --started TIME`: asks one of your processes to stop
  (SIGTERM), only if that number still names the process started at TIME,
  and never a protected one (the system's session and desktop, this
  program). Without `--yes` it only shows what it would do. Not available on
  Windows yet.

Not done, on purpose: flushing the DNS cache needs administrator rights
(left to the privileged service), and compacting app databases is left to
the apps, which do it themselves.

## Status

- `status`: processor (all cores and each core, load), graphics card,
  memory and swap, disks, network rates, the hottest sensor, battery
  (charge, health, cycles) and the five busiest processes, with a health
  score out of 100 and each reason that lowered it. Read only.
- `status --watch SECONDS [--count N]`: the same, again every few seconds
  until Ctrl-C; with `--json`, one JSON object per reading.

## Finder metadata on an external disk

- `sweep finder-metadata /Volumes/NAME [--apply ...]`: `.DS_Store` files,
  and `._name` files whose `name` is gone, on one external disk. A `._`
  file whose companion is there holds its tags and is kept. The startup
  disk, anything not mounted directly under `/Volumes` and network disks
  (`smbfs`, `afpfs`, `nfs`, `webdav`, `cifs`, `ftp`) are refused. The
  system folders at the top of the volume are skipped. Same preview,
  selection and trash as every sweep.

## Intel part of apps (Apple Silicon)

- `apps intel`: the apps whose universal files still carry an Intel part,
  and the room it takes. Reads only the file headers.
- `apps intel APP [--apply] [--yes]`: removes the Intel part from one app.
  Apple apps, App Store apps, apps outside `/Applications` or
  `~/Applications`, open apps and apps whose signature does not check out
  are refused. A copy is made beside the app with `ditto`, thinned with
  `lipo -remove x86_64`, and must pass `codesign --verify --deep --strict`
  (and Gatekeeper, when the original passes it). Only then does the
  original go to the trash and the copy take its place. Simulated unless
  `--apply`.

## Uninstall and completion

- `uninstall [--apply] [--yes]`: removes the tool's own settings,
  exclusions, saved disk maps, rule packs and list of seen startup items,
  for good. Kept: the journal, the vault and folder trash (files that can
  still be restored), the quarantine, the copies taken before a
  maintenance task, and the log of changed settings. The program file
  itself stays; its path is shown. Simulated unless `--apply`.
- `completions bash|zsh|fish|powershell|elvish`: prints the completion
  script for that shell.

## Maintenance

- `maintenance list`: the tasks this system has. macOS: `quicklook-cache`
  (`qlmanage -r cache`), `dns-flush` (needs administrator rights, left to
  the service), `compact-mail`, `compact-safari`, `compact-messages`,
  `preferences-check`, `login-items-check`, `spotlight-status`,
  `verify-disk`. Windows: `dns-flush` (`ipconfig /flushdns`),
  `login-items-check`. Linux: `dns-flush` (`resolvectl flush-caches`),
  `login-items-check`.
- `maintenance run TASK [--apply] [--yes]`: a report only reads. A task
  that changes something shows what it would do unless `--apply`, and asks
  for a code unless `--yes`. A compaction needs the app closed and the
  database passing SQLite's `quick_check`; a copy of the database and its
  journal files goes to `maintenance-backups` in the data folder first, and
  is put back if the check fails after.
- `homebrew-cleanup` (macOS): previews with `brew cleanup --dry-run`, then
  runs `brew cleanup`. `simulators-unavailable`: previews with
  `xcrun simctl list devices unavailable`, then runs
  `xcrun simctl delete unavailable`, Simulator closed.
  `time-machine-status`: whether a backup runs, and the local snapshots of
  the startup disk, for information only.
- Old window states and thumbnail caches are cleaning rules
  (`darwin.system.7`, `darwin.system.5`, `linux.system.3`,
  `win32.system.6`), with the usual preview and trash.

## Security

- `security pack install FILE`: checks the pack's signature and hash, refuses
  a pack older than the one in use, and keeps the previous one.
  `security pack status` shows the pack in use; `security pack rollback`
  goes back to the previous one, still checked.
- `security scan PATH...`: reads the files with the rule pack. A file that
  is too large, unreadable, encrypted or timed out is listed as not
  scanned, never as clean. Flagged files are shown as a plan, like
  cleaning: with `--item` or `--all` it simulates, with `--apply` (and the
  confirmation code, or `--plan` and `--yes`) each one is sealed into the
  encrypted quarantine, never deleted. The quarantine key is made on first
  use and kept in the system keychain. `restore ITEM` brings a quarantined
  file back with that key, never over an existing file.
- `security startup`: everything that starts on its own, with the clues
  that call for a closer look (no or broken signature, injected libraries,
  temporary or hidden places, missing program, new since the last check).
  Nothing is changed.
- `security extensions`: browser extensions per profile (Chrome, Brave,
  Edge, Chromium, Vivaldi, Opera, Firefox) and the permissions that reach
  far. Nothing is changed.
- `security permissions` (macOS): what apps were allowed or refused
  (camera, microphone, full disk access, screen recording, keyboard and the
  rest), read from the consent databases with `sqlite3 -readonly`. Reading
  them needs full disk access; a database that cannot be read is listed as
  such. Nothing is changed.
- `security privacy list|change|history|undo ID` (Linux, GNOME): four
  privacy settings of `org.gnome.desktop.privacy` (recent files, app usage,
  install statistics, problem reports). `change` only shows what would
  change unless `--apply` is given, and asks for a code unless `--yes`.
  Each change logs the value before; `undo` sets it back only when the
  setting still has the value this tool gave it. Apple and Microsoft
  document their privacy switches for administrators only, so nothing is
  offered on macOS or Windows.
- `security defender FILE` (Windows): Microsoft Defender's opinion on one
  file, without letting it act. Its answer "threat or scan error" is shown
  as such: Defender does not tell the two apart.

No detection rate is given: it has not been measured.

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
  `allocated`, `files`), `largestFiles` and `oldFiles` (each with `path`,
  `allocated`, `modified` in Unix seconds or null), `changes` (null without
  `--save` or a previous map; else `since` and `folders`, each with `path`
  under the measured folder, `before` and `after`).
- `duplicates`: `interrupted`, `filesSeen`, `unreadable`, `cloudOnly`,
  `reclaimable`, `groups` (largest saving first, each with `hash`, `size`,
  `reclaimable`, `files`, each with `path`, `item` or null when it cannot be
  selected, `modified`, `links`, `keep`), `action` (null without `--keep`,
  else the `clean` object).
- `sweep`: `interrupted`, `planId`, `totalBytes`, `candidates` (as for
  `scan`), `action` (null when nothing is selected, else the `clean` object).
- `apps list`: `apps` (each with `name`, `path`, `bundleId`, `version`,
  `apple`, `lastUsed` in Unix seconds or null). The other `apps` commands
  answer like `sweep`.
- `startup list`: `items` (each with `name`, `path`, `program`, `broken`,
  `own`, `disabled`). `startup disable` answers like `sweep`.
- `processes list`: `processes` (each with `pid`, `name`, `started`, `cpu`,
  `memory`, `own`, `protected`). `processes end`: `pid`, `name`, `ended`.
- `rules list`: `rules` (each with `id`, `name`, `platform`, `category`,
  `status`). `rules show`: `rule` (the full rule) and `name`.
- `config show`: `settings`, `settingsFile`, `dataDir`. `config set`: `key`,
  `value`.

A field is only added in version 1. Removing a field or changing its meaning
raises the version.

## Scheduled scan

`arkwren config set scan-schedule off|daily|weekly|monthly` turns the
scheduled scan on or off. On macOS it writes a launch agent in
`~/Library/LaunchAgents` and loads it; the scan then runs at 12:30 every
day, every Monday, or on the first of each month, or when the computer
wakes after a missed time. The choice is saved only once the system
accepted it. The scan counts what could be cleaned, searches Downloads and
Desktop for malware when a rule pack is installed, saves a report, and
removes nothing. Windows and Linux: refused for now, with the reason.
