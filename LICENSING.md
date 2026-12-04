# Licensing

RT-Math uses different licenses for different parts of the repository.
Every source file declares its license with an `SPDX-License-Identifier`
header, and the full license texts live in [`LICENSES/`](LICENSES/).

| Part | License | Why |
|---|---|---|
| Engine crates (`crates/*`, `apps/*`), except `rtm-plugin-api` | [MPL-2.0](LICENSES/MPL-2.0.txt) | Improvements to the engine stay open; anyone may still build on it. |
| `crates/rtm-plugin-api` | [MIT](LICENSES/MIT.txt) OR [Apache-2.0](LICENSES/Apache-2.0.txt) | Plugins can be released under any license, including closed ones. |
| Bundled packages (`stdlib/`) and methods (`methods/`), including their `README.md` files | [MPL-2.0](LICENSES/MPL-2.0.txt) | A modified built-in method stays open when redistributed. |
| Documentation prose (`docs/`) | [CC-BY-4.0](LICENSES/CC-BY-4.0.txt) | Reusable in lectures, theses and translations with attribution. |
| Code examples inside `docs/` | [MIT-0](LICENSES/MIT-0.txt) | Copy-paste into your own work with no conditions at all. |

## What this means in practice

- **Using RT-Math** (running it, writing notebooks, publishing results):
  no obligations. Your calculations and results are yours.
- **Modifying engine source files and distributing the result:** the modified
  MPL-2.0 files must remain available under MPL-2.0. Your own new files may use
  any license.
- **Writing a plugin or built-in extension:** depend only on `rtm-plugin-api`
  and you may choose any license for it.
- **Writing a package or method:** choose any license and declare it in the
  manifest (`license = "<SPDX expression>"`). Third-party methods are not
  required to be MPL-2.0. Copying an MPL-2.0 method (such as a bundled one)
  and modifying it keeps your copy MPL-2.0.

## Rules for contributors

1. `rtm-plugin-api` must **never** depend on, or contain code copied from, an
   MPL-2.0 crate. The engine depends on the API, never the reverse.
2. New source files start with the SPDX header for the part they belong to:
   ```rust
   // SPDX-License-Identifier: MPL-2.0
   ```
   (Engine files also carry the MPL-2.0 Exhibit A notice; copy it from any
   existing file.)
3. Every artifact manifest (methods, results, packages, plugins and types
   defined by plugins, built-in extensions or official modules) must have a `license` field with a valid SPDX
   expression. The registry rejects manifests without one.
4. New dependencies must be license-compatible with MPL-2.0 (and with MIT/Apache
   for `rtm-plugin-api`). LGPL libraries such as GMP/MPFR/FLINT may only be
   used behind optional, off-by-default Cargo features.

## Contributions

Contributions are accepted under the license of the files they touch, certified
with the Developer Certificate of Origin. See [CONTRIBUTING.md](CONTRIBUTING.md).

*This file is an explanation, not legal advice. The license texts in
`LICENSES/` are authoritative.*
