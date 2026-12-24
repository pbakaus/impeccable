//! Cascade priority, specificity, the specified-declaration store, inline
//! `style=""` parsing, and the stylesheet rule collector.
//!
//! JS: css-cascade.mjs#compareStaticPriority, #staticSpecificity,
//! #applyStaticDeclaration, #parseStaticStyleAttribute,
//! #collectStaticCssRules
//!
//! ## css-tree behaviors `collect_static_css_rules` reproduces
//!
//! The JS hands the stylesheet to css-tree 3.2.1 and reads back
//! `csstree.generate(rule.prelude)` and `csstree.generate(decl.value)`. The
//! port in [`super::csstree`] re-implements the exact subset so the rule list
//! is byte-equal. Behaviors that had to be reproduced:
//!
//! - **Tolerant parsing with Raw fallback.** A rule prelude that fails the
//!   selector grammar becomes `Raw` text up to the `{` (so `} .b{...}` after
//!   a stray brace yields the selector `} .b`); a declaration whose value
//!   fails becomes a Raw *value* (`Raw` value text is emitted verbatim,
//!   e.g. `url(x y.png)`, `@x`, `1..2`, `progid:...`); a declaration that
//!   fails entirely (`b:c !important d`, `color:red !important !important`,
//!   `--y` without colon, nested `.c{d:e}`) becomes a Raw *block child*, which
//!   the JS skips (`child.type !== 'Declaration'`). Recovery consumes tokens
//!   with css-tree's balance table (`skipUntilBalanced`), so a stray `;`
//!   inside parens or a `{...}` block does not end the raw span.
//! - **Selector normalization.** Preludes are regenerated: whitespace around
//!   combinators and commas is dropped (`a > b , c` -> `a>b,c`), a
//!   descendant combinator becomes a single space, `:not( .x , .y )` ->
//!   `:not(.x,.y)`, attribute selectors lose inner spaces and re-quote their
//!   value with double quotes (`[ data-x = 'y' i ]` -> `[data-x="y"i]`), an
//!   `An+B` argument is canonicalized (`2n + 1` -> `2n+1`). Comments inside
//!   selectors vanish. Case is preserved.
//! - **Value normalization** (`parseValue: true`). Values are re-tokenized
//!   and re-emitted with a space only where two tokens would otherwise merge
//!   (css-tree's "safe" `token-before` table): `rgb( 1 , 2 , 3 )` ->
//!   `rgb(1,2,3)`, `a , b` -> `a,b`, `x  y` -> `x y`, `1 / 2` -> `1/2`,
//!   `1 - 2` stays (an operator keeps the spaces around it),
//!   `url(foo.png) no-repeat` ->
//!   `url(foo.png)no-repeat`, `1.2.3` -> `1.2 .3`. Strings are decoded and
//!   re-encoded with double quotes and CSSOM escaping (`'}'` -> `"}"`,
//!   `"\201C"` -> `"\u{201C}"`); `url("x y.png")` -> `url(x\ y.png)`,
//!   `URL(x.png)` -> `url(x.png)`; `var( --x , red )` -> `var(--x, red )`
//!   (the fallback is a raw span). Comments inside values vanish.
//! - **Adjacent numbers keep their space (a deliberate divergence).**
//!   css-tree writes `-1px +2px` as `-1px+2px`, `1 -2` as `1-2` and `10% 0`
//!   as `10%0`, which re-tokenize the same, but the shorthand expansion
//!   splits on whitespace and would read `margin: 0 0 0 -8px` as three
//!   values. At the top level of a value, a number, percentage or dimension
//!   after another one or after a function (`var(--x) 0`, which css-tree
//!   writes `var(--x)0`) keeps a space (`generate_declaration_value`);
//!   inside a function the css-tree text stands (`lab(50%40-30)`). The
//!   fixture's expectations for those top-level cases were edited by hand
//!   to match.
//! - **Custom properties** (`parseCustomProperty: false`) keep their raw text
//!   including surrounding whitespace, which the JS then trims.
//! - **`!important`** parses as `true`; another ident (`!ie`) is kept as a
//!   string; the JS coerces both with `!!`. `! important` with a space is
//!   accepted.
//! - **At-rules.** Only `@media`, `@supports`, `@layer` (named or anonymous,
//!   nested to any depth, in any order) are descended; `@keyframes`,
//!   `@font-face`, `@page`, `@container`, `@import` and unknown at-rules are
//!   skipped along with everything inside them. Nested style rules inside a
//!   style rule's block (`a { &:hover {...} }`) are not collected: the JS
//!   only walks top-level and at-rule-nested `Rule` nodes and only reads
//!   `Declaration` children.
//! - **Layer order (a deliberate divergence).** The JS read through `@layer`
//!   as if the block were not there. Each rule now carries the rank of its
//!   layer ([`LayerOrder`]), which the cascade sorts by before specificity.
//! - **Empty / whitespace-only stylesheets, CDO/CDC (`<!--` `-->`), and
//!   `/*! */` comments** contribute nothing.
//! - Selectors are split on top-level commas of the *generated* prelude
//!   with `splitCssList` (attribute values with commas stay intact) and each
//!   gets its own rule with the same `order`; empty selectors are dropped.
//! - Two css-tree details are intentionally simplified because they cannot
//!   change the output here: at-rule preludes are always consumed as Raw
//!   (see `parser.rs`), and the tokenizer's balance table is computed on a
//!   fresh buffer (css-tree reuses a typed array across parses, which can
//!   only differ for a stray top-level `)`/`]` after an earlier, longer
//!   parse in the same process).

use super::csstree::{self, Important, Node};
use super::shorthand::{
    background_longhands, expand_static_box_values, expand_static_declaration, Expanded,
};
use super::values::split_css_tokens;
use cssparser::{ParseError, Parser, ParserInput, Token};
use impeccable_common::jsp;
use impeccable_core::js;
use indexmap::IndexMap;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashMap;
use std::hash::Hash;

/// The cascade metadata carried by a specified declaration
/// (`{ important, specificity, order, inline }`, plus the rank of its
/// cascade layer, see [`LayerOrder`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclMeta {
    pub important: bool,
    pub layer: usize,
    pub specificity: [u32; 3],
    pub order: i64,
    pub inline: bool,
}

/// A winning declaration in the specified store: `{ ...meta, prop, value }`.
/// `shorthand_reset` marks the `backgroundColor: transparent` a `background`
/// shorthand with an image and no color implies (issue #964), so the hover
/// pass can tell it from an explicit `background-color: transparent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecifiedDecl {
    pub meta: DeclMeta,
    pub prop: String,
    pub value: String,
    pub shorthand_reset: bool,
    /// A block-spacing shorthand's side, selected after `var()` resolves.
    pub logical_pair_side: Option<usize>,
}

