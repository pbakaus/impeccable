//! The instrument schema: what every `impeccable measure` instrument hands
//! back, whichever engine took the page (CDP, the extension, the live
//! overlay) and whichever instrument measured it.
//!
//! An instrument measures a rendered page the way a designer's eye does and
//! reports numbers: which element, how far off, toward what, and why the
//! two are related. It is not a rule: it runs on demand, never in the edit
//! hook, and its findings are measurements a reviewer acts on.
//!
//! Units and coordinates are CSS px in document space (the page's top left,
//! scroll included). `Measurement::device_pixel_ratio` records the ratio the
//! page rendered at, and a crop states the scale its pixels were taken at.
//! The overlay contract is [`Mark`]: a renderer draws a finding from its
//! marks alone, so every instrument gets the same overlay.

use serde::{Deserialize, Serialize};

/// The schema version. A change of shape bumps it.
pub const SCHEMA: u32 = 1;

/// A rectangle in document CSS px.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct DocRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl DocRect {
    pub fn from_edges(l: f64, t: f64, r: f64, b: f64) -> DocRect {
        DocRect { x: l, y: t, w: r - l, h: b - t }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn union(&self, o: &DocRect) -> DocRect {
        DocRect::from_edges(self.x.min(o.x), self.y.min(o.y), self.right().max(o.right()), self.bottom().max(o.bottom()))
    }
}

/// The page an instrument measured.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Target {
    pub url: String,
    pub viewport: Size,
    pub document: Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

/// One instrument's run over one page.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Measurement {
    pub schema: u32,
    pub instrument: String,
    pub target: Target,
    #[serde(rename = "devicePixelRatio")]
    pub device_pixel_ratio: f64,
    pub findings: Vec<InstrumentFinding>,
    pub stats: Stats,
}

/// The denominators: what was looked at, so a finding count can be read as
/// a rate and precision can be measured.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Stats {
    /// Elements the instrument considered, by kind (`text`, `media`, ...).
    pub considered: Vec<(String, usize)>,
    /// Pairs it related and then compared.
    #[serde(rename = "pairsCompared")]
    pub pairs_compared: usize,
    /// Findings per check, every check listed even at 0.
    #[serde(rename = "findingsPerCheck")]
    pub findings_per_check: Vec<(String, usize)>,
    /// Instrument-specific counts (e.g. comparisons that lined up).
    pub extra: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Fail,
    Warn,
    Info,
}

/// An element a finding names.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Subject {
    pub selector: String,
    /// Its text or accessible name, short.
    pub label: String,
    /// `text`, `media` or `surface`.
    pub kind: String,
    #[serde(rename = "box")]
    pub rect: DocRect,
    /// The measured position the finding is about (an edge's x or y), when
    /// there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// How `at` was read (`glyph origin`, `drawn bbox`, `border box`, ...).
    #[serde(rename = "measuredBy", skip_serializing_if = "String::is_empty", default)]
    pub measured_by: String,
}

/// The number a finding is about.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Measure {
    pub value: f64,
    pub unit: String,
    /// The range a value is reported in, `[min, max]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<[f64; 2]>,
}

/// The change that resolves a finding.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Fix {
    pub selector: String,
    pub px: f64,
    /// `left`, `right`, `up` or `down`.
    pub direction: String,
}

/// What a mark stands for, which picks its colour in every renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkRole {
    /// The element that should move.
    Subject,
    /// What it should line up with.
    Anchor,
    /// The gap between them.
    Delta,
    /// Context (a grid line, a group's extent).
    Guide,
}

/// The overlay contract: a finding is drawn from its marks alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Mark {
    Line { x1: f64, y1: f64, x2: f64, y2: f64, role: MarkRole },
    Box { rect: DocRect, role: MarkRole },
    Label { x: f64, y: f64, text: String, role: MarkRole },
}

/// The region to show for a finding, and the scale its pixels were or are
/// to be taken at (device pixels per CSS px).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Crop {
    pub rect: DocRect,
    pub scale: f64,
}

/// One finding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrumentFinding {
    pub instrument: String,
    /// `<instrument>.<check>`, e.g. `align.left`.
    pub check: String,
    pub severity: Severity,
    /// One sentence a reviewer can act on.
    pub summary: String,
    /// A cluster id: findings that share one id are one problem (one row's
    /// near-misses, one grid line's strays).
    pub group: String,
    pub subject: Subject,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Subject>,
    pub measure: Measure,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
    /// Why the subject and anchor are related.
    pub why: String,
    pub crop: Crop,
    pub marks: Vec<Mark>,
}
