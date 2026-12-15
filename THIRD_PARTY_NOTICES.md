# Third-party notices

## Kudu

Cleaning rules converted from Kudu, commit
`4fb0dbdc51f65362b966d327c781dd2a874e0f00`.
The rules are rewritten into this project's format. They stay candidates and
are not preselected. Kudu is MIT, copyright (c) 2026 Advent Development Inc.

```
MIT License

Copyright (c) 2026 Advent Development Inc

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## dua-core

`vendor/dua-core`: dua-core 7.1.0, the folder walk of dua-cli
(https://github.com/Byron/dua-cli), copied unchanged from the crates.io
package (SHA-256 `1227a310f81624718853bf280d8ae8971bf0907e1114da61a6981914e07aba32`,
the checksum of the crates.io index). `cargo xtask check-vendor` refuses any
change to the copy. Used to measure the space a folder takes. MIT License,
copyright (c) 2019 Sebastian Thiel.

```
MIT License

Copyright (c) 2019 Sebastian Thiel

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Compiled dependencies, not copied

- starship-battery 0.12.0 (license ISC) and uom 0.38.0 (license MIT OR
  Apache-2.0): battery charge, health and cycle count for `status`. sysinfo
  0.40.5 (license MIT) also gives disks, network, sensors and graphics card.
- blake3 1.8.9 with its `pure` feature, and rayon-core 1.13.0 (license MIT OR
  Apache-2.0). File fingerprints are computed by the Rust code of BLAKE3,
  spread over the cores, so no C or assembly is compiled for them.
- winapi-util 0.1.11, license Unlicense OR MIT. Reads a Windows file identity
  (volume serial and file index) through a safe function. The `windows` crate
  is not a direct dependency.
- windows-sys 0.101.0, license MIT OR Apache-2.0. Used only in the
  `platform` crate, the only one allowed to contain `unsafe`.
  `NtSetInformationFile` with `FileRenameInformation` renames an already
  opened file into an already opened directory handle and does not replace an
  existing name. `SetEntriesInAclW` and `SetNamedSecurityInfoW` leave only the
  current user on the access list of the receipt key and of the vault and
  trash folders, without starting PowerShell.
- rustix 1.1.6, license Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT.
  Unix move: open a directory without following links, then `renameat`.
- objc2 0.6.5 and objc2-foundation 0.3.2, license MIT. macOS system trash.
  The call returns the destination URL, which is checked before the plan
  continues.
- crossbeam 0.8.5 (with crossbeam-channel, crossbeam-deque, crossbeam-epoch,
  crossbeam-queue and crossbeam-utils), license MIT OR Apache-2.0. Thread
  pool of the vendored dua-core walk.
- sysinfo 0.40.5, license MIT, with only its `system` feature. Lists the
  running processes so that the files of an open app are kept.
- clap 4.6.10 (with clap_derive), license MIT OR Apache-2.0. Reads the
  command line of the `arkwren` program and prints its help.
- clap_complete 4.6.12, license MIT OR Apache-2.0. Writes the shell
  completion scripts of the `completions` command. Copyright the clap
  contributors. <https://github.com/clap-rs/clap>
- gpui 0.3.0 and gpui_platform 0.3.0 (with their own `gpui_*` crates),
  license Apache-2.0. Draw the window of the application and report it to
  screen readers. Copyright Zed Industries, Inc.
  <https://github.com/zed-industries/gpui>
- nix 0.32.0, license MIT, with only its `socket` feature (macOS). Asks the
  kernel who is at the other end of the service's local socket.
  <https://github.com/nix-rust/nix>
- security-framework 3.7.0 and core-foundation 0.10.1, license MIT OR
  Apache-2.0 (macOS). Ask the system to check the code signature of the
  program connected to the service.
  <https://github.com/kornelski/rust-security-framework>
  <https://github.com/servo/core-foundation-rs>
- ctrlc 3.5.4, license MIT OR Apache-2.0. Catches Ctrl+C so that a clean
  finishes the item in progress, records it, and stops before the next one.
- serde_json 1.0.157, license MIT OR Apache-2.0. Prints the `--json` output
  of the command line (already used by `base`).
- trash 5.4.0, license MIT. Windows recycle bin. The call takes a path.
  The handle rename above is used for the vault and for restore, not for
  this bin.
- jiff 1.1.1, license Unlicense OR MIT. Linux only: writes the deletion date
  of a trashed item in local time, as the freedesktop.org trash
  specification asks.
- plist 1.10.5, license MIT, without default features. Reads the
  `Info.plist` of an installed app (identifier, program name, version).
  With it: quick-xml 0.42.0 (MIT), time 0.3.55 and time-core 0.1.9,
  deranged 0.5.9, num-conv 0.2.2, powerfmt 0.2.1, base64 0.23.1,
  indexmap 2.14.2, hashbrown 0.17.2 and equivalent 1.0.3 (all MIT OR
  Apache-2.0).