/// JS: css-cascade.mjs#compareStaticPriority(a, b)
/// True when `b` should replace the existing `a` (or there is no `a`).
pub fn compare_static_priority(a: Option<&DeclMeta>, b: &DeclMeta) -> bool {
    let Some(a) = a else {
        return true;
    };
    if b.important != a.important {
        return b.important;
    }
    if b.inline != a.inline {
        return b.inline;
    }
    // The later layer wins, or the earlier one between `!important`s.
    if b.layer != a.layer {
        return (b.layer > a.layer) != b.important;
    }
    for i in 0..3 {
        if b.specificity[i] != a.specificity[i] {
            return b.specificity[i] > a.specificity[i];
        }
    }
    b.order >= a.order
}

static WHERE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r":where\([^)]*\)").expect("WHERE_RE"));
static ID_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"#[0-9A-Za-z_-]+").expect("ID_RE"));
// JS `:(?!:)[\w-]+`: the lookahead is implied because `[\w-]` excludes `:`.
static CLASS_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\.[0-9A-Za-z_-]+|\[[^\]]+\]|:[0-9A-Za-z_-]+(?:\([^)]*\))?").expect("CLASS_RE")
});
static CLASS_STRIP_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\.[0-9A-Za-z_-]+|\[[^\]]+\]|:{1,2}[0-9A-Za-z_-]+(?:\([^)]*\))?")
        .expect("CLASS_STRIP_RE")
});
static PUNCT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[*>+~(),]").expect("PUNCT_RE"));
static TYPE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?-u:\b)[a-zA-Z][0-9A-Za-z_-]*(?-u:\b)").expect("TYPE_RE"));
static BORDER_SIDE_STYLE_PROP_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^border-(top|right|bottom|left)-style$").expect("BORDER_SIDE_STYLE_PROP_RE")
});
static BORDER_SIDE_SHORTHAND_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^border-(top|right|bottom|left)$").expect("BORDER_SIDE_SHORTHAND_RE")
});
static BORDER_STYLE_VALUE_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:none|hidden|solid|dashed|dotted|double|groove|ridge|inset|outset)$")
        .expect("BORDER_STYLE_VALUE_RE")
});

fn internal_border_style_expansion(prop: &str, value: &str) -> Vec<(String, String)> {
    let prop = js::to_lower_case(prop);
    let value = js::trim(value);
    let side_names = [
        "borderTopStyle",
        "borderRightStyle",
        "borderBottomStyle",
        "borderLeftStyle",
    ];
    if prop == "border-style" {
        let [top, right, bottom, left] = expand_static_box_values(&split_css_tokens(value));
        return side_names
            .into_iter()
            .zip([top, right, bottom, left])
            .map(|(name, value)| (name.to_string(), value))
            .collect();
    }
    if let Some(captures) = BORDER_SIDE_STYLE_PROP_RE.captures(&prop) {
        let index = match &captures[1] {
            "top" => 0,
            "right" => 1,
            "bottom" => 2,
            _ => 3,
        };
        return vec![(side_names[index].to_string(), value.to_string())];
    }

    let side = if prop == "border" {
        None
    } else if let Some(captures) = BORDER_SIDE_SHORTHAND_RE.captures(&prop) {
        Some(match &captures[1] {
            "top" => 0,
            "right" => 1,
            "bottom" => 2,
            _ => 3,
        })
    } else {
        return Vec::new();
    };
    let tokens = split_css_tokens(value);
    let style = tokens
        .iter()
        .find(|token| BORDER_STYLE_VALUE_RE.is_match(token))
        .or_else(|| tokens.iter().find(|token| token.to_ascii_lowercase().contains("var(")));
    let Some(style) = style else {
        return Vec::new();
    };
    match side {
        Some(index) => vec![(side_names[index].to_string(), style.clone())],
        None => side_names
            .into_iter()
            .map(|name| (name.to_string(), style.clone()))
            .collect(),
    }
}

/// JS: css-cascade.mjs#staticSpecificity(selector) -> [ids, classes, types]
pub fn static_specificity(selector: &str) -> [u32; 3] {
    let no_where = WHERE_RE.replace_all(selector, "");
    let ids = ID_RE.find_iter(&no_where).count() as u32;
    let classes = CLASS_RE.find_iter(&no_where).count() as u32;
    let stripped = ID_RE.replace_all(&no_where, " ");
    let stripped = CLASS_STRIP_RE.replace_all(&stripped, " ");
    let stripped = PUNCT_RE.replace_all(&stripped, " ");
    let types = TYPE_RE.find_iter(&stripped).count() as u32;
    [ids, classes, types]
}

/// The JS `specified` map: node -> (expanded prop -> winning declaration).
/// Generic over the node key so the DOM engine can key it by node id.
#[derive(Debug, Clone)]
pub struct SpecifiedStore<K: Hash + Eq> {
    map: HashMap<K, IndexMap<String, SpecifiedDecl>>,
}

impl<K: Hash + Eq> Default for SpecifiedStore<K> {
    fn default() -> Self {
        SpecifiedStore {
            map: HashMap::new(),
        }
    }
}

impl<K: Hash + Eq> SpecifiedStore<K> {
    pub fn new() -> Self {
        Self::default()
    }
    /// JS `specified.get(node)`: the per-property winners in insertion order.
    pub fn get(&self, node: &K) -> Option<&IndexMap<String, SpecifiedDecl>> {
        self.map.get(node)
    }
    pub fn get_mut(&mut self, node: &K) -> Option<&mut IndexMap<String, SpecifiedDecl>> {
        self.map.get_mut(node)
    }
    pub fn contains(&self, node: &K) -> bool {
        self.map.contains_key(node)
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&K, &IndexMap<String, SpecifiedDecl>)> {
        self.map.iter()
    }
}

/// The alignment values in a `place-*` shorthand, one per axis. An overflow
/// keyword (`safe`, `unsafe`) belongs to the position after it and a
/// `first`/`last` to the `baseline` after it, so `safe center` is one value
/// and, alone, sets both axes.
fn place_alignment_components(tokens: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    for token in tokens {
        let lower = js::to_lower_case(&token);
        if matches!(lower.as_str(), "safe" | "unsafe" | "first" | "last") {
            pending = Some(match pending.take() {
                Some(p) => format!("{p} {token}"),
                None => token,
            });
            continue;
        }
        out.push(match pending.take() {
            Some(p) => format!("{p} {token}"),
            None => token,
        });
    }
    if let Some(p) = pending {
        out.push(p);
    }
    out
}

#[cfg(test)]
mod place_alignment_tests {
    use super::*;

    fn comps(v: &str) -> Vec<String> {
        place_alignment_components(split_css_tokens(v))
    }

    #[test]
    fn overflow_and_baseline_keywords_join_their_value() {
        assert_eq!(comps("safe center"), vec!["safe center"]);
        assert_eq!(comps("unsafe end safe start"), vec!["unsafe end", "safe start"]);
        assert_eq!(comps("first baseline center"), vec!["first baseline", "center"]);
        assert_eq!(comps("center start"), vec!["center", "start"]);
    }
}

