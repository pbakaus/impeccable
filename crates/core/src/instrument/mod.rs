//! The instruments: on-demand measurements of a rendered page, written
//! against the [`Dom`](crate::browser::dom::Dom) probe so the same source
//! runs over a CDP snapshot, the extension's page and the live overlay.
//!
//! Each instrument returns a [`Measurement`] in the shared schema
//! (`impeccable_foundation::instruments`). Instruments never run in the edit
//! hook and never emit detector findings; one whose precision holds up on
//! the corpus can graduate into a rule.

pub mod align;
pub mod layout;
pub mod optical;

use crate::browser::dom::Dom;
use crate::instruments::{Measurement, Target};

/// The instruments by name.
pub const INSTRUMENTS: &[&str] = &["align", "optical"];

/// What every instrument takes besides the page.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Measure only inside the elements this selector matches.
    pub selector: Option<String>,
}

/// Run the named instrument. `None` for a name that is not one.
pub fn run(name: &str, dom: &dyn Dom, target: Target, options: &Options) -> Option<Result<Measurement, String>> {
    match name {
        "align" => Some(align::measure(dom, target, options)),
        "optical" => Some(optical::measure(dom, target, options)),
        _ => None,
    }
}
