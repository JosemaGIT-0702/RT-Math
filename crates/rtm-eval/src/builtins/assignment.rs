// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Assignments: `Set`, `SetDelayed`, `UpSet`, `UpSetDelayed`, `TagSet`,
//! `TagSetDelayed`, `Unset` and `TagUnset`, and the session's limits,
//! which are assigned as variables (RFC 0007, "Definitions").
//!
//! As in Mathematica, an assignment evaluates its right side (unless
//! delayed), then the head and the arguments of its left side, unless the
//! head holds them; the left side is sorted for an `Orderless` head, and
//! no rule is applied to it. `lhs := rhs /; test` is the definition `lhs
//! /; test := rhs`: the same left side, in the same place of the order.
//!
//! Where a definition attaches follows from its left side:
//!
//! | Left side            | `=`, `:=`           | `^=`, `^:=`    | `g /: … =` |
//! |----------------------|---------------------|----------------|------------|
//! | `x`                  | own value of `x`    | —              | own value if `g` is `x` |
//! | `f[…]`               | down-value of `f`   | up-value of each argument's tag | down-value if `g` is `f`, else up-value if `g` is an argument's tag |
//! | `f[…][…]`            | sub-value of `f`    | as above       | sub-value if `g` is `f`, else as above |
//! | `f::tag`             | message text of `f` | | |
//! | `Default[f, …]`      | default of `f`      | | |
//! | `DownValues[f]` …    | all the rules there | | |
//! | `{a, b, …}`          | each in turn        | | |
//!
//! An argument's tag is the symbol itself, the innermost head of a call,
//! or an atom's head (`Integer` for `1`). A `Protected` symbol takes no
//! definitions, except message texts. Unlike Mathematica, a failed
//! assignment changes nothing at the places it fails for: `g[1, f] ^= 2`
//! with `Integer` protected attaches to `f` neither.

use rtm_core::Attribute::{HoldAll, HoldFirst, Protected, ReadProtected, SequenceHold};
use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_lang::Contexts;

use super::values;
use super::{Builtin, MessageText, Outcome, Value, error};
use crate::definitions::{self, Place, Rule, Rules};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count, count, pattern_failure};
use crate::session::{Session, Settings};

const SET: &[MessageText] = &[
    error("setraw", "Cannot assign to raw object `1`."),
    error("shape", "Lists `1` and `2` are not the same shape."),
];

const NOREP: MessageText = error("norep", "Assignment on `2` for `1` not found.");

const TAG: &[MessageText] = &[
    error("tagnf", "Tag `1` not found in `2`."),
    error(
        "tagpos",
        "Tag `1` in `2` is too deep for an assigned rule to be found.",
    ),
    NOREP,
];

const LIMSET: &[MessageText] = &[error(
    "limset",
    "Cannot set `1` to `2`; value must be Infinity or an integer at least `3`.",
)];

pub(super) const BUILTINS: &[Builtin] = &[
    function(system::Set, &[HoldFirst, Protected, SequenceHold], SET, set),
    function(
        system::SetDelayed,
        &[HoldAll, Protected, SequenceHold],
        SET,
        set_delayed,
    ),
    function(
        system::UpSet,
        &[HoldFirst, Protected, SequenceHold],
        SET,
        up_set,
    ),
    function(
        system::UpSetDelayed,
        &[HoldAll, Protected, SequenceHold],
        SET,
        up_set_delayed,
    ),
    function(
        system::TagSet,
        &[HoldAll, Protected, SequenceHold],
        TAG,
        tag_set,
    ),
    function(
        system::TagSetDelayed,
        &[HoldAll, Protected, SequenceHold],
        TAG,
        tag_set_delayed,
    ),
    function(
        system::Unset,
        &[HoldFirst, Protected, ReadProtected],
        &[NOREP],
        unset,
    ),
    function(system::TagUnset, &[HoldAll, Protected], TAG, tag_unset),
    limit(system::DollarRecursionLimit, |ev| {
        Limit::Recursion.value(&ev.session.settings)
    }),
    limit(system::DollarIterationLimit, |ev| {
        Limit::Iteration.value(&ev.session.settings)
    }),
    limit(system::DollarMatchStepLimit, |ev| {
        Limit::MatchSteps.value(&ev.session.settings)
    }),
    limit(system::DollarMaxResultSize, |ev| {
        Limit::ResultSize.value(&ev.session.settings)
    }),
    Builtin {
        symbol: system::DollarModuleNumber,
        attributes: &[],
        messages: &[error(
            "set",
            "Cannot set `1` to `2`; value must be a positive machine integer.",
        )],
        function: None,
        value: Some(|ev| Limit::ModuleNumber.value(&ev.session.settings)),
    },
];

