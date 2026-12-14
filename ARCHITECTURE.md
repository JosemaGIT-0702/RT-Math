# Architecture

## Crate map and layering

Arrows mean "depends on". Dependencies are added to `Cargo.toml` only once code
actually uses them, so this diagram is the **intended** layering.

```
rt-math         → rtm-lang, rtm-core, rtm-eval
rtm-eval        → rtm-core, rtm-num, rtm-lang, rtm-pattern, rtm-artifacts, rtm-plugin-api
rtm-lang        → rtm-core
rtm-pattern     → rtm-core, rtm-num
rtm-artifacts   → rtm-core, rtm-lang, rtm-plugin-api
rtm-core        → rtm-num
rtm-num         → (nothing from this workspace)
rtm-plugin-api  → (nothing from this workspace; MIT OR Apache-2.0)

Higher-level crates register their functions the same way plugins and
built-in extensions do:
rtm-poly        → rtm-core, rtm-num, rtm-plugin-api
rtm-numeric     → rtm-core, rtm-num, rtm-artifacts, rtm-plugin-api
```

| Crate | Responsibility | Phase |
|---|---|---|
| `rtm-num` | Big integers, rationals, finite fields, arbitrary-precision reals, complex numbers | 1 (complex numbers: 2; ball arithmetic: 3) |
| `rtm-core` | Expressions, symbols, canonical order | 1 |
| `rtm-lang` | Parser, `FullForm`/`InputForm`/`TeXForm` (LaTeX) printers | 1 |
| `rtm-pattern` | Pattern matching (incl. associative-commutative), rules | 2 |
| `rtm-eval` | Evaluator, attribute handling, definitions, scoping, messages, built-in functions (arithmetic, `Expand`, …; [RFC 0007](docs/rfcs/0007-evaluator.md)) | 2 |
| `rtm-artifacts` | Artifacts of every type: manifests, resolution, local artifacts and patches, lockfiles | 3 |
| `rtm-numeric` | `NIntegrate`, `NSolve`, ODEs, linear algebra | 3 |
| `rtm-poly` | Multivariate polynomials, GCD, factorization, rational functions | 4 |
| `rtm-plugin-api` | Stable interface for plugins, built-in extensions and higher-level crates: compiled method interfaces and artifact types (Phase 3), WASM component interface (Phase 5) | 3 (WASM: 5) |
| `apps/rt-math` | REPL (on the `reedline` line editor) and script runner; installs the `rtm` command | 1+ |

Planned later crates: `rtm-registry` (remote registry client and publishing
tools; registries are static, phase 6),
`rtm-calculus` (`D`, `Integrate`, `Series`, `Limit`; phase 7, replacing
the Phase 2 example package `D`, which only proves that users can extend
RT-Math in its own language), `rtm-hep` (Dirac
and color algebra, tensors, IBP; phase 7), `apps/rtm-jupyter` (phase 8), and a
FORM-style streaming mode for huge expressions (after phase 8; see RFC 0001, Q5).

## Principles

1. **The core knows no mathematics beyond arithmetic.** Calculus, numerics and
   physics live in higher crates and register functions through the same
   interface third-party plugins use. If a built-in module can't be written
   that way, the plugin API is not good enough yet.
2. **Methods are data, not hidden code.** Any function with more than one way
   to compute something dispatches to methods found by the method registry
   ([RFC 0003](docs/rfcs/0003-method-registry.md)). Reusable computed
   knowledge (master integrals, splitting functions, …) is shared as
   **results**, a separate artifact type with its own interface
   ([RFC 0004](docs/rfcs/0004-results.md)).
3. **Three kinds of extension** ([RFC 0006](docs/rfcs/0006-project-manifest.md)).
   *Packages* are RT-Math code run at runtime, and can declare their own
   method interfaces. They are how users extend RT-Math in its own
   language: everything RT-Math itself ships is native Rust (RFC 0007). *Plugins* are Rust compiled to WASM components, loaded
   at runtime, sandboxed and pinned per project. Native code from remote
   registries is accepted only as WASM (plugins and `wasm` methods). *Built-in extensions* are Rust crates
   compiled into the binary (fastest, needs a rebuild); they are never
   loaded, and the lockfile checks them.
4. **Reproducibility is a feature.** Every artifact resolution (methods,
   results, packages, plugins, other artifact types) and the engine build can
   be recorded in a lockfile.
5. **`rtm-plugin-api` stays independent.** It is MIT/Apache-licensed and must
   not depend on MPL crates (see [LICENSING.md](LICENSING.md)). It defines its
   own types for expressions, reals and sessions, which the engine maps to
   its internal ones.

## Roadmap

| Phase | Deliverable | Milestone that proves it works |
|---|---|---|
| 0 | Repo, licensing, design RFCs | RFCs 0001–0006 accepted |
| 1 | `rtm-core` + `rtm-num` + parser/printer + REPL | Input parses, builds and prints back (`FullForm`, `InputForm`) unchanged; core benchmarks |
| 2 | Pattern matcher + evaluator ([RFC 0007](docs/rfcs/0007-evaluator.md)) + local packages (`./packages/`; not yet locked) | `Expand[(a+b)^20]`, correct and fast; `D` (differentiation) written *as a user package* (`docs/examples/packages/SimpleCalculus/`) |
| 3 | `rtm.toml` + lockfile (packages and methods), local method registry, compiled interfaces in `rtm-plugin-api`, `rtm-numeric`, ball arithmetic in `rtm-num` (changes results, RFC 0001) | `NIntegrate` with 3 swappable, inspectable methods |
| 4 | Polynomials / rational functions | `Together`, `Factor`, `Apart`, `Simplify` v1 |
| 5 | Plugin API (WASM) | A third-party plugin adds a function |
| 6 | Remote registry, results | Install a method and a result from a git-hosted registry |
| 7 | HEP layer (`rtm-hep`: Dirac traces, tensors) and `rtm-calculus` (`D`, `Integrate`, `Series`, `Limit`) | A tree-level QED cross section end to end |
| 8 | Jupyter kernel, rendered (typeset) output in notebooks, Python bindings | Day-to-day usability |
