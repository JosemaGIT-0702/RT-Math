# RFC 0006: Project manifest, lockfile, packages and plugins

- **Status:** Accepted (2026-12-04)
- **Created:** 2026-12-04
- **Affects:** `rtm-artifacts`, `rtm-eval`, `rtm-plugin-api`, `apps/rt-math`

## Summary

A project is a directory with an **`rtm.toml`** manifest and an **`rtm.lock`**
lockfile. The manifest states what the project needs: registries, packages,
plugins, built-in extensions, methods, results and other artifacts. The
lockfile records exactly what the project resolved to, including the engine
build.
**Packages** and **plugins** become core artifact types (`Package`, `Plugin`),
so they get registries, signing, locking and yanking like methods and results.
Rust code that a user compiles into the RT-Math binary is no longer called a
plugin: it is a **built-in extension** (the engine's own crates are official
modules, see "Engine modules"). It is never loaded, cannot be pinned per project, and
the lockfile checks it.

## Motivation

RFCs 0002–0005 rely on a project manifest and a lockfile without defining
them. `Needs` resolves "through `rtm.toml` and a lockfile" (RFC 0002),
registry aliases and patches are declared in `rtm.toml` (RFC 0003), and the
RFC 0005 error message tells users to pin a plugin version there. Packages and
plugins are distributed through registries, but neither was an artifact type.
And the reproducibility promise ("same lockfile and engine, same result") needs
the lockfile to record the engine build, which it did not.

## Design

### Three kinds of extension

*(Decided 2026-12-04.)*

| | **Package** | **Plugin** | **Built-in extension** |
|---|---|---|---|
| Written in | RT-Math | Rust, compiled to a WASM component | Rust |
| Comes from | a registry, the project or the user directory | a registry, the project or the user directory | the RT-Math binary itself |
| Per project | registry versions required in `rtm.toml` and pinned in `rtm.lock`; local ones need no entry | the same | cannot be pinned; checked against the lockfile |
| Runs | in the evaluator, with capabilities | in the WASM sandbox | natively, fully trusted |
| Can define artifact types | no (RFC 0005) | yes | yes |
| Artifact type | `Package` | `Plugin` | none; recorded in the lockfile's `[engine]` table |

A project loads **one version of each plugin** (RFC 0005, resolved Q8), and
in fact **one version of every artifact**: each name resolves to exactly one
version per project, as the context rules of packages and results require.
Incompatible requirements (one dependency needs `Combinatorics ^1`, another
`^2`) are a resolution error that names both requirers *(decided
2026-12-04)*.
Built-in extensions are Cargo crates compiled into the binary, the same way
the engine's own higher-level crates (`rtm-numeric`, later `rtm-hep`) are
built. Both plugins and built-in extensions use `rtm-plugin-api`.

### Project manifest (`rtm.toml`)

```toml
[project]
name    = "two-loop-dis"
version = "0.1.0"
rt-math = "^0.9"                          # engine versions the project supports

[registries.example-lab]                  # aliases used in qualified names (RFC 0003)
index = "https://methods.example.org/rtm"
keys  = ["<minisign public key>"]         # optional; pins the registry's keys

[dependencies.Package]
"core:hep/DiracAlgebra" = "^1.2"

[dependencies.Plugin]
"core:sugra/SugraPlugin" = "~1.4"

[dependencies.Method]
"example-lab:hep/SectorRule" = "^2.1"
"example-lab:numeric/GaussKronrodPatchSmith" = "^1"   # an installed patch, enabled below

[dependencies.Result]
"example-lab:qcd/SplittingFunctions" = "^3"

[dependencies."sugra.SUGRASolution"]
"core:sugra/AdS5xS5" = "^1"

[modules]                                 # engine modules this project needs (any origin)
lattice = "^1.2"

[defaults.Method]                         # resolves ambiguous short names (RFC 0003)
SectorRule = "example-lab:hep/SectorRule"

[patch.Method]                            # enables an installed patch (RFC 0003)
GaussKronrod = "GaussKronrodPatchSmith"
```

- Every per-type table is keyed by the **type id** without its version, in
  its original case (the registry index lowercases it, RFC 0005):
  `[dependencies.<type-id>]`,
  `[defaults.<type-id>]`, `[patch.<type-id>]`.
- In `[dependencies.<type-id>]`, keys are qualified names without a version
  and values are semver requirements. In `[defaults.<type-id>]` and
  `[patch.<type-id>]`, keys are short names; a default's value is a qualified
  name without a version, and a patch's value is the short name of a patch
  that is itself a dependency or local. `rtm add` writes dependency entries
  (see "Commands").
