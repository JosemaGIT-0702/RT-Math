# RFC 0007: Evaluator and pattern matching

- **Status:** Accepted (2026-12-11)
- **Created:** 2026-12-11
- **Affects:** `rtm-eval`, `rtm-pattern`, `rtm-core`, `rtm-num`, `rtm-lang`,
  `apps/rt-math`

## Summary

Phase 2 makes RT-Math compute. This RFC fixes how expressions are
evaluated (the evaluation sequence, attributes, holding, limits), how
definitions are stored and ordered, how patterns match (including `Flat`
and `Orderless` heads), how scoping, contexts, messages and failures work,
which crate holds what, and what Phase 2 builds in which order. The rule
throughout is RT-Math's usual one: **behave like Mathematica** unless a
deviation listed in [RFC 0002](0002-language-syntax.md) says otherwise. This
RFC adds one deviation there (15: errors return a `Failure`).

## Motivation

RFCs 0001–0006 fix the expression type, the language, and how artifacts are
found and locked, but say little about evaluation beyond where attributes and
definitions live (per session, RFC 0001) and what undefined results give
(`Failure`, RFC 0002 deviation 4). The evaluator is the heart of the engine:
every later phase (numerics, polynomials, plugins, physics) registers
functions with it and relies on its semantics. Its design must be settled
before code is written (CONTRIBUTING: implementation does not get ahead of an
accepted RFC for core semantics).

The Phase 2 milestone (ARCHITECTURE.md) is `Expand[(a+b)^20]`, correct and
fast, and `D` written as a package.

## Design

### Crates and layering

*(Decided 2026-12-11.)*

```
rtm-eval    → rtm-core, rtm-num, rtm-lang, rtm-pattern
rtm-pattern → rtm-core, rtm-num
```

- **`rtm-pattern`** matches patterns against expressions. It knows nothing
  about sessions; where matching must evaluate something (`Condition`,
  `PatternTest`, `Optional` defaults), it calls back through a small trait
  that `rtm-eval` implements.
- **`rtm-eval`** holds sessions, the evaluation loop, definitions, scoping,
  messages and the **built-in functions**. It depends on `rtm-lang`, which
  depends only on `rtm-core`, so there is no cycle: the evaluator parses
  files (`Get`, `ToExpression`) and prints message arguments itself.
  (`rtm-artifacts` already depends on `rtm-lang` the same way.) The
  dependencies on `rtm-artifacts` and `rtm-plugin-api` arrive in Phase 3.
- **Everything RT-Math bundles is native Rust** *(decided 2026-12-11)*.
  There are no bundled packages written in the RT-Math language: the former
  `stdlib/` directory is dropped (RFCs 0003 and 0006 amended). Packages are
  how **users** extend RT-Math in its own language. The openness goal is
  served by the bundled `methods/` directory (RFC 0003), not by packages.
- **Built-in functions register through a table**, not through code paths
  hard-wired into the evaluator. A registration gives the symbol, its
  attributes, its messages (with severities, see "Messages") and a Rust
  function. `rtm-eval`'s own built-ins (`Plus`, `Part`, `Expand`, …)
  register in it directly, with the engine's own types. In Phase 3,
  `rtm-plugin-api` gets its own registration interface with its own types,
  because it may not depend on the MPL engine crates (LICENSING.md, rule 1).
  The engine translates what plugins, built-in extensions and the
  higher-level crates (`rtm-numeric`, `rtm-poly`, …) register through that
  interface into this same table, so every function, whoever wrote it, ends
  up in one place and is called the same way (ARCHITECTURE Principle 1).
- **`Expand` is built into `rtm-eval`** *(decided 2026-12-11)*. Expanding
  products and integer powers of sums is arithmetic on expressions, like
  `Plus`, `Times` and `Power` themselves. `rtm-poly` (Phase 4) may later
  provide a faster method through the method registry; the result does not
  change. *(Step 8d-1, 2026-12-16: `Expand[e]` and `Expand[e, pattern]`
  as in Mathematica: products and positive integer powers of sums
  multiplied out at any depth of sums and products, the fractional part of
  a positive rational power kept as a factor (`(a + b)^(5/2)` gives terms
  times `Sqrt[a + b]`), denominators and arguments of other functions left
  alone, lists, rules, equations, inequalities and logical operators
  threaded over, parts free of `pattern` left alone; `Modulus` and `Trig`
  only with their defaults for now. Powers of sums use the multinomial
  expansion; the number of terms, and from it the size of the result, is
  checked against `$MaxResultSize` before any term is made.)* *(Step 8d-2,
  2026-12-16: sums of monomials, exact numbers times integer powers of
  symbols and calls of user functions without up-values, are multiplied
  without the evaluator: like terms are collected by hashing their
  exponents, and the result is built as the evaluator would leave it, in
  the canonical order, and marked evaluated. Anything else takes the
  general way through `Plus` and `Times`, and so does every expansion once
  `Plus`, `Times` or `Power` have definitions of the session's own, numbers
  have up-values, or `Plus` or `Times` lose `Flat` or `Orderless`; tests
  check on random expressions that both ways give the same expression.)*

### Sessions

A **session** holds everything a running RT-Math program changes:

- attributes and definitions of every symbol (RFC 0001: per session, never
  in the global symbol table);
- `$Context` and `$ContextPath` (an `rtm-lang` `Contexts`);
- the message log (`$MessageList` as in Mathematica, and `$MessageFailures`,
  the failures and warnings logged so far for the statement being
  evaluated, as `$MessageList` describes it *(decided 2026-12-15)*),
  `Off`/`On` state and message texts;
- settings: `$RecursionLimit` (1024), `$IterationLimit` (4096),
  `$MatchStepLimit` (10⁸, see "Pattern matching"), `$MaxResultSize` (see
  "Resource limits"). They are assigned as variables (`$RecursionLimit =
  100`); as in Mathematica, a value must be `Infinity` or an integer at
  least 20 (at least 1 for `$MatchStepLimit`), else the assignment fails
  with `limset`; `Unset` and `Clear` restore the default;
- `$ModuleNumber` (1), assigned the same way (see "Scoping and
  contexts");
- the input history: `$Line`, `In`, `Out`, `%`.

Two sessions in one process share expressions and symbol ids but nothing
else.

**Evaluation runs on its own thread** *(decided 2026-12-11)*. The evaluator
is plainly recursive (builtins that evaluate sub-expressions, such as `If`,
`Table` or a pattern condition, are ordinary Rust calls), and always runs on
a thread that `rtm-eval` starts with a large stack (256 MiB reserved;
untouched pages cost no memory). Callers hand inputs to that thread. An
**abort flag** shared with the caller is checked at every evaluation step,
so Ctrl-C in the REPL stops a running evaluation, which then gives
`$Aborted` as in Mathematica.

**The kernel** *(decided 2026-12-15)*. Programs reach a session only
through a `Kernel` handle, which owns the session's thread: no session is
ever evaluated on another thread, so the depth guard always matches the real
stack, and tests use the kernel too. An input (source text or an
expression) is handed to the thread and evaluated after the inputs given
before it. Its **events stream** back as they happen: messages (and later
`Print` output) arrive while the evaluation runs, before its result, so a
REPL shows them at once, even for an evaluation that is then aborted.

### The evaluation sequence

RT-Math follows Mathematica's standard evaluation sequence:

1. **Atoms.** A number or string is itself. A symbol is replaced by its own
   value (`OwnValues`) if it has one; otherwise it is itself.
2. **Already evaluated?** A normal expression whose evaluation stamp is the
   session's current stamp is returned unchanged (RFC 0001: the session
   takes a fresh stamp whenever any definition, attribute or value
   changes, including inside `Block`).
3. **Head**, then **arguments**, each evaluated unless the head's attributes
   hold it (`HoldFirst`, `HoldRest`, `HoldAll`, `HoldAllComplete`).
   `Evaluate[x]` forces evaluation of a held argument (not under
   `HoldAllComplete`); `Unevaluated[x]` passes `x` on unevaluated.
4. **`Sequence`** arguments are spliced in, unless the head has
   `SequenceHold` or `HoldAllComplete`.
5. **Attributes** reshape the call: `Flat` flattens nested calls of the same
   head, `Listable` threads over lists (lists of different lengths are an
   error, deviation 15), `Orderless` sorts the arguments into the canonical
   order (RFC 0001). A numeric built-in (`Exp`, `Log`, `Sin`, `Cos`,
   `Tan`) over a list of inexact numbers gives the list of values at once,
   without a call per element, unless it has definitions of its own or an
   element has no plain value (see "Arithmetic" under "Performance").
6. **Failures.** A head with the `NumericFunction` attribute returns a
   `Failure` argument unchanged; several failures combine into one that
   lists them (RFC 0002, deviation 4). The same failure twice counts once,
   and the lists of combined failures are merged, so the result is never
   nested.
7. **Rules**, in Mathematica's order: up-values of the arguments' symbols,
   then the head symbol's down-values (user definitions, also on built-in
   symbols after `Unprotect`), then the built-in function; sub-values for
   `f[a][b]`.
8. If a rule applied, the result is **evaluated again** from step 1. If not,
   the expression is stamped and returned.

**Limits.** Evaluating the result of a rule again counts towards
`$IterationLimit` for that expression; evaluations nested inside other
evaluations count towards `$RecursionLimit`. What exactly counts is
Mathematica's: it evaluates a 10⁴-deep tree of a head without definitions
without reaching a recursion limit of 1024, so plain descent into arguments
does not count. Measured against Mathematica 15 *(2026-12-15)*:

