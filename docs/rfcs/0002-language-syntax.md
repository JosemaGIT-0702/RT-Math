# RFC 0002: Language syntax

- **Status:** Accepted (2026-12-03)
- **Created:** 2026-12-02
- **Affects:** `rtm-lang`, `rtm-eval`, everything user-facing

## Summary

The RT-Math language uses **Wolfram-like syntax** in most cases. Code that a
Mathematica user writes by habit should parse and mean the same thing. Every
deliberate deviation must be listed in this RFC with a reason.

## Motivation

The project's main goal is to lower the cost of leaving a proprietary tool.
Syntax people already know, and the ability to import expressions saved from
Mathematica, are the cheapest way to do that. Copyright does not protect a
programming language's syntax or functionality (CJEU, *SAS Institute v. World
Programming*, C-406/10, 2012), and open implementations such as Mathics
already exist. The trademarks "Wolfram" and "Mathematica" must not be used in
the project's name or branding.

## Design

### Adopted unchanged

| Construct | Example | Meaning |
|---|---|---|
| Function application | `f[x, y]` | Normal expression with head `f` |
| Lists | `{a, b, c}` | `List[a, b, c]` |
| Arithmetic and implicit multiplication | `2 a b + c^2` | `Plus[Times[2, a, b], Power[c, 2]]` |
| Patterns | `x_`, `x__`, `x___`, `x_h`, `x_?test`, `x_:default` | Blank, sequence and conditional patterns |
| Conditions | `f[x_] /; x > 0 := ...` | `Condition` |
| Definitions | `=`, `:=`, `^=`, `^:=`, `=.` | `Set`, `SetDelayed`, `UpSet`, `UpSetDelayed`, `Unset` |
| Rules | `->`, `:>`, `/.`, `//.` | `Rule`, `RuleDelayed`, `ReplaceAll`, `ReplaceRepeated` |
| Pure functions | `#^2 &`, `#1 + #2 &`, `Function[{x}, x^2]` | `Function` |
| Prefix/postfix application | `f @ x`, `x // f`, `f /@ list`, `f @@ list` | `Map`, `Apply`, … |
| Comparisons and logic | `==`, `===`, `!=`, `=!=`, `&&`, `\|\|`, `!` | |
| Compound expressions | `a; b; c` | `CompoundExpression` |
| Parts and spans | `expr[[1, 2]]`, `expr[[2 ;; -1]]` | `Part`, `Span` |
| Strings | `"abc" <> "def"` | `StringJoin` |
| Contexts | ``Global`x``, ``MyPackage`f`` | Namespaced symbols |
| Comments | `(* ... *)` (nesting allowed) | |
| Numbers | `123`, `1/3`, `1.5`, `16^^FF`, `1.2*^-5` | Exact, rational, machine real, radix, exponent (``1.5`30``: see deviation 10) |
| `FullForm` | `Plus[a, Times[2, b]]` | Always valid input; output in this form round-trips exactly |

- Operator precedence and associativity follow Wolfram's documented operator
  table. `rtm-lang` will include that table as data, with a test for every
  entry.
- Built-in functions keep familiar names where the semantics match (`Plus`,
  `Expand`, `D`, `Integrate`, `Simplify`, `NIntegrate`, …). Where RT-Math's
  semantics differ, the function's docs must have a "Differences from
  Mathematica" section.
- The language is case-sensitive. Built-in symbols start with a capital letter,
  and user symbols should start lowercase (a convention, not enforced).
- Unicode letters are valid in symbol names (`α`, `μ`, `ψ`), which physics
  notation needs.

### Files and import

- RT-Math source files use the **`.rtm`** extension (resolved Q4).
- **Wolfram data import only** (resolved Q1). Expressions saved from
  Mathematica in `FullForm` or `InputForm` (e.g. an amplitude written to a `.m`
  file with `>>` or `Put`) are guaranteed to load via `Import["file.m"]` /
  `Get["file.m"]`. **Wolfram programs (`.wl` packages) are explicitly not
  supported** and must be rewritten for RT-Math. Loading a file that contains
  definitions (`:=`, `=` with patterns, `BeginPackage`) in Wolfram-data mode is
  an error that explains this.
- **Artifact data files use the same data-only mode** *(decided 2026-12-04)*.
  Files such as a result's `data.rtm` or a solution's `fields.rtm`
  ([RFC 0004](0004-results.md), [RFC 0005](0005-artifact-types.md)) may contain
  only expressions and plain assignments `sym = expr` to symbols in the
  artifact's own context. Delayed or pattern definitions, `Unprotect` and
  assignments to other contexts are errors. Code belongs in packages and
  methods.
- Data import maps the reserved names RT-Math freed (deviation 7) to their
  RT-Math equivalents, so imported results keep their meaning, and turns
  `ComplexInfinity` and `Indeterminate` into `Failure` (deviation 4).

### Named characters and `Method` names

- The first parser supports these `\[...]` named characters (resolved Q2):
  all Greek letters, lower and upper case (`\[Alpha]` … `\[Omega]`,
  `\[CapitalGamma]`, …), plus `\[Infinity]`, `\[PartialD]`, `\[Rule]`,
  `\[RuleDelayed]`, `\[Element]`, `\[Degree]`, `\[ImaginaryI]` and
  `\[ExponentialE]`. The list can grow in later phases. Writing the Unicode
  characters directly (`α`, `∞`, `∂`) is always equivalent. `∂` reads as
  a derivative, `∂_x f` (deviation 14).
- As in Mathematica, **`\[Pi]`/`π` means the constant `Pi`**, not a Greek
  symbol, and `\[ImaginaryI]`/`ⅈ` and `\[ExponentialE]`/`ⅇ` mean `I` and `E`
  *(decided 2026-12-04)*. All other Greek letters are ordinary symbols.
- *Decided 2026-12-09 (lexer):*
  - `→` (U+2192) and `⧴` (U+29F4) read as `\[Rule]` and `\[RuleDelayed]`.
    Mathematica reads `→` as `\[RightArrow]`, an operator without built-in
    meaning, and stores `\[Rule]` as a private-use character, which RT-Math
    also accepts.
  - Inside a string, a named character outside the list is kept as the text
    `\[Name]`, so Mathematica data whose strings use other named characters
    still reads; outside strings it is an error. Printers write such text
    back unchanged (`"\[Bullet]"`), so it reads back the same and
    Mathematica reads the character it was written for.
  - `∞` and `°` are always the symbols `Infinity` and `Degree`. In
    Mathematica they are letters inside a longer name (`a∞b` is one symbol);
    in RT-Math symbol names hold only letters, digits and `$`, so `a∞b` is a
    product. Letters such as `π` and `ⅈ` mean `Pi` and `I` only on their own
    (`aπ` is a symbol), as in Mathematica.
- `Method` names are **case-sensitive strings**, as in Mathematica
  (`Method -> "GaussKronrod"`) (resolved Q3).

### Deliberate deviations

1. **Packages are versioned and resolved by a package manager.**
   `BeginPackage`/`Begin`/`End`/`EndPackage` are kept for compatibility, but
   ``Needs["Name`"]`` resolves through a manifest (`rtm.toml`) and a lockfile
   rather than Wolfram's `$Path` search path, so the exact package versions
   used are recorded ([RFC 0006](0006-project-manifest.md)). Local
   packages are found in fixed places (RFC 0003, "Resolution order") and
   locked when used. RT-Math bundles no packages: everything it ships is
   native Rust *(decided 2026-12-11, RFC 0007)*.
   *Reason: reproducibility.*
2. **`Method` options go through the method registry.**
   `Method -> "GaussKronrod"` looks the name up in the method registry
   ([RFC 0003](0003-method-registry.md)). A fully qualified name such as
   `Method -> "example-lab:hep/MyRule@1.2"` (`registry:namespace/Name@version`)
   names a specific, possibly remote, method and version. The version may be
   partial (`@1.2` means any compatible `1.x` from `1.2` on) or omitted, and
   the lockfile fixes the exact version (RFC 0003, "Names and versions").
   *Reason: the open-methods goal.*
3. **Plain-text input only (initially).** No 2D box input and no notebook
   `\[...]` named characters beyond a supported subset. Typeset *output* is
   provided via `TeXForm`.
   *Reason: scope. Revisit in Phase 8.*
4. **Errors are structured values.** Messages (`f::tag`) exist as in Wolfram,
   but each message is also recorded as an inspectable `Failure[...]` object
   carrying source location and context, not only printed. For warnings the
   return value is the same as in Mathematica; for errors it is a `Failure`
   (deviation 15).
   **Undefined results are failures** *(decided 2026-12-04)*. Where
   Mathematica returns `ComplexInfinity` (`1/0`) or `Indeterminate` (`0/0`,
   `0^0`, `Infinity - Infinity`), RT-Math returns a `Failure[...]`, because the
   value is not well defined (`1/0` does not say which infinity it is).
   Directed infinities (`Infinity`, `-Infinity`, `DirectedInfinity[z]`, e.g.
   from a one-sided `Limit`) remain ordinary values.
   *(Decided 2026-12-16.)* The names `ComplexInfinity` and `Indeterminate`,
   and `DirectedInfinity[]` and `DirectedInfinity[0]`, which mean the same,
   evaluate to a `Failure` with the message `General::undef` ("`1` is not a
   defined value in RT-Math."), so a typed undefined value fails like a
   computed one. Computed ones keep Mathematica's messages
   (`Infinity::indet`, `Power::infy`).
   - A `Failure` **propagates**: functions with the `NumericFunction`
     attribute (`Plus`, `Times`, `Power`, `Sin`, …) return it unchanged, so
     the final result points to where the problem first occurred. Combining
     several failures gives one `Failure` that lists all of them.
   - Containers keep it as an element: `{1, 1/0}` gives `{1, Failure[...]}`.
   - Wolfram data containing `ComplexInfinity` or `Indeterminate` is imported
     as `Failure` (see "Files and import").
   *Reason: debuggability and programmatic error handling; an undefined value
   should never flow silently into later results.*

The following deviations fix well-known Mathematica pitfalls (resolved Q5).
Deviations 5, 6 and 8 are **warnings**: the code still runs exactly as in
Mathematica, and each warning can be silenced individually.

5. **Typo warnings.** Using an undefined symbol that starts with a capital
   letter and is close to a built-in name (by edit distance) gives a warning
   such as *"`Sinn` is not defined; did you mean `Sin`?"*. Mathematica silently
   leaves `Sinn[x]` unevaluated.
   *Reason: a common source of silently wrong results.*
6. **No silent multiplication across line breaks.** Inside brackets,
   Mathematica reads `(a` ⏎ `b)` as `a*b`. RT-Math still parses it that way
   but warns, suggesting an explicit `*` if the product is intended. Data
   imported from Mathematica is unaffected, because `InputForm` output always
   writes `*` explicitly. The warning is `Syntax::newl`, the name of the same
   warning in Mathematica's notebook front end; Mathematica's kernel (`Get`,
   `ToExpression`) gives none *(decided 2026-12-10)*.
   *Reason: a classic silent bug in long expressions split over lines.*
7. **Fewer reserved single-letter symbols.** Mathematica reserves `C`, `D`,
   `E`, `I`, `K`, `N` and `O`. RT-Math keeps `D` (derivative), `E` (Euler's
   number), `I` (imaginary unit) and `N` (numerical value), because they are
   used too widely to change. `O` is also kept, so series remainders keep
   their familiar form `O[x]^n` (decided 2026-12-03). RT-Math **frees `C` and
   `K`** for users (e.g. a Casimir `C`). Integration constants `C[n]` get a new
   name, `Const[n]`, and dummy summation and product indices `K[n]` become
   `Dummy[n]` (both provisional, fixed when the functions are designed).
   Wolfram data import converts both automatically.
   *Reason: clashes with standard physics notation.*
8. **`Set` versus `SetDelayed` hints.** A warning is given for `f[x_] = rhs`
   when evaluating `rhs` has side effects or depends on random or
   time-dependent functions (`RandomReal`, `Print`, `AbsoluteTime`, …). In
   those cases `:=` was almost certainly intended.
   *Reason: one of the most common beginner mistakes.*

The following deviations come from the expression and number design of
[RFC 0001](0001-expression-representation.md) *(listed 2026-12-04)*.

9. **Own canonical and sorting orders.** The order in which `Orderless`
   arguments are stored is RT-Math's own, and output follows it unless a
   printer reorders terms for display (RFC 0001). `Sort`, `Order`,
   `OrderedQ` and `Union` use a separate documented user order that is close
   to, but not guaranteed identical with, Wolfram's. Complex numbers sort by
   real part, then imaginary part (`-I`, `0`, `I`), where Wolfram compares
   the size of the imaginary part first (`0`, `-I`, `I`) *(decided
   2026-12-11, RFC 0001 "Complex numbers")*. `InputForm` and `TeXForm`
   print sums and products in the user order, `TeXForm` too rather than
   in Mathematica's descending `TraditionalForm` order (`1+x+x^2`, not
   `x^2+x+1`) *(decided 2026-12-16, RFC 0007 step 8c-2)*.
   *Reason: speed and byte-comparable terms for out-of-core work; a readable
   user order where people see it.*
10. **Ball arithmetic.** Arbitrary-precision reals are balls, not
    significance-arithmetic numbers. `N[expr, n]` gives `n` *guaranteed*
    digits. `==` on balls is `True` when one ball contains the other, `False`
    when they are disjoint, and a `Failure` ("not enough precision") on
    partial overlap, with a one-time warning that such comparisons depend on
    precision and are not transitive. That warning can be silenced like those
    of deviations 5, 6 and 8. A literal with a precision mark, such as
    ``1.5`30``, is the ball `1.5 ± 1.5·10⁻³⁰` (30 claimed digits). Machine
    reals behave as in Mathematica, except that undefined results are
    failures (deviation 4).
    *Reason: every printed digit is correct.*

The following deviation comes from the package rules of
[RFC 0006](0006-project-manifest.md) *(listed 2026-12-04)*.

11. **Packages own one context and run with declared capabilities.** A
    package defines symbols only in its one top-level context and its
    subcontexts; defining them anywhere else is an error. Two packages (or a
    package and a result) that claim the same context are an error, and the
    top-level context may not be the name of a ``System` `` symbol, an
    interface owner of the engine or an official module, or a prefix of one
    of the project's plugins or an engine module. A package that performs I/O it did not declare
    in its `[capabilities]` table fails. Local packages and the user's own
    session code are trusted.
    *Reason: packages from different authors cannot overwrite each other or
    built-ins, and installed code cannot reach files or the network
    unannounced.*

The following deviations come from the parser and printer design
*(decided 2026-12-09)*. Both change only unevaluated trees: evaluation gives
the same result as in Mathematica.

12. **Consistent sign folding.** Mathematica's parser folds a minus sign
    into a number in some cases and not others (`-2 b` is `Times[-2, b]`,
    but `a - 2 b` is `Plus[a, Times[-1, 2, b]]`). RT-Math applies one rule
    to a minus, unary (`-x`) or binary (`a - x`), in front of a term:
    1. a number becomes the negated number: `a - 2` is `Plus[a, -2]`;
    2. in a product or quotient written without parentheses whose first
       factor is a number, that number is negated: `a - 2 b` is
       `Plus[a, Times[-2, b]]` and `a - 2/3` is `Plus[a, Times[-2, Power[3, -1]]]`,
       the same terms as `-2 b` and `-2/3`;
    3. otherwise `-1` is put in front as a factor: `a - b` is
       `Plus[a, Times[-1, b]]`, `a - x 2` is `Plus[a, Times[-1, x, 2]]`.

    The sign goes to the first factor of the term, so a prefix minus also
    goes into the product or quotient that follows it: `-a b` is
    `Times[-1, a, b]` and `-x/2` is `Times[-1, x, Power[2, -1]]`, the same
    terms as in `c - a b` and `c - x/2`, where Mathematica reads
    `Times[Times[-1, a], b]` and `Times[Times[-1, x], Power[2, -1]]`
    *(decided 2026-12-09)*. Only `*`, `/` and juxtaposition take the sign
    in: after any other operator it applies to its operand alone, as in
    Mathematica (`a/-b c` is `Times[Times[a, Power[Times[-1, b], -1]], c]`).

    A sign never moves into the base of a power (`-2^2` is
    `Times[-1, Power[2, 2]]`, which is −4) or through parentheses
    (`-(2 b)` is `Times[-1, Times[2, b]]`). This includes a lone number:
    `-(2)` is `Times[-1, 2]`, where Mathematica reads `-2` *(decided
    2026-12-09)*.
    *Reason: the same term always gives the same tree.*
13. **`InputForm` drops redundant parentheses for `Flat` heads.** Parentheses
    keep their grouping when parsed, as in Mathematica: `(a + b) + c` is
    `Plus[Plus[a, b], c]`. Mathematica prints that back as `(a + b) + c`;
    RT-Math prints `a + b + c` whenever the inner and outer head are the same
    and have the `Flat` attribute (`Plus`, `Times`, `Dot`,
    `NonCommutativeMultiply`, `And`, `Or`, `StringJoin`, `Composition`,
    `RightComposition`, `StringExpression`), because the nested and the flat
    tree are equal after evaluation. The text is what Mathematica prints for
    the flattened tree: `Times[a, Times[b, Power[c, -1]]]` is `(a*b)/c`.
    Other operators keep their parentheses: `(a == b) == c` is not
    `a == b == c`.
    *Reason: readable output for trees the evaluator has not flattened yet.*
14. **`∂_x f` is a plain-text derivative.** In Mathematica `∂` works only in
    2D input, with the variable in a subscript box; every plain-text form of
    it is a syntax error. RT-Math reads `∂_x f` as `D[f, x]`, with braces
    standing for the subscript box: `∂_{x, y} f` is `D[f, x, y]` and
    `∂_{{x, 2}} f` is `D[f, {x, 2}]`. It binds as the 2D form does
    (`Precedence` 550): `∂_x f^2` is `D[f^2, x]`, `∂_x f g` is
    `D[f, x] g` and `a ∂_x f` is `a D[f, x]`. Printers write `D[f, x]`, so
    printed output stays readable by Mathematica *(decided 2026-12-09)*.
    *Reason: the notation physicists write, without 2D input.*

The following deviation comes from the evaluator design of
[RFC 0007](0007-evaluator.md) *(listed 2026-12-11)*.

15. **Errors return a `Failure`.** When a built-in function reports an
    error message, the call evaluates to a `Failure` carrying that message
    instead of staying unevaluated: `Sin[1, 2]` prints `Sin::argx` and
    gives a `Failure`, where Mathematica gives `Sin[1, 2]`. The failure then
    propagates like an undefined result (deviation 4), and lists of
    different lengths given to a `Listable` function fail the same way.
    Every built-in message is declared as an error or a warning; warnings
    leave the return value as in Mathematica, and a message issued by user
    code with `Message[…]` changes nothing. Reaching `$RecursionLimit` or
    `$IterationLimit` also gives a `Failure`, where Mathematica 15 gives
    `TerminatedEvaluation[…]` *(decided 2026-12-11)*.
    *Reason: an error is never carried along silently as an unevaluated
    call.*
16. **Unevaluated `Rational` and `Complex` calls are not numbers to
    matching.** A held call `Rational[1, 2]` or `Complex[2, 3]` is a
    different expression from the number `1/2` or `2 + 3 I`, so neither
    matches the other as a literal: `MatchQ[1/2, HoldPattern[Rational[1, 2]]]`
    is `False`, where Mathematica gives `True` (it does not do the same for
    `Association[…]`). A pattern with blanks still matches a number by its
    parts, as in Mathematica: `1/2` matches `Rational[x_, 2]`. Only held
    input is affected, since evaluation turns these calls into numbers
    *(decided 2026-12-15)*.
    *Reason: literal parts of a pattern are compared with `==`, which keeps
    them fast.*
17. **`Flat` heads match in one pass.** An argument of a `Flat` head's
    pattern that stands for one element, such as `x_`, can take a run of
    arguments, wrapped in the head when there are two or more. RT-Math
    gives a run of one element bare, as Mathematica does when the head also
    has `OneIdentity` (as `Plus` and `Times` do). Without `OneIdentity`,
    Mathematica first tries every run wrapped, a single element too, and
    then all of them again bare: `fl[x_, y_] := g[x, y]` turns `fl[a, b]`
    into `g[fl[a], fl[b]]` there and into `g[a, b]` in RT-Math, and
    `ReplaceList[fl[a, b], fl[x_] :> x]` gives `{fl[a, b], fl[a, b]}` there
    and `{fl[a, b]}` here *(decided 2026-12-16)*.
    *Reason: `fl[a]` for one element surprises, and the second pass only
    repeats matches.*

### Parser implementation

`rtm-lang` uses a hand-written lexer and a Pratt (precedence-climbing) parser
driven by the operator table. Hand-written parsers give the best error messages
and handle Wolfram's context-sensitive cases (implicit multiplication, `;;`,
`.` as `Dot` versus a decimal point, the `&` precedence) more easily than parser
generators. *Decided 2026-12-09:*