- Bundled artifacts and local ones (`./methods/`, `./results/`,
  `./packages/`, `./plugins/`, `./artifacts/<type-id>/`) need no entry. They
  are found by the resolution order of RFC 0003 and locked when used.
- The core registry always has the alias `core` and needs no `[registries]`
  entry.
- **Workspaces** (several projects sharing one lockfile) are not part of the
  first version (resolved Q5). The format must keep them possible: a later
  `[workspace]` table in a root `rtm.toml`, with `members = [...]` and one
  shared `rtm.lock`.

### Sessions outside a project

A session started in a directory without `rtm.toml` (e.g. a quick REPL
calculation) uses an **implicit user project** (resolved Q1): a personal
default project in its own subdirectory of the user data directory (e.g.
`<data dir>/default-project/`), with its own `rtm.toml` and `rtm.lock`, like
Julia's default environment. Its project-local `./methods/` is therefore
separate from the user methods directory `<data dir>/methods/`, so `path+`
and `user+` sources never point to the same place *(decided 2026-12-04)*.
`rtm add` run outside a project adds to it. Results saved from such a session therefore still get a complete
provenance.

### User configuration

Credentials and personal trust decisions (`allow_unsigned`) never go into
the project; pinned registry `keys` are shared project data in
`[registries]` (RFC 0003). Personal settings live in the user's
configuration file (platform config directory, e.g.
`~/.config/rtm/config.toml`), keyed by registry URL:

```toml
[credentials."https://methods.example.org/rtm"]
token = { env = "EXAMPLE_LAB_RTM_TOKEN" }      # sent as a Bearer token
# allow_unsigned = true                         # explicit opt-in (RFC 0003)
```

### Packages (core type `Package`)

```
packages/tensor-tools/
├─ package.toml     manifest (required)
├─ TensorTools.rtm  the package code (BeginPackage["TensorTools`"] …)
├─ methods/         methods the package ships (optional, RFC 0003)
├─ README.md        what it provides (required)
└─ tests.rtm        tests, marked quick or slow (required)
```

```toml
[package]
type    = "Package@1"
name    = "TensorTools"
version = "1.0.0"
summary = "Symbolic tensor contraction helpers."
license = "MIT"
authors = ["..."]
context = "TensorTools`"                  # the context Needs[...] refers to
entry   = "TensorTools.rtm"

[[package.dependencies]]
type    = "Package"
name    = "core:math/Combinatorics"
version = "^1"
```

- ``Needs["TensorTools`"]`` looks for the package that declares that
  `context` among the project's locked and local packages; RT-Math
  bundles no packages *(decided 2026-12-11, RFC 0007)*. Two packages that
  declare the same context are an error.
- **Contexts** (resolved Q3): a package owns exactly **one top-level
  context** and may define subcontexts under it (``TensorTools`Private` ``,
  ``TensorTools`Internal` ``). Defining symbols in any other context is an
  error. The top-level context may not be the name of a ``System` `` symbol,
  an owner of an engine or official-module interface, or a prefix of one
  of the project's plugins or an engine module, ignoring case; this is checked at project
  start (RFC 0003, "Runtime interfaces").
- **Capabilities** (resolved Q2): packages follow the method rules of
  RFC 0003. They declare capabilities in a `[capabilities]` table of
  `package.toml`, which are granted at install time, and undeclared I/O
  fails. Capabilities apply to the whole call stack. Local packages
  (`./packages/`, the user directory) are trusted like local methods. The
  user's own session code keeps full access.
- A package may ship methods and declare runtime interfaces (RFC 0003). Its
  methods come with it, resolve at the package's own level (RFC 0003,
  "Resolution order": project, user directory or installed) and are
  locked with an `in+Package/<Name>@<version>` source (RFC 0003, "Methods
  shipped inside other artifacts").

### Plugins (core type `Plugin`)

```
plugins/sugra/
├─ plugin.toml      manifest (required)
├─ plugin.wasm      the compiled WASM component
├─ README.md        what it provides (required)
└─ tests.rtm        tests, marked quick or slow (required)
```

```toml
[plugin]
type     = "Plugin@1"
name     = "SugraPlugin"                   # published name; its identity is the prefix
version  = "1.4.2"
summary  = "Supergravity solutions and Killing spinor tools."
license  = "Apache-2.0"
authors  = ["..."]
prefix   = "sugra"                        # type prefix, assigned by the core registry (RFC 0005)
types    = ["sugra.SUGRASolution@1"]      # artifact types it defines (@2 arrives in 1.5)
interfaces = ["Sugra/Killing@1"]          # compiled interfaces it defines; owner = capitalized prefix
source   = "https://example.org/sugra-plugin"   # link to the Rust source (required)

