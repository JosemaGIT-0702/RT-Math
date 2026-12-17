# RFC 0001: Expression representation

- **Status:** Accepted (2026-12-03)
- **Created:** 2026-12-02
- **Affects:** `rtm-core`, `rtm-num`

## Summary

Every value in RT-Math is an **expression**: either an atom (symbol, number,
string) or a *normal expression* `head[arg1, arg2, ...]` whose head is itself
an expression. This is the Wolfram model. This RFC fixes the in-memory
representation, symbol handling, attributes, canonical ordering and the number
tower, because everything else is built on them and they are expensive to
change later.

## Motivation

Expression representation decides the performance of everything else.
Symbolic HEP calculations routinely produce sums with 10⁵–10⁸ terms. Equality
tests, hashing, sorting of commutative arguments and memory overhead per term
dominate the running time. Getting this wrong is the most common reason
computer algebra systems become unusable at scale.

## Design

### The expression type

```rust
pub struct Expr(Arc<Node>);          // cheap clone, shareable across threads

enum Node {
    Symbol(SymbolId),                // interned, see below
    Number(Number),                  // rtm-num's Number: Integer, Rational
                                     // (normalized, denominator > 1) or Real
    String(Box<str>),                // the node is already shared through Expr
    Normal { head: Expr, args: Box<[Expr]>, meta: Meta },
}

struct Meta {
    hash: u64,                       // structural hash, computed once at construction
    flags: Flags,                    // e.g. "fully evaluated", "contains patterns", "numeric"
}
```

- Numbers are stored as one `rtm-num` `Number`, which already guarantees
  that a rational's denominator is greater than 1, and orders and hashes
  numbers itself *(decided 2026-12-08)*. Finite-field elements (`Zp`) are not
  `Number`s and are not stored in expressions for now.
- `Expr` is **immutable**. Transformations build new expressions and share
  unchanged subtrees.
- The structural hash is computed at construction, so hashing and the fast
  path of equality (`hash differs ⇒ not equal`) are O(1).
- The hash has **no random seed** *(decided 2026-12-09)*: an expression
  hashes the same on every run, so hash-table order can never make output
  differ between runs. Crafted inputs could therefore be made to collide on
  purpose, which slows hash tables down but never gives a wrong result,
  since equality still compares structure. A random seed is added once
  RT-Math reads input from untrusted sources (a public server, remote
  registries). The hash is never stored or shown, so that changes no output.
- `flags` cache facts the evaluator needs often. In particular, an
  "evaluated against definitions version N" stamp lets the evaluator skip
  re-evaluating unchanged subexpressions. Wolfram does the same. The stamp is
  the only part of a node that changes after construction. It is updated
  atomically and never affects the expression's value, hash or order.
  Because definitions are per session (see "Symbols") while nodes are
  shared, a stamp must identify **both the session and its definitions
  version** *(decided 2026-12-04)*, so one session's stamp never makes
  another skip an evaluation. *Implemented as (decided 2026-12-09):* stamps
  come from **one counter for the whole process**, and a session takes a
  fresh stamp whenever its definitions change. No two sessions or versions
  ever share a stamp, which gives the pair's guarantee in a single 64-bit
  word that never wraps (a split such as 32/32 bits could wrap in a long
  session and wrongly skip an evaluation). Only normal expressions carry a
  stamp; evaluating an atom is a single lookup anyway.
- Besides the stamp, a node's **flags** depend only on its structure and
  are set at construction *(decided 2026-12-09)*. They share the hash's
  64-bit word (8 bits of flags, 56 of hash) to keep nodes small. The first
  flag is "contains a pattern construct" (`_`, `x_`, `a | b`, …); a flag
  like "numeric" depends on per-session attributes, so it cannot be a node
  flag.
- **Associations** are atoms, as in Mathematica (`AtomQ[<|a -> 1|>]` is
  `True`): a new kind of node holds the rules in insertion order with a
  hash index on the keys. An association hashes and orders exactly like the
  normal expression `Association[rule, …]` with its rules in insertion
  order, so hashing and the canonical order stay structural *(decided
  2026-12-11, [RFC 0007](0007-evaluator.md))*.
