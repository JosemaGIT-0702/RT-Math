# RFC 0005: Extensible artifact types

- **Status:** Accepted (2026-12-03)
- **Created:** 2026-12-03
- **Affects:** `rtm-plugin-api`, `rtm-artifacts` (registry machinery), later `rtm-registry`

## Summary

Registries share **artifacts**. Methods ([RFC 0003](0003-method-registry.md))
and results ([RFC 0004](0004-results.md)) are the first two **artifact
types**, but the set is open: **plugins, built-in extensions and official
modules (only Rust code) can define new artifact types** with their own
manifest, layout,
checks, loader, session functions and commands. The engine's own official
modules define their types through the same mechanism: the core types
(methods, results, and the `Package` and `Plugin` types of
[RFC 0006](0006-project-manifest.md)) and, e.g., `hep.Model` in the official
`hep` module. This follows the principle that built-ins use the same API as
plugins.

## Motivation

Some knowledge is too specific for the generic "result" type but too
valuable to share as loose files. Two examples:

- A **supergravity plugin** wants a `SUGRASolution` artifact: metric, gauge
  fields, scalars, Killing spinors, preserved supersymmetry, and checks that
  the field equations hold.
- The **HEP layer** (the official `hep` module) wants a `Model` artifact:
  particle content, parameters,
  Lagrangian, derived Feynman rules, and export to UFO.

Built into the engine, these would bloat the core with field-specific
concepts. Without a type system, each plugin would reinvent versioning,
signing, locking and distribution. Extensible types give every field
first-class shared artifacts for the price of a plugin.

## Design

### What every artifact has (the common header)

Every artifact, of any type, has a manifest with a common header that the
registry, the lockfile and the generic tooling understand without knowing
the type:

```toml
[solution]                                 # table name = the type's manifest key
type        = "sugra.SUGRASolution@1"     # artifact type and its major version
name        = "AdS5xS5"
version     = "1.0.0"
summary     = "The maximally supersymmetric AdS5 x S5 solution of type IIB."
license     = "CC0-1.0"                   # SPDX, required
authors     = ["..."]

[solution.references]
arxiv = ["hep-th/9711200"]

[solution.conventions]                     # RFC 0004 vocabulary (core + extensions)
metric_signature = "-+++"
"sugra.spinor_convention" = "..."

[[solution.dependencies]]                  # other artifacts, any type
type    = "Result"                         # type id only; see "Version notation"
name    = "core:math/ZetaValues"           # registry:namespace/Name
version = "^1"
```

- **Version notation** *(decided 2026-12-04)*: `X@v` means "version `v` of
  `X`", where `X` is an artifact (`GaussKronrod@1.0.0`), an interface
  (`NIntegrate/1D@1`), an artifact type (`Method@1`, the type's format
  version), an engine module or provider prefix (`numeric@0.4.0`,
  `sugra@1.4.2`) or the engine itself (`rt-math@0.9.0`). It is used **only where one string must carry both**: references
  in RT-Math code (`Method -> "example-lab:hep/SectorRule@2.1"`,
  `LoadResult[...]`) and single-value fields such as `type`, `implements` and
  `patch_of`. Where a table has its own `version` field it is used instead. A
  dependency therefore names the type id without `@`: the artifact version it
  selects fixes the type's format version, and migrations handle older ones.
- **Conventions** *(decided 2026-12-04)*: the `conventions` table is
  mandatory for results (RFC 0004). Each plugin type declares in its schema
  whether it is required for that type. Methods have none.

The rest of the manifest, and the rest of the directory, belong to the type.

### Defining a type (in a plugin or built-in extension)

A type is a Rust implementation of the `ArtifactType` trait in
`rtm-plugin-api`, so plugins and built-in extensions of any license can
define one. The types it uses (`Session`, `ArtifactDir`, `Diagnostics`, …)
live in `rtm-plugin-api` too. They are written independently of the MPL
engine crates (`LICENSING.md`, rule 1): `rtm-plugin-api` has its own handle
types for sessions, expressions and reals, which the engine maps to its
internal ones. How WASM plugins implement it (through a WASM
component interface) is specified with the plugin API in Phase 5.