const fn function(
    symbol: SymbolId,
    attributes: &'static [rtm_core::Attribute],
    messages: &'static [MessageText],
    function: super::Function,
) -> Builtin {
    Builtin {
        symbol,
        attributes,
        messages,
        function: Some(function),
        value: None,
    }
}

/// A limit of the session, as a variable. Its attributes are
/// Mathematica's: none.
const fn limit(symbol: SymbolId, value: Value) -> Builtin {
    Builtin {
        symbol,
        attributes: &[],
        messages: LIMSET,
        function: None,
        value: Some(value),
    }
}

/// How an assignment attaches its definitions.
#[derive(Debug, Clone, Copy)]
enum Way {
    /// `=`, `:=`, `=.`: by the left side's form.
    Plain,
    /// `^=`, `^:=`: to the tags of the left side's arguments.
    Up,
    /// `g /: … =`: to `g`.
    Tag(SymbolId),
}

/// An assignment: the function, for its messages, and how it attaches.
#[derive(Debug, Clone, Copy)]
struct How {
    f: SymbolId,
    way: Way,
    delayed: bool,
}

/// `lhs = rhs`: evaluates `rhs`, makes it the value of `lhs`, and gives
/// it.
fn set(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let how = How {
        f: system::Set,
        way: Way::Plain,
        delayed: false,
    };
    two(ev, e, how)
}

/// `lhs := rhs`: makes `rhs`, unevaluated, the value of `lhs`.
fn set_delayed(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let how = How {
        f: system::SetDelayed,
        way: Way::Plain,
        delayed: true,
    };
    two(ev, e, how)
}

/// `lhs ^= rhs`: as `=`, attached to the tags of the arguments of `lhs`.
fn up_set(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let how = How {
        f: system::UpSet,
        way: Way::Up,
        delayed: false,
    };
    two(ev, e, how)
}

/// `lhs ^:= rhs`: as `:=`, attached to the tags of the arguments of `lhs`.
fn up_set_delayed(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let how = How {
        f: system::UpSetDelayed,
        way: Way::Up,
        delayed: true,
    };
    two(ev, e, how)
}

/// `g /: lhs = rhs`: as `=`, attached to `g`.
fn tag_set(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    three(ev, e, system::TagSet, false)
}

/// `g /: lhs := rhs`: as `:=`, attached to `g`.
fn tag_set_delayed(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    three(ev, e, system::TagSetDelayed, true)
}

/// `TagSet` or `TagSetDelayed`, as `f` says.
fn three(ev: &mut Evaluator<'_>, e: &Expr, f: SymbolId, delayed: bool) -> eval::Result<Outcome> {
    let [tag, lhs, rhs] = e.args() else {
        return Ok(argument_count(f, e.args().len(), 3).into());
    };
    let Some(tag) = tag.as_symbol() else {
        return Ok(Failure::new(f, "sym", [tag.clone(), count(1)]).into());
    };
    let how = How {
        f,
        way: Way::Tag(tag),
        delayed,
    };
    assignment(ev, lhs, rhs, how)
}

/// An assignment with a left and a right side.
fn two(ev: &mut Evaluator<'_>, e: &Expr, how: How) -> eval::Result<Outcome> {
    let [lhs, rhs] = e.args() else {
        return Ok(argument_count(how.f, e.args().len(), 2).into());
    };
    assignment(ev, lhs, rhs, how)
}