/// Properties the static adapters need that are not in the frozen
/// `expandStaticDeclaration` allowlist: layout for the stripe-child adapter,
/// `text-indent` for the sampled-contrast path. Applied here so the recorded
/// vectors stay byte-equal.
fn extra_specified_expansions(prop: &str, value: &str) -> Vec<Expanded> {
    let p = js::to_lower_case(prop);
    let v = js::trim(value);
    if v.is_empty() {
        return Vec::new();
    }
    match p.as_str() {
        "flex-direction" => vec![("flexDirection".into(), v.to_string())],
        "align-items" => vec![("alignItems".into(), v.to_string())],
        "align-self" => vec![("alignSelf".into(), v.to_string())],
        "justify-content" => vec![("justifyContent".into(), v.to_string())],
        "justify-items" => vec![("justifyItems".into(), v.to_string())],
        // How image-replacement text leaves its box, and a blend or a filter
        // the sampled path cannot reproduce (#560).
        "text-indent" => vec![("textIndent".into(), v.to_string())],
        "mix-blend-mode" => vec![("mixBlendMode".into(), v.to_string())],
        "filter" => vec![("filter".into(), v.to_string())],
        "backdrop-filter" | "-webkit-backdrop-filter" => {
            vec![("backdropFilter".into(), v.to_string())]
        }
        // cramped-padding's walk through a transparent shell (#963) stops at
        // a shell a transform moves, and reads a float as a box that holds
        // its children's margins. Unset, both read as "".
        "transform" => vec![("transform".into(), v.to_string())],
        "float" => vec![("float".into(), v.to_string())],
        // A box that centres its text inside a minimum height insets it
        // without padding (#1596).
        "min-height" => vec![("minHeight".into(), v.to_string())],
        // A minimum width can widen a box centred inside a narrower one
        // back to its container's edges (#1721).
        "min-width" => vec![("minWidth".into(), v.to_string())],
        // `var()` and CSS-wide keywords resolve later, per longhand; the
        // stripe adapter picks the keyword out of the resolved list.
        "flex-flow" | "place-items" | "place-self"
            if js::to_lower_case(v).contains("var(")
                || matches!(
                    js::to_lower_case(v).as_str(),
                    "inherit" | "initial" | "unset" | "revert" | "revert-layer"
                ) =>
        {
            let longhand = match p.as_str() {
                "flex-flow" => "flexDirection",
                "place-items" => "alignItems",
                _ => "alignSelf",
            };
            let mut out: Vec<Expanded> = vec![(longhand.into(), v.to_string())];
            // `place-items` sets both axes; a single var() answers for both.
            if p == "place-items" {
                out.push(("justifyItems".into(), v.to_string()));
            }
            out
        }
        // Shorthands reset what they omit: `flex-flow: wrap` is a row.
        "flex-flow" => {
            let direction = split_css_tokens(v)
                .into_iter()
                .find(|t| {
                    matches!(
                        js::to_lower_case(t).as_str(),
                        "row" | "row-reverse" | "column" | "column-reverse"
                    )
                })
                .unwrap_or_else(|| "row".to_string());
            vec![("flexDirection".into(), direction)]
        }
        // `place-items: <align> [<justify>]`, one value setting both.
        "place-items" => {
            let tokens = place_alignment_components(split_css_tokens(v));
            match tokens.first() {
                Some(align) => {
                    let justify = tokens.get(1).unwrap_or(align).clone();
                    vec![("alignItems".into(), align.clone()), ("justifyItems".into(), justify)]
                }
                None => Vec::new(),
            }
        }
        "place-content" => {
            let tokens = split_css_tokens(v);
            match tokens.get(1).or(tokens.first()) {
                Some(justify) => vec![("justifyContent".into(), justify.clone())],
                None => Vec::new(),
            }
        }
        "place-self" => split_css_tokens(v)
            .into_iter()
            .next()
            .map(|t| vec![("alignSelf".into(), t)])
            .unwrap_or_default(),
        "inset" => {
            let vals = expand_static_box_values(&split_css_tokens(v));
            vec![
                ("top".into(), vals[0].clone()),
                ("right".into(), vals[1].clone()),
                ("bottom".into(), vals[2].clone()),
                ("left".into(), vals[3].clone()),
            ]
        }
        _ => Vec::new(),
    }
}

/// JS: css-cascade.mjs#applyStaticDeclaration(specified, node, prop, value, meta)
pub fn apply_static_declaration<K: Hash + Eq + Clone>(
    specified: &mut SpecifiedStore<K>,
    node: K,
    prop: &str,
    value: &str,
    meta: &DeclMeta,
) {
    apply_static_declaration_with_pair_side(specified, node, prop, value, meta, None);
}