[capabilities]                            # what the plugin may do; default: nothing
filesystem = false
network    = false
```

- The `source` link is required, so a plugin stays human-readable like a
  `native` method (RFC 0003).
- A plugin's capabilities are declared in its `[capabilities]` table and
  enforced by the WASM sandbox, as granted at install time. **Local plugins** (`./plugins/`, the user directory) are
  trusted like local methods and packages: their declared capabilities are
  granted, with a notice on first use, and recorded in the lockfile. They
  still run in the sandbox *(decided 2026-12-04)*.
- `interfaces` lists the plugin's compiled interfaces, so package contexts
  can be checked against their owners at project start (RFC 0003, "Runtime
  interfaces").
- **Loading on first use** (resolved Q4). At project start RT-Math reads only
  the manifests of the project's plugins (pinned and local), so it knows which types, functions and
  prefixes each provides, and reports prefix clashes immediately. The WASM
  component is instantiated the first time something it provides is used.

### Built-in extensions

A built-in extension is a Rust crate compiled into the RT-Math binary. It may
add functions, methods with `kind = "native"`, compiled interfaces and
artifact types. Because it is part of the binary:

- it is always present in that build and is **never loaded** or unloaded;
- a project **cannot pin** its version. It states what it needs in
  `[modules]`, and a build that does not match gives an error such as
  *"this build lacks lattice 1.2; rebuild RT-Math with it, or use a release
  that includes it"* (RFC 0005, "Registries stay generic");
- it is listed with its version in the lockfile's `[engine]` table when the
  project used or requires it, and always in a
  session by `$EngineModules` (see "Engine modules").

**Names** (resolved Q6). Plugins and built-in extensions share **one
namespace of prefixes**, assigned by the core registry (RFC 0005, "Type
names"). A plugin's identity there is its `prefix` (`sugra`); its artifact
name (`SugraPlugin`) is only the name it is published under *(decided
2026-12-04)*. An extension's name is its prefix (`lattice.GaugeEnsemble`
from the `lattice` extension). A build that includes two extensions with the
same name fails to compile. The names of official modules (below) are
reserved in the same namespace.

### Engine modules

*(Decided 2026-12-04; resolves the former open question on extensions versus
engine modules.)* **Every RT-Math crate in a build is an engine module**: the
infrastructure crates (`rtm-core`, `rtm-eval`, `rtm-lang`, `rtm-num`,
`rtm-pattern`, `rtm-artifacts`, `rtm-plugin-api`), the higher-level crates
(`rtm-numeric`, `rtm-poly`, later `rtm-hep`, …), the application crate
(`rt-math`) and every built-in extension. Third-party Rust dependencies (e.g.
`dashu`) are not modules. Each module has an **origin**:

- **`"Official"`**: part of the released RT-Math engine;
- **`"Extension"`**: added to the build at compile time.

**Versions** *(decided 2026-12-04)*. Only the **core modules** (the
infrastructure crates `rtm-core`, `rtm-eval`, `rtm-lang`, `rtm-num`,
`rtm-pattern`, `rtm-artifacts` and the application crate `rt-math`) carry the
engine version. Every other module has its **own version line**:
`rtm-plugin-api`, the higher-level official modules (`rtm-numeric`,
`rtm-poly`, later `rtm-hep`) and every extension, which keeps its version
line if it later becomes official. `native` methods of a core module are
locked as `in+module/<name>@<engine version>` (RFC 0003, "Methods shipped
inside other artifacts") *(decided 2026-12-04)*.

`$EngineModules` lists every module of the running build:

```wolfram
$EngineModules
(* {<|"Name" -> "core",       "Crate" -> "rtm-core",       "Version" -> "0.9.0", "Origin" -> "Official"|>,
    <|"Name" -> "eval",       "Crate" -> "rtm-eval",       "Version" -> "0.9.0", "Origin" -> "Official"|>,
    <|"Name" -> "lang",       "Crate" -> "rtm-lang",       "Version" -> "0.9.0", "Origin" -> "Official"|>,
    <|"Name" -> "plugin-api", "Crate" -> "rtm-plugin-api", "Version" -> "1.0.0", "Origin" -> "Official"|>,
    <|"Name" -> "numeric",    "Crate" -> "rtm-numeric",    "Version" -> "0.4.0", "Origin" -> "Official"|>,
    …,
    <|"Name" -> "lattice",    "Crate" -> "rtm-ext-lattice", "Version" -> "1.2.0", "Origin" -> "Extension"|>} *)