- zip 9.9.0 (MIT), without default features, with the pure-Rust deflate
  of flate2 only; tar 0.4.46 (MIT OR Apache-2.0), without default
  features; flate2 1.1.11 (MIT OR Apache-2.0) with miniz_oxide. Read the
  inside of archives in memory for the malware scan.
- sha2 0.11.3 (MIT OR Apache-2.0). SHA-256 of scanned files, for the
  verdict cache and the list of files known as safe.
- ed25519-dalek 3.0.0 (BSD-3-Clause), with curve25519-dalek and ed25519.
  Checks the signature of the rule pack.
- chacha20poly1305 0.11.0 (Apache-2.0 OR MIT), without default features,
  with aead, chacha20, poly1305 and cipher from the same RustCrypto
  project. Seals quarantined files (XChaCha20-Poly1305).
- keyring 4.2.0 (MIT OR Apache-2.0) with keyring-core and its native
  stores: apple-native-keyring-store (macOS Keychain Services),
  windows-native-keyring-store (Credential Manager) and
  zbus-secret-service-keyring-store with zbus (Linux Secret Service), all
  MIT OR Apache-2.0. Keeps the quarantine key in the system keychain.
- icu_normalizer 2.4.0, license Unicode-3.0. Compares file names on macOS
  as the file system does: a name written precomposed or decomposed is the
  same entry. Exclusions use the same comparison on every system.
- junction 2.1.0, license MIT. Test-only. Creates a Windows directory
  junction so the rename tests can check that the target is not followed.
- jsonschema 0.65.0, license MIT. Used by `xtask` to check rule files against
  `rules/schema/rule.schema.json`. Default features are off, so it does not
  fetch schemas over the network.
- blake3 1.8.9, license CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception.
  Plan digest and confirmation token.
- getrandom 0.4.4, license MIT OR Apache-2.0. Random key for a confirmation
  token. The interface never receives that key.

## YARA-X

`vendor/yara-x`, `vendor/yara-x-macros` and `vendor/yara-x-parser`: YARA-X
1.25.0, copied unchanged from crates.io and checked by their `.blake3`
manifests. The malware scanning engine of `crates/security`, built with its
default modules and without generated protobuf code. A weekly workflow
reports newer versions without updating.

```
Copyright (c) 2024. The YARA-X Authors. All Rights Reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software without
   specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS “AS IS” AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (
INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS
OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE,
EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

YARA-X brings its own dependencies from crates.io (among them wasmtime,
Apache-2.0 WITH LLVM-exception), all checked by `cargo deny`.

Other dependencies are downloaded from their registry and checked by
`cargo deny`. The Mac Sai notice will be added only when its code is
actually reused.

## macOS desktop integration and updates

- tray-icon 0.27.0 and muda 0.22.2, MIT, Tauri Programme within The Commons
  Conservancy. Native status item and menu events.
- resvg 0.49.0, MIT, resvg authors. Rendering the project's own menu icon.
- objc2 0.6.5, objc2-foundation 0.3.2 and objc2-core-services 0.3.2,
  MIT, objc2 contributors. AppKit termination requests and Apple events.
- semver 1.0.28, MIT, semver contributors. Release ordering.
- ed25519-dalek 3.0.0, BSD-3-Clause, dalek cryptography contributors.
  Application manifest verification.
- flate2 1.1.11 and tar 0.4.46, MIT, Rust project contributors.
  Bounded extraction of verified application files.
- rustix 1.1.6, MIT, rustix contributors. Atomic application exchange.
- blake3 1.8.9, CC0-1.0, BLAKE3 authors. Application archive digest.

## Optional desktop detection rules

The Mac build with a pinned main pack includes compiled detection rules from
[ReversingLabs](https://github.com/reversinglabs/reversinglabs-yara-rules/tree/e0a0be54aa1e11ccfd6854e4f19e9476f328fd84)
and [signature-base](https://github.com/Neo23x0/signature-base/tree/a64d7083c60480dac8771b5b8ed3f156c193d93c).
The included rules are selected and compiled by Arkwren. The per-rule names,
source files, authors where supplied, and licenses are listed in
`Licenses/main.licences.json` in the bundle. The bundle includes the upstream MIT
and Detection Rule License 1.1 texts. Entries marked CC-BY-4.0 are distributed
under [Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/).
The community and Elastic packs are not included.

### objc2-app-kit 0.3.2

macOS application lifecycle and menu bar positioning bindings used by the memory review and the status panel. Copyright the
objc2 contributors. [Source and MIT license](https://github.com/madsmtm/objc2).

## Téléchargement facultatif des règles

- ureq 3.6.0 (MIT ou Apache-2.0), client HTTPS.
- rustls-rustcrypto 0.1.0-pre.0 (MIT ou Apache-2.0), fournisseur cryptographique de rustls 0.23.48 (Apache-2.0, ISC ou MIT).