```rust
pub trait ArtifactType {
    /// Namespaced id and major version, e.g. ("sugra.SUGRASolution", 1).
    fn id(&self) -> ArtifactTypeId;
    /// Manifest file name and table key, e.g. ("solution.toml", "solution").
    fn manifest(&self) -> ManifestSpec;
    /// Schema for the type-specific manifest fields and required files.
    fn schema(&self) -> Schema;
    /// Structural validation (files present, fields well-formed). Cheap.
    fn validate(&self, artifact: &ArtifactDir) -> Result<(), Diagnostics>;
    /// Domain checks (e.g. "the field equations hold"), marked quick or slow.
    fn checks(&self, artifact: &ArtifactDir) -> Vec<Check>;
    /// Make the artifact available in a session (define symbols, register data).
    fn load(&self, artifact: &ArtifactDir, session: &mut Session) -> Result<Loaded, Error>;
    /// Convert an artifact from the previous major version (`from`) to `from + 1`.
    /// Required for every major version bump (see "Type evolution").
    fn migrate(&self, from: u32, artifact: ArtifactDir) -> Migration;
    /// Extra session functions and CLI subcommands specific to this type.
    fn extensions(&self) -> TypeExtensions { TypeExtensions::default() }
}
```

### Example: `SUGRASolution`

```
sugra-solutions/ads5xs5/
├─ solution.toml    manifest (common header + type fields such as dimension, susy_fraction)
├─ fields.rtm       metric, form fields, scalars, Killing spinors
├─ README.md        conventions, derivation, references (required for every type)
└─ checks.rtm       field equations hold; Killing spinor equations hold
```

```wolfram
LoadArtifact["sugra.SUGRASolution", "core:sugra/AdS5xS5@1"]
SUGRASolutionInformation["AdS5xS5"]        (* type-specific function from the plugin *)
```

### Who can define types

**Only Rust code: plugins and built-in extensions**, plus the engine's own
official modules, which define the core types the same way (resolved Q1;
built-in extensions added 2026-12-04, official modules stated 2026-12-04).
This follows the general division of labor in RT-Math:

- **Packages** (RT-Math code) build simple functionality on top of what
  RT-Math already has. They can add functions, rules, methods for existing
  interfaces, and lightweight runtime interfaces (RFC 0003), but **not new kinds
  of objects**.
- **Plugins** (WASM components loaded at runtime and pinned per project) and
  **built-in extensions** (Rust compiled into the RT-Math binary, never
  loaded) are the way to create new kinds of objects, including new artifact
  types. Both are defined in [RFC 0006](0006-project-manifest.md). Built-in
  extensions were called "compiled-in plugins" before 2026-12-04.

In the rest of this RFC, "the plugin that defines a type" means a plugin, a
built-in extension or an official module, unless stated otherwise.

### Type names

Type ids **must be prefixed** with the prefix of the plugin, built-in
extension or official module that defines them: `sugra.SUGRASolution`,
`hep.Model` (resolved Q3). Unprefixed names (`Method`, `Result`, `Package`,
`Plugin`) are **reserved for core types** defined by the engine's core
modules. A type's id says which plugin or module provides it.

**Prefixes are assigned by the core registry** *(decided 2026-12-04)*, first
come, first served, like crate names on crates.io. Plugins that are not
published there may use any prefix, but loading two plugins that use the same
prefix is an error. Built-in extensions share this namespace
([RFC 0006](0006-project-manifest.md)). The namespace holds **prefixes**: a
plugin is identified by its prefix (`sugra`), and its artifact name
(`SugraPlugin`) is only the name it is published under *(decided
2026-12-04)*. Type ids are unique ignoring case.

### What every type gets for free

Defining a type automatically provides:

- **Registry hosting** under `index/<type-id>/<namespace>/<name>`, where
  `<type-id>` is the type id without its version, and every segment is
  lowercased (RFC 0003, "Names and versions"): `index/method/`,
  `index/result/`, `index/sugra.sugrasolution/`. This holds for core and
  plugin types alike, so no mapping table is needed. Registries list the type
  ids they host in `config.json`. Index lines of plugin types carry a
  `"provider"` field naming the plugin or engine module that defines the
  type, by prefix (`"sugra"`). Because the index is split by type, the same
  `namespace/name` may exist under two types; references that do not already
  imply a type (dependencies, generic functions such as `LoadArtifact`) name
  it explicitly.
- **Signing and verification** (registry signature, optional author
  signatures, RFC 0004).
- **Lockfile entries** and yank/errata warnings. All types use one generic
  entry format (resolved Q2):
  ```toml
  [[artifact]]
  type     = "sugra.SUGRASolution@1"
  name     = "AdS5xS5"
  namespace = "sugra"
  version  = "1.0.0"
  source   = "registry+https://core.example.org/rtm"
  sha256   = "…"
  provider = "sugra@1.5.0"                # prefix@version, whatever the origin
  ```
  The `provider` field records the plugin or engine module (official or
  extension), with its version, that defines the type, so the way an
  artifact was loaded is reproducible too. It names only the prefix and
  version, not the origin, so it stays valid when an extension becomes
  official *(decided 2026-12-04)*. Core types (`Method`, `Result`, `Package`, `Plugin`) need
  no `provider`; the `[engine]` table covers them
  ([RFC 0006](0006-project-manifest.md)).