- **Straight to expressions.** The parser builds `Expr` values directly, with
  no syntax tree in between, so large data files (amplitudes) cost no extra
  memory or pass. Source spans are kept for errors, warnings and each
  top-level statement. Spans for single nodes, which the evaluator's
  messages need (deviation 4), are a side table keyed by node, filled only
  when asked for (`Parser::with_spans`) *(implemented 2026-12-14)*. Only
  nodes the text writes get one: atoms, calls, brackets, each operator
  expression as a whole, and a sign written in front (`-x`); nodes the
  parser adds do not (the head `Plus` of `a + b`, the `Times[-1, b]` of
  `a - b`, `Blank[]`, the `Null` of an empty argument). Parentheses only
  group: in `(a + b) c` the sum's span is `a + b`. A parser that records
  no spans is compiled without that code, so it pays nothing for them.
- **Symbols are resolved while parsing**, as in Mathematica: a short name is
  the first existing symbol on `$ContextPath`, otherwise a new symbol in
  `$Context`; ``a`b`` is a full name and `` `b`` is relative to `$Context`.
  The contexts are passed for each top-level statement, so
  `BeginPackage`/`Begin` take effect from the next statement on. Printers
  write a symbol's short name when reading it back gives the same symbol,
  and its full name otherwise.
- **Parse-time rewrites follow Mathematica** except for sign folding
  (deviation 12): parentheses keep their grouping, chains such as
  `a == b == c` give one `Equal[a, b, c]`, and `2/3` is
  `Times[2, Power[3, -1]]`, not a number; making rational numbers (and
  complex numbers, RFC 0001) is the evaluator's job. So `Rational[1, 3]`,
  as `FullForm` prints the number, reads back as an expression, as in
  Mathematica.
