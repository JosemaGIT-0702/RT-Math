# RFC 0004: Results

- **Status:** Accepted (2026-12-03)
- **Created:** 2026-12-03
- **Affects:** `rtm-artifacts` (shared registry machinery), later `rtm-registry`, `results/`

## Summary

A **result** is a versioned, documented, checkable piece of knowledge that is
expensive to compute and is reused: a table of master integrals, an IBP
reduction, splitting functions, anomalous dimensions, β-function
coefficients, matching coefficients. Results are a **separate artifact type**
from methods ([RFC 0003](0003-method-registry.md), resolved Q3). They have
their own manifest, directory layout, index tree, commands and session
functions, and share only the registry machinery: transport, hashing,
signatures, authentication and the lockfile.

## Motivation

In HEP today, results travel as arXiv ancillary files, email attachments and
`.m` files on personal websites. They usually lack versions, checksums,
provenance and a statement of conventions. Errors in them circulate for years
because there is no way to tell users that a file was wrong.

| Methods (RFC 0003) | Results (this RFC) |
|---|---|
| Algorithms: *how* to compute | Knowledge: *what* was computed |
| Executed | Loaded |
| Validated by **tests** (the method gives known answers) | Validated by **checks** (the data satisfies known constraints) |
| Swappable through interfaces | Referenced by name and version |

## Design

### Directory layout

```
results/qcd/splitting-functions/
├─ result.toml     manifest (required)
├─ data.rtm        the expressions (or data.rtmb, compressed binary, for large tables)
├─ README.md       contents and CONVENTIONS (required)
├─ checks.rtm      consistency checks (required)
├─ provenance.lock exact artifacts used to compute it (optional, see below)
└─ provenance/     local artifacts included at publish time (optional)
```

### Manifest (`result.toml`)

```toml
[result]
type        = "Result@1"                  # artifact type (RFC 0005)
name        = "SplittingFunctions"
version     = "3.0.1"
summary     = "QCD splitting functions P_ij to three loops."
license     = "CC-BY-4.0"                 # SPDX; data licenses recommended
authors     = ["..."]

[result.references]
arxiv = ["hep-ph/0403192", "hep-ph/0404111"]
doi   = []                                # e.g. a Zenodo DOI for archived copies

[result.conventions]                      # machine-readable, also explained in README
units               = "natural"           # core vocabulary (field-neutral)
expansion_parameter = "a_s = alpha_s / (4 pi)"
normalization       = "P_ij = sum_n a_s^(n+1) P_ij^(n)"
"hep.scheme"        = "MSbar"             # vocabulary extension of the hep module
"hep.gamma5"        = "Larin"

[result.provenance]                       # optional, filled automatically when
engine   = "rt-math@0.9.0"                # the result is produced by RT-Math
lockfile = "provenance.lock"              # exact methods/results used to compute it

[result.contents]                         # what the result defines
symbols = ["Pqq", "Pqg", "Pgq", "Pgg"]
```

- The `[result.conventions]` table is **mandatory**, even if it only says
  `none = "dimensionless pure numbers"` (`none` is a core key, see
  "Conventions vocabulary"). Convention mismatches are among the most
  common errors when reusing published results. See "Conventions vocabulary".
- When RT-Math itself produces a result, `provenance` records the engine
  version and the exact lockfile of the methods, results, packages,
  plugins and other artifacts used to compute it
  (see "Creating a result").
- `data.rtm` is **data only** *(decided 2026-12-04)*: expressions and plain
  assignments to symbols in the result's own context, read in the data-only
  mode of [RFC 0002](0002-language-syntax.md) ("Files and import"). A result
  cannot define rules, unprotect built-ins or touch other contexts.

### Creating a result

*(Decided 2026-12-04.)* A result is created from a session:

```wolfram
SaveResult["SplittingFunctions", <|"Pqq" -> pqq, "Pgg" -> pgg|>]
```

`SaveResult` writes a result directory with `data.rtm` (or `data.rtmb` for
large data) and `provenance.lock` filled in, plus templates for the manifest,
`README.md` and `checks.rtm`. `rtm results new <name>` creates the same
templates from the command line, for results whose data is written by hand.

`provenance.lock` records **only what was actually used**. The engine tracks
which artifacts (methods, results, packages, plugins, other types)
contributed to the saved symbols, and records just those, plus the `[engine]` table of
[RFC 0006](0006-project-manifest.md), listing only the engine modules the
result used. Unused entries of the project lockfile
are left out, so they never need to be included or published.