fn apply_static_declaration_with_pair_side<K: Hash + Eq + Clone>(
    specified: &mut SpecifiedStore<K>,
    node: K,
    prop: &str,
    value: &str,
    meta: &DeclMeta,
    logical_pair_side: Option<usize>,
) {
    // Logical spacing uses the physical sides of horizontal, left-to-right
    // writing: `border-inline-start` is `border-left`, and `padding-block`
    // reaches the top and bottom. Each form says whether its two-side
    // property takes a start/end pair: `border-inline-width: 0 4px` and
    // `margin-inline: 0 auto` do, while `border-inline` gives both sides one value.
    const BORDER: &[(&str, bool)] = &[("", false), ("-width", true), ("-style", true), ("-color", true)];
    const PAIR: &[(&str, bool)] = &[("", true)];
    let lower = js::to_lower_case(prop);
    for (logical, physical, forms) in [
        ("border-inline-start", &["border-left"][..], BORDER),
        ("border-inline-end", &["border-right"][..], BORDER),
        ("border-inline", &["border-left", "border-right"][..], BORDER),
        ("padding-inline-start", &["padding-left"][..], PAIR),
        ("padding-inline-end", &["padding-right"][..], PAIR),
        ("padding-inline", &["padding-left", "padding-right"][..], PAIR),
        ("margin-inline-start", &["margin-left"][..], PAIR),
        ("margin-inline-end", &["margin-right"][..], PAIR),
        ("margin-inline", &["margin-left", "margin-right"][..], PAIR),
        ("padding-block-start", &["padding-top"][..], PAIR),
        ("padding-block-end", &["padding-bottom"][..], PAIR),
        ("padding-block", &["padding-top", "padding-bottom"][..], PAIR),
        ("margin-block-start", &["margin-top"][..], PAIR),
        ("margin-block-end", &["margin-bottom"][..], PAIR),
        ("margin-block", &["margin-top", "margin-bottom"][..], PAIR),
    ] {
        if let Some(rest) = lower.strip_prefix(logical) {
            if let Some(&(_, takes_pair)) = forms.iter().find(|(suffix, _)| *suffix == rest) {
                let parts = split_css_tokens(value);
                // A variable can expand to both values; splitting its tokens
                // now would copy the first resolved length onto both sides.
                let block_pair = matches!(logical, "padding-block" | "margin-block");
                let deferred_pair = block_pair && value.contains("var(");
                if block_pair && !deferred_pair && !(1..=2).contains(&parts.len()) {
                    return;
                }
                let pair = physical.len() == 2 && takes_pair && parts.len() == 2 && !deferred_pair;
                for (i, side) in physical.iter().enumerate() {
                    let v = if pair { parts[i].as_str() } else { value };
                    apply_static_declaration_with_pair_side(
                        specified, node.clone(), &format!("{side}{rest}"), v, meta,
                        deferred_pair.then_some(i),
                    );
                }
                return;
            }
        }
    }
    let map = specified.map.entry(node).or_default();
    let mut expanded: Vec<(String, String, bool)> = expand_static_declaration(prop, value)
        .into_iter()
        .chain(expand_border_radius_corners(prop, value))
        .chain(internal_border_style_expansion(prop, value))
        .chain(extra_specified_expansions(prop, value))
        .map(|(p, v)| (p, v, false))
        .collect();
    expanded.extend(super::shorthand::expand_background_color_reset(prop, value));
    // The sampled path's background longhands (#560) come after the reset:
    // a literal color they read beside the image names the slot, so it is
    // not a reset the shorthand implies, and a later entry wins the key.
    expanded.extend(
        background_longhands(prop, value)
            .into_iter()
            .map(|(p, v)| (p, v, false)),
    );
    for (expanded_prop, expanded_value, shorthand_reset) in expanded {
        let existing = map.get(&expanded_prop).map(|d| &d.meta);
        if compare_static_priority(existing, meta) {
            let next = SpecifiedDecl {
                meta: meta.clone(),
                prop: expanded_prop.clone(),
                value: expanded_value,
                shorthand_reset,
                logical_pair_side,
            };
            map.insert(expanded_prop, next);
        }
    }
}

/// The corner longhands a `border-radius` shorthand sets, entered into the
/// specified store beside the shorthand itself (which the recorded
/// `expandStaticDeclaration` still returns alone). Carrying the shorthand's
/// cascade metadata onto each corner is what lets a later
/// `border-top-right-radius: 0` win that corner and a later shorthand reset
/// it. A value built from `var()` cannot be split before it resolves, so each
/// corner carries the whole value, and `resolve_border_radius_corners` picks
/// the corner's own position once the value has resolved.
fn expand_border_radius_corners(prop: &str, value: &str) -> Vec<(String, String)> {
    const CORNERS: [&str; 4] = [
        "borderTopLeftRadius",
        "borderTopRightRadius",
        "borderBottomRightRadius",
        "borderBottomLeftRadius",
    ];
    if js::to_lower_case(prop) != "border-radius" {
        return Vec::new();
    }
    let v = js::trim(value);
    if v.is_empty() {
        return Vec::new();
    }
    let mut halves = v.split('/');
    let horizontal = halves.next().unwrap_or("");
    let tokens = super::values::split_css_tokens(horizontal);
    if tokens.is_empty() || v.contains("var(") {
        return CORNERS
            .iter()
            .map(|c| (c.to_string(), v.to_string()))
            .collect();
    }
    let vals = super::shorthand::expand_static_box_values(&tokens);
    // The vertical radii after a `/` go to each corner as its second value
    // (`10px / 0` sets `border-top-left-radius: 10px 0`), so a corner whose
    // vertical radius is zero reads square.
    let vertical = halves
        .next()
        .map(super::values::split_css_tokens)
        .filter(|t| !t.is_empty())
        .map(|t| super::shorthand::expand_static_box_values(&t));
    CORNERS
        .iter()
        .enumerate()
        .zip(vals)
        .map(|((i, c), val)| match vertical.as_ref().and_then(|v| v.get(i)) {
            Some(v) => (c.to_string(), format!("{val} {v}")),
            None => (c.to_string(), val),
        })
        .collect()
}

/// One declaration from a `style=""` attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleAttrDecl {
    pub prop: String,
    pub value: String,
    pub important: bool,
    pub order: i64,
}

static IMPORTANT_TAIL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(r"(?i)!important{ws}*$", ws = js::WS)).expect("IMPORTANT_TAIL_RE")
});
static IMPORTANT_STRIP_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(r"(?i){ws}*!important{ws}*$", ws = js::WS)).expect("IMPORTANT_STRIP_RE")
});

/// JS: css-cascade.mjs#parseStaticStyleAttribute(styleText, orderBase = 0)
pub fn parse_static_style_attribute(style_text: &str, order_base: i64) -> Vec<StyleAttrDecl> {
    let mut decls: Vec<StyleAttrDecl> = Vec::new();
    for part in style_text.split(';') {
        let Some(idx) = part.find(':') else {
            continue;
        };
        if idx == 0 {
            continue;
        }
        let prop = js::trim(&part[..idx]).to_string();
        let mut value = js::trim(&part[idx + 1..]).to_string();
        let important = IMPORTANT_TAIL_RE.is_match(&value);
        value = js::trim(&IMPORTANT_STRIP_RE.replace(&value, "")).to_string();
        let order = order_base + decls.len() as i64;
        decls.push(StyleAttrDecl {
            prop,
            value,
            important,
            order,
        });
    }
    decls
}

/// A declaration inside a collected rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleDecl {
    pub prop: String,
    pub value: String,
    pub important: bool,
}

/// One entry of `collectStaticCssRules`' output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssRule {
    pub selector: String,
    pub declarations: Vec<RuleDecl>,
    /// The rank of the rule's cascade layer, highest for unlayered rules
    /// (see [`LayerOrder`]).
    pub layer: usize,
    pub specificity: [u32; 3],
    pub order: i64,
    pub is_hover: bool,
    /// The state-stripped selector for :hover rules (`None` when the rule
    /// is not a hover rule or the stripped selector is unusable).
    pub match_selector: Option<String>,
}

/// The cascade layers a page declares, ordered by the first mention of each
/// name across all its sheets. Layer 0 stands for the unlayered rules, and
/// every other layer sits under its parent.
#[derive(Debug)]
pub struct LayerOrder {
    children: Vec<Vec<usize>>,
    named: HashMap<(usize, String), usize>,
}

impl Default for LayerOrder {
    fn default() -> Self {
        LayerOrder {
            children: vec![Vec::new()],
            named: HashMap::new(),
        }
    }
}