/// Assigns `rhs` to `lhs` and gives the assignment's value: the right
/// side, evaluated, for an immediate one, and `Null` (in the shape of a
/// list left side) for a delayed one.
fn assignment(ev: &mut Evaluator<'_>, lhs: &Expr, rhs: &Expr, how: How) -> eval::Result<Outcome> {
    let rhs = if how.delayed {
        rhs.clone()
    } else {
        ev.evaluate_nested(rhs)?
    };
    if let Err(failure) = assign(ev, lhs, &rhs, how)? {
        return Ok(failure.into());
    }
    Ok(Outcome::Value(if how.delayed { nulls(lhs) } else { rhs }))
}

/// `Null`, or for a list a list of the `nulls` of its elements.
fn nulls(lhs: &Expr) -> Expr {
    if matches!(lhs.kind(), ExprKind::Normal { .. }) && lhs.has_head(system::List) {
        Expr::normal(system::List, lhs.args().iter().map(nulls))
    } else {
        Expr::symbol(system::Null)
    }
}

/// Makes `rhs` the value of `lhs`. A list is assigned element by element,
/// in order, after its shape is checked; the first failure stops it.
fn assign(
    ev: &mut Evaluator<'_>,
    lhs: &Expr,
    rhs: &Expr,
    how: How,
) -> eval::Result<Result<(), Failure>> {
    if matches!(how.way, Way::Plain) && lhs.has_head(system::List) {
        if let Some((l, r)) = misshapen(lhs, rhs) {
            return Ok(Err(Failure::new(how.f, "shape", [l.clone(), r.clone()])));
        }
        for (l, r) in lhs.args().iter().zip(rhs.args()) {
            if let Err(failure) = assign(ev, l, r, how)? {
                return Ok(Err(failure));
            }
        }
        return Ok(Ok(()));
    }
    let (lhs, target) = match target(ev, lhs, how)? {
        Ok(found) => found,
        Err(failure) => return Ok(Err(failure)),
    };
    let places = match target {
        Target::Setting(setting) => {
            let value = evaluated(ev, rhs, how)?;
            return Ok(setting.set(ev.session, &value));
        }
        Target::Values(id, place) => {
            let value = evaluated(ev, rhs, how)?;
            return Ok(set_values(ev, id, place, &lhs, &value));
        }
        Target::Rules(places) => places,
    };
    let conditional = how.delayed
        && rhs.has_head(system::Condition)
        && rhs.args().len() == 2
        && !matches!(places[0].1, Place::Default | Place::Message);
    let room = ev.room();
    for (id, place) in places {
        let rule = if conditional {
            let [value, test] = rhs.args() else {
                unreachable!("two arguments")
            };
            Rule::conditional(lhs.clone(), value, test, &room)
        } else {
            Rule::new(&lhs, rhs, &room)
        };
        let defined = match rule {
            Ok(rule) => ev.session.define(id, place, rule, &room),
            Err(error) => return Ok(Err(pattern_failure(&error))),
        };
        if let Err(deep) = defined {
            return Ok(Err(deep.into()));
        }
    }
    Ok(Ok(()))
}

/// `rhs`, evaluated if the assignment did not.
fn evaluated(ev: &mut Evaluator<'_>, rhs: &Expr, how: How) -> eval::Result {
    if how.delayed {
        ev.evaluate_nested(rhs)
    } else {
        Ok(rhs.clone())
    }
}

/// The first parts of the list `lhs` and `rhs` that are not the same
/// shape, if any: where `lhs` has a list, `rhs` must have one as long.
fn misshapen<'a>(lhs: &'a Expr, rhs: &'a Expr) -> Option<(&'a Expr, &'a Expr)> {
    if !lhs.has_head(system::List) {
        return None;
    }
    if !rhs.has_head(system::List) || lhs.args().len() != rhs.args().len() {
        return Some((lhs, rhs));
    }
    lhs.args()
        .iter()
        .zip(rhs.args())
        .find_map(|(l, r)| misshapen(l, r))
}