```

`"Name"` is the module's name in the shared namespace of plugins and
extensions (see "Names" above), and `"Crate"` is its Cargo crate name.

The origin is a property of a module, not a different kind of thing, so an
extension can later become an official module without breaking projects. A
requirement in `[modules]`, or a module recorded in the lockfile, is
satisfied by **any module with that name and a matching version**, whatever
its origin. The lockfile's `[engine]` table records the modules with their
own version line that the project **used or requires** in `[modules]`,
whatever their origin, and the engine check compares those by name and
version only *(decided 2026-12-04)*.

### Lockfile (`rtm.lock`)

```toml
version = 1                               # lockfile format

[engine]
version    = "0.9.0"                      # engine version = version of the core modules
features   = ["rug"]                      # build features that can change results (here the optional GMP/MPFR backend, RFC 0001)
modules    = ["plugin-api@1.0.0", "numeric@0.4.0", "lattice@1.2.0"]
                                          # used or required modules with their own version line

[[artifact]]
type     = "Package@1"
name     = "DiracAlgebra"
namespace = "hep"
version  = "1.2.3"
source   = "registry+https://core.example.org/rtm"
sha256   = "…"

[[artifact]]
type     = "Plugin@1"
name     = "SugraPlugin"
namespace = "sugra"
version  = "1.4.2"
source   = "registry+https://core.example.org/rtm"
sha256   = "…"