impl LayerOrder {
    /// Adds the layers an `@layer` prelude names under `parent` and returns
    /// the last one, or `None` for a prelude a browser drops the rule over. A
    /// block names one layer at most; without a name it opens an anonymous one.
    fn declare(&mut self, parent: usize, prelude: Option<&Node>, block: bool) -> Option<usize> {
        let names = match prelude {
            Some(Node::Raw { value }) => layer_names(value)?,
            _ => Vec::new(),
        };
        if block && names.len() > 1 {
            return None;
        }
        let mut last = None;
        for name in names {
            let mut layer = parent;
            for part in name {
                let key = (layer, part);
                layer = match self.named.get(&key) {
                    Some(&known) => known,
                    None => {
                        let new = self.add(layer);
                        self.named.insert(key, new);
                        new
                    }
                };
            }
            last = Some(layer);
        }
        Some(last.unwrap_or_else(|| self.add(parent)))
    }

    fn add(&mut self, parent: usize) -> usize {
        let layer = self.children.len();
        self.children.push(Vec::new());
        self.children[parent].push(layer);
        layer
    }

    /// Turns the layer each rule was collected in into that layer's rank,
    /// weakest first. A layer's own rules outrank its sublayers, so the
    /// unlayered rules come last. Walked from the strongest down, without
    /// recursion: `@layer a.a.a...` nests as deep as the file likes.
    pub fn rank(&self, rules: &mut [CssRule]) {
        let mut ranks = vec![0; self.children.len()];
        let mut above = ranks.len();
        let mut stack = vec![0];
        while let Some(layer) = stack.pop() {
            above -= 1;
            ranks[layer] = above;
            stack.extend(&self.children[layer]);
        }
        for rule in rules {
            rule.layer = ranks[rule.layer];
        }
    }
}

/// The names in an `@layer` prelude, each split at its dots (`a, b.c`), or
/// `None` when one of them is malformed.
fn layer_names(prelude: &str) -> Option<Vec<Vec<String>>> {
    let mut input = ParserInput::new(prelude);
    let mut input = Parser::new(&mut input);
    if input.is_exhausted() {
        return Some(Vec::new());
    }
    input.parse_comma_separated(layer_name).ok()
}

/// One dotted name. No space may stand around its dots.
fn layer_name<'i>(input: &mut Parser<'i, '_>) -> Result<Vec<String>, ParseError<'i, ()>> {
    let mut parts = vec![input.expect_ident()?.to_string()];
    while input
        .try_parse(|i| match i.next_including_whitespace() {
            Ok(Token::Delim('.')) => Ok(()),
            _ => Err(()),
        })
        .is_ok()
    {
        match input.next_including_whitespace()? {
            Token::Ident(part) => parts.push(part.to_string()),
            _ => return Err(input.new_custom_error(())),
        }
    }
    Ok(parts)
}

static HOVER_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i):hover(?-u:\b)").expect("HOVER_RE"));
static TRAILING_COMBINATOR_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(r"[>+~]{ws}*$", ws = js::WS)).expect("TRAILING_COMBINATOR_RE")
});

fn is_combinator_or_ws(c: char) -> bool {
    js::is_js_whitespace(c) || c == '>' || c == '+' || c == '~'
}

/// JS `matchSelector.replace(/(^|[\s>+~])(?=$|[\s>+~])/g, '$1*')`, done by
/// hand because the regex crate has no lookahead. Walks the string the way
/// a global replace does: at each position try `^` (only at 0), then one
/// combinator/whitespace char; the lookahead requires end-of-string or a
/// combinator/whitespace char right after group 1. An empty match inserts
/// `*` and advances one char; a one-char match appends `*` after it.
fn star_empty_compounds(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let mut out = String::new();
    let mut pos = 0usize;
    let look = |at: usize| -> bool { at >= n || is_combinator_or_ws(chars[at]) };
    while pos <= n {
        if pos == 0 && look(0) {
            // `^` alternative: empty match, replacement is `*`.
            out.push('*');
            if n == 0 {
                break;
            }
            out.push(chars[0]);
            pos = 1;
            continue;
        }
        if pos < n && is_combinator_or_ws(chars[pos]) && look(pos + 1) {
            out.push(chars[pos]);
            out.push('*');
            pos += 1;
            continue;
        }
        if pos < n {
            out.push(chars[pos]);
        }
        pos += 1;
    }
    out
}

/// JS: css-cascade.mjs#collectStaticCssRules(cssText, csstree)
pub fn collect_static_css_rules(css_text: &str) -> Vec<CssRule> {
    let mut layers = LayerOrder::default();
    let mut rules = collect_static_css_rules_from(css_text, 0, None, &mut layers);
    layers.rank(&mut rules);
    rules
}

/// `collect_static_css_rules` for one stretch of a page's CSS: `order_start`
/// continues the cascade order of the stretches before it, and `url_base`,
/// set for a stylesheet linked from another directory, resolves that sheet's
/// relative `url()`s against the sheet (see [`UrlBase`]). `layers` is shared
/// by the stretches of one page; the rules leave here with the layer they sit
/// in, and the caller ranks them once every stretch is read
/// ([`LayerOrder::rank`]).
pub fn collect_static_css_rules_from(
    css_text: &str,
    order_start: i64,
    url_base: Option<&UrlBase>,
    layers: &mut LayerOrder,
) -> Vec<CssRule> {
    let mut rules: Vec<CssRule> = Vec::new();
    let ast = match csstree::parse_stylesheet(css_text) {
        Ok(ast) => ast,
        Err(_) => return rules,
    };
    let mut order: i64 = order_start;
    let Node::StyleSheet { children } = &ast else {
        return rules;
    };
    walk_list(children, &[], &mut rules, &mut order, url_base, layers);
    rules
}

static URL_SCHEME_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("URL_SCHEME_RE"));

/// Where a linked stylesheet lives relative to the page that links it. A
/// relative `url()` in a stylesheet is relative to the sheet, while the
/// cascade keeps one computed style per element with no memory of which
/// sheet a value came from, so the url is restated relative to the page as
/// its declaration is read: on the parsed `Url` node, where css-tree has
/// already decoded it, never on the stylesheet text. The path math is POSIX
/// on both directories, since a CSS url is POSIX on every OS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlBase {
    sheet_dir: String,
    page_dir: String,
}

impl UrlBase {
    pub fn new(sheet_dir: &str, page_dir: &str) -> Self {
        UrlBase {
            sheet_dir: jsp::to_posix(sheet_dir),
            page_dir: jsp::to_posix(page_dir),
        }
    }

    /// `url` restated relative to the page, or `None` when it already means
    /// the same thing from both directories: root-relative, remote, `data:`,
    /// a fragment, or empty.
    fn rebase(&self, url: &str) -> Option<String> {
        let target = js::trim(url);
        if target.is_empty()
            || target.starts_with('#')
            || target.starts_with('/')
            || URL_SCHEME_RE.is_match(target)
        {
            return None;
        }
        let cut = target.find(['?', '#']).unwrap_or(target.len());
        let (path, suffix) = target.split_at(cut);
        let absolute = jsp::posix::resolve("/", &[&self.sheet_dir, path]);
        let relative = jsp::posix::relative("/", &self.page_dir, &absolute);
        if relative.is_empty() || relative == path {
            return None;
        }
        Some(format!("{relative}{suffix}"))
    }
}