- The `Node` layout stays private. All access goes through methods on `Expr`,
  so the storage can change later (see Alternatives) without breaking
  dependents.

### Symbols

- Symbols are interned into a global `SymbolTable` and referenced by a
  `SymbolId(u32)`. Testing two symbols for equality is an integer comparison
  (their *order* is by name, see "Canonical order"). The global
  table holds **only names and ids**, plus a creation flag for temporary
  symbols (see below) *(decided 2026-12-04)*; nothing in it
  changes the meaning of a symbol.
- Every symbol has a **context** (namespace), using Wolfram conventions:
  ``System` `` for built-ins, ``Global` `` for user code, ``Package`Private` ``
  for package internals.
- Symbols have **attributes**, stored as a bitset **per session** in the
  evaluator (`rtm-eval`), not in the global table. Two sessions in one
  process (e.g. two notebooks served by one kernel, or tests run in parallel)
  are therefore independent: `SetAttributes[f, Listable]` in one does not
  change `f` in the other, yet both can share expressions because ids are
  global. The initial set mirrors Wolfram's semantics, since users will
  expect it: `Flat`, `Orderless`, `OneIdentity`,
  `Listable`, `HoldFirst`, `HoldRest`, `HoldAll`, `HoldAllComplete`,
  `SequenceHold`, `NumericFunction`, `Protected`, `Locked`, `ReadProtected`,
  `Constant`, `Temporary`.
- Definitions (`DownValues`, `UpValues`, `OwnValues`, …) are also stored per
  session in the evaluator, so the core stays free of evaluation semantics.
- **Temporary symbols are collected** *(decided 2026-12-04)*. Symbols created
  by `Module` and similar constructs (`x$123`) carry the `Temporary`
  attribute and are reference-counted. Once no expression or definition
  refers to one any more, it is forgotten and its id is reused. Ordinary
  symbols are never freed. Whether a symbol is temporary is fixed when it is
  created and stored as a **creation flag in the global table**, next to its
  name and id; the per-session `Temporary` attribute mirrors that flag, so no
  session decides for another *(decided 2026-12-04)*. *Phasing (decided
  2026-12-08):* Phase 1 stores the creation flag; reference counting and id
  reuse arrive in Phase 2 with `Module`, the first construct that creates
  temporary symbols. *Mechanism (decided 2026-12-11, RFC 0007):* the table
  counts the expression nodes of each temporary symbol (ordinary symbols
  are not counted); after each top-level evaluation, a temporary symbol
  that nothing but its own definitions refers to loses its definitions and
  its id is reused. *Implemented as (decided 2026-12-14):* a symbol node
  knows whether its symbol is temporary, and counts itself in the table
  when it is made and when it goes. `SymbolId::node_count` gives the count;
  `SymbolId::release` frees a temporary symbol whose count is zero (its
  name is forgotten, its id goes to the next temporary symbol, and making a
  node of the released id panics); `SymbolId::generation`, the number of
  times an id was released, tells per-session data kept under a reused id
  apart. Deciding when to release is the evaluator's (RFC 0007, step 9).

### Canonical order

A total order on expressions, used to sort arguments of `Orderless` heads
(`Plus`, `Times`, …) into a canonical form. **RT-Math defines its own order**
(resolved Q4). It does not try to match Wolfram's `Sort` order. The order is
**structural** *(decided 2026-12-04)*: it does not compare hashes, so the hash
function can change without changing any output. **Symbols are ordered by
their full name** (context and name), never by `SymbolId`, because ids depend
on the order in which symbols were created *(decided 2026-12-04)*. It is
designed so that two flat-encoded terms can be compared by their bytes
(resolved Q5), and it must be:

- **total and deterministic** across runs, platforms and thread counts,
  because the same input must always print the same output for reproducibility;
- **stable within a major engine version.** It changes only in a major
  release, with a release note. Stored results record the order version they
  were written with and are re-sorted in memory when an engine with another
  order reads them (RFC 0004, "Large data") *(decided 2026-12-04)*;
- **documented** in the user docs, since output follows it unless a printer
  reorders terms for display (see below).