[[artifact]]
type     = "sugra.SUGRASolution@1"
name     = "AdS5xS5"
namespace = "sugra"
version  = "1.0.0"
source   = "registry+https://core.example.org/rtm"
sha256   = "…"
provider = "sugra@1.4.2"
```

| Field | Meaning |
|---|---|
| `type` | artifact type and its format version (`X@v`, RFC 0005) |
| `name`, `version` | the artifact and the exact version used |
| `namespace` | for registry and bundled entries: `type`, `namespace`, `name` and the source (registry URL, or `bundled`) together identify the artifact (RFC 0003, "Names and versions"), where `bundled` and the core registry count as one source (RFC 0003, "Resolution order"); `in+` entries are found through their container |
| `source` | `bundled`, `registry+<url>`, `path+<dir>`, `user+<dir>`, `included+<dir>` or `in+<container>` (RFCs 0003, 0004) |
| `sha256` | **content hash** of the artifact's own files, taken in a fixed order, the same for every source kind: an archive is hashed after unpacking, and an `in+` entry hashes the method's own directory. Publishing, including or bundling an artifact therefore keeps its hash *(decided 2026-12-04)* |
| `patch_of` | the original a patch replaces (RFC 0003) |
| `active` | `true` if the patch actually replaced its original in this project; only such patches are active when reproducing (RFC 0003) |
| `collection` | the collection an artifact was published in (RFC 0003, Q2) |
| `capabilities` | capabilities granted to a local method, package or plugin (RFC 0003; "Packages" and "Plugins" above) |
| `provider` | plugin or engine module that defines a prefixed type, by prefix and version, whatever its origin (`sugra@1.4.2`, RFC 0005) |

**Engine check.** When a project runs on a build whose `[engine]` table
differs from the lockfile (another engine version, other result-affecting
features, or a recorded module that is missing or has another version),
RT-Math warns and names the difference. With `--locked` it is an error.
Modules in the build that the project neither used nor requires are
ignored. Each Cargo feature of the engine declares whether it can change
results, and only those appear in `features`.

### Commands

| Command | Does |
|---|---|
| `rtm init` | creates `rtm.toml` |
| `rtm add <qualified name> [--type <type-id>]` | adds a dependency and installs it; the type is inferred, and `--type` is needed only when the name exists under several types |
| `rtm install` | installs exactly what `rtm.lock` lists |
| `rtm update [name]` | moves dependencies to the newest allowed versions |
| `rtm audit` | refreshes the cached registry indexes and lists yanked versions, including yanks reached through provenance (RFC 0004) |

The type-specific install commands (`rtm methods install`, `rtm results
install`, …) are shortcuts for `rtm add --type <type-id>`, and the generic
`rtm artifacts install` is a shortcut for `rtm add`, so they all write
`rtm.toml` *(decided 2026-12-04)*.

`rtm.lock` records **everything the project resolved**: its dependencies,
plus local and bundled artifacts once used. A result's `provenance.lock`
records only what that result actually used (RFC 0004).

Every command that resolves takes `--locked`, which turns any change to the
lockfile into an error.

## Alternatives considered

- **No project file; one global installation per user** (the Mathematica
  model): simple, but a calculation cannot say which versions it used, and two
  projects cannot need different versions.
- **One manifest per kind** (`packages.toml`, `plugins.toml`, …): more files
  holding the same information. One file with per-type tables matches the
  single resolver of RFC 0005.
- **Plugins as Cargo crates fetched at install time:** would need a Rust
  toolchain on every user's machine and gives no sandbox. Cargo remains the
  mechanism for built-in extensions, which are compiled in on purpose.

## Resolved questions

All resolved on 2026-12-04. The draft's own proposals (per-type dependency
tables keyed by qualified name, result-affecting features declared per Cargo
feature and the required plugin `source` link) were accepted the same day.
The proposed `$Extensions` was replaced by `$EngineModules` (Q7).

1. **Sessions outside a project:** an **implicit user project** in the user
   data directory, with its own manifest and lockfile. See "Sessions outside
   a project".
2. **Package capabilities:** **same rules as methods**: declared, granted at
   install, enforced over the whole call stack; local packages trusted.
3. **Package contexts:** **one top-level context** per package, with
   subcontexts allowed under it.
4. **When plugins load:** **on first use**; manifests are read at project
   start.
5. **Workspaces:** **later**; the format keeps a future `[workspace]` table
   possible.
6. **Extension names:** **one namespace** shared with plugins, assigned by
   the core registry; an extension's name is its type prefix.
7. **Built-in extension or engine module?** Resolved (2026-12-04): every
   RT-Math crate in a build, infrastructure crates included, is an **engine
   module**, listed by `$EngineModules` with an origin of `"Official"` or
   `"Extension"`. An extension that later ships with the released engine
   simply changes origin, and requirements match modules by name and version
   whatever their origin. See "Engine modules".
8. **Gap review:** Resolved (2026-12-04): only core modules carry the engine
   version; every other module has its own version line, and `[engine]`
   records them by name and version; the namespace holds prefixes; `rtm add`
   infers the type (`--type` when ambiguous) and the type-specific install
   commands are shortcuts for it; the implicit user project has its own
   subdirectory; pinned keys are project data; `rtm.lock` records everything
   resolved, `provenance.lock` only what was used.
9. **Second gap review:** Resolved (2026-12-04): `[extensions]` is renamed
   `[modules]`; `[engine]` records only the modules used or required, and
   extra modules in the build are ignored; `provider` is origin-neutral;
   one version of every artifact per project, with incompatible
   requirements an error; local plugins are trusted like other local code;
   plugins list their compiled interfaces.
10. **Third gap review:** Resolved (2026-12-04): compiled interfaces of
    plugins and built-in extensions use the capitalized prefix as owner;
    plugins declare `[capabilities]`; package methods resolve at the
    package's level.
11. **Fourth gap review:** Resolved (2026-12-04): lockfile entries from
    registries and bundled sources record their `namespace`.
12. **Fifth gap review:** Resolved (2026-12-04): patch entries carry
    `active`; methods of `stdlib/` packages are bundled (since the sixth gap
    review they live in `methods/`).
13. **Sixth gap review:** Resolved (2026-12-04): `stdlib/` packages ship no
    `methods/` directory, and their methods are ordinary bundled methods in
    `methods/`; `Needs` also finds bundled packages; `native` methods of core
    modules are locked as `in+module/<name>@<engine version>`.
14. **Seventh gap review:** Resolved (2026-12-04): `sha256` is a content
    hash of the artifact's files, the same for every source kind; `bundled`
    and the core registry count as one source; package rules are listed as
    RFC 0002 deviation 11; project start reads the manifests of pinned and
    local plugins.
15. **Phase 2 design:** Resolved (2026-12-11, [RFC 0007](0007-evaluator.md)):
    RT-Math bundles no packages; everything it ships is native Rust, and the
    `stdlib/` directory is dropped. Items 12 and 13 above describe `stdlib/`
    as it was planned then.

## Open questions

None. Every question is resolved.