### Provenance with local methods

*(Added 2026-12-03.)* A result may have been computed with a local method: a
project's own method or a patched copy of an existing one, locked with a
`path+` or `user+` source (RFC 0003, "Local methods in the lockfile"). Readers
of the published result could not obtain that code, so **a result whose
`provenance.lock` contains a `path+` or `user+` entry, or an `in+` entry
whose container is local (a method from a package in `./packages/`, RFC 0003
"Methods shipped inside other artifacts"), cannot be published as is.**
For an `in+` entry the container is what gets included or published.
`rtm results publish` stops and names each local method. For every one of
them the author chooses one of two options:

1. **Include it with the result.** The method directory is copied into the
   result's archive under `provenance/Method/<Name>/`, and its lockfile entry
   is rewritten to point there:
   ```toml
   [[artifact]]
   type     = "Method@1"
   name     = "GaussKronrodPatchSmith"
   version  = "1.0.0"
   source   = "included+provenance/Method/GaussKronrodPatchSmith"
   sha256   = "…"                                           # unchanged
   patch_of = "GaussKronrod@1.0.0"
   active   = true
   ```
   The included method is covered by the result's registry signature (and
   author signature, if any). Its own `license` field still applies to it.
2. **Publish it to a method registry.** The method is published first (RFC
   0003), and its entry is rewritten to the registry source, with the
   namespace it was published under:
   ```toml
   namespace = "numeric"
   source    = "registry+https://methods.example.org/rtm"
   ```

In both cases **the `sha256` must stay the same**: the code readers get must be
exactly the code that ran. `rtm results publish` checks the method directory's
hash against `provenance.lock` before doing either. If the method was edited
after the result was computed, publishing stops: the author either restores
the exact version that ran or recomputes the result. A patched method never
needs renaming at this point, because it already has its own name
(`<Original>Patch<Author>`, RFC 0003 "Patched methods") before it is first
used.

`rtm results publish` takes the choice as an option (`--include-local`, or
`--publish-local <registry>`, as for every artifact type in RFC 0005) and
otherwise asks interactively.

### Session functions (separate from the method functions)

```wolfram
LoadResult["example-lab:qcd/SplittingFunctions@3"]   (* defines symbols in context SplittingFunctions` *)
Results[]                                            (* installed results *)
ResultInformation["SplittingFunctions"]              (* manifest, conventions, references, files *)
CheckResult["SplittingFunctions"]                    (* run checks.rtm *)
CiteResult["SplittingFunctions"]                     (* BibTeX for the result and its references *)
```

A **patched result** (`SplittingFunctionsPatchSmith`, RFC 0005 "Local
artifacts and patches") loads into the **original's context**
(``SplittingFunctions` ``) *(decided 2026-12-04)*, so code written against
the original runs unchanged with the patch.

**Context collisions are an error** *(decided 2026-12-04)*. Short names are
unique only within one registry namespace, so two results (or a result and
a package) could claim the same context. (Two versions of one result cannot
meet: a project resolves one version of every artifact, RFC 0006.)
Loading an artifact into a context that is already in use is an error that
names both, as for packages ([RFC 0006](0006-project-manifest.md)).
``LoadResult[..., "Context" -> "QCD3`"]`` loads a result into another context
instead. A patch still loads into its original's context, in place of the
original.

Command line: `rtm results new | install | update | check | publish | yank`.

### Checks

`checks.rtm` contains assertions the data must satisfy: known limits,
symmetries, sum rules, comparisons with independent numerical values. Like
method tests, checks are marked `quick` or `slow`. Quick checks run on install,
and a failure blocks the install unless `--force` is given (same policy as RFC
0003, Q6).

### Conventions vocabulary

Convention keys come in three layers (resolved Q5):