- **Operators:** every plain-text operator of the Wolfram operator table,
  plus the Unicode forms of the named characters above (`→`, `∈`, `∂`, …).
  `<|…|>` reads as the normal expression `Association[…]`, which the
  evaluator makes an association (RFC 0007), as in Mathematica. Not yet:
  box syntax `\(…\)` (deviation 3).
  The table's binding powers are Mathematica's `Precedence` values times
  ten, adjusted where Mathematica groups operators of equal `Precedence`
  differently (`===` below `==`, `||` below `&&`); `|->`, which has no
  `Precedence`, groups like `=`; `'` binds between `!` and `/@`, as
  Mathematica groups it, not at its `Precedence` (670). A prefix operator
  right after `.` is accepted (`a.-b` is `Dot[a, Times[-1, b]]`), where
  Mathematica reports a syntax error *(decided 2026-12-09)*. After `<<`,
  `>>` and `>>>` the file name is read as written, as in Mathematica
  (`<<a/b.m` is `Get["a/b.m"]`). `[[` is one token, so `a[ [1] ]`, which
  Mathematica reads as `Part[a, 1]`, is an error.
- **Errors:** parsing stops at the first error, with a span and a message.
  Incomplete input (an unclosed bracket, string or comment, or an operator
  still waiting for what follows it, as in `a +` or `f /: g`) is reported
  as such, so the REPL can ask for another line. Warnings come back with the
  statement they belong to, each with a kind, a span and a message name, so
  that `Off[...]` can switch them off once messages exist; until then a
  caller filters them by kind. There are two: an empty argument read as
  `Null` (`f[a,]`, `Syntax::com`, as in Mathematica) and a product across a
  line break (deviation 6, `Syntax::newl`). `Sin (x)`, which reads as
  `Sin*x`, gets no warning yet: whether a symbol is a function is the
  evaluator's to know, so it comes with the typo warnings (deviation 5)
  *(decided 2026-12-10)*.