The ranking *(decided 2026-12-08)*: numbers, then strings, then symbols,
then normal expressions. Numbers follow `Number`'s total order. Normal
expressions compare their heads, then their arguments left to right, and a
shorter argument list that is a prefix of a longer one comes first, so
`3 + "s" + a + f[a] + f[a, b] + f[b] + g[a]` is in canonical order.

Hashes are still used for the fast path of equality and for hash tables.

The canonical order is **not** the order users sort with. `Sort`, `Order`,
`OrderedQ` and `Union` use a separate, documented **user order**: numbers by
value, then strings and symbols alphabetically, then normal expressions, close
to Wolfram's. *(Implemented 2026-12-16, RFC 0007 step 8c-1, as
`Expr::user_cmp`, checked against Mathematica 15 on generated lists.)* It is
Mathematica's order but for numbers (below): numbers first; products
compared factor by factor from the last, in the user order, with fewer
factors first and their numbers last (`x < 2 x < x y < x^2 y`,
`-x < x/2 < x`); powers by base, then exponent (`x^-1 < Sqrt[x] < x <
x^2 < y`); sums term by term from the last, their numbers last (`-1 + x <
x < 1 + x`, `a < a + b < b`); then strings, symbols and other normal
expressions, these by head, then number of arguments, then arguments
(`f[b] < f[a, b] < g[a]`). Strings and symbols compare alphabetically,
small letters before capitals at the first difference (`a < A < ab < aB <
Ab < b`); symbols put digits before letters and `$` after them, strings
count punctuation and spaces only to break ties. Balls that overlap are ordered by midpoint and, for equal
midpoints, smaller radius first, so the user order stays total *(decided
2026-12-04)*. Numbers of different kinds with equal value are ordered exact
first, then machine reals, then balls: `1`, `1.`, then a ball around 1.
The canonical order is only how `Orderless` arguments are stored
([RFC 0002](0002-language-syntax.md), deviation 9).

The canonical order (used internally) is kept separate from the **display
order**. Printers may reorder terms for readability without changing the
stored expression. *Decided 2026-12-11 (RFC 0007):* `InputForm` and
`TeXForm` print the arguments of `Plus` and `Times` in the user order, so
an evaluated sum prints as Mathematica prints it
(`1 + a*b + c + x + x^2 + y + y^2`); `FullForm` shows the stored order.
*(Implemented 2026-12-16, RFC 0007 step 8c-2: only arguments in the
canonical order are sorted, so an unevaluated `Hold[b + a]` prints as
written, as in Mathematica.)*

### Number tower (`rtm-num`)

| Type | Representation |
|---|---|
| `Integer` | `i64` inline; promoted to a big integer on overflow |
| `Rational` | pair of integers, normalized; demoted to `Integer` when the denominator is 1 |
| `Real` | either a machine `f64` or an arbitrary-precision **ball** (see below) |
| `Complex` | a number with real and imaginary parts from the types above, an atom as in Mathematica (`AtomQ[1 + I]` is `True`); implemented in `rtm-num` early in Phase 2 *(decided 2026-12-09, replacing a `Complex[re, im]` normal expression)* |
| Finite fields | `Zp` elements for modular algorithms (polynomial GCD, rational reconstruction) |

