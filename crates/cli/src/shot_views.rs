//! Rendering of `--view` abstractions for `impeccable shot`:
//! - pixel views (`squint`, `gray`, `notan`, `weight`, `mirror`) delegate to
//!   [`impeccable_comp::views`] over [`impeccable_comp::metrics`];
//! - layout views (`boxes`, `guides`, `gaps`) are drawn by [`impeccable_shot`]
//!   from the page's layout geometry in a [`Dom`] captured through the shared
//!   acquisition adapter (`impeccable_browser::instruments::capture_instrument_dom`)
//!   without mutating source files or the live page.

use impeccable_comp::raster::Image;
use impeccable_comp::views;
use impeccable_core::browser::dom::Dom;
use impeccable_shot::{render_boxes, render_gaps, render_guides, render_guides_hairlines};

/// Every supported view name, in canonical sheet order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewKind {
    Boxes,
    Guides,
    /// Hairlines-only guides ablation (no `measure align` highlights);
    /// intentionally excluded from `ALL_VIEWS` and `DEFAULT_SHEET_VIEWS`.
    GuidesHairlines,
    Gaps,
    Squint,
    Gray,
    Notan,
    Weight,
    Mirror,
}

/// Default views included in `--sheet` when `--view` is not specified.
pub const DEFAULT_SHEET_VIEWS: &[ViewKind] = &[
    ViewKind::Boxes,
    ViewKind::Guides,
    ViewKind::Gaps,
];

pub const ALL_VIEWS: &[ViewKind] = &[
    ViewKind::Boxes,
    ViewKind::Guides,
    ViewKind::Gaps,
    ViewKind::Squint,
    ViewKind::Gray,
    ViewKind::Notan,
    ViewKind::Weight,
    ViewKind::Mirror,
];

impl ViewKind {
    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Boxes => "boxes",
            ViewKind::Guides => "guides",
            ViewKind::GuidesHairlines => "guides-hairlines",
            ViewKind::Gaps => "gaps",
            ViewKind::Squint => "squint",
            ViewKind::Gray => "gray",
            ViewKind::Notan => "notan",
            ViewKind::Weight => "weight",
            ViewKind::Mirror => "mirror",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ViewKind::Boxes => "BOXES",
            ViewKind::Guides | ViewKind::GuidesHairlines => "GUIDES",
            ViewKind::Gaps => "GAPS",
            ViewKind::Squint => "SQUINT",
            ViewKind::Gray => "GRAY",
            ViewKind::Notan => "NOTAN",
            ViewKind::Weight => "WEIGHT",
            ViewKind::Mirror => "MIRROR",
        }
    }

    pub fn needs_layout(self) -> bool {
        matches!(
            self,
            ViewKind::Boxes | ViewKind::Guides | ViewKind::GuidesHairlines | ViewKind::Gaps
        )
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "boxes" => Some(ViewKind::Boxes),
            "guides" => Some(ViewKind::Guides),
            "guides-hairlines" => Some(ViewKind::GuidesHairlines),
            "gaps" => Some(ViewKind::Gaps),
            "squint" => Some(ViewKind::Squint),
            "gray" | "grey" => Some(ViewKind::Gray),
            "notan" => Some(ViewKind::Notan),
            "weight" => Some(ViewKind::Weight),
            "mirror" => Some(ViewKind::Mirror),
            _ => None,
        }
    }
}

pub fn valid_view_names() -> String {
    ALL_VIEWS.iter().map(|v| v.name()).collect::<Vec<_>>().join(", ")
}

/// Parse a comma-separated `--view` list (supports `all` as shorthand).
pub fn parse_views(spec: &str) -> Result<Vec<ViewKind>, String> {
    let mut out = Vec::new();
    for raw in spec.split(',') {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        if tok.eq_ignore_ascii_case("all") {
            for &v in ALL_VIEWS {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
            continue;
        }
        let kind = ViewKind::from_name(tok).ok_or_else(|| {
            format!("Unknown view \"{tok}\". Valid views: {}", valid_view_names())
        })?;
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    if out.is_empty() {
        return Err(format!("--view expects a view name ({})", valid_view_names()));
    }
    Ok(out)
}

/// Render a single view from the base screenshot and (for layout views) the
/// captured [`Dom`].
pub fn render_view(
    kind: ViewKind,
    base: &Image,
    dom: Option<&dyn Dom>,
    scale: f64,
) -> Result<Image, String> {
    match kind {
        ViewKind::Gray => Ok(views::gray(base)),
        ViewKind::Squint => Ok(views::squint(base)),
        ViewKind::Notan => Ok(views::notan(base)),
        ViewKind::Weight => Ok(views::weight(base)),
        ViewKind::Mirror => Ok(views::mirror(base)),
        ViewKind::Boxes => {
            let d = dom.ok_or("boxes view requires layout snapshot")?;
            Ok(render_boxes(d, base.width, base.height, scale))
        }
        ViewKind::Guides => {
            let d = dom.ok_or("guides view requires layout snapshot")?;
            Ok(render_guides(base, d, scale))
        }
        ViewKind::GuidesHairlines => {
            let d = dom.ok_or("guides view requires layout snapshot")?;
            Ok(render_guides_hairlines(base, d, scale))
        }
        ViewKind::Gaps => {
            let d = dom.ok_or("gaps view requires layout snapshot")?;
            Ok(render_gaps(base, d, scale))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_views_accepts_known_names_and_all() {
        assert_eq!(
            parse_views("boxes,guides,squint").unwrap(),
            vec![ViewKind::Boxes, ViewKind::Guides, ViewKind::Squint]
        );
        assert_eq!(
            parse_views("guides-hairlines").unwrap(),
            vec![ViewKind::GuidesHairlines]
        );
        assert_eq!(parse_views("grey,gray").unwrap(), vec![ViewKind::Gray]);
        assert_eq!(parse_views("all").unwrap(), ALL_VIEWS.to_vec());
        assert!(!ALL_VIEWS.contains(&ViewKind::GuidesHairlines));
        assert!(parse_views("nope").is_err());
        assert!(parse_views("").is_err());
    }
}