- **Generic session functions:** `Artifacts["sugra.SUGRASolution"]`,
  `ArtifactInformation[...]`, `LoadArtifact[...]`, `CheckArtifact[...]`,
  `CiteArtifact[...]`. `LoadArtifact` follows the context rules of RFC 0004
  ("Session functions"): a context collision is an error, and the
  `"Context"` option loads elsewhere.
- **Generic CLI:** `rtm artifacts install | update | check | publish | yank |
  migrate`. `rtm artifacts install` is a shortcut for `rtm add`
  ([RFC 0006](0006-project-manifest.md), "Commands").
- **Install policy:** quick checks run on install and failures block it
  (as RFC 0003, Q6). For plugin types these are **both** the quick checks of
  the type's `checks()` and the quick checks in the artifact's own
  `checks.rtm` *(decided 2026-12-04)*. For an artifact published under an
  older version of its type, only `checks()` runs on install, on the
  migrated artifact, and skipping `checks.rtm` prints a notice (see "Type
  evolution").

Methods and results keep their dedicated functions (`Methods[]`,
`LoadResult[]`, `rtm methods …`, `rtm results …`). These are the type-specific
extensions of the two built-in types, implemented through `extensions()`.

### Local artifacts and patches

*(Added 2026-12-03.)* The rules for local and patched methods (RFC 0003,
"Patched methods" and "Local methods in the lockfile") and for publishing
with local dependencies (RFC 0004, "Provenance with local methods") apply to
**every artifact type**. Methods and results are the first two cases.

- **Where local artifacts live.** In a project, core types keep their
  directories (`./methods/`, `./results/`, `./packages/`, `./plugins/`), and
  plugin types use `./artifacts/<type-id>/` (e.g.
  `./artifacts/sugra.SUGRASolution/ads5xs5/`).
  The user data directory has the same layout. Within a type, resolution
  follows the RFC 0003 order: project, user, installed, bundled.
- **Locking.** Local artifacts are locked with a `path+` source (relative to
  the project's `rtm.toml`) or a `user+` source (relative to the user data
  directory), and a `sha256` of the whole artifact directory. When a local
  artifact changes, RT-Math updates the entry and prints a notice; with
  `--locked` a mismatch is an error. `user+` artifacts do not travel with the
  project, and resolving a missing one is an error that names it and its hash.
- **No name reuse.** A local artifact may not reuse the name of a bundled or
  installed artifact of the same type, nor of another local artifact of the
  same type at its own level (RFC 0003).
- **Patches.** A patched copy of an existing artifact is renamed
  `<Original>Patch<Author>` (e.g. `AdS5xS5PatchSmith`) and declares
  `patch_of = "<Original>@<version>"` in its common header. While active it
  replaces the original whenever the original's name is requested (never for
  fully qualified names), with a one-time notice. Local patches are active
  automatically. Installed patches are active only when the project enables
  them, per type:
  ```toml
  [patch.Method]
  GaussKronrod = "GaussKronrodPatchSmith"

  [patch."sugra.SUGRASolution"]
  AdS5xS5 = "AdS5xS5PatchSmith"
  ```
  Patches locked with `active = true` (those that actually replaced their
  original) are active when reproducing from a lockfile; other locked
  patches are not (RFC 0003). A
  version mismatch between `patch_of` and the available original gives a
  warning.
- **Publishing.** An artifact cannot be published while anything it refers to
  is local: its dependencies, and its provenance lockfile if it has one,
  including `in+` entries whose container is local. For
  each local artifact, the author either **includes** it in the archive under
  `provenance/<type-id>/<Name>/` (`source = "included+..."`) or **publishes**
  it to a registry first (`source = "registry+..."`). In both cases the
  `sha256` must stay the same, so readers get exactly what was used. If the
  local artifact changed since it was used, publishing stops until the exact
  version is restored or the work is redone. The generic
  `rtm artifacts publish` asks which option to use, or takes
  `--include-local` / `--publish-local <registry>`.

### Type evolution

When a plugin bumps a type's major version (e.g. `sugra.SUGRASolution@1` →
`@2`), **artifacts published under the old version must stay loadable** by the
new plugin (resolved Q4). This is done with **migrations**:

- A plugin that bumps a type's major version **must implement `migrate`** for
  the step from the previous version. Loading an older artifact chains the
  steps (1→2→3…).