/// `DownValues[f] = {lhs :> rhs, …}` and the like: makes the rules, in
/// this order, all of `f`'s at `place`.
fn set_values(
    ev: &mut Evaluator<'_>,
    id: SymbolId,
    place: Place,
    lhs: &Expr,
    value: &Expr,
) -> Result<(), Failure> {
    let f = values::function(place);
    let vlist = || Failure::new(f, "vlist", [lhs.clone(), value.clone()]);
    if !value.has_head(system::List) {
        return Err(vlist());
    }
    let room = ev.room();
    let mut rules = Rules::default();
    for rule in value.args() {
        let [l, r] = rule.args() else {
            return Err(vlist());
        };
        if !(rule.has_head(system::Rule) || rule.has_head(system::RuleDelayed)) {
            return Err(vlist());
        }
        // The `HoldPattern` the rules are listed with.
        let l = match l.args() {
            [inner] if l.has_head(system::HoldPattern) => inner,
            _ => l,
        };
        let rule = Rule::new(l, r, &room).map_err(|e| pattern_failure(&e))?;
        rules.push(rule, &room)?;
    }
    ev.session.set_rules(id, place, rules);
    Ok(())
}

/// `lhs =.`: removes the definition of `lhs`. A symbol without a value is
/// left as it is, silently, as in Mathematica; other left sides without a
/// definition are an error. A list is unset element by element.
fn unset(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [lhs] = e.args() else {
        return Ok(argument_count(system::Unset, e.args().len(), 1).into());
    };
    let how = How {
        f: system::Unset,
        way: Way::Plain,
        delayed: false,
    };
    removal(ev, lhs, how)
}

/// `g /: lhs =.`: removes the definition of `lhs` attached to `g`.
fn tag_unset(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [tag, lhs] = e.args() else {
        return Ok(argument_count(system::TagUnset, e.args().len(), 2).into());
    };
    let Some(tag) = tag.as_symbol() else {
        return Ok(Failure::new(system::TagUnset, "sym", [tag.clone(), count(1)]).into());
    };
    let how = How {
        f: system::TagUnset,
        way: Way::Tag(tag),
        delayed: false,
    };
    removal(ev, lhs, how)
}

/// `Unset` or `TagUnset`, giving `Null` in the shape of `lhs`.
fn removal(ev: &mut Evaluator<'_>, lhs: &Expr, how: How) -> eval::Result<Outcome> {
    Ok(match remove(ev, lhs, how)? {
        Ok(()) => Outcome::Value(nulls(lhs)),
        Err(failure) => failure.into(),
    })
}

fn remove(ev: &mut Evaluator<'_>, lhs: &Expr, how: How) -> eval::Result<Result<(), Failure>> {
    if matches!(how.way, Way::Plain) && lhs.has_head(system::List) {
        for l in lhs.args() {
            if let Err(failure) = remove(ev, l, how)? {
                return Ok(Err(failure));
            }
        }
        return Ok(Ok(()));
    }
    let (lhs, target) = match target(ev, lhs, how)? {
        Ok(found) => found,
        Err(failure) => return Ok(Err(failure)),
    };
    match target {
        Target::Setting(setting) => setting.reset(ev.session),
        Target::Values(id, place) => ev.session.clear(id, &[place]),
        Target::Rules(places) => {
            let room = ev.room();
            for (id, place) in places {
                let removed = match ev.session.undefine(id, place, &lhs, &room) {
                    Ok(removed) => removed,
                    Err(deep) => return Ok(Err(deep.into())),
                };
                if !removed && place != Place::Own {
                    let failure = Failure::new(how.f, "norep", [lhs.clone(), Expr::symbol(id)]);
                    return Ok(Err(failure));
                }
            }
        }
    }
    Ok(Ok(()))
}

/// Where an assignment to a left side goes.
#[derive(Debug, Clone)]
enum Target {
    /// A session setting.
    Setting(Setting),
    /// All the rules of a symbol at a place: `DownValues[f] = …`.
    Values(SymbolId, Place),
    /// A rule for each of these symbols, at these places.
    Rules(Vec<(SymbolId, Place)>),
}