**Complex numbers** *(decided 2026-12-11, Phase 2 step 2; the rules are
Mathematica's unless marked)*:

- **Storage.** Machine complex numbers hold two `f64` parts inline, so
  `Number` stays 32 bytes and they never allocate; exact and big-real
  complex numbers keep their two parts behind one pointer.
- **Normal form.** A machine part makes both parts machine reals
  (`1.5 + I/3` is `1.5 + 0.3333333333333333 I`). Otherwise each part keeps
  its own type: `1 + 2.`30 I` keeps the exact 1, and `2.`20 + 3.`30 I`
  keeps both precisions. An **exact** zero imaginary part makes the number
  real (`(1 + 2 I) + (1 - 2 I)` is the integer 2); an inexact one keeps it
  complex (`1. + 0. I`).
- **Arithmetic** works part by part with the rules of the real types:
  `(1 + 2 I) + 1.`30` is `2.`30 + 2 I`, its imaginary part still exact.
  Big-real parts are **correctly rounded** (each part is the exact value
  rounded once), like every big-real operation; machine parts use the
  standard formulas, with fused multiply-add and a division that cannot
  overflow. Undefined results are errors (`1/(0. + 0. I)`; `0^z` when
  `Re[z] <= 0`, while `0^(1 + I)` is 0).
- **Exact roots.** A power `z^(p/2)` of a negative or complex exact number
  is exact when the principal square root is a Gaussian rational:
  `(-4)^(1/2)` is `2 I`, `(3 + 4 I)^(1/2)` is `2 + I`, `(-4)^(3/2)` is
  `-8 I`. Higher roots (`(2 + 11 I)^(1/3)`, which Mathematica gives as
  `2 + I`) stay symbolic until Gaussian factorization arrives with the
  other deferred factorization work. `Sqrt[x]` is not a separate function:
  it evaluates to `Power[x, 1/2]`, as in Mathematica, and printers write it
  back as `Sqrt[x]`.
- **Inexact powers** *(decided 2026-12-11, step 2c)*. Integer powers of
  every complex number and square roots `z^(p/2)` of inexact negative or
  complex numbers have values: `(-4.)^(1/2)` is `0. + 2. I`,
  ``(-4.`30)^(1/2)`` is ``2.`30 I`` (exact zero real part, as in
  Mathematica). Big-real parts are correctly rounded. Machine parts use the
  standard formulas (repeated squaring with the machine product, the
  textbook square root without cancellation), built only from IEEE
  operations so that every platform gives the same digits; these may differ
  from Mathematica's last digit, which is not correctly rounded either.
  `z^0` keeps the type of `z` (`(1. + 1. I)^0` is `1. + 0. I`). Roots of
  degree 3 or more of inexact negative or complex numbers (`(-8.)^(1/3)`)
  and inexact or complex exponents (`2^I`) need the elementary functions of
  Phase 3; until then only `0^z` (0 for `Re[z] > 0`) and `1^z` (1) have
  values.
- **`Floor`, `Ceiling`, `Round`** apply to each part (`Floor[1.5 + 2.5 I]`
  is `1 + 2 I`), so they return a `Number`, not an `Integer`.
- **Order** *(deviation from Mathematica's `Sort`)*: by real part, then by
  imaginary part, each compared with `Number`'s own order (value, then exact
  before machine before big); a real number counts as having an exact zero
  imaginary part. So `-I < 0 < I` and `1 - 2 I < 1 - I < 1 + I`, where
  Mathematica's `Sort` compares the size of the imaginary part first
  (`0, -I, I`). The same order serves the canonical order and `Sort`
  (RFC 0002, deviation 9).

**Arbitrary-precision reals use ball arithmetic** (resolved Q3). A real number
is a midpoint `m` plus a rigorous error radius `r`, meaning the true value lies
in `[m − r, m + r]`, as in Arb/FLINT. Every operation propagates the radius,
so every printed digit is guaranteed correct, and a result that has lost all
precision says so instead of printing wrong digits. This deliberately differs
from Wolfram's significance arithmetic. `N[expr, n]` means "give `n` *guaranteed*
digits", and it raises the working precision internally until the ball is
small enough or a limit is hit. A literal with a precision mark, such as
``1.5`30``, is the ball `1.5 ± 1.5·10⁻³⁰`: it claims 30 correct digits
*(decided 2026-12-04)*.

**Machine reals are outside the guarantee** *(decided 2026-12-04)*. As with
Mathematica's `MachinePrecision`, they are plain `f64` values with no radius
and no guaranteed digits. `N[expr]` gives a machine real and `N[expr, n]`
gives a ball. An operation that mixes a machine real with a ball gives a
machine real.

**Comparing balls** *(decided 2026-12-04)*. For `a == b` with two balls:

| Balls | Result |
|---|---|
| One lies entirely inside the other | `True` |
| Disjoint | `False` |
| Overlap only partly | `Failure` ("not enough precision", RFC 0002 deviation 10) |