- Migration happens **in memory at load time**. The published artifact is never
  modified, so its hash and signatures stay valid. The lockfile pins the
  original artifact and the plugin version, so the migrated result is
  reproducible.
- After migrating, the plugin's built-in **quick checks run on the migrated
  artifact**, so a faulty migration is caught immediately *(decided
  2026-12-04)*. They run once per artifact hash and plugin version, and the
  outcome is cached. The artifact's own `checks.rtm` was written for the old
  format, so it is skipped on install (with a notice) and runs only on
  `CheckArtifact`. `CheckArtifact` always checks the migrated artifact; there
  a failure of an old-format `checks.rtm` is a warning saying the checks were
  written for `@1`, not an error *(decided 2026-12-04)*.

**The plugin decides what is optional.** For each piece of data a new version
introduces, the plugin declares whether it is *optional* or *required*. A
migration step returns one of three outcomes:

```rust
pub enum Migration {
    /// Everything converted.
    Complete(ArtifactDir),
    /// Converted, but optional data could not be derived. Each missing item
    /// is set to `Unknown` in the migrated artifact and reported as a warning.
    Partial { artifact: ArtifactDir, missing: Vec<MissingData> },
    /// Required data could not be derived. Loading stops with an error.
    Failed(MigrationError),
}
```

| Outcome | What the user sees |
|---|---|
| `Complete` | A warning that the artifact is outdated (published as `@1`, loaded as `@2`) |
| `Partial` | The outdated warning, plus one warning per missing optional item |
| `Failed` | An error that stops loading. It names the missing required data and the last plugin version that reads the artifact natively, and warns which other artifacts would stop loading if that plugin version were pinned |

Example warnings:

```
warning: AdS5xS5 1.0.0 is a sugra.SUGRASolution@1 artifact, loaded by migrating it to @2.
warning: AdS5xS5: optional field `isometry_group` is new in @2 and could not be derived; set to Unknown.
         The author can republish as @2; `rtm artifacts migrate AdS5xS5` creates a migrated copy.
```

```
error: AdS5xS5 1.0.0 (sugra.SUGRASolution@1) cannot be migrated to @2:
       required field `killing_spinors` is new in @2 and could not be derived.
       Options:
       - Use an @2 version of AdS5xS5 that includes `killing_spinors`, if one is
         published, or ask its authors to publish one.
       - Pin SugraPlugin 1.4.x in rtm.toml; it reads @1 artifacts natively.
         Note: a project loads only one version of a plugin, so artifacts that
         need @2 will stop loading. In this project that affects:
           AdS4xS7 2.0.0 (sugra.SUGRASolution@2)
```

If the type comes from an engine module (a built-in extension or an
official module), it cannot be pinned per project, and the second option
reads *"Rebuild RT-Math with sugra 1.4.x, or use a release whose sugra module
reads @1 natively"* instead. Both remedies are given, because whether a
module is official depends on the release *(decided 2026-12-04)*.

The list at the end names the project's artifacts of the same type that need
the newer major version (from `rtm.toml` and `rtm.lock`). If none are known,
the note still appears, without the list, as a reminder that other artifacts
may need the latest version.

**Known limitation: mixed versions after a failed migration.** A project
loads only one version of each plugin. If it needs an `@1` artifact whose
migration fails *and* an artifact that exists only as `@2`, no single plugin
version loads both. This is accepted (resolved Q8). Making a field required
means the plugin cannot work without it, so reading old artifacts natively
or loading two plugin versions at once would undermine that promise. The
remedy is an `@2` version of the old artifact with the missing data added by
hand, published as a new version by its authors or as a patch
(`<Original>Patch<Author>`, see "Local artifacts and patches").

`rtm artifacts migrate <name>` writes the migrated copy to disk (only for
`Complete` or `Partial` outcomes), so the author can complete any missing
data, sign it and publish it as a new version.

### Registries stay generic

A registry **does not need to understand a type** to host it. It only reads
the common header and stores opaque, signed archives. All type-specific
validation happens on the client, by the plugin that defines the type.
Installing an artifact whose type no installed plugin defines is an error that
names the plugin providing it (the `"provider"` field of the index line).
Because `provider` is only a prefix, RT-Math looks the prefix up in the
**core registry's prefix list** (from the cached index), which records
whether a prefix belongs to a `Plugin` artifact (`core:sugra/SugraPlugin`)
or to an engine module. The error then gives the matching remedy:
`rtm add core:sugra/SugraPlugin`, or for an engine module *"rebuild RT-Math
with the lattice extension, or use a release that includes it"*. Both are
given because whether a module is official depends on the release *(decided
2026-12-04)*. A prefix that is not in the list (an unpublished plugin) gives
the prefix only.