/// The left side `lhs` of an assignment, as it is stored, and where it
/// goes; a failure when it cannot be assigned to.
fn target(
    ev: &mut Evaluator<'_>,
    lhs: &Expr,
    how: How,
) -> eval::Result<Result<(Expr, Target), Failure>> {
    // Inside a condition or `HoldPattern` nothing is evaluated.
    let (core, wrapped) = unwrapped(lhs);
    let lhs = if wrapped { lhs.clone() } else { ev.lhs(lhs)? };
    let core = if wrapped { core.clone() } else { lhs.clone() };
    let target = match how.way {
        Way::Plain => plain(&core, wrapped, how),
        Way::Up => up(&core, &lhs, how),
        Way::Tag(tag) => tagged(&core, &lhs, tag, how),
    };
    let target = match target {
        Ok(target) => target,
        Err(failure) => return Ok(Err(failure)),
    };
    let protected = |id| ev.session.symbols.attributes(id).contains(Protected);
    let refused = match &target {
        Target::Setting(_) => None,
        Target::Values(id, _) => Some(*id).filter(|&id| protected(id)),
        Target::Rules(places) => places
            .iter()
            .find(|&&(id, place)| place != Place::Message && protected(id))
            .map(|&(id, _)| id),
    };
    if let Some(id) = refused {
        let failure = match target {
            Target::Rules(places) if places[0].1 == Place::Own => {
                Failure::new(how.f, "wrsym", [Expr::symbol(id)])
            }
            _ => Failure::new(how.f, "write", [Expr::symbol(id), lhs]),
        };
        return Ok(Err(failure));
    }
    Ok(Ok((lhs, target)))
}

/// Where `=`, `:=` and `=.` attach a definition for `core`.
fn plain(core: &Expr, wrapped: bool, how: How) -> Result<Target, Failure> {
    let one = |id, place| Ok(Target::Rules(vec![(id, place)]));
    let head = match core.kind() {
        ExprKind::Symbol(id) => {
            return match Setting::of(id) {
                Some(setting) if !wrapped => Ok(Target::Setting(setting)),
                _ => one(id, Place::Own),
            };
        }
        ExprKind::Normal { head, .. } => head,
        _ => return Err(Failure::new(how.f, "setraw", [core.clone()])),
    };
    let Some(h) = head.as_symbol() else {
        return match definitions::innermost(head).as_symbol() {
            Some(f) => one(f, Place::Sub),
            None => Err(Failure::new(
                how.f,
                "setraw",
                [definitions::innermost(head).clone()],
            )),
        };
    };
    let args = core.args();
    match h {
        system::MessageName => match args {
            [f, tag] | [f, tag, _] if tag.as_str().is_some() => {
                if let Some(f) = f.as_symbol() {
                    return one(f, Place::Message);
                }
            }
            _ => {}
        },
        system::Default if (1..=3).contains(&args.len()) => {
            if let Some(f) = args[0].as_symbol() {
                return one(f, Place::Default);
            }
        }
        _ => {
            if let Some(place) = values::place(h)
                && let [f] = args
                && let Some(f) = f.as_symbol()
            {
                return Ok(Target::Values(f, place));
            }
        }
    }
    one(h, Place::Down)
}

/// Where `^=` and `^:=` attach a definition for `core`: to each
/// argument's tag.
fn up(core: &Expr, lhs: &Expr, how: How) -> Result<Target, Failure> {
    let mut places: Vec<(SymbolId, Place)> = Vec::new();
    if !core.is_atom() {
        for arg in core.args() {
            if let Some(tag) = definitions::tag(arg)
                && !places.iter().any(|&(t, _)| t == tag)
            {
                places.push((tag, Place::Up));
            }
        }
    }
    if places.is_empty() {
        return Err(Failure::new(how.f, "nosym", [lhs.clone()]));
    }
    Ok(Target::Rules(places))
}