`True` therefore means "equal to the available precision", not "proven
equal", and this equality is not transitive. The first such comparison in a
session gives a warning saying so, and the warning can be silenced like the
warnings of RFC 0002 deviations 5, 6 and 8. `SameQ` (`===`) compares midpoint
and radius exactly, and the hash and canonical order use both.

*Phasing:* Phase 1 ships plain fixed-precision reals behind the `Real` API,
with the radius field present but not yet maintained. Ball arithmetic proper
lands in `rtm-num` in Phase 3, alongside `rtm-numeric`. The API does not
change between the two, but **results do** *(decided 2026-12-04)*: before
Phase 3 every radius is 0, so `==` on reals compares exactly and ``1.5`30``
carries no error radius. The Phase 3 release notes must say so.

**Backend:** pure-Rust [`dashu`](https://crates.io/crates/dashu) (MIT/Apache)
by default. `rug` (GMP/MPFR, LGPL) is an optional, off-by-default Cargo
feature for speed (see `LICENSING.md`, rule 4). `rtm-num` hides the backend
behind its own types.

*Machine elementary functions (decided 2026-12-16, RFC 0007 step 8e):*
`exp`, `log`, `sin`, `cos`, `tan` and real powers of machine numbers come
from the pure-Rust [`libm`](https://crates.io/crates/libm) crate (MIT), a
port of musl's, rather than from the platform's math library, so every
platform gives the same digits. Its results are within an ulp but not
always correctly rounded (`e^1.` is `2.7182818284590455`); correctly
rounded functions replace it in Phase 3, built with ball arithmetic.
CORE-MATH's correctly rounded C library was considered: its bindings need a
C compiler with 128-bit integers, which MSVC lacks.

### Packed arrays (Phase 3)

*(Decided 2026-12-17.)* Phase 3 adds **packed arrays**: a list whose
elements are all machine numbers of one type (machine integers, machine
reals or machine complex numbers) stored as one array of machine values;
nested lists, when rectangular, as one array with a shape. Numerical work
is mostly such arrays (event samples, Monte Carlo, histograms, numerical
linear algebra), and computing on them a node per element is what keeps
RT-Math from matching Mathematica there: `Sin` of 10⁵ machine reals takes
2.5 ms against Mathematica's 267 µs (RFC 0007, "Performance").

As in Mathematica, a packed array is a representation, not a type of the
language. It prints, compares (`===`), hashes and orders exactly as the
same list of number nodes, and patterns match it as a list (`{a_, b_,
c_}`). Mathematica, verified: ``Developer`ToPackedArray[{1., 2., 3.}] ===
{1., 2., 3.}`` and their `Hash`es agree; `{1, 2.}`, `{1. + I, 2.}`, lists
of rationals or of big integers, and ragged nested lists do not pack;
replacing an element by a symbol unpacks; `Range` and `Sin` of a packed
array give packed arrays. Built-ins then work on the whole array: the
numeric functions, `Plus` and `Times` element by element, `Total`, `Dot`,
`Part`, `Length`, with `Range` and `Table` giving packed results, in loops
over machine values that the compiler can vectorize.

**The argument API changes** *(chosen 2026-12-17)*. A packed array cannot
serve `Expr::args() -> &[Expr]` without making a node for each element.
`args()` therefore gives way to an access that serves both kinds of list:
the number of arguments, the argument at an index (an `Expr`, made on
demand for an element of a packed array), iteration, and the raw array
itself for the code that works on packed arrays. Every crate that reads
arguments (`rtm-pattern`, `rtm-eval`, the printers of `rtm-lang`) moves to
it. The alternative, a packed node that makes and keeps its ordinary list
the first time `args()` is asked, would keep the API, but any code that
does not know packed arrays would pay the full cost of the ordinary list
the first time it looks, and the array would be held twice.

Flat byte-encoded terms (alternative 2, Phase 4) rest on the same idea,
raw data instead of a node per element, so the new access is designed to
serve them too. A separate RFC settles the details before Phase 3's
implementation: the node layout; equality, hashing and the canonical order
agreeing with ordinary lists; when lists pack and unpack; and which
built-ins work on packed arrays first.