- **Depth:** the parser is recursive with a nesting limit of 512 levels,
  beyond which it returns an error; the printers use an explicit stack, so
  any expression the evaluator builds can be printed. Mathematica's parser
  has a limit too, and 512 reads anything it reads (509 nested parentheses
  take 510 levels), while fitting a 2 MiB thread stack in a debug build
  with a fifth of it to spare *(decided 2026-12-10)*.
- **Printers:** `FullForm` and `InputForm` print the same text as
  Mathematica, except for deviation 13 and for characters beyond ASCII,
  which are written as themselves (`α`) where Mathematica writes
  `\[Alpha]`; both read back the same. A negative number as a head is
  written in parentheses, ``(-1.5`)[x]``, where Mathematica writes
  ``-1.5`[x]``, which reads back as ``Times[-1, 1.5`[x]]``. `InputForm`
  differs in five more ways *(decided 2026-12-09)*:
  - a product with a leading -1 keeps no parentheses that deviation 12 makes
    needless: `Times[-1, a, b]` is `-a*b` and `Times[-1, a, Power[b, -1]]`
    is `-a/b`, where Mathematica writes `-(a*b)` and `-(a/b)`; `-(2*a)`
    keeps them, since `-2*a` reads -2 as a number;
  - no stray spaces: `!a`, `a && !b`, `#1 + 1 &`, `a =.` and `a;`, where
    Mathematica writes ` !a`, `a &&  !b`, `#1 + 1 & `, `a =. ` and `a; `;
  - an operand of `..` or `...` whose text ends with a dot is followed by a
    space: `a . 1. ..`, where Mathematica writes `a . 1...`, which reads
    back as `RepeatedNull[a . 1]` (likewise `Repeated[1.]` is `(1.)..`);
  - a minus before text that starts with a sign gets parentheses:
    `Times[-1, PreDecrement[a]]` is `-(--a)`, where Mathematica writes
    `---a`, which reads back as `--(-a)`;
  - forms whose Mathematica text reads back as something else are written
    as `h[args]`: `SlotSequence["a"]` (Mathematica: `##a`, which reads as
    `##1*a`), `Slot["a b"]` (`#"a b"`), `CompoundExpression[Null]` (`; `).

- **`TeXForm`** *(decided 2026-12-11)* writes LaTeX math for pasting into
  papers. It uses Mathematica's notation, so it typesets as Mathematica's
  `TeXForm` does (`\frac{a+b}{c d}`, `x^{-2}` as `\frac{1}{x^2}`,
  `\sqrt[3]{x}`, `f(x)`, `f\left(\frac{x}{y}\right)`, `\{a,b\}`, a list
  of equal-length lists as a matrix, `\pi`, `e`, `i`, `\infty`, `1.5\times
  10^{20}`, `\text{a string}`), down to its programming constructs:
  `x_` is `\text{x$\_$}`, `a /. b -> c` is `a\text{/.}\, b\to c`, and
  `x = 5`, `a == b` and `f[x_] := x^2` are `x=5`, `a=b` and
  `f(\text{x$\_$})\text{:=}x^2`. The text differs from Mathematica's in
  these ways:
  - **Tidy text.** No spaces TeX ignores anyway: `\pi r^2`, `|x|`,
    `\sin(x)`, where Mathematica writes `\pi  r^2`, `| x|`, `\sin (x)`; a
    matrix on one line, without the final `\\`.
  - **Multi-letter names in `\mathit`.** `xy` and `mu12` are `\mathit{xy}`
    and `\mathit{mu12}`, italic like one-letter names and spaced as one
    word, where Mathematica writes `\text{xy}`, which turns italic or bold
    with the text around it. Lowercase names spelling a Greek letter are
    the letter, as in Mathematica: `mu` is `\mu` (`Omega` stays a name).
    ``System` `` names, which name functions and constants rather than
    variables, are upright: `\mathrm{Length}[x]`, `\mathrm{True}`, where
    Mathematica writes `\text{Length}[x]`.
  - **Function notations come from the functions.** Mathematica writes many
    functions in their own notation (`\sin (x)`, `J_n(x)`, `\Gamma (x)`,
    `\frac{\partial f}{\partial x}`). In RT-Math the crate that defines a
    function registers its notation with it, through the same interface as
    its definition (principle 1 of ARCHITECTURE.md), so a plugin's functions
    print as well as built-in ones. `rtm-lang` knows only the notation of
    what `rtm-core` defines: arithmetic, `Sqrt`, lists, the constants and
    the operators. Until a crate registers the notation of `Sin`, `Sin[x]`
    (a reserved ``System` `` name, RFC 0007) prints as `\mathrm{Sin}[x]`,
    and `D[f, x]`, which has no operator, as `\mathrm{D}[f,x]`. `f'` is an operator:
    `f'`, `f''(x)`, `f^{(3)}`, `f^{(1,0)}`, as in Mathematica.
  - **Deviation 13** holds as in `InputForm`: `(a + b) + c` is `a+b+c`.
  - **Reals keep every digit:** `3.141592653589793`, where Mathematica
    rounds machine reals to six (`3.14159`), so that a pasted result never
    loses digits silently. Arbitrary-precision reals are padded to their
    precision, as in Mathematica: ``1.5`5`` is `1.5000` *(decided
    2026-12-11)*.
  - **Complex numbers** are written as Mathematica writes them: `1+2 i`,
    `-i`, `\frac{i}{2}`, `x-(1+2 i)` for `x + (-1 - 2 I)`, `\frac{i x}{2}`
    for `(I/2) x`, `(1+2 i) x`, `x^{3 i/2}`; but with no thin space after
    a machine real part, as after a machine real in any sum: `1.+2. i` and
    `1.5+x`, where Mathematica writes `1.\, +2. i` and `1.5\, +x`. Its
    slips are put right: `x (-2 i)` and `x^{i/2}` (Mathematica: `x (-2) i`,
    `x^{1 i/2}`) *(decided 2026-12-14)*.
  - **Associations** are `\langle|a\to 1,b:\to x^2|\rangle`, growing
    around tall contents as list braces do, where Mathematica writes the
    private-use characters `\unicode{f113}` and `\unicode{f114}`, which no
    TeX font has; `\langle a,b\rangle` stays `AngleBracket`'s *(decided
    2026-12-14)*.
  - **Strings** use text-mode escapes where LaTeX has them (`\text{a\_b}`,
    where Mathematica writes `\text{a$\_$b}`) and write each character
    once: a backslash is one `\backslash`, where Mathematica writes the
    two of its escape.
  - **Text that LaTeX cannot typeset, or typesets as something else,** is
    replaced: `x |-> x^2` and `Function[x, x^2]` are `x\mapsto x^2`
    (Mathematica: `x\unicode{f4a1}x^2`, which only MathJax reads), and
    `a <-> b` is `a\leftrightarrow b` (Mathematica: `\unicode{f120}`);
    `2*3.5`
    is `2\ 3.5` (Mathematica: `2 3.5`, which typesets as 23.5);
    `1.5*^-20` is `1.5\times 10^{-20}` (Mathematica: a `\text{...}` of
    its input form); a superscript as a base gets parentheses,
    `\left(1.5\times 10^{20}\right)^2` and `\left({}^{\circ}\right)^2`
    (Mathematica: a double superscript, a LaTeX error). Characters with no
    LaTeX command, such as koppa, are written as themselves, which needs
    XeLaTeX or LuaLaTeX (Mathematica: `\mathsym{\koppa}`, which is not
    LaTeX).
  - **Operators** are written with Mathematica's signs (`\to`, `\land`,
    `\neq`, `\text{/@}`, `\text{x$\_$h}`, `a[[1]]`, `\%`, `\text{$\#$1}`)
    and its parentheses (`(a=b)=c`, `\neg (\neg a)`, `(f\text{/@}x)(y)`,
    `(1)\text{..}`), and `x\mapsto a=b` reads as `x |-> a = b` does.
    Where Mathematica's are unclear, the text is clearer: a pure function
    `a\&` is in parentheses wherever an operator binds more tightly,
    `(a\&) b` (Mathematica: `a\& b` but `(a\&)\to b`); the sign of a
    negative number goes in front of a fraction, `-\frac{a}{3}` for
    `a*(-1/3)` (Mathematica: `\frac{1}{3} a (-1)`), and `-2/3 (a+b)` is
    `-\frac{2 (a+b)}{3}` as `1/3 (a+b)` is `\frac{a+b}{3}` (Mathematica:
    `-\frac{2}{3} (a+b)`); a pattern as a base has no empty group, `\_^2`
    (Mathematica: `\_{}^2`); `(1.)\text{..}` as `(1)\text{..}`. A pattern
    name prints as its symbol, `\text{$\alpha\_$}` for `alpha_`, and a
    message tag is always text, `f\text{::}\text{t}` (Mathematica:
    `f\text{::}t` for one letter).

  The text needs `amsmath`, and `amssymb` for a few letters (`\digamma`,
  `\varkappa`). Each output in the tests was checked against Mathematica's,
  comparing the TeX tokens without the spaces TeX ignores (differences
  listed as such), and every one, with thousands of random expressions,
  typesets with `pdflatex` (or `lualatex` for characters beyond ASCII).
- **Performance** *(measured 2026-12-10, Apple Silicon,
  `cargo bench -p rtm-lang`)*: a 20,000-term sum shaped like an amplitude
  (0.99 MB in `InputForm`, 2.2 MB in `FullForm`) reads in 43 ms and 66 ms
  and is written in 26 ms and 11 ms. Mathematica 15.0.1 on the same machine
  and text takes 68, 127, 42 and 190 ms (`ToExpression[text, InputForm,
  Hold]`, `ToString`). Numeric data reads at 70 MB/s (Mathematica: 4.4
  MB/s). Building the same sum from the `Expr` API takes 6 ms, so reading
  costs about seven times that; the rest is spread over the lexer (14 ms),
  allocation (a quarter) and the parser itself. The benchmarks found and
  fixed four costs *(decided 2026-12-10)*: a scan of the operator table for
  every token (now an index); a `String` and symbol-table lookups for every
  symbol a printer writes (now remembered for each print); resolving every
  occurrence of a name (now once per statement, keeping the symbol's id
  rather than its node, which rtm-core found contended under threads when
  shared); and a copy of every real literal in `rtm-num`. The symbol table
  keeps SipHash, whose seed resists crafted names. Left until real data
  shows the need (Phase 4 imports): the parser's argument vectors (one
  extra allocation per call), the `InputForm` printer's piece lists, and
  the size of tokens.
- **Later:** data-only mode and the Wolfram data-import conversions (see
  "Files and import") come with `Get`/`Import` and artifact loading.

**Round trips.** `FullForm` text read back and printed again is the same
text. An expression printed with `FullForm` reads back as the same
expression, except that rational and complex numbers read back as
expressions that evaluate to them (`Rational[1, 3]`). An expression printed
with `InputForm` reads back as an expression that evaluates to the same one,
as in Mathematica, but not always as the same tree: `1/3` reads back as
`Times[1, Power[3, -1]]`, `a/x^2` with `Power[Power[x, 2], -1]`, `Sqrt[x]`
as itself, `%` as `Out[]`, and nested `Flat` heads flattened (deviation 13).
Every operator has a test whose
expected `FullForm` and `InputForm` were checked against Mathematica when it
was written (deviations marked as such); the tests run without Mathematica.
Property tests check the round trips on random expressions.

## Alternatives considered

- **Lisp-like syntax** (`(Plus a (Times 2 b))`): trivial to parse and close to
  `FullForm`, but foreign to the target users. Rejected; `FullForm` already
  serves this purpose.
- **A new modern syntax** (Julia- or Python-like): could fix Wolfram's warts,
  but every user would pay the switching cost the project exists to remove.
  Rejected as the primary syntax. Python *bindings* are planned (Phase 8) for
  users who prefer Python.

## Resolved questions

All resolved on 2026-12-03.

1. **Wolfram import scope:** data only (`FullForm`/`InputForm` expressions).
   Programs are not supported. See "Files and import".
2. **Named characters:** Greek letters plus a short list of math symbols. See
   "Named characters and `Method` names".
3. **`Method` names:** case-sensitive strings.
4. **File extension:** `.rtm`. `.m` files are accepted for data import only.
5. **Pitfalls to fix:** typo warnings, line-break multiplication warnings,
   freeing `C`/`K`, and `Set`/`SetDelayed` hints. See deviations 5–8.

Amended on 2026-12-04: undefined results return `Failure` (deviation 4),
`K[n]` becomes `Dummy[n]` (deviation 7), `π` means `Pi`, artifact data files
are data-only, and deviations 9 and 10 list the RFC 0001 differences.

Amended again on 2026-12-04 (gap review): ``1.5`30`` is a ball with 30
claimed digits (deviation 10), the ball-comparison warning can be silenced,
and machine reals follow deviation 4.

Amended again on 2026-12-04 (seventh gap review): deviation 11 lists the
package rules of RFC 0006 (one context per package, context clashes,
reserved context names, declared capabilities).

Amended on 2026-12-09 (Phase 1 parser design): parser implementation
decisions (expressions built directly, symbol resolution while parsing,
operator coverage, errors, depth, printers), deviations 12 (consistent sign
folding) and 13 (`InputForm` drops redundant parentheses for `Flat` heads).

Amended on 2026-12-09 (lexer): `→`/`⧴` read as rules, unknown named
characters stay as text inside strings, `∞` and `°` never join names (see
"Named characters and `Method` names").

Amended on 2026-12-09 (`FullForm` parser and printer): `-(2)` is
`Times[-1, 2]` (deviation 12), printers write unknown named characters in
strings back unchanged, and characters beyond ASCII print as themselves.

Amended on 2026-12-09 (operators of arithmetic, comparison and logic): under
deviation 12 a prefix minus also goes into the product that follows
(`-a b` is `Times[-1, a, b]`); `a.-b` is accepted; an operator waiting for
its operand at the end of the input is incomplete input; negative numbers as
heads print in parentheses; the operator table's binding powers.

Amended on 2026-12-09 (parts, spans and the remaining operators): deviation
14 (`∂_x f` is `D[f, x]`); `'` binds as Mathematica groups it; file names
after `<<`, `>>` and `>>>` are read as written; `a[ [1] ]` is an error.

Amended on 2026-12-09 (`InputForm` printer): deviation 13 covers
`Composition`, `RightComposition` and `StringExpression` and prints what
Mathematica prints for the flattened tree; `InputForm` writes `-a*b`, no
stray spaces, a space before `..` after a dot, `-(--a)`, and `h[args]` for
forms whose Mathematica text reads back as something else; an `InputForm`
round trip gives an expression that evaluates to the same one.

Amended on 2026-12-10 (diagnostics): parse warnings (`Syntax::com` for an
empty argument, `Syntax::newl` for deviation 6) come back with each
statement and carry message names; the nesting limit is 512.

Amended on 2026-12-10 (benchmarks): measured performance against
Mathematica, the four costs the benchmarks found and fixed, and what is left
for real data.

Amended on 2026-12-11 (`TeXForm`): Mathematica's notation with tidy text,
`\mathit` for multi-letter names and `\mathrm` for ``System` `` ones,
function notations registered by the crates that define the functions,
deviation 13, and `\mapsto` for `Function`.

Amended on 2026-12-11 (`TeXForm` printer): reals keep every digit; string
escapes; Mathematica's `TeXForm` text that does not typeset (`2 3.5`,
`\text{1.5$\grave{ }$*...}`, double superscripts, `\mathsym`) is replaced;
only lowercase Greek names become letters.

Amended on 2026-12-11 (`TeXForm` operators): the operators in Mathematica's
signs and parentheses, `\leftrightarrow` for `TwoWayRule`, `D` left to the
crate that defines it, and clearer text where Mathematica's is unclear.

Amended on 2026-12-11 (evaluator design, [RFC 0007](0007-evaluator.md)):
deviation 15 (errors return a `Failure`, also at the recursion and
iteration limits); RT-Math bundles no packages (deviation 1); `<|…|>`
arrives in Phase 2.

Amended on 2026-12-11 (complex numbers): deviation 9 notes the order of
complex numbers.

Amended on 2026-12-14 (complex numbers printed): `FullForm`, `InputForm`
and `TeXForm` of complex numbers, as Mathematica writes them; in `TeXForm`
no thin space after a machine real in a sum, and two slips put right.

Amended on 2026-12-14 (associations): `<|…|>` reads as `Association[…]`;
`FullForm` and `InputForm` write associations as Mathematica does, and
`TeXForm` as `\langle|…|\rangle`. Unimplemented ``System` `` names now
print upright, as reserved names (RFC 0007).

Amended on 2026-12-14 (per-node spans): the side table of spans for
single nodes, which nodes get one, and parentheses left out of them.

Amended on 2026-12-15 (pattern matching): deviation 16, unevaluated
`Rational` and `Complex` calls against numbers.

Amended on 2026-12-16 (pattern matching): deviation 17, `Flat` heads
match in one pass.

Amended on 2026-12-16 (arithmetic): deviation 4, typed `ComplexInfinity`,
`Indeterminate`, `DirectedInfinity[]` and `DirectedInfinity[0]` evaluate
to a `Failure` with `General::undef`.
