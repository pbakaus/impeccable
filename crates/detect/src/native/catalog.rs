//! Native-only catalog; never registered with the web or wasm registry.
use impeccable_core::registry::Antipattern;
pub struct NativeRule {
    pub platform: &'static str,
    pub rule: Antipattern,
}
pub static RULES: &[NativeRule] = &[
NativeRule { platform: "ios", rule: Antipattern { id: "ios-fixed-font-size", category: "native", scopes: Some(&["ios"]), severity: None, name: "Fixed font size", description: "Fixed font size stops text following Dynamic Type; use a text style or a custom font with size instead of fixedSize.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "ios", rule: Antipattern { id: "ios-tiny-text", category: "native", scopes: Some(&["ios"]), severity: None, name: "Tiny text", description: "Text is smaller than 11 pt; use a larger text style.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "ios", rule: Antipattern { id: "ios-tap-gesture-not-button", category: "native", scopes: Some(&["ios"]), severity: None, name: "Tap gesture lacks button semantics", description: "Tappable content lacks button semantics; use Button or add button traits and an accessibility action.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "ios", rule: Antipattern { id: "ios-reduce-motion-ignored", category: "native", scopes: Some(&["ios"]), severity: Some("advisory"), name: "Reduce Motion ignored", description: "Repeating motion ignores Reduce Motion; read accessibilityReduceMotion and provide a reduced animation.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "android", rule: Antipattern { id: "android-tiny-text", category: "native", scopes: Some(&["android"]), severity: None, name: "Tiny text", description: "Text is smaller than 11 sp; use a larger typography style.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "android", rule: Antipattern { id: "android-small-touch-target", category: "native", scopes: Some(&["android"]), severity: None, name: "Small touch target", description: "The touch target is smaller than 48 dp; add a minimum interactive size or sufficient padding.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "android", rule: Antipattern { id: "android-icon-button-no-description", category: "native", scopes: Some(&["android"]), severity: None, name: "Unlabeled icon control", description: "The icon button has no spoken label; supply a contentDescription.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "android", rule: Antipattern { id: "android-back-handler-trap", category: "native", scopes: Some(&["android"]), severity: None, name: "Back handler traps navigation", description: "The back handler consumes Back without acting; remove it or navigate back.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "android", rule: Antipattern { id: "android-font-scale-cancelled", category: "native", scopes: Some(&["android"]), severity: None, name: "Font scaling cancelled", description: "Text sizing cancels the user's font scale; use sp without density or fontScale compensation.", skill_section: None, skill_guideline: None } },
NativeRule { platform: "android", rule: Antipattern { id: "android-clickable-text-not-button", category: "native", scopes: Some(&["android"]), severity: None, name: "Clickable text lacks a role", description: "Clickable text lacks an announced control role; use TextButton or supply a semantic role.", skill_section: None, skill_guideline: None } },
];
pub fn get(id: &str) -> Option<&'static Antipattern> {
    RULES.iter().find(|r| r.rule.id == id).map(|r| &r.rule)
}
