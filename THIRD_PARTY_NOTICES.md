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

## Compiled dependencies, not copied

- winapi-util 0.1.11, license Unlicense OR MIT. Reads a Windows file identity
  (volume serial and file index) without `unsafe` in this project's code.
  The `windows` crate's file functions are not called.
- jsonschema 0.65.0, license MIT. Used by `xtask` to check rule files against
  `rules/schema/rule.schema.json`. Default features are off, so it does not
  fetch schemas over the network.
- blake3 1.8.9, license CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception.
  Plan digest and confirmation token.
- getrandom 0.4.4, license MIT OR Apache-2.0. Random key for a confirmation
  token. The interface never receives that key.

Other dependencies are downloaded from their registry and checked by
`cargo deny`. Mac Sai and YARA-X notices will be added only when their code
is actually reused.