/// `node` with every `Url` beneath it rebased, or `None` when nothing in it
/// changes, so the common declaration is generated without a copy. A custom
/// property's value is `Raw` to the stylesheet parse; one that mentions a
/// url is read as a value first, so `--hero: url(../img/hero.jpg)` follows
/// its sheet like any other declaration.
fn rebase_urls(node: &Node, base: &UrlBase) -> Option<Node> {
    let children_of = |children: &[Node]| -> Option<Vec<Node>> {
        let mut out: Option<Vec<Node>> = None;
        for (i, child) in children.iter().enumerate() {
            if let Some(rebased) = rebase_urls(child, base) {
                out.get_or_insert_with(|| children.to_vec())[i] = rebased;
            }
        }
        out
    };
    match node {
        Node::Url { value } => base.rebase(value).map(|value| Node::Url { value }),
        Node::Raw { value } => {
            let mentions_url = value
                .as_bytes()
                .windows(4)
                .any(|window| window.eq_ignore_ascii_case(b"url("));
            if !mentions_url {
                return None;
            }
            rebase_urls(&csstree::parse_value(value).ok()?, base)
        }
        Node::Value { children } => children_of(children).map(|children| Node::Value { children }),
        Node::Parentheses { children } => {
            children_of(children).map(|children| Node::Parentheses { children })
        }
        Node::Brackets { children } => {
            children_of(children).map(|children| Node::Brackets { children })
        }
        Node::Function { name, children } => children_of(children).map(|children| Node::Function {
            name: name.clone(),
            children,
        }),
        _ => None,
    }
}

const MAX_NESTING_DEPTH: usize = 64;
const MAX_NESTED_SELECTOR_BYTES: usize = 4096;
const MAX_NESTED_SELECTORS: usize = 64;

#[derive(Clone)]
struct ResolvedSelector {
    selector: String,
    /// Overrides `static_specificity(&self.selector)` for nested rules so
    /// generated `:is(...)` wrappers and partitioned hover/resting parent lists
    /// keep CSS Nesting Level 1 specificity (highest-specificity parent branch).
    specificity: Option<[u32; 3]>,
}

fn add_specificity(a: [u32; 3], b: [u32; 3]) -> [u32; 3] {
    [
        a[0].saturating_add(b[0]),
        a[1].saturating_add(b[1]),
        a[2].saturating_add(b[2]),
    ]
}

fn find_matching_paren(s: &str, open_idx: usize) -> Option<usize> {
    let mut depth: usize = 0;
    let mut in_quote: Option<char> = None;
    let mut bracket_depth: usize = 0;
    let mut prev_escape = false;
    for (rel, ch) in s[open_idx..].char_indices() {
        if prev_escape {
            prev_escape = false;
            continue;
        }
        if ch == '\\' {
            prev_escape = true;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            '(' if bracket_depth == 0 => depth += 1,
            ')' if bracket_depth == 0 => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open_idx + rel);
                }
            }
            _ => {}
        }
    }
    None
}