1. **Core vocabulary**, defined by the engine and **not specific to any
   scientific field**. Initial list: `units`, `metric_signature`,
   `normalization`, `expansion_parameter`, `fourier_convention`,
   `index_convention`, `conventions_reference` (a paper whose conventions are
   followed) and `none` (no conventions apply; its value is a free-text
   explanation, and it must be the only key). The list may grow, but only
   with field-neutral keys.

   Three of these keys have **closed value lists** *(decided 2026-12-04)*.
   Each list includes `other`, an escape value that is never compared:

   | Key | Values |
   |---|---|
   | `units` | `natural`, `SI`, `Gaussian`, `Heaviside-Lorentz`, `atomic`, `geometrized`, `other` |
   | `metric_signature` | `+---`, `-+++`, `euclidean`, `other` |
   | `fourier_convention` | the `{a, b}` parameters of the transform `sqrt(\|b\| / (2π)^(1−a)) ∫ f(x) e^(i b k x) dx`: `{0,1}`, `{1,-1}`, `{-1,1}`, `{0,-2pi}`, `other` |

2. **Extension vocabularies**, registered by plugins, built-in extensions
   and official modules, and namespaced by their prefix
   ([RFC 0005](0005-artifact-types.md), "Type names"): the `hep` module
   defines `hep.scheme` and `hep.gamma5`, a supergravity plugin
   `sugra.spinor_convention`, and so on. Packages can use these keys but not
   define new ones, because they have no prefix *(decided 2026-12-04)*. Each
   extension declares its allowed values and which values are compatible.
3. **Free keys**, allowed but never checked.

Only keys with a **fixed list of values** are compared *(decided
2026-12-04)*: the core keys `units`, `metric_signature` and
`fourier_convention` (except the value `other`), and every extension key
(extensions declare their values). When a calculation loads artifacts whose
values for such a key are **incompatible** (different, unless the extension
declares the two values compatible), RT-Math warns, naming both artifacts
and the conflicting key. This applies to every loaded artifact with a
conventions table, whatever its type ([RFC 0005](0005-artifact-types.md))
*(decided 2026-12-04)*. The free-text core keys (`normalization`,
`expansion_parameter`, `index_convention`, `conventions_reference`, `none`)
and free keys are shown in `ResultInformation` (and `ArtifactInformation`) but never
compared, because comparing text would give false warnings over spacing or
notation.

### Signatures

Every result is signed by the registry that publishes it (RFC 0003). Authors
**may additionally sign** their results with their own minisign key (resolved
Q2). Author-signed results are shown as *"signed by <author>"*, and the author
signature travels with the archive, so authorship survives mirroring to other
registries. Author signatures are optional.

### Large data

Resolved Q3: large results use a binary `data.rtmb` file built on the
self-contained flat term encoding of RFC 0001 (resolved Q5 there), so they can
be streamed. They support **lazy loading** per symbol and per chunk:
`LoadResult` reads only what a calculation actually uses. The exact binary
layout is fixed in Phase 4 together with `rtm-poly`. Two properties are fixed
now *(decided 2026-12-04)*:

- **Its own symbol table.** Symbol ids are valid only inside one process
  (RFC 0001), so each `data.rtmb` lists the symbol names it uses, sorted by
  name, and its terms refer to symbols by rank in that list (RFC 0001,
  resolved Q5). The ranks are mapped to the reader's ids when the file is
  opened, and the stored terms stay in canonical order and byte-comparable
  within the file. Combining terms from two files first remaps their ranks to
  a combined table (RFC 0001, resolved Q5) *(decided 2026-12-04)*. The
  stored order is guaranteed for the result's own context: loaded under
  another context (the `"Context"` option), the affected sums are re-sorted
  in memory as their chunks are loaded, and the file is unchanged *(decided
  2026-12-04)*. Each file also records the **canonical-order version** it
  was written with (RFC 0001: the order changes only in a major engine
  release). A reader whose order differs re-sorts the affected sums in
  memory in the same way *(decided 2026-12-04)*.
- **A tree fallback.** The flat encoding is built for sums of products.
  Parts that do not fit it (e.g. `HPL[{1, 0, 1}, x]` or `Gamma[1 - ε]` inside
  a coefficient) are stored as ordinary expression trees, so any expression
  can be stored.

### Errata

Publishing a corrected version and **yanking** the old one is the errata
mechanism. Any project whose lockfile pins a yanked version gets a warning on
its next run, with the reason the publisher recorded (`yank_reason` in the
index line, RFC 0003):

```
warning: SplittingFunctions 3.0.0 was yanked: "sign error in Pgq^(2) C_F^3 term".
         3.0.1 is available. Run `rtm results update SplittingFunctions`.
```

