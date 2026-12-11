# Contributing to RT-Math

Thanks for your interest! RT-Math has finished **Phase 1**: the design is
settled in the RFCs in [`docs/rfcs/`](docs/rfcs/), and the number library
`rtm-num`, the expression core `rtm-core`, the parser and printers (including
`TeXForm`) in `rtm-lang` and the `rtm` REPL (`apps/rt-math`) are done; the
evaluator (Phase 2) comes next. The most valuable
contributions right now are comments on the RFCs and reviews of `rtm-num`,
`rtm-core`, `rtm-lang` and the REPL.

## Developer Certificate of Origin (DCO)

You keep the copyright to your contributions. To confirm that you have the
right to submit them under this project's licenses, every commit must be
signed off:

```
Signed-off-by: Your Name <your.email@example.org>
```

`git commit -s` adds this line automatically. Pull requests with commits that
lack a sign-off cannot be merged.

By signing off you certify the following (from <https://developercertificate.org>):

```
Developer Certificate of Origin
Version 1.1

Copyright (C) 2004, 2006 The Linux Foundation and its contributors.

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.


Developer's Certificate of Origin 1.1

By making a contribution to this project, I certify that:

(a) The contribution was created in whole or in part by me and I
    have the right to submit it under the open source license
    indicated in the file; or

(b) The contribution is based upon previous work that, to the best
    of my knowledge, is covered under an appropriate open source
    license and I have the right under that license to submit that
    work with modifications, whether created in whole or in part
    by me, under the same open source license (unless I am
    permitted to submit under a different license), as indicated
    in the file; or

(c) The contribution was provided directly to me by some other
    person who certified (a), (b) or (c) and I have not modified
    it.

(d) I understand and agree that this project and the contribution
    are public and that a record of the contribution (including all
    personal information I submit with it, including my sign-off) is
    maintained indefinitely and may be redistributed consistent with
    this project or the open source license(s) involved.
```

> **Note for academics:** in many countries, code you write as part of your
> employment (including PhD contracts and postdoc positions) belongs to your
> employer by default. Check with your institution before contributing
> substantial work.

## Licensing of contributions

Your contribution is licensed under the license of the files it touches. See
[LICENSING.md](LICENSING.md). New files must start with the appropriate SPDX
header.

## Development

RT-Math tracks the **latest stable Rust**: `rust-version` in `Cargo.toml` is
raised with each stable release, and CI builds with the latest stable. Run
`rustup update` if the build asks for a newer compiler.

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```

## RFC process

Significant design decisions are written up as RFCs in `docs/rfcs/`, starting
from [`0000-template.md`](docs/rfcs/0000-template.md). An RFC moves from
**Draft** → **Accepted** (or **Rejected**) once its open questions are resolved.
Implementation should not get ahead of an accepted RFC for core data
structures, the language, or the method registry.
