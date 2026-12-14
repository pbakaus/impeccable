use super::{lex::Source, Report};

pub fn scan(s: &Source, _path: &str, report: &mut Report) {
    let all = s.text(0, s.tokens.len());
    if !all.contains("importandroidx.compose") {
        return;
    }
    super::kotlin_semantics::scan(s, report);
    for i in 0..s.tokens.len() {
        let rest = s.text(i, (i + 10).min(s.tokens.len()));
        if rest.starts_with("LocalMinimumInteractiveComponentEnforcementprovidesfalse")
            || rest.starts_with("LocalMinimumInteractiveComponentSizeprovidesDp.Unspecified")
            || rest.starts_with("LocalMinimumInteractiveComponentSizeprovides0.dp")
        {
            report.add("android-small-touch-target", s, i);
        }
    }
    for i in 0..s.tokens.len() {
        let Some(c) = s.call(i) else { continue };
        let name = s.at(i);
        let args = c.args(s);
        let body = c.body(s);
        if ["Text", "BasicText", "TextStyle", "SpanStyle"].contains(&name) {
            if let Some(value) = s.named(&c, "fontSize") {
                if let Some(n) = value
                    .strip_suffix(".sp")
                    .and_then(super::lex::number)
                    .filter(|n| *n < 11.)
                {
                    let _ = n;
                    report.add("android-tiny-text", s, s.anchor(&c, "fontSize", "="));
                }
            }
        }
        // A composable's argument range excludes its trailing lambda and its children.
        let own_modifier = super::kotlin_semantics::modifier_range(s, &c)
            .map(|(a, b)| s.resolved(a, b))
            .unwrap_or_default();
        let modifier = own_modifier.strip_prefix("Modifier").unwrap_or("");
        let interactive = [
            ".clickable",
            ".toggleable",
            ".selectable",
            ".combinedClickable",
        ]
        .iter()
        .any(|v| modifier.contains(v));
        let own_mods = super::kotlin_semantics::modifier(s, &c);
        let icon_control = ["IconButton", "IconToggleButton"].contains(&name)
            && own_modifier.starts_with("Modifier");
        if (interactive || icon_control) && !["Checkbox", "RadioButton", "Switch"].contains(&name) {
            for (index, m) in own_mods.iter().enumerate().filter(|(_, m)| {
                ["size", "requiredSize", "height", "width"].contains(&s.at(m.start))
            }) {
                let a = m.args(s);
                let size = a
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .strip_suffix(".dp")
                    .and_then(super::lex::number);
                if let Some(n) = size.filter(|n| *n < 48.) {
                    let enlarged = own_mods
                        .iter()
                        .skip(if icon_control { 0 } else { index + 1 })
                        .any(|p| {
                            let a = p.args(s);
                            s.at(p.start) == "minimumInteractiveComponentSize"
                                || (s.at(p.start) == "padding" && {
                                    let horizontal =
                                        super::kotlin_semantics::padding(s, p, "horizontal")
                                            .unwrap_or(0.);
                                    let vertical =
                                        super::kotlin_semantics::padding(s, p, "vertical")
                                            .unwrap_or(0.);
                                    let need = 48. - n;
                                    match s.at(m.start) {
                                        "width" => horizontal * 2. >= need,
                                        "height" => vertical * 2. >= need,
                                        _ => horizontal * 2. >= need && vertical * 2. >= need,
                                    }
                                })
                                || (s.at(p.start) == "sizeIn"
                                    && (a.contains("minWidth=") || a.contains("minHeight=")))
                        });
                    if !enlarged {
                        report.add("android-small-touch-target", s, m.start);
                    }
                }
            }
        }
        if ["IconButton", "IconToggleButton", "FloatingActionButton"].contains(&name)
            || (["Surface", "Card"].contains(&name) && s.named(&c, "onClick").is_some())
            || interactive
        {
            if (body.starts_with("Icon(") || body.starts_with("Image("))
                && c.bodies.iter().any(|&(a, b)| {
                    (a..b).any(|j| {
                        s.at(j) == "contentDescription"
                            && s.at(j + 1) == "="
                            && (s.at(j + 2) == "null" || s.blank_literal(j + 2, j + 3))
                    })
                })
                && !body.contains("semantics")
                && !args.contains("semantics")
                && !args.contains("clearAndSetSemantics")
                && body.matches("contentDescription=").count() == 1
                && !super::precision::named_clickable(s, &c)
                && !super::precision::merged_text_label(s, &c)
            {
                let token = c
                    .bodies
                    .last()
                    .and_then(|&(a, b)| (a..b).find(|&j| s.at(j) == "contentDescription"))
                    .unwrap_or(i);
                report.add("android-icon-button-no-description", s, token);
            }
        }
        if name == "BackHandler"
            && !args.contains("enabled=false")
            && (!c.bodies.is_empty() || !args.contains("onBack="))
        {
            let only_log = body.starts_with("Log.") || body.starts_with("println(");
            if body.is_empty()
                || (only_log && !body.contains(';') && body.matches('(').count() == 1)
            {
                report.add("android-back-handler-trap", s, i);
            }
        }
    }
}