- **`$RecursionLimit`** counts an evaluation started while evaluating the
  result of a rule, and one a built-in starts for its held arguments
  (`CompoundExpression`, `Module`, `Table`): `g[n_] := 1 + g[n - 1]`,
  `a[n_] := {a[n - 1]}` and `a[n_] := Module[{}, a[n - 1]]` each use one
  level per call. Evaluating the parts of an expression as written uses
  none, however deep. A statement starts at level 0, so `g[n]` evaluates
  up to `n = $RecursionLimit`; in Mathematica the code around the
  statement (the front end's or a `Block`) uses a few levels first.
- **`$IterationLimit`** counts the evaluations of one expression, the
  first included: `h[n_] := h[n - 1]` with a limit of 20 stops at the 20th
  rule applied. A tail call such as `h[n - 1]` or `If[c, h[n - 1]]` uses
  iterations, not recursion levels.

Reaching either limit ends the whole evaluation with a **`Failure`**
*(decided 2026-12-11; Mathematica 15 gives
`TerminatedEvaluation["RecursionLimit"]`)*, with Mathematica's message
(`$RecursionLimit::reclim`, `$IterationLimit::itlim`). A separate **depth
guard** turns an expression too deep to evaluate into a `Failure` with
RT-Math's `General::stack` instead of a stack overflow. It compares the address of a local variable with the one at the
start of the statement, so it measures the stack really used, whatever the
build profile or a built-in's frames cost, and stops 16 MiB before the end
of the evaluation thread's stack; a 10⁵-deep expression without
definitions evaluates. Every walk that recurses through an expression
checks it too *(decided 2026-12-15)*: the level walks of `Replace` and
the matching functions, and matching itself (each step, and each time the
matcher goes on with the rest of a pattern). Analyzing a pattern, preparing
a right side and ordering definitions run outside the evaluation proper:
`rtm-pattern` takes the check as a closure (`Pattern::guarded`,
`Template::guarded`), and a pattern or right side too deep for it fails as
a malformed pattern does, with `General::stack`, as does a left side too
deep to order a definition by; the definition is then not made.

### Definitions

`Set`, `SetDelayed`, `UpSet`, `UpSetDelayed`, `TagSet`, `TagSetDelayed`,
`Unset`, `Clear`, `ClearAll`, `Protect`, `Unprotect`, `SetAttributes`,
`ClearAttributes` and `Attributes` work as in Mathematica, and a definition
attaches where Mathematica attaches it (own-values for `x = …`, down-values
for `f[…] = …`, sub-values for `f[…][…] = …`, up-values with `^=` and
`/:`). `Protected` and `Locked` behave as in Mathematica; built-in symbols are
`Protected`.

**Order of definitions** *(decided 2026-12-11)*. A symbol's definitions are
tried in a **documented specificity order**:

1. Definitions whose left side contains no pattern (`f[1] = 5`) live in a
   hash table and are tried first, by exact lookup.
2. Pattern definitions follow, **more specific first**: `p` is more
   specific than `q` when everything `p` matches is matched by `q`, and not
   the other way round. That `p` is within `q` is shown by these rules
   only; when they cannot show it either way, the two are not comparable:
   - a literal part is within `q` when `q` matches it, conditions and
     tests in `q` counting as failing;
   - `p /; c` and `p ? t` are within `q` when `p` is (so `f[x_] /; c` and
     `f[x_?t]` come before `f[x_]`);
   - `p1 | p2` is within `q` when each alternative is (`f[a | b]` before
     `f[x_]`), and `p` is within `q1 | q2` when it is within one of them;
   - every single element is within `_`, and one that always has head `h`
     (`_h`, a call `h[…]`, a literal with that head) within `_h`
     (`f[g[x_]]` before `f[x_g]` before `f[x_]`);
   - two calls compare their heads and their argument sequences, which are
     aligned: an element of `q` takes one element of `p` within it, and
     `__`, `___`, `x_:d` and `p..` take a run of `p`'s elements of a
     length they allow, each within their element (`f[0, y_]` before
     `f[x_, y_]`, `f[x_, y_]` before `f[x_, y_:0]` and before `f[x__]`,
     `x_` before `x__` before `x___`);
   - pattern names do not matter (`x_` is `_`), except that a name `q`
     repeats asks `p` to be the same pattern, repeating its names at least
     where `q` does (`f[x_, x_]` before `f[x_, y_]`);
   - otherwise `p` is within `q` only when they are the same pattern.
3. A new definition goes before the first existing one that is less specific
   than it, else at the end; definitions that are not comparable keep the
   order in which they were entered. A definition whose left side is the
   same as an existing one replaces it in place. As in Mathematica, left
   sides are the same when one becomes the other by renaming its pattern
   names, conditions included (`f[x_] /; x > 0` and `f[y_] /; y > 0`), a
   name used only once counting as none (`x_g` and `_g`), and
   `HoldPattern` counting as nothing.

This gives Mathematica's order: the rule, its extension to calls,
alignment, alternatives and repeated names, and sameness were checked
against Mathematica's `DownValues` on 21 sets of definitions *(decided
2026-12-15)*, with a written rule instead of an undocumented heuristic.
The rule is part of the user documentation.

**Assignments** *(checked against Mathematica 2026-12-15)*. As in
Mathematica:

- `Set` evaluates its right side first, then the head and the arguments of
  its left side that the head does not hold, splicing sequences and sorting
  the arguments of an `Orderless` head; no rule applies to the left side,
  and `Flat` and `Listable` do not reshape it. Nothing inside `HoldPattern`
  or a condition is evaluated. `Set` gives the right side, `SetDelayed`
  `Null`.
- The left side says where the definition attaches: `x` to `x`'s own
  values, `f[…]` to `f`'s down-values, `f[…][…]` to `f`'s sub-values,
  `f::tag` to `f`'s message texts, `Default[f, …]` to `f`'s defaults, and
  `DownValues[f]` (and `OwnValues` … `Messages`) replaces all of `f`'s rules
  there, in the order given. A list is assigned element by element, after
  its shape is checked (`Set::shape`). `lhs ^= rhs` attaches to the tag of
  each argument of `lhs` (the symbol itself, a call's innermost head, an
  atom's head such as `Integer`); `g /: lhs = rhs` attaches to `g` as a
  down-value or sub-value if `g` is the innermost head of `lhs`, else as an
  up-value if `g` is an argument's tag (`tagpos` when it is deeper,
  `tagnf` when it is absent).
- When evaluating a call, the up-values of its arguments' tags are tried
  first, from the first argument (not under `HoldAllComplete`), then the
  down-values or sub-values of its head, then the head's built-in
  function.
- `lhs := rhs /; test` is the definition `lhs /; test := rhs`: the same
  left side for replacement and the same place in the order (so `f[x_] :=
  a /; x > 0` replaces `f[x_] /; x > 0 := b` and comes before `f[x_] :=
  c`). `DownValues` and the like show each rule as it was written,
  `HoldPattern[lhs] :> rhs`, the rules without patterns first.
- `lhs =.` and `g /: lhs =.` on a left side without a definition fail with
  `norep`, except on a symbol without a value, which they leave silently.
- `Clear` removes own values, down-values, up-values and sub-values;
  `ClearAll` defaults, message texts and attributes too. `Protect` and
  `Unprotect` give the names of the symbols they changed. All four take
  symbols, names and name patterns (`"Global`*"`, `*` for any characters
  and `@` for non-uppercase ones, neither crossing a context mark).
- A program's message text (`f::tag = "…"`, allowed on `Protected`
  symbols) is used before the registered one, and `General::tag`'s before
  the registered `General` one. `Default[Plus]` (0), `Default[Times]` (1)
  and `Default[Power, 2]` (1) are defined in every session; for `x_.`, the
  first defined of `Default[f]`, `Default[f, i]` and `Default[f, i, n]` is
  used.
- Errors have Mathematica's messages: `setraw` (a number, string or such
  head), `wrsym` and `write` (a `Protected` symbol or tag), `locked`,
  `ssym`, `pssl`, `nosym`, `vlist`, and those of malformed patterns
  (`Pattern::patv` …).

Unlike Mathematica, and as everywhere in RT-Math, a failed assignment gives
a `Failure` instead of Mathematica's value (`$Failed`, or the right side
for `Set`), and changes nothing where it fails: `g[1, f] ^= 2` attaches to
neither `Integer` (`Protected`) nor `f`, and `Protect`, `Clear` and
`ClearAll` change no symbol when one argument fails (Mathematica issues
`Protect::locked` and goes on). A list assignment stops at its first
failing element.


### Pattern matching (`rtm-pattern`)

**Constructs in Phase 2:** `Blank`, `BlankSequence`, `BlankNullSequence`
(with heads), `Pattern`, `Optional` and `Default`, `Alternatives`,
`Condition`, `PatternTest`, `Repeated`, `RepeatedNull`, `Except`,
`HoldPattern`, `Verbatim`, `PatternSequence`, `Longest`, `Shortest`.
`OrderlessPatternSequence` and `KeyValuePattern` come later.

**Semantics are Mathematica's**: a name used twice must bind the same value,
sequences try the shortest assignment first, `Flat` heads match a
sub-sequence of arguments wrapped in the head (`f[a, b, c]` matches
`f[x_, y_]` with `x` bound to `f[a, b]` when `f` is `Flat`; in one pass,
RFC 0002 deviation 17), `OneIdentity` and defaults combine with `Flat` as
in Mathematica, and `Orderless` heads match their arguments in any order.

