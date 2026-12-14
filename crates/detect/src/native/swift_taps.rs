//! Tap ownership and accessible actions, including local view composition.
use super::{lex::Source, swift_structure as structure, Report};
pub fn scan(s: &Source, report: &mut Report) {
    let calls = structure::expressions(s);
    for c in &calls {
        let chain = s.chain(c);
        if !chain.iter().any(|m| s.at(m.start) == "onTapGesture") {
            continue;
        }
        let deferred_rows =
            ["List", "Form"].contains(&s.at(c.start)) && c.bodies.iter().any(|&(a, b)| a < b);
        let content = deferred_rows
            || structure::has(
                s,
                c,
                &[
                    "Text",
                    "Button",
                    "Toggle",
                    "Slider",
                    "TextField",
                    "TextEditor",
                    "Picker",
                ],
                0,
            );
        if !structure::button_semantics(s, c)
            && (content || structure::has(s, c, &["Image"], 0))
            && ![
                "TextField",
                "TextEditor",
                "Slider",
                "Button",
                "Toggle",
                "Picker",
                "Menu",
                "NavigationLink",
                "Stepper",
            ]
            .contains(&s.at(c.start))
        {
            for m in chain.iter().filter(|m| s.at(m.start) == "onTapGesture") {
                let action = m.body(s);
                let ordinary_tap = s
                    .named_range(m, "count", ":")
                    .is_none_or(|(a, b)| s.text(a, b) == "1");
                if ordinary_tap
                    && ![
                        "isFocused=",
                        "hideKeyboard(",
                        "endEditing(",
                        "focusedField=nil",
                    ]
                    .iter()
                    .any(|v| action.contains(v))
                    && !chain.iter().any(|m| {
                        s.at(m.start) == "accessibilityAction"
                            || (s.at(m.start) == "accessibilityAddTraits"
                                && m.args(s).contains(".isButton"))
                    })
                {
                    report.add("ios-tap-gesture-not-button", s, m.start);
                }
            }
        }
    }
}
