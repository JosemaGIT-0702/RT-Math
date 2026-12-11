# RFC 0003: Method registry

- **Status:** Accepted (2026-12-03)
- **Created:** 2026-12-02
- **Affects:** `rtm-artifacts`, `rtm-eval`, `methods/`, later `rtm-registry`

## Summary

Functions that can compute something in more than one way (`NIntegrate`,
`NSolve`, `Integrate`, `Simplify`, …) do not hard-code their algorithms. They
dispatch to **methods**: self-contained, versioned, documented units that live
as readable files in known directories. Users can read, override or add
methods, and institutions can publish **method registries** that others can use
remotely. A **lockfile** records exactly which methods a project resolved to,
and a result's provenance records the ones it used.

## Motivation

In proprietary systems, the algorithm behind `NIntegrate` or `Integrate` is
opaque. Users can't check it, cite it precisely or replace it. For scientific
results that is a reproducibility problem. RT-Math makes the algorithm a
first-class, inspectable artifact.

## Design

### Concepts

- **Interface:** the contract for a family of methods, e.g. "1-D numerical
  integration: takes `f`, `a`, `b`, precision goals; returns a value and an
  error estimate". Defined by the function that dispatches (e.g. `NIntegrate`).
  An interface is either a Rust trait or declared in RT-Math code (resolved
  Q1); see "Interfaces" below.