**Order of matches** (checked against Mathematica's `ReplaceList`). In a
sequence, each element's length is chosen first, shortest first, and the
element is then matched against exactly that many elements: in
`f[x__ | y_, z___]` both alternatives are tried with one element before
either is tried with two. A call's arguments are matched before its head.
Alternatives are tried in order, but when none of them contains a pattern
name, only the first that matches is used (`f[a | _, y___]` matches
`f[a, b]` once); with names, each one is a separate match (`f[y_ | y_]`
matches `f[a]` twice). A number with parts matches as a call:
`1/2` as `Rational[1, 2]`, `2 + 3 I` as `Complex[2, 3]`, an association as
`Association[rules…]`; literal parts are compared with `==`, so a held,
unevaluated `Rational[1, 2]` and the number `1/2` do not match each other
(RFC 0002 deviation 16).

**Repeats, `Longest` and `Shortest`** (checked against `ReplaceList`). The
repetitions of `p..` each take one element or more, the first as few as
it can; an empty repetition can only end the repeat (`Repeated[___, {3}]`
matches `f[]`). Without pattern names in `p`, only the first way of
splitting the elements that matches is used (`(__)..` matches `f[a, b, c]`
once). `Longest[p]` tries longest first the item it is, also through a
name, condition, test, repeat or alternative (`f[a | Longest[__], y___]`),
and it is the order of everything inside `p` that has none of its own, down
into calls (`Longest[f[x__, y__]]` takes `x` longest first); the innermost
`Longest` or `Shortest` counts. `Shortest[x_:1]` tries the default first.
A priority, `Longest[p, n]`, is reported as unavailable for now
(`Longest::unavail`): in Mathematica it reorders the whole search, and a
silently different order would be worse than an error *(decided
2026-12-15)*.

**Algorithm.** A backtracking matcher. Each definition's left side is
analyzed once, when the definition is made: argument count range, literal
positions, required heads. Literal parts are compared with `==` (the
"contains a pattern" node flag of RFC 0001 tells which subtrees are
literal), and literal and head-constrained arguments are matched before free
ones. For `Orderless` heads the candidates are tried in canonical order.
Indexing definitions by their first argument, or automaton-based matching,
is added only if benchmarks call for it.

**Malformed patterns and long matches** *(decided 2026-12-15)*. A pattern
is checked when it is analyzed. A malformed construct (a name that is not a
symbol, a wrong argument count, a bad `Repeated` count, one name for both
`x_` and `x__`) gives a `Failure` with Mathematica's message
(`Pattern::patvar`, `Blank::argt`, `Repeated::range`, `Pattern::patv`, …),
where Mathematica prints the message and lets the pattern match nothing
(deviation 15). A match that backtracks for long is stopped by the abort
flag, as in Mathematica, and also by a step limit, a session setting that
gives a `Failure` when reached: **`$MatchStepLimit`**, 10⁸ steps by default,
counted afresh for each match of one pattern against one expression (a
match inside a condition counts on its own). Like the other limits, it
ends the statement, with RT-Math's message `$MatchStepLimit::mslim`; the
name is RT-Math's own, reserved in ``System` ``. A step
is one attempt to match a part of the pattern against some elements; it
costs 12–24 ns in a release build, so the default allows 1–2.5 s of
backtracking *(decided 2026-12-15)*.

**Callbacks.** `rtm-pattern` asks the evaluator, through its `Host` trait,
to evaluate conditions and pattern tests, for `Default` values, and at each
step whether to go on (the abort flag and `$MatchStepLimit`). As in
Mathematica, a condition `p /; test` is evaluated as soon as `p` matches,
and sees only the names in `p` (in `f[x_, y_ /; x < y]`, `x` has no value
for the condition); `p ? test` applies `test` to each element `p` matched.
A missing `Optional` element takes its default: it is tried present first,
and `x_.` in `f[...]` asks for `Default[f]`, `Default[f, i]` or
`Default[f, i, n]` in that order, `i` being its position and `n` the
number of arguments of the pattern.

**Right sides.** A `Template` puts the values of a match's names into an
expression, the right side of a rule or a condition, prepared once per
rule. As in Mathematica (checked against `Replace`), a sequence is spliced
into the arguments around it, held ones included, and is `Sequence[...]`
as a head or alone; a name without a value leaves nothing; names are
replaced everywhere, local variables included (`f[x_] :> Function[x, x]`
gives `Function[1, 1]`). The local variables of `Function`, `With`,
`Module`, `Compile`, and of rules and assignments inside, are renamed with
a `$` (`y` to `y$`) when their body holds a name of the match, so that no
value inserted is captured by them: `f[x_] :> Function[y, x + y]` on
`f[y]` gives `Function[y$, y + y$]`. They are renamed where they are
introduced and in the body, not in initial values or the rest of a rule's
left side, and the renaming goes on into the constructs inside ("Scoping
and contexts", *2026-12-24*). `Block` and `Table` are not scoping
constructs here, as in Mathematica.

**`Orderless` heads** *(checked against `ReplaceList` 2026-12-15)*. The
arguments of a call pattern whose head is a symbol with the `Orderless`
attribute match the arguments of the expression in any order, as in
Mathematica. The lengths of all the pattern's arguments are chosen first,
in the order written, each in its own order (shortest first by default).
The elements are then given out: first to the arguments that match one
element (`x_`, `_h`, `g[…]`, a literal, an `Optional` one), then to the
others, in the order written, each taking a combination of the elements
left in their order: `o[x__, y_]` on `o[a, b, c]` gives `y = a, x = {b,
c}` first, and `o[x__, y__]` gives `x` the values `{a}`, `{b}`, `{c}`,
`{a, b}`, `{a, c}`, `{b, c}`. Equal elements are separate choices, so a
match can come twice, and a `PatternSequence` matches the elements it was
given in any order too. A head that is itself a pattern (`h_[x_, y_]`)
takes no attributes, as in Mathematica. Attributes are read when matching:
unlike Mathematica's definitions, which keep the attributes their head had
when they were made (its documentation asks that `Orderless` and `Flat`
be set first), a definition made before `SetAttributes` matches with
them.

**`Flat` heads** *(checked against `ReplaceList` 2026-12-16)*. An argument
of a call pattern whose head is a symbol with the `Flat` attribute can take
a run of the expression's arguments when it stands for one element through
a blank: `x_`, `_h`, and these inside a name, a condition, a test,
`Optional`, `Longest` or `Shortest`, alternatives of one element, or
`Except[c, p]`. A run of one element is the element itself; two or more
are wrapped in the head: `fl[x_, y_]` on `fl[a, b, c]` gives `x = a, y =
fl[b, c]`, then `x = fl[a, b], y = c`. Lengths are tried in each
argument's order, as in a sequence. As in Mathematica, literals and calls
take one element (`HoldPattern[fl[fl[x_, y_], z_]]` does not match
`fl[a, b, c]`), and so do `Except[c]`, the items of a `PatternSequence`
and the repetitions of a repeat; sequences (`x__`) take runs as they always
do, unwrapped. Mathematica matches this way when the head also has
`OneIdentity`; without it, it tries every run wrapped first, one element
too, and then again bare, which RT-Math does not (RFC 0002, deviation 17,
*decided 2026-12-16*). One oddity is not followed either: an alternative
that can be empty, `y_ | PatternSequence[]`, takes runs in Mathematica as
an unwrapped sequence and gives duplicate matches; in RT-Math it takes one
element or none. With `Orderless` too, an argument that takes runs takes
any combination of elements, wrapped when two or more, and gets its
elements in the order written with the other arguments of variable length
(`foi[x__, y_]` gives `x = {a}, y = foi[b, c]` first).

**`OneIdentity` heads** *(checked against `ReplaceList` 2026-12-16)*. When
a call pattern's head is a symbol with the `OneIdentity` attribute and one
of its arguments is an `Optional` element, `head[p]` counts as `p`: a match
in which only one argument of the pattern is present, the others taking
their defaults, matches that argument against the whole expression rather
than against its arguments, and the expression need not be a call of the
head. With `Default[di] = 0`, `di[x_, y_.]` matches `a` with `x = a, y =
0`, and `di[a]` with `x = di[a]`, not `x = a`; `a_. x + b_.` matches `x`
this way, through `Plus` and then `Times`. An argument that is not
`Optional` counts as present even when it takes no element (`x___`).
Matches come in the usual order, the one with the whole expression after
those in which that argument is present and before those in which it is
missing: `di[x_., y_., z_.]` on `di[a, b]` gives `{a, b, 0}`, `{a, 0,
b}`, `{di[a, b], 0, 0}`, `{0, a, b}`, `{0, di[a, b], 0}`, `{0, 0, di[a,
b]}`, and likewise with `Orderless` and `Flat`, which give out the
elements as above. Without defaults, or without `Optional` arguments,
`OneIdentity` changes nothing in matching.

**Parts of `Flat` calls** *(checked against `ReplaceAll` and definitions
2026-12-16)*. In `ReplaceAll`, `ReplaceRepeated` and definitions, and
nowhere else (not `Replace`, `ReplaceList`, `Cases` or `MatchQ`), a rule
whose left side is a call of a `Flat` head `f`, possibly named, with a
condition or a test, under `HoldPattern`, in `Except[c, p]`, `Longest` or
`Shortest` but not among alternatives, can match part of a call of `f`
when it does not match the whole: some of its arguments, matched as a
call of `f` of their own. `fl[a, b, c] /. fl[a, b] -> x` gives `fl[x,
c]`. Each rule tries the whole call and then its parts before the next
rule is tried (`fl[a, b, c] /. {fl[b, c] -> y, fl[a, b, c] -> w}` gives
`fl[a, y]`; definitions likewise, the literal ones first); the parts are
tried the longest first, down to none, and of one length the earliest
first: runs of consecutive arguments, or for an `Orderless` head their
combinations in order. The first match replaces the part, once: in its
place (`fl[a, b, a, b] /. fl[a, b] -> x` gives `fl[x, a, b]`), or for an
`Orderless` head after the other arguments (`fo[a, b, c] /. fo[a, c] ->
x` gives `fo[b, x]`). `ReplaceAll` leaves the rest of that call alone.
As in Mathematica, the empty part counts: `fl[a, b] /. fl[] -> x` gives
`fl[x, a, b]`, so a definition `fl[] := 0` for a `Flat` head never stops
and ends at `$IterationLimit`. One difference: Mathematica finds no part
of a held `Orderless` call whose arguments are not sorted (`Hold[fo[c, b,
a]] /. fo[a, c] -> x`), where RT-Math does; evaluation sorts them anyway.
A pattern for one element with another head, `x_Integer`, never takes a
run of two elements or more (it cannot match the head's call that wraps
it), so a failing `fp[x_Integer, y_Integer] := …` tries only the pairs of
neighbors, as Mathematica's time shows it does too.

**`Verbatim` heads** *(checked 2026-12-16)*. In Mathematica a call
pattern whose head is written `Verbatim[f]` matches as if `f` had no
attributes: no `Orderless`, `Flat` or `OneIdentity` matching, and no
parts. RT-Math reads `Verbatim[f]` as the literal head `f` and gives it
`f`'s attributes: `Verbatim[o][a, x_]` matches `o[b, a]` with `x = b` for
an `Orderless` `o`, `Verbatim[fl][x_, y_]` matches `fl[a, b, c]` as
`fl[x_, y_]` does, and `fl[a, b, c] /. Verbatim[fl][a, b] -> x` gives
`fl[x, c]`, where Mathematica finds no match in each case. `Verbatim` is
meant for the pattern constructs themselves (`Verbatim[_]`), where the two
agree.

**Consequence of deviation 9.** When a pattern can match an `Orderless`
expression in several ways, the **first** match found follows RT-Math's
canonical order and may differ from Mathematica's: a left side is sorted
in that order (`p[x_, g[y_]]` in RT-Math, `p[g[y_], x_]` in Mathematica),
and its arguments get their elements in it. The **set** of matches
(`ReplaceList`, `Cases`) is the same.

Rules and the functions using them are built-ins: `Rule`, `RuleDelayed`,
`Replace`, `ReplaceAll`, `ReplaceRepeated`, `ReplaceList`, `MatchQ`,
`Cases`, `Position`, `Count`, `FreeQ`, `MemberQ`, `DeleteCases`.

**Replacement** *(checked against Mathematica 2026-12-15)*. As in
Mathematica, rules are a rule, a list of rules, an association, or a list
of such lists (a list of results); each part takes the first rule that
matches it, in the order written; `lhs :> rhs /; test` holds only when
`test` does, while with `->` the condition is part of the right side; and
the right side goes in unevaluated, the result being evaluated as usual
(so not inside `Hold`). `/.` goes from the whole expression down, heads
included, and leaves the parts of a replaced part alone; an association's
values are parts, its keys are not. `Replace` takes a level specification
(`n`, `{n}`, `{m, n}`, `Infinity`, `All`, negative levels for depths, and
`Heads -> True`) and replaces the deepest parts first. `//.` evaluates
each result before the next round and stops when it no longer changes or
after `MaxIterations` (65536) rounds; then, as in Mathematica, it gives the
last result with the warning `ReplaceRepeated::rrlim` (a warning, not an
error, since the value is meaningful: it is logged as a `Warning`). `ReplaceList` gives every match of
every rule, at most `n`. The operator forms (`ReplaceAll[rules]`) stay
unevaluated until operator forms are designed.

**Matching functions** *(checked against Mathematica 2026-12-15)*.
`MatchQ`, and `Cases`, `Position`, `Count`, `FreeQ`, `MemberQ` and
`DeleteCases`, which take `f[expr, pattern, levels, n, Heads -> …]` with
Mathematica's defaults: level 1 without heads, but every level with heads
for `Position` and `FreeQ`. As in Mathematica, the parts are visited depth
first, each after its own parts and a head before the arguments, and an
association's values are parts (`Position` writes `Key[k]`). `Cases` with
a rule gives the right side for each part the left side matches.
`DeleteCases` tests each part as it is in the expression, then deletes the
first `n` that match with their own parts; a deleted head leaves its
arguments as a `Sequence`, and the whole expression is never deleted.

### Scoping and contexts

- **`Function`** *(step 9a, 2026-12-17)* applies as in Mathematica 15.
  Named parameters take the first arguments (the others are left out;
  too few is `Function::fpct`) and go into the body as they are, `Hold`
  included, but not into a scoping construct (`Function`, `Module`,
  `With`, a rule or an assignment) that has them as local variables; the
  local variables of a construct whose body mentions a parameter are
  renamed with a `$`, whatever the value: `Function[x, Function[y, x +
  y]][1]` is `Function[y$, 1 + y$]`. Slots `#n`, `#0` (the function),
  `##n` (spliced, under `Hold` too) and `#name` (a key of an association
  given first) belong to the innermost function without named
  parameters, and are not renamed: `(Function[x, x + #] &)[x]` is
  `Function[x, x + x]`, as in Mathematica. The third argument gives the
  calls of the function attributes, as a symbol's do (`HoldAll`,
  `Listable`, …). A call whose head is a function is applied after the
  up-values of its arguments, as a symbol's sub-values would be. A
  malformed function (`Function[]`, `Function[1, 2]`, duplicate
  parameters, an unknown attribute) fails when it is evaluated, so its
  call fails once where Mathematica gives the message twice, and a slot
  that cannot be filled is a `Failure` (`slotn`, `slota`, `slots`, …)
  where Mathematica leaves the slot in the body (deviation 15).
- **`With`** *(step 9b, 2026-12-24)* puts the values of its variables into
  its held body and evaluates it, as in Mathematica 15: values given with
  `=` are evaluated first, in turn, those given with `:=` are not, and
  each goes in as it is (a `Sequence` is not spliced). Several lists of
  variables are nested `With`s (`With[{x = 1}, {y = x}, body]`). A
  malformed list (`lvlist`, `lvws`, `lvset`, `dup`) is a `Failure`
  before any value is evaluated, where Mathematica leaves the `With` as
  it is (deviation 15).
- **Free variables.** `Function` and `With` put a value in only where its
  variable is free: not inside a scoping construct (`Function`, `With`,
  `Module`, `Compile`, a rule or an assignment) that has it as a local
  variable, except in the parts out of that construct's reach, its
  initial values (`{y = init}`), a function's attributes and the left
  side of a rule but for its pattern names and conditions:
  `With[{x = 1}, Hold[With[{x = x}, x]]]` is `Hold[With[{x = 1}, x]]`,
  `With[{x = 1}, Hold[f[x_, x] -> 2]]` is `Hold[f[x_, 1] -> 2]`. The
  variables of an inner construct whose body has one free are renamed
  with a `$` where they are introduced and in the body, and the renaming
  goes on into the constructs inside whose body has a renamed one free:
  `With[{x = 1}, Hold[Function[y, x + Function[z, y + z]]]]` is
  `Hold[Function[y$, 1 + Function[z$, y$ + z$]]]`. Rule templates rename
  the same way, but put values in everywhere ("Right sides"). One case differs
  from Mathematica, on purpose: a rule whose pattern names include the
  variable and whose condition mentions it, `With[{x = 1}, Hold[f[y_ /; y
  > x, x_] -> 2]]`, stays as it is, where Mathematica gives `f[y$_ /; y$
  > 1, x$_] -> 2`, which changes what the condition means.
- **`Module`** *(step 9c, 2026-12-24)* puts new temporary symbols in
  place of its variables, as `With` puts values (see "Free variables"),
  then evaluates the body, as in Mathematica 15. The symbols are named
  after the variables in their contexts and numbered by `$ModuleNumber`
  (``x$123``; ``x$123`` for `x$` too): each `Module` evaluated takes the
  next number, one without variables too, skipping the numbers whose
  names exist already. A variable given a value has it as its symbol's
  own value: with `=` evaluated before the symbols are made, with the
  outer variables in view (`Module[{x = y, y = 2}, {x, y}]` is `{y,
  2}`); with `:=` as it is. The symbols carry the `Temporary` creation
  flag (RFC 0001), which `Attributes` reports in every session.
  `$ModuleNumber` starts at 1 and takes a positive machine integer
  (`$ModuleNumber::set` otherwise); `Unset` and `Clear` set it back to
  1, where Mathematica refuses `Clear` (`Clear::spsym`). A malformed list
  (`lvlist`, `lvsym`, `lvset`, `dup`) is a `Failure`, as for `With`.
- **`Block`** saves and restores values and definitions. *Implemented as
  (step 9e, 2026-12-24), as in Mathematica 15:* the values given with
  `=` are evaluated first, all with the outer variables in view
  (`Block[{x = 2, y = x}, y]` is the outer `x`); then each variable loses
  its attributes and definitions (`Protected` too, so `Block[{Sin}, Sin[1]
  = 3; Sin[1]]` is 3), takes its value, and the body is evaluated. On
  every way out, a failure or a stopped evaluation included, the
  variables get back what they had, with a fresh stamp, and the body's
  value is evaluated again (`x = 5; Block[{x}, x]` is 5). A session
  setting (`$RecursionLimit`, `$IterationLimit`, `$MatchStepLimit`,
  `$MaxResultSize`, `$ModuleNumber`) is set back to its default and then
  to its value; a limit reached inside reports the value in force there.
  `Block` is not a scoping construct for `Function`, `With` or rules.
  Malformed lists fail as for `Module`, and a `Locked` variable with
  `lockv` or `lockt`. *Deviations (2026-12-24):* a value a setting cannot
  take is a `Failure` (deviation 15), where Mathematica goes on with the
  default; and the built-in code of a symbol stays, where Mathematica
  keeps it for some symbols (`Block[{Plus}, 1 + 1]` is 2) and not others
  (`Block[{Sin}, Sin[0]]` stays as it is).
- **Temporary symbols are collected** (RFC 0001). The symbol table keeps a
  count of the expression nodes of each temporary symbol (ordinary symbols
  are not counted). After each top-level evaluation, a temporary symbol
  that no expression refers to, except its own definitions, loses its
  definitions and its id is reused. *(Decided 2026-12-17.)* Temporaries
  that only refer to each other are freed too: those reachable from
  outside (an expression, or a definition of an ordinary symbol) are
  marked through their definitions, and the others are freed.
  Mathematica frees chains (`p = 1; q := p` inside a `Module` frees
  both) but keeps cycles (`a[] := b; b[] := a` stays), which only
  `Names` can tell apart. *Implemented as (step 9d, 2026-12-24):* node
  counts alone cannot tell, because nodes are shared: `Module` puts one
  node of each symbol everywhere in its body, so in `Module[{e}, e = 1;
  g = Hold[e]]` the node in `e`'s own definition is the node in `g`'s
  value. *(Decided 2026-12-24.)* Collection is exact, by trial
  deletion: every expression handle the temporaries' definitions hold
  (their patterns and templates included, `Pattern::for_each_expr`,
  `Template::for_each_expr`) is counted node by node, and a node with
  more references (`Expr::ref_count`) than handles found is held from
  elsewhere, as is a temporary symbol with more nodes than found, and
  rules shared with the evaluator. The temporaries under those are
  roots, marked through their definitions; the others lose their
  definitions, and a temporary without nodes left is released. It runs
  after a statement, once its value is sent, if the statement made
  temporaries or changed a definition, attribute or value; a temporary
  only a value the caller let go of referred to waits for the next. It
  walks the definitions of every live temporary: a statement that runs a
  `Module` takes about 7 ms with 10⁴ of them kept alive, others nothing
  more.
- **Contexts.** `Begin`, `End`, `BeginPackage`, `EndPackage`, `$Context`
  and `$ContextPath` work as in Mathematica and live in the session. Each
  statement is parsed with the session's current contexts, so ``Begin["a`"]``
  changes how the next statement reads. The REPL's highlighter, completer
  and input validator read the session's contexts instead of their own copy.
  *Implemented as (step 9f, 2026-12-28), as in Mathematica 15:* `Begin`
  makes a context current and `End[]` goes back, giving the context it
  ends; `BeginPackage` makes a context current with only it and
  ``System` `` on the path, and `EndPackage[]` goes back to the contexts
  before, with the package's context first on the path, once. A context
  starting with a backtick is relative to the current one. A statement is
  read whole before it is evaluated, so in ``Begin["a`"]; x`` the `x` is
  still ``Global`x``. `Context[x]` (`HoldFirst`) is the context of a
  symbol, or of the symbol a name means if it exists (`notfound`
  otherwise); `Context[]` is `$Context`. `$Context` and `$ContextPath`
  are assigned as variables (`cxset`, `cxlist`), set back to their
  defaults by `=.`, and by `Block` before it gives them its values, like
  the session's limits. Malformed calls fail with Mathematica's messages
  (`cxt`, `noctx`, `argx`, …). *Deviations and later steps (2026-12-28):*
  a value `$Context` cannot take is refused, where Mathematica takes
  ``"`a`"`` as it is; `Clear` sets them back to their defaults, where
  Mathematica refuses (`Clear::spsym`), as for `$ModuleNumber`;
  `BeginPackage` with needed packages and `$Packages` come with `Needs`
  (step 12), and until then a second argument fails (`argx`); results
  print with the default contexts until the REPL reads the session's (step
  11).

### Messages and failures

- `f::tag` names a message; `Message[f::tag, args…]` issues it with
  `` `1` `` slots filled from the arguments; texts live per symbol, with
  `General::tag` as the fallback, as in Mathematica. `Off`, `On`, `Quiet`
  and `Check` work as in Mathematica. Parse warnings (`Syntax::newl`,
  `Syntax::com`) become ordinary messages that `Off` silences.
- Every message is printed **and recorded** in the session's message log,
  with its location (RFC 0002, deviation 4): an error as a `Failure`, a
  warning as a `Warning` *(decided 2026-12-15)*.
- **Severity.** Every built-in message is declared as an **error** or a
  **warning**. When a built-in reports an **error**, the call evaluates to
  that `Failure` instead of staying unevaluated: `Sin[1, 2]` gives a
  `Failure` where Mathematica returns `Sin[1, 2]` **(RFC 0002, deviation
  15; decided 2026-12-11)**. A **warning** leaves the return value as in
  Mathematica (`ReplaceRepeated` at its `MaxIterations` gives its last
  result), and is logged as `Warning[tag, <|…|>]`, laid out exactly as a
  `Failure`, so that the log tells them apart *(decided 2026-12-15)*. A
  message issued by user code with `Message[…]` only prints and is logged;
  the function returns whatever it returns.
- **The `Failure` value** follows Mathematica's layout:
  `Failure[tag, <|"MessageTemplate" :> f::tag, "MessageParameters" -> {…}, …|>]`,
  plus RT-Math's `"Location"` (where the problem occurred) and
  `"Expression"` (the call that failed). Several failures combined (step 6
  of the evaluation sequence) give one
  `Failure["Multiple", <|"Failures" -> {…}|>]` listing them all.
- **Locations.** The parser records spans for single nodes in a side table
  (RFC 0002, "Parser implementation"); a `Failure` points to the nearest
  enclosing node that came from parsed text (file, line and column), else to
  the top-level statement. It is written as Mathematica's `CodeParser`
  writes a `Source`: `"Location" -> {{line, column}, {line, column}}`, from
  the first character to the one just past the last, a `"File"` entry
  joining it once files are read *(decided 2026-12-15)*. An expression
  handed to the kernel as such has no location.
- **Repeats.** As in Mathematica, a message prints at most three times in
  a statement, the third followed by `General::stop`; the ones not printed
  are not recorded. A `Failure` passed on by a `NumericFunction` head is
  not issued again. A message issued with `Message[…]` has the severity
  registered for it, and is an error when it has none.

### Associations

*(Decided 2026-12-11.)* `Failure`, messages and much modern Wolfram code use
associations, so they arrive in Phase 2:

- `Association` is an **atom** as in Mathematica (`AtomQ[<|a -> 1|>]` is
  `True`): a new kind of `rtm-core` node holding the rules in insertion
  order with a hash index on the keys.
- Its hash and canonical order are those of the normal expression
  `Association[rule, …]` with the rules in insertion order (RFC 0001
  amended), so the order and the byte-comparable encoding stay structural.
- The parser reads `<|…|>`; the printers write it as Mathematica does.
- Phase 2 functions: `Association`, `AssociationQ`, `Keys`, `Values`,
  `Lookup`, `KeyExistsQ`, `KeyDrop`, `KeyTake`, `Normal`, `assoc[key]`,
  `Part` and `Map` over values; others follow with demand.

### Numbers and arithmetic

- **Complex numbers** become a `Number` variant in `rtm-num` first (RFC
  0001). Mixing exact and inexact parts follows Mathematica (a machine part
  makes both parts machine reals; otherwise each part keeps its type); their
  canonical and user order are fixed in that step.
- **`Plus`, `Times`, `Power`** combine numbers, collect like terms
  (`x + 2 x` → `3 x`, `x x^2` → `x^3`) and apply Mathematica's automatic
  power rules (`(x^a)^b` only for integer `b`, `(x y)^n` for integer `n`).
- **Powers** *(implemented 2026-12-16, step 8b-1)*: `Power[]` is 1,
  `Power[x]` is `x`, `Power[a, b, c]` is `a^(b^c)`, and `Sqrt[x]` is
  `x^(1/2)`. `x^0` is 1 (`x^0.` is `1.`), `x^1` is `x`, `1^x` is 1 (`1.^x`
  is `1.`); numbers raise to numbers as `rtm-num` does. Positive number
  factors come out of a power with any exponent other than an integer:
  `(2 x)^(1/2)` is `Sqrt[2] Sqrt[x]`, `(2 x)^a` is `2^a x^a`,
  `(-2 x)^(1/2)` is `Sqrt[2] Sqrt[-x]`. A positive real power of an
  infinity is the infinity in the power of its direction
  (`(-Infinity)^(1/2)` is `DirectedInfinity[I]`), a negative one 0;
  `b^Infinity` is `Infinity` for a real `b > 1` and 0 for `|b| < 1`.
  `1/0` gives `Power::infy` and `0^0` `Power::indet`, as in Mathematica;
  `Infinity^0`, `x^Infinity` and `1^Infinity` give `Infinity::indet`.
  Where Mathematica gives `ComplexInfinity` without a message
  (`(-2)^Infinity`, `Infinity^Infinity`), RT-Math gives `Power::infy`.
- **Exact roots** extract what Mathematica extracts: divide out the primes
  below 2^16, then test whether the cofactor is a perfect power. This
  reproduces Mathematica on `Sqrt[8]` (`2 Sqrt[2]`), `Sqrt[(2^61 - 1)^2 3]`
  (`2305843009213693951 Sqrt[3]`) and `Sqrt[(2^89 - 1)^2 (2^61 - 1)]` (left
  alone). *(Implemented 2026-12-16, step 8b-2a.)* Each factor's exponent
  is split into an integer part, rounded toward 0, which goes in front,
  and the rest; factors with the same rest in absolute value share one
  base (`12^(1/3)` is `2^(2/3) 3^(1/3)`, `(2/3)^(1/2)` stays, `(1/4)^(1/3)`
  is `2^(-2/3)`). The sign is the factor `(-1)^1`, `±I` is
  `(-1)^(±1/2)`, and the exponent of `-1` is taken into `[0, 1)`:
  `(-8)^(1/3)` is `2 (-1)^(1/3)`, `(-12)^(1/3)` is `(-3)^(1/3) 2^(2/3)`,
  `(-1)^(4/3)` is `-(-1)^(1/3)`, `I^(1/3)` is `(-1)^(1/6)`. A complex
  base has its principal root when that is a Gaussian rational
  (`(2 + 11 I)^(1/3)` is `2 + I`, found near a numerical root and
  checked); otherwise its content comes out when the rest has a Gaussian
  root (`(9 + 12 I)^(1/2)` is `(2 + I) Sqrt[3]`), or the perfect power in
  its content (`(12 + 12 I)^(1/2)` is `2 Sqrt[3 + 3 I]`). Real negative
  bases have no such roots, as in Mathematica: `(-4)^(1/4)` is
  `(-1)^(1/4) Sqrt[2]`, not `1 + I`. A power of a number's power
  multiplies the exponents when that keeps the value, for a positive base
  or an exponent of at most 1 in absolute value: `(2^(1/2))^x` is
  `2^(x/2)`, `((-2)^(2/3))^(1/2)` is `(-2)^(1/3)`. `(1/2)^x` is `2^(-x)`.
- **Products of powers of numbers** *(implemented 2026-12-16, step
  8b-2b)* follow Mathematica's rules, the first that changes the product
  applying and evaluation taking it again: an inexact number in front
  takes in the powers that are numbers, each on its own (`2. Sqrt[2]` is
  `2.8284271247461903`); powers of one base add their exponents
  (`2^x Sqrt[2]` is `2^(1/2 + x)`); powers with the same exponent, or
  opposite ones, multiply their bases when one base is positive
  (`Sqrt[2] Sqrt[3]` is `Sqrt[6]`, `3^x/2^x` is `(3/2)^x`, while
  `(-2)^(1/3) (-3)^(1/3)` stays); `I (-1)^(1/3)` is `(-1)^(5/6)`; and two
  factors whose bases share a factor, the number in front being one, are
  written over a coprime base of the two, one pair at a time, rational
  exponents ending in the form of roots above: `6 4^x` is `3 2^(1 + 2 x)`
  and `12 4^x` is `3 4^(1 + x)`, `(1/2) Sqrt[6]` is `Sqrt[3/2]`,
  `Sqrt[6] 2^(1/3)` is `2^(5/6) Sqrt[3]`, `2 (-6)^x` is
  `(-3)^x 2^(1 + x)`. RT-Math differs on a few products, all rare:
  `(2 I)^x I^y` stays (Mathematica: `I^(x + y) 2^x`); an inexact number
  in front leaves roots of degree 3 or more of negative and complex
  numbers until Phase 3 (`2. (-1)^(1/3)`); and it multiplies by the
  machine root of an exact complex number, where Mathematica rounds a
  more precise one (`2. (1 + I)^(1/2)` differs in the last digit).
- **Sums and products** *(implemented 2026-12-16, step 8a)*: `Plus` and
  `Times` have Mathematica's attributes (`Flat`, `Listable`,
  `NumericFunction`, `OneIdentity`, `Orderless`, `Protected`), so patterns
  such as `a_. x + b_.` match `x`, `2 x` and `3 + x` as in Mathematica.
  Numbers combine; like terms collect their numeric coefficients and like
  factors their exponents (an exponent sum that is not a number is
  evaluated: `x x^a` is `x^(1 + a)`); no product is distributed
  (`2 (a + b)` stays). An inexact zero stays where Mathematica keeps it:
  `x + 0.` is `0. + x`, `0. x` is `0.`, and terms that cancel to an
  inexact zero leave it (`y + 2. x - 2. x` is `0. + y`). `Minus`,
  `Subtract` and `Divide` rewrite to `Times[-1, x]`, `Plus[a, Times[-1,
  b]]` and `Times[a, Power[b, -1]]`.
- **Infinities**: `Infinity` is `DirectedInfinity[1]`, and a numeric
  direction is made a unit (`DirectedInfinity[2 I]` is
  `DirectedInfinity[I]`). A sum with infinities drops its finite terms and
  keeps one of each direction; a product takes numbers into the direction
  (`2 Infinity` is `Infinity`, `I x Infinity` is `x DirectedInfinity[I]`),
  and infinities with symbolic directions multiply their directions
  (`DirectedInfinity[x] DirectedInfinity[y]` is `DirectedInfinity[x y]`).
- **Undefined results** give a `Failure` (RFC 0002, deviation 4); directed
  infinities stay values (`Infinity + 1` is `Infinity`). Opposite
  infinities in a sum and `0 Infinity` (also `0.`) give
  `Infinity::indet` with the whole call, as in Mathematica; the names
  `ComplexInfinity` and `Indeterminate`, and `DirectedInfinity[]` and
  `DirectedInfinity[0]`, give `General::undef`. Number overflow and
  underflow give `General::ovfl` and `General::unfl`.
- **Elementary functions** (`Sin`, `Exp`, `Log`, …) get their exact special
  values and machine-precision `N` in Phase 2, as far as tests and the `D`
  example need them; guaranteed digits with balls come in Phase 3. *(Step 8e, decided 2026-12-16: machine values
  come from the `libm` crate, the same digits on every platform but not
  always correctly rounded (RFC 0001, "Backend"); `N[e]` gives machine
  numbers, and `N[e, n]` works for exact numbers only, with `Pi`, `E` and
  elementary functions at precision `n` unavailable until Phase 3. Step
  8e-1, 2026-12-16: `rtm-num` gives `exp`, `log`, `sin`, `cos`, `tan` and
  powers with inexact exponents for machine numbers, real and complex,
  with out-of-range results as 53-bit big reals. Step 8e-2, 2026-12-16:
  the built-ins `Exp` (`Exp[x]` is `E^x`), `Log` (`Log[b, z]` is
  `Log[z]/Log[b]`), `Sin`, `Cos` and `Tan` compute machine arguments;
  big-real arguments and big-real powers give `General::unavail`. The
  `libm` crate's `pow` is off by an ulp in about one case in ten
  (`2.^1.5` is `2.82842712474619`, Mathematica `2.8284271247461903`);
  decided to keep it until Phase 3 rather than port more accurate
  routines now. Step 8e-3a, 2026-12-16: `Pi` and `E` (symbolic,
  `Constant`), `NumericQ`, and `N`, which converts numbers and constants
  everywhere in an expression, held parts included, keeps exact exponents
  of bases that are not numbers (`N[x^2]` is `x^2`), and computes `E^k`
  as `e^k`; `N[e, n]` rounds exact numbers and lowers inexact ones, and
  `Pi` or `E` at `n` digits give `General::unavail`. Where Mathematica
  keeps `N[x, p]` unevaluated with `N::precbd` or warns with `N::precsm`
  and uses `$MinPrecision`, RT-Math fails with `N::precbd`; a precision
  over `$MaxResultSize` fails with `General::maxsize`. Step 8e-3b,
  2026-12-16: `Plus`, `Times` and `Power` turn numeric terms next to an
  inexact number into numbers at its precision when their value is one, as
  Mathematica does: `2. Pi` is `6.283185307179586`, `E^1.5` is `e^1.5`,
  but `2. f[1]` stays for a `NumericFunction` `f` with no value; at more
  digits, `Pi` and `E` give `General::unavail` (``1.`30 + Pi``). Step
  8e-4a, 2026-12-16: `Log`'s exact values as in Mathematica: `Log[1]`,
  infinities, fractions below 1, negative and imaginary numbers
  (`Log[-2] == I Pi + Log[2]`), powers of `E` in the principal branch,
  roots of numbers, and `Log[b, z]` when `z` is a rational power of `b`
  (`Log[8, 4] == 2/3`). A finite argument with an infinite value is a
  limit, which `Limit` will give: `Log[0]` (Mathematica's `-Infinity`)
  fails with `General::infy`, as `1/0` does with `Power::infy`, and so
  will `Tan[Pi/2]`; infinite arguments keep Mathematica's arithmetic
  (`Log[Infinity] == Infinity`). Step 8e-4b, 2026-12-16: exact powers of
  `E` as in Mathematica (`E^Log[x] == x`, `E^(2 Log[x] + y) == E^y x^2`,
  `E^(I Pi/2) == I`, `E^(I Pi + 1) == -E`), and infinities with numeric
  operands (`Pi^Infinity == Infinity`, `(1 - Pi) Infinity == -Infinity`,
  `Infinity^-Pi == 0`). Until Phase 3's ball arithmetic, the sign or size
  of a numeric expression comes from its machine value, trusted only when
  it is 1e-8 clear of the boundary (0, or 1 for a magnitude), no sum in
  it is below 1e-8 times its terms, and no `Sin`, `Cos` or `Tan` takes an
  argument above 2^20; otherwise the expression stays
  (`(10^20 Pi - 314159265358979323846) Infinity`). Step 8e-4c,
  2026-12-17: exact values and symmetries of `Sin`, `Cos` and `Tan` as in
  Mathematica: radicals at multiples of `Pi/12` and `Pi/10`, a multiple
  of `Pi` reduced into `[-Pi/4, Pi/4]` (`Sin[x + Pi/3] == Cos[Pi/6 - x]`,
  `Sin[8 Pi/7] == -Sin[Pi/7]`), a negative first term out
  (`Sin[-x] == -Sin[x]`). `Tan[Pi/2]` fails with `General::infy`, and
  `Sin[Infinity]` (Mathematica's `Interval[{-1, 1}]`) gives
  `General::unavail`. Results Mathematica writes with `Cot`, `Sinh`,
  `Cosh` or `Tanh` stay until those exist (`Tan[x + Pi/2]`, `Sin[I x]`).)*

### Resource limits

*(Decided 2026-12-11.)* The evaluator checks the size of a result **before**
allocating it (rtm-num stays unbounded, and Rust aborts the process on an
out-of-memory error). One session setting, **`$MaxResultSize`** (in bytes),
bounds the estimated size of a single result (a number's digits, or `Expand`'s
predicted number of terms times their size). Its default is a **fixed** 2 GiB,
the same on every machine, so the same input fails the same way everywhere;
users raise or lower it. Exceeding it gives a `Failure` with the RT-Math
message ``General::maxsize`` ("The result of `` `1` `` would need more than
$MaxResultSize = `` `2` `` bytes.") *(decided 2026-12-16)*. An exact power
of numbers is checked before it is computed (from the bits of its base
times its exponent).

### Built-in names

*(Decided 2026-12-11.)* RT-Math ships the list of Mathematica's ``System` ``
names (names only, generated once from Mathematica), apart from those it
deliberately frees (`C`, `K`; RFC 0002, deviation 7). All of them are
``System` `` symbols from the start:

- implemented ones behave as documented;
- **unimplemented ones are `Protected`**, and calling one gives a `Failure`
  with the message ``General::unavail``: "`` `1` `` is not available in
  RT-Math yet." Used as a bare symbol (an
  option name, say), such a name stays itself. They have no other
  attribute, not even Mathematica's *(decided 2026-12-15)*: their arguments
  are evaluated before the `Failure`, and the notation symbols Mathematica
  leaves unprotected for users (`CirclePlus`, `Subscript`, …) cannot be
  defined until RT-Math gives them a meaning.

Scripts that use a missing function therefore fail clearly instead of
running silently with a `Global` symbol, user code cannot take a name the
engine will later define, and the typo warnings (deviation 5) use the same
list. `D` and `∂_x f` read as ``System`D``, which is not available until
`rtm-calculus` (Phase 7).

**Display order.** *(Decided 2026-12-11.)* Sums and products are stored in
the canonical order but **printed in the user order** (the order `Sort`
uses, close to Mathematica's): `InputForm` and `TeXForm` sort the arguments
of `Plus` and `Times` while printing, so an evaluated
`1 + x + y + x^2 + c + a b` prints as Mathematica prints it,
`1 + a*b + c + x + x^2 + y + y^2`. `FullForm` shows the stored order. The
user order's exact rules are written in the evaluator step and checked
against Mathematica on generated sums. *(Step 8c-1, 2026-12-16: the user
order, RFC 0001, with `Sort`, `OrderedQ` and `Order`, checked on 25
generated lists of sums, products and powers. `Sort[e, p]` keeps `e` when
each argument may come before the next, and otherwise merge sorts it,
taking the left argument unless `p` gives `False` or a negative number, as
Mathematica does; an association sorts by its values.)* *(Step 8c-2,
2026-12-16: the printers sort the arguments of a sum or product only when
they are in the canonical order, as the evaluator stores them; arguments in
another order come from an unevaluated expression and print as written, as
Mathematica prints `Hold[b + a]`. `TeXForm` uses the user order too, not
the descending order of Mathematica's `TraditionalForm` (`x^2+x+1`),
decided 2026-12-16. With this step `Times` takes the sign of a rational
with numerator -1 into a sum, when the product is just those two, as
Mathematica does: `-(a + b)` is `-a - b`, `-(a + b)/2` is `(-a - b)/2`.
Mathematica reads `-(a + b) y` as `Times[Times[-1, a + b], y]`, whose inner
product takes the sign in, and prints `(-a - b)*y`; RT-Math reads
`Times[-1, a + b, y]` (deviation 13) and keeps `-(a + b)*y`.)*

### The REPL

The REPL evaluates. The Phase 1 handling of `FullForm`/`InputForm`/
`TeXForm` wrappers moves into the evaluator (they are built-in display
wrappers, as in Mathematica); `%`, `%%`, `Out[n]` and `In[n]` work; a
trailing `;` suppresses the output; messages print in the warning slot above
the result; Ctrl-C aborts the running evaluation. The `In`/`Out` numbering
moves into the session (`$Line`).

### Packages in Phase 2

Local packages, not yet locked (lockfiles are Phase 3):

- `Get["file.rtm"]` and `<< file.rtm` run a file.
- ``Needs["Ctx`"]`` finds the package that declares that `context` in its
  `package.toml` (RFC 0006 format) among `./packages/` and the user
  directory's packages, and loads its entry file.
- RFC 0002 deviation 11's context rule is enforced: a package defines
  symbols only in its own context and its subcontexts. Capabilities are not
  checked yet: local packages are trusted (RFC 0006), and Phase 2 has no
  I/O functions besides `Get` and printing.

**The milestone package.** `D` is written as an example package,
`docs/examples/packages/SimpleCalculus/` (MIT-0, like every code example in
`docs/`), defining ``SimpleCalculus`D`` with rules (linearity, product rule,
chain rule for a few elementary functions, powers). After
``Needs["SimpleCalculus`"]``, `D[x^2, x]` reads as ``SimpleCalculus`D``
(its context comes first on `$ContextPath`, with Mathematica's
`General::shdw` warning about the shadowed ``System`D``). A test loads it
through `Needs` from a temporary project. It proves that users can extend
RT-Math in its own language; `rtm-calculus` replaces it in Phase 7.

Typo warnings (deviation 5), `Set` hints (deviation 8) and the `Sin (x)`
warning (`Syntax::bktwrn`) arrive with packages, once the evaluator knows
which symbols have definitions.

### Performance

The milestone's `Expand` is measured against Mathematica 15.0.1 on the same
machine (Apple Silicon, 2026-12-11):

| Input | Terms | Mathematica | RT-Math (step 8d-2) |
|---|---|---|---|
| `Expand[(a+b)^20]` | 21 | 14 µs | 17 µs |
| `Expand[(a+b+c+d)^20]` | 1771 | 1.75 ms | 0.54 ms |
| `Expand[(a+b+c+d+e)^20]` | 10626 | 11.5 ms | 3.7 ms |

RT-Math's times *(measured 2026-12-16, `cargo bench -p rtm-eval --
expand`, medians)* include a round trip through the kernel, about 5 µs.
Step 8d-1's general way took 27 µs, 2.8 ms and 19.6 ms; the fast path for
sums of monomials (see "`Expand` is built into `rtm-eval`") gives the
times above. What remains is mostly making and freeing the result's nodes.

**Target** *(decided 2026-12-11)*: as fast as we can make it. Mathematica's
times are the reference to measure against, not a threshold that ends the
work: each benchmark is profiled, and the costs it finds are fixed while
fixing them is worth it (as for the parser in Phase 1).

The evaluator's own overhead is measured too (a recursive definition, a
`Do` loop of simple arithmetic, pattern dispatch over many definitions),
against Mathematica with the same inputs. Representation choices RFC 0001
left to Phase 2 (symbols and small integers inside `Expr`, a cached node per
symbol) are decided by these benchmarks (see "Arithmetic" below).

**The evaluation sequence** *(measured 2026-12-15, Apple Silicon,
`cargo bench -p rtm-eval`, against Mathematica 15.0.1 on the same
machine)*. Before definitions and arithmetic, the benchmarks time the
sequence itself on fresh, unevaluated expressions: Mathematica's on copies
read with `ToExpression[text, InputForm, Hold]` and evaluated with
`ReleaseHold` (median of 5), RT-Math's through a `Kernel`, so with the
trip to its thread and back (3 µs). Both keep the input alive, so neither
times freeing it.

| Input (n = 10³ / 10⁵) | RT-Math | Mathematica |
|---|---|---|
| `f[g[0], …, g[n − 1]]`, no definitions | 45 µs / 3.2 ms | 47 µs / 4.5 ms |
| `f[f[…f[0]…]]`, n = 10³ / 10⁴ deep | 58 µs / 0.47 ms | 92 µs / 0.73 ms |
| `li[{0, …, n − 1}]`, `Listable` | 81 µs / 7.0 ms | 84 µs / 8.2 ms |
| `or[…]`, `Orderless`, n integers shuffled | 80 µs / 10.2 ms | 69 µs / 10.3 ms |
| `fl[fl[0, 1], fl[2, 3], …]`, `Flat` | 39 µs / 2.6 ms | 33 µs / 3.4 ms |
| `{Attributes[f], …}`, n calls | 111 µs / 9.6 ms | 73 µs / 7.4 ms |
| `{Attributes[1], …}`, n failures and their messages | 0.58 ms / 57 ms | 4.2 ms / 396 ms |
| `f[g[0], …]` as text, read and evaluated | 0.43 ms / 51 ms | 0.45 ms / 52 ms |

An expression evaluated before comes back at once (its stamp), and a
10⁵-deep one evaluates in 5.5 ms; Mathematica's parser refuses text 10³
deep, so its deep trees were built by replacement inside `Hold`. The
benchmarks found and fixed two costs *(decided 2026-12-15)*: the path of
expressions being evaluated, which locates failures, holds node addresses
instead of clones (two atomic operations per evaluation: 6% of plain
descent, 15% of deep descent; now 3% and none), and counting a message for
`General::stop` allocated a key. What remains is the representation: a
built-in's result allocates a node for each symbol in it (`{}` is two
allocations, one for `List`), which makes `Attributes` calls 1.3–1.5×
slower than Mathematica's, and three quarters of a failure's cost is its
`Failure` expression, about a dozen nodes. Symbols and small integers
inside `Expr` (RFC 0001, resolved question 1) are decided with the
arithmetic benchmarks of step 8, the real evaluation that question waits
for. (The times above were taken again after the fixes below, which sped
up the sequence too.)

**Definitions, recursion and replacement** *(measured 2026-12-15, the
same way)*. Without arithmetic, the recursions run on symbolic data: Peano
numerals (`plus[z, y_] := y`, `plus[s[x_], y_] := s[plus[x, y]]`) and a
list of cells (`len[nil, k_] := k`, `len[c[_, t_], k_] := len[t, s[k]]`,
a tail call). Mathematica's kernel restarts on inputs 10⁵ deep, so the
deep inputs stop at 10⁴.

| Input (sizes) | RT-Math | Mathematica |
|---|---|---|
| `{f[0], …, f[n − 1]}`, `f[i] = i` defined for each (10³ / 10⁵) | 89 µs / 10.4 ms | 184 µs / 13.7 ms |
| 1000 calls `f[hj[i]]`, `f[_hj] := j` for k heads (k = 10 / 100) | 206 µs / 0.89 ms | 171 µs / 0.71 ms |
| Making n definitions `f[x_, _hj] := j`, then `ClearAll[f]` (10² / 10³) | 0.51 ms / 43 ms | 0.63 ms / 61 ms |
| `plus[s[…z…], z]`, n nested calls (10³ / 10⁴) | 0.51 ms / 5.0 ms | 0.37 ms / 4.8 ms |
| `len[c[0, c[1, …nil…]], z]`, n tail calls (10³ / 10⁴) | 0.38 ms / 3.7 ms | 0.34 ms / 3.4 ms |
| `fp[s0, …]` for `Flat` `fp`, `fp[x_Integer, y_Integer] := …` failing on the call and its parts (n = 50 / 100 / 200) | 17 / 25 / 43 µs | 28 / 64 / 110 µs |
| `{f[0], …} /. f[x_] :> g[x]` (10³ / 10⁵) | 0.20 ms / 18.3 ms | 0.20 ms / 21.6 ms |
| 1000 parts `/.` k literal rules (k = 10 / 100) | 138 µs / 0.69 ms | 0.52 ms / 3.2 ms |
| Peano addition by `//.`, n + 1 passes (10² / 10³) | 1.0 ms / 98 ms | 2.4 ms / 1.68 s |
| `Cases[{f[0], g[1], …}, _f]` (10³ / 10⁵) | 61 µs / 5.0 ms | 74 µs / 7.4 ms |
| `Count[f[f[…f[0]…]], _f, Infinity]` (10³ / 10⁴ deep) | 81 µs / 0.70 ms | 88 µs / 0.90 ms |
| `{fu[0], …}`, `fu = Function[x, g[x, x]]` (10³ / 10⁵) *(2026-12-24)* | 202 µs / 19.3 ms | 396 µs / 28.5 ms |
| `{fs[0], …}`, `fs = g[#, #] &` (10³ / 10⁵) *(2026-12-17)* | 205 µs / 19.2 ms | 170 µs / 17.9 ms |

These benchmarks found and fixed *(decided 2026-12-15)*: the small
accessors of `Expr` (`kind`, `head`, `args` …) were not inlined into the
other crates, which cost 5–13% of every evaluation and a third of
matching integers; ordering a new definition worked out each other left
side's names again for every comparison (each rule now keeps them, its
shape); testing whether a node is a pattern construct compared its head
with 18 names (`rtm-core` now records it in the node, as it does whether
a pattern is inside); small hash maps with SipHash where a few pairs do;
the matcher's vector of name values, made the slow way even for patterns
without names; each new definition walked every other left side to see
whether it replaces one (the shape now has a key, a hash of the left side
that renaming its names keeps, and different keys settle it); and
comparing two left sides for specificity walked them again at each level
(two calls are compared part by part only) and allocated for argument
sequences without runs. Making definitions went from 5.8× Mathematica's
time to 0.7×, dispatch from 1.5× to 1.25×. Placing a definition still
compares it with each other one, as Mathematica's times show it does
too. Dispatch tries the rules in turn, as Mathematica does, at about
37 ns a rule against its 31.

**Arithmetic** *(measured 2026-12-17, the same way)*. `fib` is the
doubly recursive `fib[n_] := fib[n - 1] + fib[n - 2]`, `memo` its
memoizing form `fibm[k_] := fibm[k] = …`; the sums are `Plus` of n
distinct symbols `x0`, `x1`, … out of order, and of n terms `i xj` with
j = i mod 10, which collect into 10.

| Input (sizes) | RT-Math | Mathematica |
|---|---|---|
| `fib[n]` (15 / 20) | 1.04 / 11.3 ms | 0.89 / 7.2 ms |
| `fibm[1000]`, then `ClearAll[fibm]` | 1.64 ms | 2.5 ms |
| `Plus` of n distinct terms (10³ / 10⁵) | 67 µs / 7.7 ms | 154 µs / 34 ms |
| `Plus` of n like terms (10³ / 10⁵) | 184 µs / 19.4 ms | 329 µs / 42 ms |
| `1 + 1/2 + … + 1/1000`, a `Plus` of rationals | 172 µs | 494 µs |
| `1 2 … 1000`, a `Times` of integers | 56 µs | 81 µs |
| `{Sqrt[1], …, Sqrt[1000]}` | 1.0 ms | 2.8 ms |
| `{Sqrt[10^k + 1], Sqrt[(10^k + 1)^2 2]}` (k = 20 / 40) | 50 / 134 µs | 221 / 411 µs |
| `Sin` of a list of n machine reals (10³ / 10⁵) | 32 µs / 2.5 ms | 4 µs / 267 µs |

The benchmarks decided RFC 0001's representation questions *(decided
2026-12-17)*: symbols and small integers stay nodes, as a `fib` call makes
none of the first and 1.5 of the second among its allocations; keeping
up to three items inside the node gained nothing, as most allocations
were the evaluator's temporary vectors. Those were removed (an evaluated
argument went into a vector of its own; a template put its calls
together in another), and a node keeps its head apart from its
arguments, so that a vector of arguments becomes the node's array without
a copy: 28 allocations per `fib` call became 17, and `fib`, the
recursions and the replacements above are 15–22% faster. A sum or
product of numbers alone, every one in `fib`, now makes its vectors of
symbolic terms only at the first such term: 13 allocations a call, 12%
faster again. (Checking first whether all the arguments are numbers cost
`Plus` of 10⁵ symbolic terms 5–18%, through the code's layout rather
than the work.)

Three more costs were fixed *(2026-12-17)*:

- **Lists of numbers.** `Sin` over a list made and evaluated a call per
  element, 125 ns each, a third of it the evaluation sequence. A
  numeric built-in (`Exp`, `Log`, `Sin`, `Cos`, `Tan`) over a list of
  inexact numbers now computes the list of values directly and marks it
  evaluated, and evaluating a number returns it at once: 4–5× faster. The
  general way remains whenever the result could differ: definitions of
  the function apply to each element, as in Mathematica (`Sin[0.5] = 7`
  makes `Sin[{0.5, 0.25}]` `{7, 0.24740395925452294}`), and an exact
  element, a symbol or an element without a plain value (a failure, a big
  real) takes the call per element. Mathematica's remaining 10× lead
  comes from packed arrays, machine numbers stored as one array, which
  RT-Math does not have.
- **Trial division of big integers.** Roots take the primes below 2^16
  out of a number by trial division; for a number beyond `i64` it took a
  big remainder, and a big quotient, by each of the 6542 primes. It now
  takes one remainder by the product of a run of primes that fits in a
  machine word (about four), tells from it which of them divide, and
  goes on in machine words once what is left fits: 5–10× faster.
- **Many exact numbers.** `1 + 1/2 + … + 1/1000` and `1000!` added or
  multiplied a thousand times a growing number by a small one. From 8
  arguments, the exact numbers among them are now combined in a balanced
  tree, which gives the same value with operands of like size: 3.5× and
  2.3× faster. Inexact numbers are combined in order, as their rounding
  depends on it.

The structural hash every new node gets (RFC 0001) was measured and kept:
building nodes without it would make `fib` 6% faster and `Sin` over a list
9%, but `Plus` of 10⁵ like terms 18% slower, since sorting and collecting
terms rely on it; a hash computed when first needed would win less than
that and needs an atomic in each node.

**Scoping** *(measured 2026-12-28, the same way)*. Each input is a list
of n calls `h[i]`, with `h[x_] := scope[{y = x}, body]`; the `Module`
times include collecting its temporary symbols after the statement, and
with `Hold[y]` as the body the symbols outlive it, held by its value.

| Input (n = 10³ / 10⁵) | RT-Math | Mathematica |
|---|---|---|
| `With[{y = x}, g[y, y]]` | 0.41 ms / 40 ms | 0.85 ms / 43 ms |
| `Module[{y = x}, g[y, y]]` | 1.45 ms / 267 ms | 1.70 ms / 98 ms |
| `Module[{y = x}, Hold[y]]` | 2.04 ms / 428 ms | 1.35 ms / 100 ms |
| `Block[{y = x}, g[y, y]]` | 0.73 ms / 72 ms | 0.56 ms / 45 ms |

`Module` evaluates about as fast as Mathematica's (1.2 µs a call against
its 1.0 µs, collection included); RT-Math's extra time is collection, 1.6
µs a temporary symbol at 10⁵, against Mathematica's reference counts,
which free a symbol as its last reference goes. A collection walks the
definitions of every live temporary symbol, counts their nodes in a hash
map (a fifth of its time), drops the definitions of the unreachable ones
(two fifths) and releases their ids (a tenth); the walks reach memory not
touched since the symbols were made, which costs more per symbol as n
grows (1.4 µs a call at 10³, 2.7 µs at 10⁵). Two costs were fixed
*(2026-12-28)*: a symbol's definitions made an empty list of rules for
each of their six places, where they now share one until a place gets a
rule (5–9% on `Module` and `Block`, and two allocations instead of seven
for any symbol's first definition), and marking what is kept made a hash
map for each kept symbol, where one walk now visits each node once (4%
with the symbols kept). Two more were tried and left out: a check of each
temporary symbol on its own, to free those referred to only by their own
definitions without the global counts, does not apply when a value is
shared with anything else, as each value in this benchmark is (an input's
integer), and so saves nothing here; and releasing the ids under one lock
of the symbol table would save little, the lock being a small part of a
release. Collecting less often would trade memory for time; it waits for
a program that needs it.

### Phase 2 steps

Each step is designed, implemented and reviewed on its own, like the Phase 1
crates:

1. This RFC.
2. `Complex` in `rtm-num`.
3. `rtm-core`: the ``System` `` name list, `Association` nodes, counted
   temporary symbols; `rtm-lang`: `<|…|>`, per-node spans.
4. `rtm-pattern`: matching without attributes.
5. `rtm-eval`: sessions, the evaluation thread, the evaluation sequence,
   attributes, holding, `Sequence`, the built-in registration table,
   `Failure` and basic messages, with their locations (brought forward
   from step 10).
6. Definitions and their order; rules and replacement functions; level
   specifications.
7. `Flat`, `Orderless` and `OneIdentity` matching.
8. Arithmetic: canonical sums and products, powers and roots, the user
   order and display order, `Expand`, elementary functions, `N`, resource
   limits.
9. Scoping, temporary-symbol collection and contexts.
10. Messages in full (`Off`, `Quiet`, `Check`, files in locations),
    associations' functions, unavailable names.
11. The REPL evaluates.
12. Packages: `Get`, `Needs`, `./packages/`, the `SimpleCalculus` example;
    typo warnings and `Set` hints.
13. Benchmarks against Mathematica and crate docs.

## Alternatives considered

- **`Expand` in its own crate or as a package.** A crate (`rtm-algebra`)
  would keep `rtm-eval` free of algebra at the cost of one more crate before
  the registration API is proven; a package would be far slower than
  Mathematica, failing the milestone.
- **An evaluator that does not use `rtm-lang`**, with parsing and printing
  injected through a trait: parser-agnostic, but every embedder and test
  must wire it up, for no present need.
- **Growing the stack with `stacker`**, or an **explicit-stack evaluator**:
  the first adds platform-specific unsafe code, the second makes every
  builtin that evaluates sub-expressions much harder to write, including for
  plugin authors.
- **Printing the stored order** (fast, but `c + a*b`, `x + y + x^2 + y^2`)
  or reordering only in `TeXForm`.
- **Definitions in insertion order only** (simplest, but `f[x_] := 0;
  f[x_Integer] := 1` would never use the second rule), or a warning on every
  ambiguous overlap.
- **Mathematica's return values for errors**, with the `Failure` only in the
  log: rejected for deviation 15, so that errors are never carried along
  silently as unevaluated calls.
- **`TerminatedEvaluation`** for the iteration and recursion limits: a second
  error value next to `Failure`.
- **A memory limit from the machine's RAM** (results would depend on the
  machine), or **no limit** (the REPL can die without a message).
- **A bundled `stdlib/` of RT-Math packages**: two languages for built-in
  functions, slower functions, and an exception to deviation 11 so that
  packages could define ``System` `` symbols. Dropped.
- **Only implemented names in ``System` ``**: missing functions would stay
  silently unevaluated as ``Global` `` symbols, and user definitions of them
  would clash later.
- **`Failure` with a list of rules until associations exist**: a smaller
  Phase 2, but the printed form and saved data would change later.

## Resolved questions

1. **Speed target:** Resolved (2026-12-11): as fast as we can make it, with
   Mathematica's times as the reference. See "Performance".

2. **Names:** Resolved (2026-12-11): `$MaxResultSize` (bytes) for the size
   limit; `$MessageFailures` for the failures logged for the statement
   being evaluated, next to Mathematica's `$MessageList` (an RT-Math name,
   reserved in ``System` ``); ``General::unavail`` for a name
   RT-Math does not have yet; `"Multiple"` as the tag of a combined
   `Failure`; `Warning` for how a warning is logged *(2026-12-15)*, also an
   RT-Math name in ``System` ``.

## Open questions

None. To check against Mathematica in the implementation steps (not blocking):
what counts towards `$RecursionLimit`; whether `f[x_]` and `f[y_]` are the
same left side; whether `<|a -> 1, b -> 2|> === <|b -> 2, a -> 1|>`; which
`General::` messages Phase 2 needs.