### Thread safety

`Expr: Send + Sync`. Symbol interning uses a concurrent table. Parallel
evaluation is not designed here, but nothing in this RFC may rule it out.

## Alternatives considered

1. **Global hash-consing** (every distinct expression stored exactly once;
   `Expr` is an index into an arena). Equality becomes O(1) everywhere and
   memory use drops for repetitive expressions. The costs are a global lock or
   sharded table on every construction, and needing a garbage collector for the
   arena. **Deferred:** the `Arc` design can add an optional weak-reference
   interner later without changing the API.
2. **Flat byte-encoded terms** (FORM and Symbolica style): sums of products
   stored as contiguous byte buffers. This is excellent for huge polynomial-like
   expressions and cache use, but awkward for general tree manipulation.
   **Deferred:** likely the right representation *inside* `rtm-poly` and for
   large `Plus` expressions, chosen by benchmark in Phase 4. It is also the
   basis for a future FORM-style streaming mode (resolved Q5).
3. **E-graphs** (`egg`): a powerful representation for simplification with
   equality saturation, but not a general expression store. It may be used
   inside `Simplify` later.

## Resolved questions

1. **`Arc` or `Rc`?** Resolved (2026-12-03): **`Arc`**, which keeps parallel
   evaluation possible. Overhead is measured in Phase 1 and the decision is
   revisited only if the benchmarks show it matters. *Measured (2026-12-09,
   `rtm-core` benches):* cloning and dropping through `Arc` cost the same as
   through `Rc` (3.8 ns each, Apple Silicon), so `Arc` stays. Sharing one
   node per symbol was rejected: 3.5× faster on one thread, but 10–20×
   slower than allocating when 4–8 threads use the same symbol, because they
   contend on its reference count. Storing symbols and small integers
   inside `Expr` without a node (no allocation, no shared count) is to be
   measured in Phase 2 with real evaluation. *Measured (2026-12-17, RFC
   0007's arithmetic benchmarks):* **not done.** A call of `fib[n_] :=
   fib[n - 1] + fib[n - 2]` makes no symbol node and 1.5 small integers
   among its 13 allocations; its normal expressions and the evaluator's
   own vectors are the cost.
2. **Inline small argument lists?** Resolved (2026-12-03): **deferred to Phase 1
   benchmarks.** This is an internal detail behind the `Expr` API.
   *Measured (2026-12-09):* the separate argument array is about 4 of the
   22 ns it takes to build `f[x, y]`. Saving it needs unsafe code or a new
   dependency, so it is **deferred to Phase 4**, together with the flat
   term representation (Alternatives, 2). *Measured again (2026-12-17,
   with evaluation):* a safe version keeping up to three items in the node
   gained nothing on `fib` (16.3 against 16.4 ms), because most
   allocations were the evaluator's temporary vectors. What helped is the
   layout of the Design section, the head apart from the arguments
   (`Expr::normal` then takes a vector of arguments without copying it),
   with those vectors removed: 28 allocations per `fib` call down to 17,
   21% faster (13 once sums of numbers stopped allocating, RFC 0007). A node is 48 bytes. One allocation per node stays
   deferred to Phase 4. Also measured: interning an
   existing name slows from 18 ns on one thread to 2 µs with 8 threads
   contending on the table's lock; parsing is single-threaded for now, and
   a sharded table can fix it when parallel evaluation needs it.
3. **Arbitrary-precision reals:** Resolved (2026-12-03): **ball arithmetic**
   (see "Number tower"), with plain fixed precision as the Phase 1 stepping stone.
4. **Canonical order:** Resolved (2026-12-03): **RT-Math's own documented
   order**, not Wolfram's (see "Canonical order").
5. **FORM-style out-of-core expressions:** Resolved (2026-12-03): **later, but
   the design must not block it.** No streaming mode is built in the early
   phases. These constraints keep it possible:
   - **Self-contained terms.** The flat term encoding in `rtm-poly` (alternative
     2) must encode each term without pointers into process memory. Terms
     written to disk refer to symbols by **rank in a name-sorted symbol table
     stored with them**, never by in-memory `SymbolId` *(decided 2026-12-04)*.
     Ids therefore never reach disk, and reusing the id of a collected
     temporary symbol cannot corrupt spilled terms.
   - **Byte-comparable order.** The canonical order of resolved Q4 is chosen
     so that two flat-encoded terms *in that on-disk form* can be compared by
     comparing their bytes (decided 2026-12-04: the order does not use hashes,
     and symbol ranks follow name order). That is what makes fast external
     merge sort possible. Byte comparison holds **within one table**: each
     spilled run, and each `data.rtmb` file (RFC 0004), has its own
     name-sorted table, so a symbol met later never shifts ranks already
     written. **Merging runs or files first remaps their ranks to a combined
     table**, a linear pass that the merge makes over every term anyway
     *(decided 2026-12-04)*.
   - **Term-local rules are identifiable.** The evaluator should be able to
     tell when a set of rules only rewrites individual terms of a sum. Those are
     the rules that could later run in streaming mode.
   - **A serializable symbol table** within a session, written with the
     spilled terms as the name-sorted rank table above.

   Until a streaming mode exists, very large multi-loop calculations stay in
   FORM. An interface for calling FORM from RT-Math is a candidate plugin.
6. **Symbol table and sessions:** Resolved (2026-12-04): the global table
   holds only names and ids (plus a creation flag for temporary symbols since
   the second gap review). Attributes and definitions are per session.
   Temporary symbols are reference-counted and their ids reused. See
   "Symbols".
7. **Canonical order basis and stability:** Resolved (2026-12-04):
   structural and byte-comparable (no hashes), stable within a major engine
   version. `Sort` and related functions use a separate user order. See
   "Canonical order".
8. **Machine reals and ball comparison:** Resolved (2026-12-04): machine
   reals are outside the ball guarantee. `==` on balls is `True` when one
   contains the other, `False` when disjoint and a `Failure` on partial
   overlap, with a one-time warning that such comparisons depend on precision
   and are not transitive. See "Number tower".
9. **Gap review:** Resolved (2026-12-04): evaluation stamps carry the
   session id; symbols are ordered by name, and terms on disk refer to
   symbols by rank in a name-sorted table; overlapping balls sort by
   midpoint, then radius; ``1.5`30`` is a ball claiming 30 digits. See "The
   expression type", "Canonical order" and "Number tower".
10. **Second gap review:** Resolved (2026-12-04): temporariness is a creation
    flag in the global table; equal numbers sort exact, machine, ball; ball
    arithmetic lands in `rtm-num` in Phase 3, and results (not the API)
    change then.
11. **Third gap review:** Resolved (2026-12-04): each spilled run and
    `data.rtmb` has its own rank table, byte comparison holds within it, and
    merging remaps ranks to a combined table.
12. **Sixth gap review:** Resolved (2026-12-04): stored results record the
    canonical-order version and are re-sorted in memory when it differs from
    the reader's.
13. **Implementation (Phase 1):** Resolved (2026-12-09): numbers are one
    `Number` node; strings are `Box<str>`; the hash has no random seed until
    untrusted input arrives; evaluation stamps come from one process-wide
    counter; flags share the hash word. See "The expression type".
14. **Complex numbers:** Resolved (2026-12-09): `Complex` becomes a
    `Number` variant (an atom) instead of a `Complex[re, im]` normal
    expression, so rules and `Length` do not reach inside it (as in
    Mathematica: `(1 + 2 I) /. 2 -> 3` leaves it unchanged) and complex
    arithmetic stays inside `rtm-num`. It is implemented early in Phase 2,
    when evaluator arithmetic needs it; the mixing rules for its parts and its
    place in the canonical order are fixed then. See "Number tower".
    *Fixed 2026-12-11:* see "Complex numbers" under "Number tower".
15. **Phase 2 design:** Resolved (2026-12-11, [RFC 0007](0007-evaluator.md)):
    associations are atoms that hash and order like `Association[rule, …]`;
    the symbol table counts the nodes of temporary symbols; `InputForm` and
    `TeXForm` print sums and products in the user order. See "The expression
    type", "Symbols" and "Canonical order".