fn nested_child_specificity(selector: &str, parent_spec: [u32; 3], depth: usize) -> [u32; 3] {
    if depth >= MAX_NESTING_DEPTH {
        return static_specificity(selector);
    }
    let mut remainder = String::with_capacity(selector.len());
    let mut extra = [0u32; 3];
    let mut i = 0;
    let mut in_quote: Option<char> = None;
    let mut bracket_depth: usize = 0;
    let mut prev_escape = false;
    while i < selector.len() {
        let ch = selector[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        if prev_escape {
            remainder.push(ch);
            prev_escape = false;
            i += ch_len;
            continue;
        }
        if ch == '\\' {
            remainder.push(ch);
            prev_escape = true;
            i += ch_len;
            continue;
        }
        if let Some(q) = in_quote {
            remainder.push(ch);
            if ch == q {
                in_quote = None;
            }
            i += ch_len;
            continue;
        }
        if matches!(ch, '\'' | '"') {
            in_quote = Some(ch);
            remainder.push(ch);
            i += ch_len;
            continue;
        }
        if ch == '[' {
            bracket_depth += 1;
            remainder.push(ch);
            i += ch_len;
            continue;
        }
        if ch == ']' {
            bracket_depth = bracket_depth.saturating_sub(1);
            remainder.push(ch);
            i += ch_len;
            continue;
        }
        if bracket_depth == 0 && ch == '&' {
            extra = add_specificity(extra, parent_spec);
            remainder.push(' ');
            i += ch_len;
            continue;
        }
        if bracket_depth == 0 && ch == ':' && (i == 0 || selector.as_bytes()[i - 1] != b':') {
            let rest = &selector[i + 1..];
            let matched = if rest.len() >= 6 && rest[..6].eq_ignore_ascii_case("where(") {
                Some((6usize, true))
            } else if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("is(") {
                Some((3usize, false))
            } else if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("not(") {
                Some((4usize, false))
            } else {
                None
            };
            if let Some((prefix_len, is_where)) = matched {
                let open_idx = i + 1 + prefix_len - 1;
                if let Some(close_idx) = find_matching_paren(selector, open_idx) {
                    if !is_where {
                        let inner = &selector[open_idx + 1..close_idx];
                        let arg_max = super::values::split_css_list(inner)
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .map(|arg| nested_child_specificity(&arg, parent_spec, depth + 1))
                            .max()
                            .unwrap_or([0, 0, 0]);
                        extra = add_specificity(extra, arg_max);
                    }
                    remainder.push(' ');
                    i = close_idx + 1;
                    continue;
                }
            }
        }
        remainder.push(ch);
        i += ch_len;
    }
    add_specificity(extra, static_specificity(&remainder))
}

fn is_simple_compound_selector(selector: &str) -> bool {
    let mut in_quote: Option<char> = None;
    let mut bracket_depth: usize = 0;
    let mut paren_depth: usize = 0;
    let mut prev_escape = false;
    for ch in selector.chars() {
        if prev_escape {
            prev_escape = false;
            continue;
        }
        if ch == '\\' {
            prev_escape = true;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            c if bracket_depth == 0 && paren_depth == 0 => {
                if c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~' | ',') {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

enum AmpersandReplace {
    Replaced(String),
    NotFound,
    Overflow,
}

fn replace_nesting_ampersand(selector: &str, parent_ref: &str) -> AmpersandReplace {
    let cap = selector
        .len()
        .saturating_add(parent_ref.len())
        .min(MAX_NESTED_SELECTOR_BYTES);
    let mut out = String::with_capacity(cap);
    let mut replaced = false;
    let mut in_quote: Option<char> = None;
    let mut bracket_depth: usize = 0;
    let mut prev_escape = false;
    let mut prev_char: Option<char> = None;
    // A bare type or universal selector (e.g. `p`, `div.card`, `*`) cannot be
    // concatenated immediately after another compound token (`p&`, `.a&`,
    // `[data-x]&`, `&&`) without merging identifiers or forming invalid CSS.
    let parent_starts_with_type_or_star = !parent_ref.starts_with(['.', '#', '[', ':']);
    for ch in selector.chars() {
        if prev_escape {
            if out.len().saturating_add(ch.len_utf8()) > MAX_NESTED_SELECTOR_BYTES {
                return AmpersandReplace::Overflow;
            }
            out.push(ch);
            prev_escape = false;
            prev_char = Some(ch);
            continue;
        }
        if ch == '\\' {
            if out.len().saturating_add(1) > MAX_NESTED_SELECTOR_BYTES {
                return AmpersandReplace::Overflow;
            }
            out.push(ch);
            prev_escape = true;
            prev_char = Some(ch);
            continue;
        }
        if let Some(q) = in_quote {
            if out.len().saturating_add(ch.len_utf8()) > MAX_NESTED_SELECTOR_BYTES {
                return AmpersandReplace::Overflow;
            }
            out.push(ch);
            if ch == q {
                in_quote = None;
            }
            prev_char = Some(ch);
            continue;
        }
        match ch {
            '\'' | '"' => {
                if out.len().saturating_add(1) > MAX_NESTED_SELECTOR_BYTES {
                    return AmpersandReplace::Overflow;
                }
                in_quote = Some(ch);
                out.push(ch);
            }
            '[' => {
                if out.len().saturating_add(1) > MAX_NESTED_SELECTOR_BYTES {
                    return AmpersandReplace::Overflow;
                }
                bracket_depth += 1;
                out.push(ch);
            }
            ']' => {
                if out.len().saturating_add(1) > MAX_NESTED_SELECTOR_BYTES {
                    return AmpersandReplace::Overflow;
                }
                bracket_depth = bracket_depth.saturating_sub(1);
                out.push(ch);
            }
            '&' if bracket_depth == 0 => {
                let joins_preceding = prev_char.is_some_and(|c| {
                    !c.is_ascii_whitespace() && !matches!(c, '>' | '+' | '~' | ',' | '(')
                });
                if joins_preceding && parent_starts_with_type_or_star {
                    // `:is(` (4) + parent_ref + `)` (1)
                    if out.len().saturating_add(parent_ref.len()).saturating_add(5)
                        > MAX_NESTED_SELECTOR_BYTES
                    {
                        return AmpersandReplace::Overflow;
                    }
                    out.push_str(":is(");
                    out.push_str(parent_ref);
                    out.push(')');
                } else {
                    if out.len().saturating_add(parent_ref.len()) > MAX_NESTED_SELECTOR_BYTES {
                        return AmpersandReplace::Overflow;
                    }
                    out.push_str(parent_ref);
                }
                replaced = true;
            }
            _ => {
                if out.len().saturating_add(ch.len_utf8()) > MAX_NESTED_SELECTOR_BYTES {
                    return AmpersandReplace::Overflow;
                }
                out.push(ch);
            }
        }
        prev_char = Some(ch);
    }
    if replaced {
        AmpersandReplace::Replaced(out)
    } else {
        AmpersandReplace::NotFound
    }
}

fn format_parent_ref(group: &[&str]) -> Option<String> {
    if group.is_empty() {
        return None;
    }
    if group.len() == 1 && is_simple_compound_selector(group[0]) {
        if group[0].len() > MAX_NESTED_SELECTOR_BYTES {
            return None;
        }
        return Some(group[0].to_string());
    }
    // `:is(` (4) + joined selectors + `)` (1)
    let mut total: usize = 5;
    for (idx, sel) in group.iter().enumerate() {
        if idx > 0 {
            total = total.saturating_add(2);
        }
        total = total.saturating_add(sel.len());
        if total > MAX_NESTED_SELECTOR_BYTES {
            return None;
        }
    }
    let mut out = String::with_capacity(total);
    out.push_str(":is(");
    for (idx, sel) in group.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(sel);
    }
    out.push(')');
    Some(out)
}

fn resolve_nested_selectors(
    parent_selectors: &[ResolvedSelector],
    raw_selector_text: &str,
) -> Vec<ResolvedSelector> {
    let children: Vec<String> = super::values::split_css_list(raw_selector_text)
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if parent_selectors.is_empty() {
        return children
            .into_iter()
            .map(|selector| ResolvedSelector {
                selector,
                specificity: None,
            })
            .collect();
    }
    let parent_max_spec = parent_selectors
        .iter()
        .map(|p| {
            p.specificity
                .unwrap_or_else(|| nested_child_specificity(&p.selector, [0, 0, 0], 0))
        })
        .max()
        .unwrap_or([0, 0, 0]);

    // Partition resting vs. `:hover` parents so mixed lists like
    // `.card:hover, .panel { p { ... } }` do not mark `.panel p` hover-only.
    let mut resting: Vec<&str> = Vec::new();
    let mut hovered: Vec<&str> = Vec::new();
    for p in parent_selectors {
        if HOVER_RE.is_match(&p.selector) {
            hovered.push(&p.selector);
        } else {
            resting.push(&p.selector);
        }
    }
    let mut parent_refs: Vec<String> = Vec::new();
    if !resting.is_empty() {
        if let Some(r) = format_parent_ref(&resting) {
            parent_refs.push(r);
        }
    }
    if !hovered.is_empty() {
        if let Some(h) = format_parent_ref(&hovered) {
            parent_refs.push(h);
        }
    }

    let mut resolved: Vec<ResolvedSelector> = Vec::new();
    for child in &children {
        for parent_ref in &parent_refs {
            if resolved.len() >= MAX_NESTED_SELECTORS {
                return resolved;
            }
            match replace_nesting_ampersand(child, parent_ref) {
                AmpersandReplace::Replaced(expanded) => {
                    let spec = nested_child_specificity(child, parent_max_spec, 0);
                    resolved.push(ResolvedSelector {
                        selector: expanded,
                        specificity: Some(spec),
                    });
                }
                AmpersandReplace::NotFound => {
                    let needed = parent_ref.len().saturating_add(1).saturating_add(child.len());
                    if needed <= MAX_NESTED_SELECTOR_BYTES {
                        let spec = add_specificity(
                            parent_max_spec,
                            nested_child_specificity(child, [0, 0, 0], 0),
                        );
                        resolved.push(ResolvedSelector {
                            selector: format!("{parent_ref} {child}"),
                            specificity: Some(spec),
                        });
                    }
                }
                AmpersandReplace::Overflow => {}
            }
        }
    }
    resolved
}

fn emit_rules_for_selectors(
    selectors: &[ResolvedSelector],
    layer: usize,
    declarations: Vec<RuleDecl>,
    rules: &mut Vec<CssRule>,
    order: &mut i64,
) {
    for entry in selectors {
        let selector = &entry.selector;
        if selector.is_empty() {
            continue;
        }
        // :hover rules can't be matched statically as-is (no
        // interaction state), but they carry real cascade weight
        // while hovered. Tag them and record a state-stripped
        // selector so the hover pass can find their targets;
        // specificity stays computed from the ORIGINAL selector
        // (per CSS, :hover counts as a class).
        let is_hover = HOVER_RE.is_match(selector);
        let mut match_selector: Option<String> = None;
        if is_hover {
            let stripped = HOVER_RE.replace_all(selector, "");
            let stripped = js::trim(&stripped).to_string();
            if stripped.is_empty() || TRAILING_COMBINATOR_RE.is_match(&stripped) {
                match_selector = None;
            } else {
                match_selector = Some(star_empty_compounds(&stripped));
            }
        }
        let specificity = entry
            .specificity
            .unwrap_or_else(|| static_specificity(selector));
        rules.push(CssRule {
            selector: selector.clone(),
            declarations: declarations.clone(),
            layer,
            specificity,
            order: *order,
            is_hover,
            match_selector,
        });
        *order += 1;
    }
}

fn push_declaration(
    declarations: &mut Vec<RuleDecl>,
    important: &Important,
    property: &str,
    value: &Node,
    url_base: Option<&UrlBase>,
) {
    let rebased = url_base.and_then(|base| rebase_urls(value, base));
    let generated = csstree::generate_declaration_value(rebased.as_ref().unwrap_or(value));
    declarations.push(RuleDecl {
        prop: property.to_string(),
        value: js::trim(&generated).to_string(),
        important: matches!(important, Important::Yes | Important::Other(_)),
    });
}

fn walk_list(
    list: &[Node],
    at_rule_stack: &[String],
    rules: &mut Vec<CssRule>,
    order: &mut i64,
    url_base: Option<&UrlBase>,
    layers: &mut LayerOrder,
) {
    walk_list_nested(list, at_rule_stack, 0, &[], rules, order, url_base, layers, 0);
}

fn walk_style_children(
    children: &[Node],
    at_rule_stack: &[String],
    layer: usize,
    selectors: &[ResolvedSelector],
    emit_if_empty: bool,
    rules: &mut Vec<CssRule>,
    order: &mut i64,
    url_base: Option<&UrlBase>,
    layers: &mut LayerOrder,
    depth: usize,
) {
    if depth >= MAX_NESTING_DEPTH {
        return;
    }
    let mut pending: Vec<RuleDecl> = Vec::new();
    let mut saw_nested = false;
    for child in children {
        match child {
            Node::Declaration {
                important,
                property,
                value,
            } => push_declaration(&mut pending, important, property, value, url_base),
            Node::Rule { .. } | Node::Atrule { .. } => {
                if !pending.is_empty() {
                    emit_rules_for_selectors(selectors, layer, std::mem::take(&mut pending), rules, order);
                }
                saw_nested = true;
                walk_list_nested(
                    std::slice::from_ref(child),
                    at_rule_stack,
                    layer,
                    selectors,
                    rules,
                    order,
                    url_base,
                    layers,
                    depth + 1,
                );
            }
            _ => {}
        }
    }
    if !pending.is_empty() || (emit_if_empty && !saw_nested) {
        emit_rules_for_selectors(selectors, layer, pending, rules, order);
    }
}

fn walk_list_nested(
    list: &[Node],
    at_rule_stack: &[String],
    layer: usize,
    parent_selectors: &[ResolvedSelector],
    rules: &mut Vec<CssRule>,
    order: &mut i64,
    url_base: Option<&UrlBase>,
    layers: &mut LayerOrder,
    depth: usize,
) {
    if depth >= MAX_NESTING_DEPTH {
        return;
    }
    for node in list {
        match node {
            Node::Rule { prelude, block } => {
                if at_rule_stack
                    .iter()
                    .any(|name| js::to_lower_case(name).ends_with("keyframes"))
                {
                    continue;
                }
                let selector_text = csstree::generate(prelude);
                let selector_text = js::trim(&selector_text);
                let own_selectors = resolve_nested_selectors(parent_selectors, selector_text);
                if own_selectors.is_empty() {
                    continue;
                }
                if let Node::Block { children } = &**block {
                    walk_style_children(
                        children,
                        at_rule_stack,
                        layer,
                        &own_selectors,
                        parent_selectors.is_empty(),
                        rules,
                        order,
                        url_base,
                        layers,
                        depth,
                    );
                } else if parent_selectors.is_empty() {
                    emit_rules_for_selectors(&own_selectors, layer, Vec::new(), rules, order);
                }
            }
            // `@layer a, b;` sets the order at the top level; inside a style
            // rule it is invalid.
            Node::Atrule {
                name,
                prelude,
                block: None,
            } => {
                if parent_selectors.is_empty() && js::to_lower_case(name) == "layer" {
                    layers.declare(layer, prelude.as_deref(), false);
                }
            }
            Node::Atrule {
                name,
                prelude,
                block: Some(block),
            } => {
                let lower = js::to_lower_case(name);
                let layer = if lower == "layer" {
                    match layers.declare(layer, prelude.as_deref(), true) {
                        Some(layer) => layer,
                        None => continue,
                    }
                } else {
                    layer
                };
                if lower == "media" || lower == "supports" || lower == "layer" {
                    if let Node::Block { children } = &**block {
                        let mut stack: Vec<String> = at_rule_stack.to_vec();
                        stack.push(lower);
                        if parent_selectors.is_empty() {
                            walk_list_nested(
                                children,
                                &stack,
                                layer,
                                &[],
                                rules,
                                order,
                                url_base,
                                layers,
                                depth + 1,
                            );
                        } else {
                            walk_style_children(
                                children,
                                &stack,
                                layer,
                                parent_selectors,
                                false,
                                rules,
                                order,
                                url_base,
                                layers,
                                depth + 1,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod border_radius_corner_tests {
    use super::*;

    fn corners(v: &str) -> Vec<String> {
        expand_border_radius_corners("border-radius", v).into_iter().map(|(_, v)| v).collect()
    }

    /// review of #941: the vertical half of an elliptical shorthand reaches
    /// each corner, so `10px / 0` is read as square.
    #[test]
    fn each_corner_carries_its_vertical_radius() {
        assert_eq!(corners("0 12px 12px 0"), vec!["0", "12px", "12px", "0"]);
        assert_eq!(corners("0 12px 12px 0 / 0"), vec!["0 0", "12px 0", "12px 0", "0 0"]);
        assert_eq!(corners("10px / 4px 0"), vec!["10px 4px", "10px 0", "10px 4px", "10px 0"]);
    }
}
