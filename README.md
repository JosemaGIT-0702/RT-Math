# RT-Math

An open-source engine for **analytic (symbolic) and numerical computation**,
written in Rust, aimed first at High Energy Physics and useful across the
sciences.

> **Status: Phase 1 done, Phase 2 under way.** The design is settled in
> [`docs/rfcs/`](docs/rfcs/). Three libraries are done: the numbers
> (`rtm-num`: integers, rationals, arbitrary-precision reals, prime
> fields and complex numbers), the expression core (`rtm-core`:
> expressions, symbols, attributes and the canonical order) and the
> language (`rtm-lang`: the parser and the `FullForm`, `InputForm` and
> `TeXForm` printers). So is the `rtm` command, a REPL that reads
> statements and writes them back, but does not evaluate them yet. The
> evaluator ([RFC 0007](docs/rfcs/0007-evaluator.md)) is being built: its
> library (`rtm-eval`) runs sessions on a thread of their own and follows
> Mathematica's evaluation sequence, with attributes, the evaluation
> limits, messages located in the source, definitions (`x = …`,
> `f[x_] := …`) tried in a documented order, replacement (`/.`, `//.`)
> and the matching functions (`Cases`, `Position`, `FreeQ` …), on the
> pattern matcher of `rtm-pattern`, but has no arithmetic yet.

## Goals

- **Familiar:** a Wolfram-like language (`f[x_] := x^2`, `expr /. a -> b`), so
  moving existing work is cheap.
- **Modular:** a small core, with calculus, numerics, polynomial algebra and
  physics-specific functionality as separate crates on top of it.
- **Extensible three ways:**
  - **Plugins:** new Rust code, compiled to WASM and loaded into the engine
    at runtime through a stable, permissively licensed API.
  - **Built-in extensions:** Rust crates compiled into the RT-Math binary
    through the same API.
  - **Packages:** code written in the RT-Math language itself.
- **Open methods:** every algorithm a function uses (e.g. each numerical
  integration rule) is human-readable source plus Markdown documentation in
  an accessible directory. You can read it, override it, or add your own.
- **Shareable methods:** institutions can publish method repositories that
  anyone can use through a simple remote registry protocol, with or without
  credentials.
- **Reproducible:** a lockfile records the exact versions and hashes of the
  methods, results, packages, plugins and other artifacts behind a
  calculation, and the engine build.

## Trying it

With the [latest stable Rust](https://rustup.rs):

```sh
cargo run --release -p rt-math                 # the REPL
echo 'a - 2b // FullForm' | cargo run -q -p rt-math
echo 'x^2/y // TeXForm' | cargo run -q -p rt-math   # \frac{x^2}{y}
cargo install --path apps/rt-math              # installs the `rtm` command
```

The REPL colors the input as you type, completes names with Tab and keeps
a history; see the [`rt-math` crate docs](apps/rt-math/src/lib.rs) for the
keys. It shows what each statement reads as; nothing is computed until the
evaluator arrives in Phase 2.

## Layout

```
crates/     engine crates (see ARCHITECTURE.md)
apps/       end-user programs (the `rtm` CLI)
methods/    bundled, inspectable methods
docs/       documentation and RFCs
LICENSES/   full license texts
```

## Licensing

The engine is **MPL-2.0**, the plugin API is **MIT OR Apache-2.0**, and the docs
are **CC-BY-4.0**. See [LICENSING.md](LICENSING.md) for details and
[CONTRIBUTING.md](CONTRIBUTING.md) for how to contribute (DCO sign-off).

RT-Math is not affiliated with Wolfram Research. "Wolfram" and
"Mathematica" are trademarks of Wolfram Research, Inc.