### Security

A type's loader is plugin code, so it is trusted to the same degree as the
plugin (an official module or built-in extension, or a sandboxed WASM
plugin). RT-Math code
inside an artifact whose type has no `[capabilities]` table (results and
plugin types, e.g. `checks.rtm`) is evaluated **without I/O capabilities**,
like methods with no declared capabilities. Types with a `[capabilities]`
table (`Method`, `Package`, `Plugin`) follow the capability rules of RFC 0003
*(decided 2026-12-04)*. Data files (e.g. `fields.rtm`) are read in the
**data-only mode** of [RFC 0002](0002-language-syntax.md) *(decided
2026-12-04)*: expressions and plain assignments to symbols in the artifact's
own context, nothing else. Code such as `checks.rtm` cannot unprotect
built-ins or define symbols outside the artifact's context.

## Alternatives considered

- **A fixed set of built-in types** (methods, results, models, …): simple, but
  every new field needs an engine change, against the modularity principle.
- **Untyped generic artifacts** (any directory with a header): maximally
  flexible, but no validation, checks or loaders, so no better than zip files.
  Typed, plugin-defined artifacts get the flexibility *and* the tooling.

## Resolved questions

1. **Who defines types:** Resolved (2026-12-03): **plugins only**; since
   2026-12-04 **Rust code only**: plugins, built-in extensions and the
   engine's official modules. Packages build simple functionality on existing
   features; new kinds of objects need Rust. See "Who can define types".
2. **Lockfile:** Resolved (2026-12-03): **generic `[[artifact]]` entries** for
   every type, including methods and results (RFCs 0003 and 0004 updated).
3. **Type names:** Resolved (2026-12-03): **prefix required** for third-party
   types. Unprefixed names are reserved for core types.
4. **Type evolution:** Resolved (2026-12-03): old artifacts stay loadable through
   **mandatory `migrate` steps**. The plugin declares which new data is optional
   (a missing item gives a warning) and which is required (a missing item makes
   the migration fail with an error). See "Type evolution".
5. **Cross-type dependencies:** Resolved (2026-12-03): **one resolver for all
   types.** Revisit only if a concrete type needs special rules.
6. **Registry index paths:** Resolved (2026-12-03): the index directory is
   **always the type id**, for core and plugin types (`index/method/`,
   `index/sugra.sugrasolution/`; lowercased since 2026-12-04). RFCs 0003 and 0004 updated.
7. **Local artifacts and patches:** Resolved (2026-12-03): the method rules of
   RFC 0003 and RFC 0004 apply to **every type**: `path+`/`user+` locking,
   no name reuse, `<Original>Patch<Author>` patches with `patch_of`, and
   include-or-publish when publishing. See "Local artifacts and patches".
8. **Mixed versions after a failed migration:** Resolved (2026-12-04):
   **accepted as a limitation.** One plugin version per project; the error
   offers both remedies and lists the artifacts that pinning an older plugin
   would break. See "Known limitation" under "Type evolution".
9. **Built-in extensions, prefixes and checks:** Resolved (2026-12-04):
   built-in extensions can define types and are checked through the
   lockfile (now through its `[engine]` modules, RFC 0006); the core
   registry assigns prefixes; migrated artifacts run the plugin's quick checks once per artifact hash and plugin
   version; artifact data files are data-only. `Package` and `Plugin` become
   core types in RFC 0006.
10. **Gap review:** Resolved (2026-12-04): official modules define the core
    types through the same mechanism; the shared namespace holds prefixes
    (provider `sugra@1.5.0`); index paths are lowercased; install
    runs both the type's and the artifact's quick checks; the no-I/O rule
    applies only to types without a `[capabilities]` table; `rtm-plugin-api`
    has its own handle types.
11. **Second gap review:** Resolved (2026-12-04): `provider` is
    origin-neutral (`sugra@1.5.0`), so types of official modules and former
    extensions are recorded the same way.
12. **Third gap review:** Resolved (2026-12-04): an artifact of an older
    type version runs only the plugin's `checks()` on install, and its
    `checks.rtm` failures on `CheckArtifact` are warnings; remedies for a
    missing type come from the core registry's prefix list.
13. **Fourth gap review:** Resolved (2026-12-04): the prefix list only
    distinguishes plugins from engine modules, and errors for engine modules
    give both remedies (rebuild with the extension, or use a release that
    includes it).
14. **Fifth gap review:** Resolved (2026-12-04): only patches locked with
    `active = true` are active on reproduction; local artifacts may not
    reuse each other's names at the same level.
