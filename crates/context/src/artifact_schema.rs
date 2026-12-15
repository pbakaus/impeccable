//! JS: lib/artifact-schema.mjs

use once_cell::sync::Lazy;
use regex::Regex;

pub const PRODUCT_SCHEMA_VERSION: i64 = 1;
pub const DESIGN_SIDECAR_SCHEMA_VERSION: i64 = 2;
pub const PRODUCT_V4_SECTIONS: [&str; 4] = ["Positioning", "Operating Context", "Evidence on Hand", "Product Principles"];
pub const PRODUCT_DEPRECATED_SECTIONS: [(&str, &str); 1] = [(
    "Register",
    "v4 replaced the brand/product register axis with the four visitor modes (Persuade, Operate, Read, Experience), which are chosen per surface and persisted in that surface's brief. Nothing reads `## Register` any more.",
)];

static PRODUCT_STAMP_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?imR)^[ \t]*<!--[ \t]*impeccable:product-schema[ \t]+(\d+)[ \t]*-->[ \t]*$").unwrap());

pub fn product_stamp_line(version: i64) -> String {
    format!("<!-- impeccable:product-schema {} -->", version)
}

/// JS: readProductSchemaVersion
pub fn read_product_schema_version(markdown: &str) -> Option<i64> {
    let m = PRODUCT_STAMP_RE.captures(markdown)?;
    // parseInt of digits: may overflow -> JS gives a big float; treat as integer if parses
    m[1].parse::<i64>().ok()
}

/// JS: stampProductSchema
pub fn stamp_product_schema(markdown: &str, version: i64) -> String {
    let line = product_stamp_line(version);
    if PRODUCT_STAMP_RE.is_match(markdown) {
        // JS: replace first match only (no g flag); (?R) leaves any trailing \r\n intact.
        return PRODUCT_STAMP_RE.replacen(markdown, 1, line.as_str()).into_owned();
    }
    let eol = if markdown.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = markdown.split('\n').map(|s| s.strip_suffix('\r').unwrap_or(s).to_string()).collect();
    let heading = lines.iter().position(|l| is_h1(l));
    match heading {
        None => {
            let mut rest = markdown;
            while let Some(next) = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')) {
                rest = next;
            }
            format!("{line}{eol}{eol}{rest}")
        }
        Some(i) => {
            lines.insert(i + 1, String::new());
            lines.insert(i + 2, line);
            lines.join(eol)
        }
    }
}

fn is_h1(l: &str) -> bool {
    // /^#\s+\S/
    let Some(rest) = l.strip_prefix('#') else { return false };
    let trimmed = rest.trim_start_matches(|c: char| c.is_whitespace());
    trimmed.len() < rest.len() && !trimmed.is_empty()
}

/// JS: readSidecarSchemaVersion
pub fn read_sidecar_schema_version(sidecar: Option<&serde_json::Value>) -> Option<i64> {
    let v = sidecar?.as_object()?.get("schemaVersion")?;
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    if let Some(f) = v.as_f64() {
        if f.fract() == 0.0 && f.is_finite() {
            return Some(f as i64);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_product_schema_stamp_with_lf_and_crlf_line_endings() {
        assert_eq!(read_product_schema_version("<!-- impeccable:product-schema 1 -->\n"), Some(1));
        assert_eq!(read_product_schema_version("<!-- impeccable:product-schema 1 -->\r\n"), Some(1));
        assert_eq!(
            read_product_schema_version("# Title\r\n\r\n<!-- impeccable:product-schema 1 -->\r\n\r\nbody\r\n"),
            Some(1)
        );
        assert_eq!(
            read_product_schema_version("# Title\r\n<!-- IMPECCABLE:PRODUCT-SCHEMA 2 -->  \r\nbody\r\n"),
            Some(2)
        );
        assert_eq!(read_product_schema_version("# Title\r\n\r\nbody\r\n"), None);
    }

    #[test]
    fn stamp_product_schema_preserves_crlf_and_lf_without_mixing_line_endings() {
        let crlf_with_h1 = "# Title\r\n\r\n## Positioning\r\n\r\nBody.\r\n";
        let stamped = stamp_product_schema(crlf_with_h1, 1);
        assert_eq!(
            stamped,
            "# Title\r\n\r\n<!-- impeccable:product-schema 1 -->\r\n\r\n## Positioning\r\n\r\nBody.\r\n"
        );
        assert!(!stamped.replace("\r\n", "").contains('\n'), "must not mix LF into CRLF file");
        assert_eq!(read_product_schema_version(&stamped), Some(1));

        // Replacing an existing CRLF stamp preserves CRLF.
        let bumped = stamp_product_schema(&stamped, 2);
        assert_eq!(
            bumped,
            "# Title\r\n\r\n<!-- impeccable:product-schema 2 -->\r\n\r\n## Positioning\r\n\r\nBody.\r\n"
        );
        assert!(!bumped.replace("\r\n", "").contains('\n'), "replacement must keep pure CRLF");

        // Prepending without an H1 preserves CRLF and strips leading CRLF lines cleanly.
        let crlf_no_h1 = "\r\n\r\nBody line.\r\n";
        let prepended = stamp_product_schema(crlf_no_h1, 1);
        assert_eq!(prepended, "<!-- impeccable:product-schema 1 -->\r\n\r\nBody line.\r\n");
        assert!(!prepended.replace("\r\n", "").contains('\n'));

        // Pure LF files remain pure LF.
        let lf = "# Title\n\nBody.\n";
        let lf_stamped = stamp_product_schema(lf, 1);
        assert_eq!(lf_stamped, "# Title\n\n<!-- impeccable:product-schema 1 -->\n\nBody.\n");
        assert!(!lf_stamped.contains('\r'));

        // Mixed endings insert under the H1 line rather than collapsing past it.
        let mixed = "# Title\n\nBody.\r\n";
        let mixed_stamped = stamp_product_schema(mixed, 1);
        assert_eq!(mixed_stamped, "# Title\r\n\r\n<!-- impeccable:product-schema 1 -->\r\n\r\nBody.\r\n");
    }
}
