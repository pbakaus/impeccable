use super::{
    lex::{Call, Source},
    Report,
};

fn method<'a>(s: &Source, chain: &'a [Call], name: &str) -> Option<&'a Call> {
    chain.iter().find(|m| s.at(m.start) == name)
}
fn text_content(name: &str, body: &str) -> bool {
    name == "Text"
        || ([
            "VStack",
            "HStack",
            "ZStack",
            "ScrollView",
            "List",
            "Form",
            "NavigationStack",
        ]
        .contains(&name)
            && (body.contains("Text(") || body.contains("Button(") || body.contains("Image(")))
}
pub fn scan(s: &Source, report: &mut Report) {
    super::swift_taps::scan(s, report);
    super::swift_typography::scan(s, report);
    let reduced = s
        .tokens
        .iter()
        .any(|t| ["accessibilityReduceMotion", "isReduceMotionEnabled"].contains(&t.text.as_str()));
    for i in 0..s.tokens.len() {
        let Some(c) = s.call(i) else { continue };
        let name = s.at(i);
        let body = c.body(s);
        let chain = s.chain(&c);
        let chain_text: String = chain.iter().map(|m| s.text(m.start, m.end)).collect();
        let renders = text_content(name, &body);
        if renders || name == "Image" {
            if let Some(tap) = method(s, &chain, "onTapGesture") {
                let action = tap.body(s);
                let focus = action.contains("isFocused=")
                    || action.contains("hideKeyboard(")
                    || action.contains("endEditing(")
                    || action.contains("focusedField=nil");
                let ordinary_tap = s
                    .named_range(tap, "count", ":")
                    .is_none_or(|(a, b)| s.text(a, b) == "1");
                if ordinary_tap
                    && !focus
                    && !chain.iter().any(|m| {
                        s.at(m.start) == "accessibilityAddTraits" && m.args(s).contains(".isButton")
                    })
                    && !chain_text.contains("accessibilityAction")
                {
                    report.add("ios-tap-gesture-not-button", s, tap.start);
                }
            }
        }
        if name == "repeatForever" && !reduced {
            report.add("ios-reduce-motion-ignored", s, i);
        }
    }
}