Yank status comes from the cached registry index (RFC 0003, "Remote
registries"), so this check needs no network during a run.

**Yanks propagate through provenance** *(decided 2026-12-04)*. If a result
was computed from a yanked artifact, projects that use it are warned too:

```
warning: AnomalousDimensions 1.2.0 was computed from SplittingFunctions 3.0.0,
         which was yanked: "sign error in Pgq^(2) C_F^3 term".
```

### Registry

Results live under `index/result/<namespace>/<name>` in a registry that lists
`"Result"` in its `config.json` (see RFC 0003; the index directory is always the
type id, lowercased, RFC 0005). Index lines have the same
shape as for methods, without `implements`. They are locked in `rtm.lock` as
generic `[[artifact]]` entries with `type = "Result@1"` (RFC 0005).

## Alternatives considered

- **Results as a kind of method** (a method that returns a constant): reuses
  everything, but blurs testing versus checking and executing versus loading,
  and makes conventions and citation awkward. Rejected: separate interfaces
  were explicitly requested.
- **Leaving results to Zenodo or HEPData:** good for archiving, but no
  versioned *loading* into a calculation, no errata propagation and no
  lockfile. Instead RT-Math **integrates** with them: a result can cite its
  Zenodo DOI, and publishing can optionally deposit an archive copy.

## Resolved questions

Questions 1–6 were resolved on 2026-12-03, the rest on 2026-12-04.

1. **Model definitions:** not a core type. Instead, **artifact types are
   extensible**: plugins, built-in extensions and official modules can define
   new prefixed types (e.g. a supergravity plugin's `sugra.SUGRASolution`, or
   the official `hep` module's `hep.Model`). Methods and results are the
   first two types, defined through the same mechanism. Specified in
   [RFC 0005](0005-artifact-types.md).
2. **Trust:** registry signature plus checks as the baseline. **Author
   signatures are optional.** See "Signatures".
3. **Large data:** a flat-term-based `data.rtmb` format with lazy loading.
   Layout fixed in Phase 4. See "Large data".
4. **Bundled results:** standard results will live in the project's **core
   registry** (see RFC 0003, "Core registry"), licensed **CC0-1.0**. A snapshot
   of the core registry will later be bundled with RT-Math. *Deferred: not a
   focus yet.*
5. **Conventions vocabulary:** a small **field-neutral core vocabulary** plus
   namespaced extension vocabularies from plugins and packages, plus unchecked
   free keys (since the gap review, only plugins, built-in extensions and
   official modules define vocabularies). See "Conventions vocabulary".
6. **Results computed with local methods:** they cannot be published while
   their provenance points to `path+` or `user+` sources. Each local method is
   either **included in the result's archive** or **published to a method
   registry**, and the lockfile entry is rewritten to the new source with the
   same hash. See "Provenance with local methods".
7. **Creating results and their data:** Resolved (2026-12-04): results are
   created with `SaveResult` or `rtm results new`; `provenance.lock` records
   only the artifacts actually used plus the engine build; `data.rtm` is data
   only; `data.rtmb` carries its own symbol table and a tree fallback. See
   "Creating a result" and "Large data".
8. **Conflicts, patches and errata:** Resolved (2026-12-04): only fixed-value
   convention keys are compared; a patched result loads into the original's
   context; yank warnings come from the cached index and propagate through
   provenance. See "Conventions vocabulary", "Session functions" and
   "Errata".
9. **Gap review:** Resolved (2026-12-04): loading two artifacts into one
   context is an error, with a `"Context"` option to load elsewhere;
   conventions are compared across all loaded artifacts and warn on
   incompatible values; only plugins, built-in extensions and official
   modules define vocabularies; `data.rtmb` terms refer to symbols by
   name-sorted rank.
10. **Second gap review:** Resolved (2026-12-04): `units`,
    `metric_signature` and `fourier_convention` have closed value lists with
    an uncompared `other`; `none` is a core key.
11. **Third gap review:** Resolved (2026-12-04): `data.rtmb` terms are
    byte-comparable within one file and remapped when files are combined;
    `in+` entries with a local container block publishing like `path+`.
12. **Fourth gap review:** Resolved (2026-12-04): a `data.rtmb`'s stored
    order is guaranteed for its own context; loading under another context
    re-sorts the affected sums in memory.
13. **Sixth gap review:** Resolved (2026-12-04): a `data.rtmb` records the
    canonical-order version it was written with, and an engine with another
    order re-sorts the affected sums in memory on load.