/// Where `g /: … =` attaches a definition for `core`: as a down-value or
/// sub-value if `g` is its innermost head, else as an up-value if `g` is
/// an argument's tag.
fn tagged(core: &Expr, lhs: &Expr, g: SymbolId, how: How) -> Result<Target, Failure> {
    let one = |place| Ok(Target::Rules(vec![(g, place)]));
    match core.kind() {
        ExprKind::Symbol(id) if id == g => return one(Place::Own),
        ExprKind::Normal { head, args } => {
            if definitions::innermost(head).is_symbol(g) {
                return one(if head.is_atom() {
                    Place::Down
                } else {
                    Place::Sub
                });
            }
            if args.iter().any(|arg| definitions::tag(arg) == Some(g)) {
                return one(Place::Up);
            }
        }
        _ => {}
    }
    let tag = if contains(core, g) { "tagpos" } else { "tagnf" };
    Err(Failure::new(how.f, tag, [Expr::symbol(g), lhs.clone()]))
}

/// Whether the symbol `g` is somewhere in `e`.
fn contains(e: &Expr, g: SymbolId) -> bool {
    match e.kind() {
        ExprKind::Symbol(id) => id == g,
        ExprKind::Normal { head, args } => contains(head, g) || args.iter().any(|a| contains(a, g)),
        _ => false,
    }
}

/// The left side `e` without the conditions and `HoldPattern` around it,
/// and whether it had any.
fn unwrapped(mut e: &Expr) -> (&Expr, bool) {
    let mut wrapped = false;
    loop {
        e = match e.args() {
            [x, _] if e.has_head(system::Condition) => x,
            [x] if e.has_head(system::HoldPattern) => x,
            _ => return (e, wrapped),
        };
        wrapped = true;
    }
}

/// A setting of the session, assigned as a variable: a limit or a
/// counter (`$RecursionLimit = 20`), `$Context` or `$ContextPath`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    Limit(Limit),
    Context,
    ContextPath,
}

impl Setting {
    /// The setting `id` names, if it names one.
    pub(super) fn of(id: SymbolId) -> Option<Setting> {
        match id {
            system::DollarContext => Some(Setting::Context),
            system::DollarContextPath => Some(Setting::ContextPath),
            _ => Limit::of(id).map(Setting::Limit),
        }
    }

    /// Sets it to `value`; the failure if it cannot take it, and then
    /// nothing changes.
    pub(super) fn set(self, session: &mut Session, value: &Expr) -> Result<(), Failure> {
        let set = match self {
            Setting::Limit(limit) => return limit.set(&mut session.settings, value),
            Setting::Context => value
                .as_str()
                .is_some_and(|c| session.contexts.set_context(c).is_ok()),
            Setting::ContextPath => {
                let path: Option<Vec<&str>> = value
                    .has_head(system::List)
                    .then(|| value.args().iter().map(Expr::as_str).collect())
                    .flatten();
                path.is_some_and(|path| session.contexts.set_path(path).is_ok())
            }
        };
        if set {
            return Ok(());
        }
        let (symbol, tag) = match self {
            Setting::Context => (system::DollarContext, "cxset"),
            _ => (system::DollarContextPath, "cxlist"),
        };
        let params = [Expr::symbol(symbol), value.clone(), Expr::string("`")];
        Err(Failure::new(symbol, tag, params))
    }

    /// Sets it back to its default.
    pub(super) fn reset(self, session: &mut Session) {
        self.restore(session, &Settings::default(), &Contexts::default());
    }

    /// Gives it back the value it has in `settings` and `contexts`, taken
    /// from the session before (`Block`).
    pub(super) fn restore(self, session: &mut Session, settings: &Settings, contexts: &Contexts) {
        let restored = match self {
            Setting::Limit(limit) => {
                limit.put(&mut session.settings, limit.get(settings));
                Ok(())
            }
            Setting::Context => session.contexts.set_context(contexts.context()),
            Setting::ContextPath => session.contexts.set_path(contexts.path()),
        };
        restored.expect("a value the session had");
    }
}