- **Method:** one implementation of an interface (e.g. Gauss–Kronrod 7–15).
- **Selector:** the logic used for `Method -> Automatic`. **A selector is itself
  a method** (of the interface's selector type), so the automatic choice is just
  as inspectable and replaceable as the methods it chooses between.

### Interfaces

There are two kinds of interface, matching RT-Math's two extension mechanisms
(resolved Q1):

| | **Compiled interface** | **Runtime interface** |
|---|---|---|
| Defined in | Rust trait (engine, built-in extension or plugin) | RT-Math code (a package) |
| Checked | at compile time (plus generated metadata for `rtm` methods) | at call time, by pattern matching |
| Typical use | built-in functions (`NIntegrate`, `Integrate`, …), performance-critical plugins | packages that want their own swappable steps |
| Implemented by | `rtm`, `native` and `wasm` methods | `rtm` methods; `native`/`wasm` via the generic expression interface |

Both kinds share the same id and version scheme, appear in the same registry,
get the same generated Markdown documentation, and are listed by
`InterfaceInformation[...]`. To a user picking a method, they look identical.

#### Compiled interfaces

A compiled interface is a **Rust trait** in `rtm-plugin-api` (or in a plugin
or built-in extension crate that depends on it). `rtm-plugin-api` is MIT OR
Apache-2.0, so methods under any license can implement these traits.

```rust
/// 1-D numerical integration.
#[rtm_interface(id = "NIntegrate/1D", version = 1)]
pub trait Integrate1D {
    fn integrate(&self, f: &dyn RealFn, a: Real, b: Real, goals: &Goals)
        -> Result<Estimate, MethodError>;   // value + error estimate
}
```

- **The compiler checks** native and WASM methods against the trait.
- **`rtm` methods** (written in the RT-Math language) are checked against
  metadata that the `#[rtm_interface]` macro generates from the trait: argument
  and return shapes, plus documented preconditions. An adapter calls them as
  if they implemented the trait.
- **Openness:** users should not have to read Rust to understand an interface.
  The macro also generates a Markdown page (`docs/interfaces/NIntegrate-1D.md`)
  that describes the contract in RT-Math terms, and
  `InterfaceInformation["NIntegrate/1D"]` shows the same information in a session.
- **Versioning:** the `version` in the attribute is the interface's major
  version. A method declares `implements = "NIntegrate/1D@1"`, and a breaking
  change to the trait bumps the version.

#### Runtime interfaces

A package written in the RT-Math language can declare its own interface, so
its internal steps become swappable methods without any Rust:

```wolfram
DeclareInterface["SecDec/Strategy@1",
  "Arguments" -> {poly_, vars_List},
  "Returns"   -> {__List},
  "Doc"       -> "Splits the integration domain into sectors so that each
                  sector's polynomial factorizes."
]
```

- Arguments and return values are **checked by pattern matching at call time**.
  A method that returns something not matching `"Returns"` causes an
  `Interface::badret` failure that names the method and its file.
- Interface ids use the **same `Owner/Name@major` form** as compiled
  interfaces. For a runtime interface the owner is the declaring package's
  top-level context without the backtick (`SecDec` for ``SecDec` ``; a package
  has exactly one, [RFC 0006](0006-project-manifest.md)). Every compiled
  interface of a plugin or built-in extension uses its **prefix,
  capitalized, as owner** (`Sugra/Killing@1` for `sugra`,
  `Lattice/Integrator@1` for `lattice`) *(decided 2026-12-04)*. A package's
  top-level context therefore may not be **the name of a ``System` ``
  symbol, an owner of an engine or official-module interface, or a prefix
  of one of the project's plugins or an engine module (ignoring case)**. Plugin manifests
  list their prefix and compiled interfaces ([RFC 0006](0006-project-manifest.md)),
  so this is **checked at project start**, and a clash is an error that names
  both *(decided 2026-12-04)*. Packages thus cannot collide with each other or
  with built-ins. Interfaces of
  the engine and its official modules are named after the functions that
  dispatch to them (`NIntegrate/1D`), except that a former extension may keep
  its prefix-style ids (`Lattice/Integrator@1`). When an extension becomes
  official it may rename its interfaces to that style; the old ids stay as
  **permanent aliases**, so methods that declare `implements` with an old id still match
  *(decided 2026-12-04)*. *(Unified 2026-12-04.)*
- Markdown documentation is generated from the declaration, exactly as for
  compiled interfaces.
- `native` and `wasm` methods can implement a runtime interface through a
  generic `ExprMethod` trait in `rtm-plugin-api` (expressions in, expression
  out). The runtime check applies to them too.
- Runtime interfaces cost a pattern match per call. For hot inner loops, a
  plugin with a compiled interface is the fast path.

### Method directory layout

```
methods/numeric/integrate/gauss-kronrod/
├─ method.toml      manifest (required)
├─ method.rtm       implementation in the RT-Math language   (kind = "rtm")
├─ README.md        mathematics, references, when to use (required)
└─ tests.rtm        known results with expected accuracy (required)
```

### Manifest (`method.toml`)

```toml
[method]
type        = "Method@1"                  # artifact type (RFC 0005)
name        = "GaussKronrod"
version     = "1.0.0"                     # semver
implements  = "NIntegrate/1D@1"           # interface and its major version
summary     = "Adaptive Gauss–Kronrod 7–15 quadrature."
license     = "MPL-2.0"                   # SPDX expression, required
authors     = ["The RT-Math Contributors"]
kind        = "rtm"                       # "rtm" | "native" | "wasm"
entry       = "method.rtm"

[method.references]
doi = ["10.1007/978-3-642-61786-7"]       # QUADPACK

[[parameter]]
name    = "MaxRecursion"
type    = "Integer"
default = 50
doc     = "Maximum number of interval subdivisions."

[capabilities]                            # what the method may do; default: nothing
filesystem = false
network    = false
```

- `kind = "rtm"`: the implementation is RT-Math source and is interpreted.
- `kind = "native"`: the implementation is Rust compiled into the engine,
  either by the engine itself or by a built-in extension
  ([RFC 0006](0006-project-manifest.md)). The manifest must link to the source
  (`source = "..."`) so it is still human-readable, and the README is still
  required.
- `kind = "wasm"`: a sandboxed WASM component (Phase 5). This is the only
  native-code kind allowed from remote registries.
- **Dependencies** *(decided 2026-12-04)*: a method may declare
  `[[method.dependencies]]` with the common header of
  [RFC 0005](0005-artifact-types.md), e.g. a cubature method that uses a 1-D
  rule, a result or a package. They are resolved by the single resolver and
  locked like everything else.

### Resolution order

When a method is requested by name, these places are searched:

1. Project methods: `./methods/` next to the project's `rtm.toml`, and
   methods shipped in the project's packages and plugins (`./packages/`,
   `./plugins/`)
2. User methods: the per-user data directory (e.g. `~/.local/share/rtm/methods/`,
   platform-appropriate), and methods of packages and plugins there
3. Installed methods (from remote registries, or shipped inside installed
   packages and plugins)
4. Bundled methods: `methods/` shipped with the engine, and `native`
   methods of engine modules
   (official or extension)

Qualified names (`registry:namespace/Name@version`, see "Names and
versions") skip the search.

A project or user method **may not reuse the name** of a bundled or installed
method, **nor of another local method at its own level** (e.g. a method in
`./methods/` and one shipped in a package in `./packages/`) *(decided
2026-12-04)*. Resolving such a method is an error that explains how to turn it into
a patched method (see below) or, for two local methods, to rename one. This
way a name always means the same code, and
the patched code always has a name of its own.

The order therefore only decides between levels 1 and 2: a project method
wins over a user method of the same name. Two candidates from levels 3 and 4
with the same short name but **different qualified names** are
**ambiguous**, whichever of the two levels they come from, and are handled as
described under "Names and versions" *(decided 2026-12-04)*. No installed
method silently hides a bundled one. Bundled and module methods have
qualified names too (see "Names and versions"). The same artifact present at
both levels
(e.g. `core:numeric/GaussKronrod` installed from the core registry and also in
the bundled snapshot) is one candidate, not two: its version follows the
lockfile as usual. For identity, `bundled` and the core registry count as
one source. The locked version is taken from the bundled snapshot when it
has it, so it works offline, and otherwise from the core registry. The entry
records the copy used, and its content hash must match either way *(decided
2026-12-04)*.

#### Names and versions

*(Decided 2026-12-04.)*

- **Qualified names** have the form `registry:namespace/Name@version`, or
  `registry:namespace/Container/Name@version` for a method inside an
  installed package or plugin (see below).
  `registry` is an alias defined in the project's `rtm.toml` (see "Remote
  registries") or one of the reserved aliases `core` and `engine` (below),
  so it means the same for every collaborator. The `@version`
  part may be left out: the version then comes from the lockfile, or is the
  newest one at install time. Registry and bundled lockfile entries record
  the `namespace` as well as the `name` ([RFC 0006](0006-project-manifest.md)),
  so a qualified name always finds its entry. A container-path name, or an
  `engine:` name (whose namespace is the module), finds the container's
  entry first and then the method's `in+` entry; for a core module, which
  has no entry of its own, the container is matched by the engine version
  (`in+module/<name>@<engine version>`).
- **Bundled and module methods** *(decided 2026-12-04)*. Methods in the
  bundled `methods/` directory already carry their **core-registry name**
  (`core:numeric/GaussKronrod`), ready for the future snapshot ("Core
  registry"). `native` methods of engine modules are named
  `engine:<module>/<Name>` (`engine:lattice/HMC`). `core` and `engine` are
  reserved aliases that no `[registries]` entry may redefine. Bundled
  methods are locked with `source = "bundled"`. As in the core registry, a name is unique within its namespace *(decided
  2026-12-04)*.
- **Methods inside installed packages and plugins** *(decided 2026-12-04)*
  are named by the container's qualified name plus the method name:
  `"example-lab:tools/TensorTools/TensorContract"`. Methods of local
  containers are local methods ("Resolution order") and never enter an
  ambiguity. So every candidate in an ambiguity has a qualified name the user
  can write, in `Method -> ...` and in `[defaults.Method]`.
- **Partial versions are semver-compatible.** `@2.1` means `^2.1` (any `2.x`
  from `2.1` on), `@3` means any `3.x`, and `@2.1.0` means exactly `2.1.0`. The
  lockfile records the exact version, so reruns are identical.
- **Ambiguous short names are an error.** If two installed or bundled
  methods with different qualified names share a short name (from different
  registries or namespaces, or an installed method with the name of a
  different bundled one), `Method -> "SectorRule"`
  is an error that lists the candidates. The user writes a qualified name
  (`"example-lab:hep/SectorRule"`, version optional) or sets a project
  default:
  ```toml
  [defaults.Method]
  SectorRule = "example-lab:hep/SectorRule"
  ```
- **Names are unique ignoring case.** A registry refuses a name that differs
  from an existing one of the same type only by case (`Sectorrule` next to
  `SectorRule`). Type ids are unique ignoring case too. **Every segment of an
  index path is lowercased** (type, namespace and name:
  `index/method/hep/sectorrule`) *(decided 2026-12-04)*, so registry
  checkouts work on case-insensitive file systems. In use, names and type ids
  stay case-sensitive.

#### Patched methods

*(Added 2026-12-03.)* To change an existing method, a user copies it into
`./methods/` (or the user methods directory), renames it and declares what it
patches:

```toml
[method]
name     = "GaussKronrodPatchSmith"       # <Original>Patch<Author>
version  = "1.0.0"
patch_of = "GaussKronrod@1.0.0"           # the method and exact version patched
...
```

- **Naming:** a patched method is named `<Original>Patch<Author>`, where
  `<Author>` is the patching author's name in CamelCase (e.g.
  `GaussKronrodPatchSmith`). The engine checks that the name starts with the
  original name followed by `Patch` and a non-empty author part. A later
  revision of the same patch keeps the name and bumps `version`.
- **A patch replaces its original.** While a patch is active, every request
  for the original name uses the patch: `Method -> "GaussKronrod"` and
  `Method -> Automatic` when the selector picks `GaussKronrod`. The patch can
  also be requested by its own name. Each replacement prints a one-time notice
  that names both methods and files, and `MethodUsed[...]` reports the patch
  together with the method it replaced. Fully qualified names are never
  replaced.
- **Which patches are active:** patches in `./methods/` and in the user methods
  directory are active automatically. A patch installed from a registry is
  active only if the project enables it in `rtm.toml`:
  ```toml
  [patch.Method]
  GaussKronrod = "GaussKronrodPatchSmith"
  ```
  A patch that actually replaced its original (a local patch that
  `[patch.Method]` did not set aside for another one, or a patch enabled
  there) is locked with **`active = true`**. When a calculation
  is reproduced from a lockfile, exactly those patches are active; an
  installed patch that was not enabled is locked without it and stays usable
  only by its own name *(decided 2026-12-04)*.
- **Two active patches of one original** (e.g. `GaussKronrodPatchSmith` and
  `GaussKronrodPatchJones`) are an error that names both *(decided
  2026-12-04)*. The project chooses one with `[patch.Method]`, and the other
  can then be used only by its own name.
- **License:** a patch of an MPL-2.0 method, from any source (bundled, the
  core registry or a third party), is a modified copy of MPL-2.0 code (see
  `LICENSING.md`), so its `license` must be `MPL-2.0` or an SPDX expression
  that keeps it (e.g. `MPL-2.0 AND MIT` when new files are MIT). Otherwise
  loading and publishing fail with an explanation *(decided 2026-12-04; the
  rule follows the original's license, not where it came from)*. For
  originals under other licenses the engine does not check; respecting them
  is the patch author's responsibility.
- **Version drift:** if the original's version available in the session differs
  from the one in `patch_of` (for example after an engine upgrade), RT-Math
  warns that the patch was written for another version.
- Because the name is fixed before any calculation runs, the patched method
  can later be published unchanged, with the same hash (see "Local methods in
  the lockfile" and [RFC 0004](0004-results.md)).

### User-facing functions

```wolfram
NIntegrate[Exp[-x^2], {x, 0, Infinity}, Method -> "GaussKronrod"]
NIntegrate[f, {x, 0, 1}, Method -> {"GaussKronrod", "MaxRecursion" -> 100}]
NIntegrate[f, {x, 0, 1}, Method -> "example-lab:hep/SectorRule@2.1"]

Methods["NIntegrate"]                    (* list available methods and their sources *)
MethodInformation["GaussKronrod"]        (* manifest, file path, README *)
MethodUsed[NIntegrate[...]]              (* which method Automatic picked, and why *)
```

### Remote registries

- A registry is an **index** plus downloadable **archives**. The index format
  works over **plain static HTTP or a git repository**, so an institution can
  host one on GitLab/GitHub Pages without running a server:
  ```
  <registry>/config.json
      { "api": 1, "types": ["Method", "Result"], "download": "<url template>",
        "keys": ["<minisign public key>", …] }
  <registry>/index/method/<namespace>/<name>    one JSON line per published version:
      {"name":"SectorRule","version":"2.1.0","type":"Method@1",
       "implements":"NIntegrate/1D@1",
       "license":"MIT","sha256":"…","signature":"…","yanked":false,
       "yank_reason":null}                  (the publisher's reason once yanked)
  <registry>/index/result/<namespace>/<name>    same idea, format in RFC 0004
  ```
  The index directory is always the **type id** without its version,
  lowercased (`method`, `result`, `sugra.sugrasolution`, …;
  [RFC 0005](0005-artifact-types.md)), and `config.json` lists the type ids
  the registry hosts, in their original case.
- **Methods and results are separate artifact types** (resolved Q3). A
  registry may host either or both, and declares which in `config.json`. Each
  type has its own index tree, manifest format, commands and session functions.
  They share only the underlying machinery: transport, hashing, signatures,
  authentication and the lockfile. Results are specified in
  [RFC 0004](0004-results.md).
- Registries are named in the **project's `rtm.toml`** *(decided
  2026-12-04)*, so the alias used in qualified names (`example-lab:`) travels
  with the project and means the same for every collaborator. The core
  registry always has the alias `core`.
  ```toml
  # rtm.toml (project, RFC 0006)
  [registries.example-lab]
  index = "https://methods.example.org/rtm"
  keys  = ["<minisign public key>"]               # optional; pins the registry's keys
  ```
  Pinned `keys` are **project data**, like the hashes in the lockfile: every
  collaborator verifies against the same keys *(decided 2026-12-04)*.
  Credentials stay in the **user's own configuration**, keyed by URL, and
  never in the project:
  ```toml
  # user configuration (RFC 0006)
  [credentials."https://methods.example.org/rtm"]
  token = { env = "EXAMPLE_LAB_RTM_TOKEN" }      # optional; sent as a Bearer token
  # allow_unsigned = true                         # explicit opt-in, see below
  ```
- Downloads are verified by the **registry's signature** on the archive and
  by the **SHA-256 content hash** of the unpacked files, the same hash the
  lockfile records for every source kind ([RFC 0006](0006-project-manifest.md),
  "Lockfile") *(decided 2026-12-04)*.
  Signing is **mandatory** *(decided 2026-12-04)*: a registry without keys in
  `config.json`, or an archive whose signature does not verify, is refused.
  The only exception is a registry the user explicitly marks
  `allow_unsigned = true` in their own configuration (e.g. a private lab
  registry during setup); its artifacts are then shown as *unsigned*.
- **Remote methods are never fetched implicitly during evaluation.** Using an
  uninstalled remote method is an error that says the command to install it.
  Installing records the method in the lockfile.
- **Publishing** *(decided 2026-12-04)*. Registries are static, so
  `rtm methods publish` (and the publish command of every other type) writes
  into a **local checkout of the registry repository**: it builds the
  archive, signs it with the registry key and adds the index line. The
  maintainer, or CI, then commits and pushes. No server is needed. Yanking
  works the same way and records the reason in the index line
  (`yank_reason`).
- **Yank status** *(decided 2026-12-04)* comes from a **cached copy of the
  index**, refreshed by network commands (`install`, `rtm add`, `update`
  and `rtm audit`). Every run warns about yanked versions from that cache, and
  says so when the cache is more than 30 days old. Evaluation itself never
  uses the network.

### Core registry

*(Added 2026-12-03.)* The project runs an official **core registry** that
hosts the standard methods and results (and later other artifact types,
[RFC 0005](0005-artifact-types.md)). It is configured by default, needs no
credentials, and is the place where institutions' widely useful contributions
can be upstreamed. In the future a **snapshot of the core registry is bundled**
with RT-Math, so it works offline. The bundled `methods/` directory then
becomes that snapshot rather than a separately maintained set. Results in the
core registry are CC0-1.0, and methods are MPL-2.0. Not a focus yet.

### Lockfile (`rtm.lock`)

*(Entry format generalized by [RFC 0005](0005-artifact-types.md), resolved Q2.)*

```toml
[[artifact]]
type     = "Method@1"
name     = "GaussKronrod"
namespace = "numeric"
version  = "1.0.0"
source   = "bundled"
sha256   = "…"

[[artifact]]
type     = "Method@1"
name     = "SectorRule"
namespace = "hep"
version  = "2.1.0"
source   = "registry+https://methods.example.org/rtm"
sha256   = "…"

[[artifact]]                     # results are locked the same way (RFC 0004)
type     = "Result@1"
name     = "SplittingFunctions"
namespace = "qcd"
version  = "3.0.1"
source   = "registry+https://methods.example.org/rtm"
sha256   = "…"
```

The lockfile also has an `[engine]` table: the engine version, the build
features that can change results, and the engine modules with their own
version line that the project uses or requires, built-in extensions included
([RFC 0006](0006-project-manifest.md)). With the same lockfile and a
matching engine build, a calculation resolves to byte-identical method
sources.

#### Methods shipped inside other artifacts

*(Decided 2026-12-04.)* A method that comes inside a package, a plugin or an
engine module (core, official or built-in extension) gets its own
`[[artifact]]` entry. Its source names the
container, and its `sha256` is the hash of the method's own directory:

```toml
[[artifact]]
type     = "Method@1"
name     = "TensorContract"
version  = "1.0.0"
source   = "in+Package/TensorTools@1.0.0"   # or in+Plugin/<Name>@<v>, in+module/<name>@<v>
sha256   = "…"
```

Such methods resolve at their container's level ("Resolution order")
*(decided 2026-12-04)*: level 1 for a package or plugin in the project,
level 2 for one in the user directory, level 3 for an installed one, and
level 4 for `native` methods of engine modules. Inside a local container they
count as local methods, so the no-name-reuse rule applies to them. `native`
methods of every engine module use `in+module/<name>@<v>` whatever the
module's origin, so nothing changes when an extension becomes official. For
a core module, which carries the engine version (RFC 0006), `<v>` is the
engine version (`in+module/eval@0.9.0`), so its methods can never share an
entry with a bundled method *(decided 2026-12-04)*. Methods in the bundled
`methods/` directory use `source = "bundled"`. The `/` form cannot be read
as a qualified name (`registry:namespace/Name`).

#### Local methods in the lockfile

*(Added 2026-12-03.)* A project may use its own method, or a patched copy of
an existing one, from `./methods/` or from the user methods directory (levels 1
and 2 of the resolution order). These are locked too, with a source kind that
says where they came from:

```toml
[[artifact]]                     # patched copy of a bundled method
type     = "Method@1"
name     = "GaussKronrodPatchSmith"
version  = "1.0.0"
source   = "path+methods/gauss-kronrod-patch-smith"   # relative to rtm.toml
sha256   = "…"                            # hash of the method directory
patch_of = "GaussKronrod@1.0.0"           # the method it replaced, if a patch
active   = true                           # it did replace the original (see "Patched methods")

[[artifact]]                     # method from the user methods directory
type     = "Method@1"
name     = "MyCubature"
version  = "0.1.0"
source   = "user+methods/my-cubature"     # relative to the user data directory (RFC 0005)
sha256   = "…"
```

- **The hash covers the whole method directory** (manifest, implementation,
  README, tests), so any edit to a local method is visible as a changed hash.
- **`patch_of`** records which method a patch replaced (absent for a new
  method). A reader of the lockfile can see at once that the calculation did
  not use the standard `GaussKronrod`.
- **Local methods are expected to change** while being developed. When a local
  method's hash no longer matches the lockfile, RT-Math updates the entry and
  prints a notice. With `--locked` (for reproducing a calculation, or in CI), a
  mismatch is an error instead.
- **`path+` methods are part of the project** and are shared with it (e.g.
  committed to the project's git repository). **`user+` methods are not**: on
  another machine the method is missing, and resolving it is an error that
  names the method, its expected hash and the user directory it came from. A
  project that others should be able to rerun should copy such methods into
  `./methods/` or publish them to a registry.
- **Local methods are trusted** *(decided 2026-12-04)*. They are the user's
  own code and are never installed, so their declared capabilities are
  granted automatically. The first use of each capability prints a notice,
  and the lockfile entry records the capabilities
  (`capabilities = ["filesystem"]`).
- **Published results** may not point to `path+` or `user+` methods, or to
  `in+` methods whose container is local (RFC 0004). When a
  result is published, each local method is either included in the result's
  archive (`source = "included+..."`) or published to a method registry, with
  the same hash ([RFC 0004](0004-results.md), "Provenance with local methods").

### Security model

- `rtm` methods run inside the evaluator with **no I/O by default**. Any
  capability (filesystem, network, process) must be declared in the manifest
  and is granted at install time (local methods: see "Local methods in the
  lockfile").
- Capabilities apply to the **whole call stack** *(decided 2026-12-04)*:
  everything a method calls, including package functions, runs with only
  that method's capabilities. A method cannot gain I/O by calling a package
  that has it.
- `native` methods come only from the engine itself or from built-in
  extensions the user compiles in.
- Remote native code is accepted only as `wasm`, which runs sandboxed.

## Alternatives considered

- **Plugins only** (methods as opaque Rust code): fast, but defeats the
  readability goal.
- **A central registry only** (like crates.io): simpler, but institutions want
  to host their own, sometimes private, collections. A decentralized index with
  optional auth covers both. A public default registry can still exist.
- **Fetching remote methods lazily at evaluation time:** convenient, but it
  makes results depend on network state and opens a code-injection path.
  Rejected in favor of explicit install plus lockfile.

## Resolved questions

1. **Interfaces:** Resolved (2026-12-03): **two kinds.** *Compiled interfaces*
   are Rust traits (engine, built-in extensions or plugins, checked at
   compile time). *Runtime
   interfaces* are declared in RT-Math code by packages (checked by pattern
   matching at call time). Both get generated Markdown docs. See "Interfaces".
2. **Granularity:** Resolved (2026-12-03): **one method per manifest**, but a
   **method collection** (like a Cargo workspace: a `collection.toml` that lists
   member method directories) can be versioned and published as one unit, e.g.
   a family of cubature rules. Each member is locked as its own `[[artifact]]`
   entry with a `collection = "<Name>@<version>"` field (2026-12-04).
3. **Results:** Resolved (2026-12-03): **yes, as a separate artifact type** with
   its own interface (manifest, index tree, commands, session functions),
   sharing only the registry machinery with methods. Specified in
   [RFC 0004](0004-results.md).
4. **Signatures:** Resolved (2026-12-03): **minisign** first. Registries publish
   their public keys in `config.json`, and projects can pin keys in the
   registry's `rtm.toml` entry (2026-12-04). Registry signatures are
   **mandatory**; unsigned registries need an explicit per-registry
   `allow_unsigned = true` (2026-12-04). Sigstore (keyless, tied to
   institutional identities) may be added later as a second scheme.
5. **Authentication:** Resolved (2026-12-03): **bearer tokens** in the first
   version. OIDC/SSO is added later as a new credential kind, with no change to
   the index format.
6. **Tests on install:** Resolved (2026-12-03): tests marked `quick` **run on
   install, and a failure blocks the install** unless `--force` is given. All
   tests can be run on demand with `rtm methods test <name>`. A test is marked
   in `tests.rtm` as `quick` or `slow`, and is `slow` by default.
7. **Local and patched methods:** Resolved (2026-12-03): local methods are
   **locked** with `path+` or `user+` sources and a hash of the method
   directory. A local method may not reuse an existing name (refined in the
   gap reviews: a project method may share a user method's name and wins). A
   patched copy is renamed `<Original>Patch<Author>`, declares `patch_of`,
   and **replaces the original** while active. See "Patched methods" and "Local methods in the
   lockfile".
8. **Names, registries and capabilities:** Resolved (2026-12-04): registry
   aliases live in the project's `rtm.toml` and credentials in the user's
   configuration; partial versions are semver-compatible; ambiguous short
   names are an error; names are unique ignoring case; two active patches of
   one original are an error; patches of MPL-2.0 methods stay MPL-2.0;
   publishing writes into a registry checkout; yank status comes from a
   cached index; capabilities apply to the whole call stack and local methods
   are trusted; methods may declare dependencies; the lockfile records the
   engine build.
9. **Gap review:** Resolved (2026-12-04): installed and bundled methods with
   the same short name are ambiguous (no silent shadowing); every segment of
   an index path is lowercased; index lines carry a `yank_reason`; pinned
   registry keys are project data; the patch license rule follows the
   original's license; a package's top-level context may not reuse a
   ``System` `` name or a compiled interface owner; methods shipped inside
   packages, plugins and extensions are locked with `in+` sources.
10. **Second gap review:** Resolved (2026-12-04): the container source is
    written `in+<Type>/<Name>@<v>` (`in+module/<name>@<v>` for engine
    modules, any origin); shipped methods resolve at their container's level;
    plugins list their compiled interfaces, whose owners start with the
    plugin's prefix (since the third gap review, the owner is the
    capitalized prefix).
11. **Third gap review:** Resolved (2026-12-04): bundled methods carry
    their `core:` name and module methods are `engine:<module>/<Name>`;
    compiled interfaces of plugins and built-in extensions use their
    capitalized prefix as owner.
12. **Fourth gap review:** Resolved (2026-12-04): a promoted extension may
    rename its interfaces, keeping the old ids as permanent aliases; methods
    inside installed containers are named `registry:ns/Container/Method`;
    registry and bundled lockfile entries record the `namespace`.
13. **Fifth gap review:** Resolved (2026-12-04): patches that replaced their
    original are locked with `active = true`, and only those are active on
    reproduction; local methods may not reuse each other's names at the same
    level; methods of bundled `stdlib/` packages are bundled, named
    `core:<namespace>/<Package>/<Method>` (superseded by the sixth gap
    review: they live in `methods/`).
14. **Sixth gap review:** Resolved (2026-12-04): methods of `stdlib/`
    packages live in the bundled `methods/` directory as ordinary bundled
    methods (`core:<namespace>/<Name>`); `native` methods of core modules
    are locked as `in+module/<name>@<engine version>`, like those of every
    other module.
15. **Seventh gap review:** Resolved (2026-12-04): `sha256` is a content
    hash of the artifact's files for every source kind, so publishing keeps
    it; a `core:` artifact that is both bundled and in the core registry has
    one identity, and the bundled copy is used when it has the locked
    version.
16. **Phase 2 design:** Resolved (2026-12-11, [RFC 0007](0007-evaluator.md)):
    RT-Math bundles no packages; the `stdlib/` directory is dropped, so the
    bundled `methods/` directory holds only the engine's own methods. Items
    13 and 14 above describe `stdlib/` as it was planned then.