/// A limit or a counter of the session, assigned as a variable:
/// `$RecursionLimit = 20`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Limit {
    Recursion,
    Iteration,
    MatchSteps,
    /// `$MaxResultSize`, in bytes.
    ResultSize,
    /// `$ModuleNumber`, a positive machine integer without `Infinity`.
    ModuleNumber,
}

impl Limit {
    /// The limit `id` names, if it names one.
    fn of(id: SymbolId) -> Option<Limit> {
        Some(match id {
            system::DollarRecursionLimit => Limit::Recursion,
            system::DollarIterationLimit => Limit::Iteration,
            system::DollarMatchStepLimit => Limit::MatchSteps,
            system::DollarMaxResultSize => Limit::ResultSize,
            system::DollarModuleNumber => Limit::ModuleNumber,
            _ => return None,
        })
    }

    fn symbol(self) -> SymbolId {
        match self {
            Limit::Recursion => system::DollarRecursionLimit,
            Limit::Iteration => system::DollarIterationLimit,
            Limit::MatchSteps => system::DollarMatchStepLimit,
            Limit::ResultSize => system::DollarMaxResultSize,
            Limit::ModuleNumber => system::DollarModuleNumber,
        }
    }

    /// The smallest value allowed: Mathematica's 20 for its limits, 1 for
    /// RT-Math's `$MatchStepLimit` and `$MaxResultSize`, and 1 for
    /// `$ModuleNumber`.
    fn min(self) -> u64 {
        match self {
            Limit::Recursion | Limit::Iteration => 20,
            Limit::MatchSteps | Limit::ResultSize | Limit::ModuleNumber => 1,
        }
    }

    /// Its value in `settings`; `u64::MAX` for no limit.
    fn get(self, settings: &Settings) -> u64 {
        let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        match self {
            Limit::Recursion => wide(settings.recursion_limit),
            Limit::Iteration => wide(settings.iteration_limit),
            Limit::MatchSteps => settings.match_step_limit,
            Limit::ResultSize => settings.max_result_size,
            Limit::ModuleNumber => settings.module_number,
        }
    }

    fn put(self, settings: &mut Settings, n: u64) {
        let narrow = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        match self {
            Limit::Recursion => settings.recursion_limit = narrow(n),
            Limit::Iteration => settings.iteration_limit = narrow(n),
            Limit::MatchSteps => settings.match_step_limit = n,
            Limit::ResultSize => settings.max_result_size = n,
            Limit::ModuleNumber => settings.module_number = n,
        }
    }

    /// Its value as an expression: the number, or `Infinity`.
    fn value(self, settings: &Settings) -> Expr {
        match self.get(settings) {
            u64::MAX => Expr::symbol(system::Infinity),
            n => Expr::number(rtm_num::Integer::from(n)),
        }
    }

    /// Sets it to `value`, an integer at least [`min`](Self::min) or
    /// `Infinity`; for `$ModuleNumber`, a positive machine integer.
    fn set(self, settings: &mut Settings, value: &Expr) -> Result<(), Failure> {
        if self == Limit::ModuleNumber {
            let n = value
                .as_number()
                .and_then(|n| n.as_integer())
                .and_then(|n| n.to_u64())
                .filter(|&n| n >= 1 && i64::try_from(n).is_ok());
            let Some(n) = n else {
                let params = [Expr::symbol(self.symbol()), value.clone()];
                return Err(Failure::new(self.symbol(), "set", params));
            };
            self.put(settings, n);
            return Ok(());
        }
        let n = if crate::levels::is_infinity(value) {
            Some(u64::MAX)
        } else {
            value
                .as_number()
                .and_then(|n| n.as_integer())
                .and_then(|n| n.to_u64())
                .filter(|&n| n >= self.min())
        };
        match n {
            Some(n) => {
                self.put(settings, n);
                Ok(())
            }
            None => {
                let symbol = self.symbol();
                let params = [
                    Expr::symbol(symbol),
                    value.clone(),
                    count(self.min() as usize),
                ];
                Err(Failure::new(symbol, "limset", params))
            }
        }
    }
}

#[cfg(test)]
mod tests;
