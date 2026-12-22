use impeccable_common::Io;
use impeccable_live::{event_validation, live_accept};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const SOURCE: &str = include_str!("../../../tests/fixtures/live-vue-accept/StatusCard.vue");
const MARKUP: &str = "  <section class=\"card\" @click=\"increment\">\n    <p>{{ label }}: {{ count }}</p>\n  </section>";
fn compiler_configured() -> bool {
    if std::env::var_os("IMPECCABLE_TEST_VUE_MODULES").is_none() {
        eprintln!("skip: IMPECCABLE_TEST_VUE_MODULES is unset; Vue compiler integration test requires @vue/compiler-sfc");
        return false;
    }
    true
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str, variant: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-vue-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(dir.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
        fs::write(dir.join("package.json"), "{\"type\":\"module\"}").unwrap();
        if let Ok(modules) = std::env::var("IMPECCABLE_TEST_VUE_MODULES") {
            // Forward to the real compiler without privileged Windows symlinks.
            let compiler = dir.join("node_modules/@vue/compiler-sfc");
            fs::create_dir_all(&compiler).unwrap();
            let target = PathBuf::from(modules).join("@vue/compiler-sfc");
            fs::write(
                compiler.join("index.js"),
                format!("module.exports = require({});", json!(target)),
            )
            .unwrap();
        }
        fs::write(dir.join("StatusCard.vue"), source).unwrap();
        let session = dir.join("node_modules/.impeccable-live/ab12cd34");
        let start = source
            .lines()
            .position(|line| line.contains("<section"))
            .unwrap()
            + 1;
        fs::write(session.join("manifest.json"), json!({
            "id":"ab12cd34", "previewMode":"vue-component", "count":1,
            "sourceFile":"StatusCard.vue", "componentDir":"node_modules/.impeccable-live/ab12cd34",
            "sourceStartLine": start, "sourceEndLine":start+2, "originalMarkup": MARKUP,
        }).to_string()).unwrap();
        fs::write(session.join("v1.vue"), variant).unwrap();
        fs::write(
            session.join("params.json"),
            json!({"1":[{"id":"space","kind":"range","default":8}]}).to_string(),
        )
        .unwrap();
        Self(dir)
    }
    fn accept(&self, variant: &str) -> (i32, Value) {
        self.accept_params(variant, "{\"space\":23}")
    }
    fn accept_params(&self, variant: &str, params: &str) -> (i32, Value) {
        let (mut io, cap) = Io::captured("", self.0.clone(), HashMap::new());
        let code = live_accept::run(
            &[
                "--id",
                "ab12cd34",
                "--variant",
                variant,
                "--param-values",
                params,
            ]
            .map(str::to_owned),
            &mut io,
        );
        let text = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        (
            code,
            serde_json::from_str(&text).unwrap_or_else(|_| json!({"stdout":text})),
        )
    }
    fn source(&self) -> String {
        fs::read_to_string(self.0.join("StatusCard.vue")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn variant(style: &str) -> String {
    format!("<template>\n{MARKUP}\n</template>\n<style {style}>\n.card {{ padding: calc(var(--p-space, 8) * 1px); color: red; }}\n</style>")
}

#[test]
fn vue_accept_preserves_tuned_values_scripts_and_bindings() {
    if !compiler_configured() {
        return;
    }
    let fixture = Fixture::new(
        SOURCE,
        &variant("scoped").replace("class=\"card\"", "class=\"card chosen\""),
    );
    let (_, result) = fixture.accept("1");
    assert_eq!(result["handled"], true, "{result}");
    assert_ne!(result["mode"], "error", "{result}");
    let source = fixture.source();
    assert!(source.contains("class=\"card chosen\""), "{source}");
    assert!(source.contains("padding: calc(23 * 1px)"), "{source}");
    assert!(!source.contains("var(--p-space"));
    assert_eq!(
        source.split("<template>").next(),
        SOURCE.split("<template>").next()
    );
    for binding in ["@click=\"increment\"", "{{ label }}", "{{ count }}"] {
        assert!(source.contains(binding));
    }
    assert_eq!(source.matches(".card {").count(), 1, "{source}");
    assert!(!fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34")
        .exists());
    let (_, repeated) = fixture.accept("1");
    assert_eq!(repeated["alreadyApplied"], true, "{repeated}");
}

#[test]
fn vue_accept_keeps_global_styles_and_writes_to_a_scoped_block() {
    if !compiler_configured() {
        return;
    }
    for source in [
        SOURCE.replace("<style scoped>", "<style>"),
        format!("{SOURCE}\n<style>body {{ margin: 0; }}</style>\n"),
    ] {
        let original_global = source.rsplit("<style>").next().unwrap().to_string();
        let fixture = Fixture::new(&source, &variant("scoped"));
        let (_, result) = fixture.accept("1");
        assert_ne!(result["mode"], "error", "{result}");
        let accepted = fixture.source();
        assert!(accepted.contains("<style scoped>"), "{accepted}");
        assert!(accepted.contains("padding: calc(23 * 1px)"), "{accepted}");
        assert!(
            accepted.contains(&format!("<style>{original_global}")),
            "global CSS changed: {accepted}"
        );
    }
}

#[test]
fn vue_accept_refuses_unscoped_variant_css_without_writing() {
    if !compiler_configured() {
        return;
    }
    let fixture = Fixture::new(SOURCE, &variant(""));
    let (_, result) = fixture.accept("1");
    assert_eq!(result["mode"], "error", "{result}");
    assert!(
        result["error"].as_str().unwrap_or("").contains("scoped"),
        "{result}"
    );
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn vue_accept_refuses_style_preprocessors_without_writing() {
    if !compiler_configured() {
        return;
    }
    for lang in ["sass", "scss", "less", "stylus"] {
        let fixture = Fixture::new(SOURCE, &variant(&format!("scoped lang=\"{lang}\"")));
        let (_, result) = fixture.accept("1");
        assert_eq!(result["mode"], "error", "{result}");
        assert!(
            result["error"].as_str().unwrap_or("").contains(lang),
            "{result}"
        );
        assert_eq!(fixture.source(), SOURCE);
    }
}

#[test]
fn vue_accept_rejects_stale_source_without_writing() {
    if !compiler_configured() {
        return;
    }
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    let changed = SOURCE.replace("{{ count }}", "{{ count + 1 }}");
    fs::write(fixture.0.join("StatusCard.vue"), &changed).unwrap();
    let (_, result) = fixture.accept("1");
    assert_eq!(result["mode"], "error", "{result}");
    assert!(
        result["error"].as_str().unwrap_or("").contains("changed"),
        "{result}"
    );
    assert_eq!(fixture.source(), changed);
}

#[test]
fn vue_accept_rejects_variant_zero() {
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    assert_eq!(fixture.accept("0").0, 1);
    assert!(event_validation::validate_event(
        &json!({"type":"accept","id":"ab12cd34","variantId":"0"})
    )
    .is_some());
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn vue_accept_rejects_script_edits_and_missing_behavior() {
    if !compiler_configured() {
        return;
    }
    for selected in [
        format!(
            "{}\n<script setup>const count = 99;</script>",
            variant("scoped")
        ),
        variant("scoped").replace("@click=\"increment\"", ""),
        variant("scoped").replace("{{ count }}", "0"),
        variant("scoped").replace("<p>", "<p v-if=\"missingValue\">"),
    ] {
        let fixture = Fixture::new(SOURCE, &selected);
        let (_, result) = fixture.accept("1");
        assert_eq!(result["mode"], "error", "{result}");
        assert_eq!(fixture.source(), SOURCE);
        assert!(fixture
            .0
            .join("node_modules/.impeccable-live/ab12cd34")
            .exists());
    }
}

#[test]
fn vue_accept_rejects_global_css_escape_without_writing() {
    if !compiler_configured() {
        return;
    }
    let selected = variant("scoped").replace(".card {", ":global(body) {");
    let fixture = Fixture::new(SOURCE, &selected);
    let (_, result) = fixture.accept("1");
    assert_eq!(result["mode"], "error", "{result}");
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn vue_accept_rejects_malformed_parameters_without_using_defaults() {
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    let (_, result) = fixture.accept_params("1", "{bad-json");
    assert_eq!(result["mode"], "error", "{result}");
    assert!(
        result["error"]
            .as_str()
            .unwrap_or("")
            .contains("parameter values"),
        "{result}"
    );
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn vue_accept_bakes_range_steps_and_toggle_without_preview_selectors() {
    if !compiler_configured() {
        return;
    }
    let selected = variant("scoped").replace("</style>", ".card[data-p-face=\"serif\"] { font-family: serif; }\n.card[data-p-bold] { font-weight: 700; }\n</style>");
    let fixture = Fixture::new(SOURCE, &selected);
    fs::write(
        fixture
            .0
            .join("node_modules/.impeccable-live/ab12cd34/params.json"),
        json!({"1":[
            {"id":"space","kind":"range","default":8},
            {"id":"face","kind":"steps","default":"sans"},
            {"id":"bold","kind":"toggle","default":false}
        ]})
        .to_string(),
    )
    .unwrap();
    let (_, result) = fixture.accept_params("1", "{\"space\":23,\"face\":\"serif\",\"bold\":true}");
    assert_ne!(result["mode"], "error", "{result}");
    let accepted = fixture.source();
    for value in ["calc(23 * 1px)", "font-family: serif", "font-weight: 700"] {
        assert!(accepted.contains(value), "{accepted}");
    }
    assert!(!accepted.contains("data-p-"), "{accepted}");
}

#[test]
fn vue_accept_refuses_multiple_scoped_blocks_without_reordering_css() {
    if !compiler_configured() {
        return;
    }
    let source = format!("{SOURCE}\n<style scoped>.other {{ color: blue; }}</style>");
    let fixture = Fixture::new(&source, &variant("scoped"));
    let (_, result) = fixture.accept("1");
    assert_eq!(result["mode"], "error", "{result}");
    assert!(
        result["error"]
            .as_str()
            .unwrap_or("")
            .contains("scoped CSS block"),
        "{result}"
    );
    assert_eq!(fixture.source(), source);
}

#[test]
fn vue_accept_preserves_unicode_source_offsets() {
    if !compiler_configured() {
        return;
    }
    let source = SOURCE.replace("<script>\n", "<script>\n// 状態 🚀\n");
    let fixture = Fixture::new(&source, &variant("scoped"));
    let (_, result) = fixture.accept("1");
    assert_ne!(result["mode"], "error", "{result}");
    let accepted = fixture.source();
    assert_eq!(
        accepted.split("<template>").next(),
        source.split("<template>").next()
    );
    assert!(accepted.contains("padding: calc(23 * 1px)"), "{accepted}");
}

#[test]
fn vue_scaffold_is_opt_in_and_preserves_source() {
    if !compiler_configured() {
        return;
    }
    use impeccable_live::{live_wrap, svelte_component};
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
    let mut env = HashMap::new();
    assert!(!impeccable_live::vue_component::enabled(
        "StatusCard.vue",
        &env
    ));
    env.insert("IMPECCABLE_LIVE_VUE_COMPONENT".to_string(), "1".to_string());
    let (mut io, cap) = Io::captured("", fixture.0.clone(), env);
    assert_eq!(
        live_wrap::run(
            &[
                "--id",
                "ab12cd34",
                "--count",
                "1",
                "--file",
                "StatusCard.vue",
                "--classes",
                "card",
                "--tag",
                "section"
            ]
            .map(str::to_owned),
            &mut io
        ),
        0,
        "{}",
        String::from_utf8_lossy(&cap.stderr.borrow())
    );
    let value: Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
    assert_eq!(value["previewMode"], "vue-component", "{value}");
    assert_eq!(fixture.source(), SOURCE);
    assert!(fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34/v1.vue")
        .exists());
    let check = svelte_component::compile_check_variants("ab12cd34", fixture.0.to_str().unwrap());
    assert_eq!(check["ok"], true, "{check}");
    assert_eq!(check["checked"], 1);
}

#[test]
fn audit_vue_rejects_legacy_scope_escape_selectors() {
    if !compiler_configured() {
        return;
    }
    for selector in [
        "::v-global(body)",
        ".card ::v-deep(p)",
        ".card ::v-slotted(p)",
        ".card >>> p",
        ".card /deep/ p",
    ] {
        let fixture = Fixture::new(
            SOURCE,
            &variant("scoped").replace(".card {", &format!("{selector} {{")),
        );
        let (_, result) = fixture.accept("1");
        assert_eq!(result["mode"], "error", "accepted {selector}: {result}");
        assert_eq!(fixture.source(), SOURCE);
    }
}

#[test]
fn audit_vue_rejects_behavior_relocation() {
    if !compiler_configured() {
        return;
    }
    let selected = variant("scoped")
        .replace(" @click=\"increment\"", "")
        .replace("<p>", "<p @click=\"increment\">");
    let fixture = Fixture::new(SOURCE, &selected);
    let (_, result) = fixture.accept("1");
    assert_eq!(result["mode"], "error", "{result}");
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn audit_vue_rejects_changed_slot_and_component_contracts() {
    if !compiler_configured() {
        return;
    }
    for (original, changed) in [
        ("<slot name=\"header\" />", "<slot name=\"footer\" />"),
        ("<slot name=\"header\" />", ""),
        (
            "<AccountCard account-id=\"123\" />",
            "<AccountCard account-id=\"456\" />",
        ),
    ] {
        let markup = MARKUP.replace("</p>", &format!("</p>{original}"));
        let source = SOURCE.replace(MARKUP, &markup);
        let selected = variant("scoped").replace(MARKUP, &markup.replace(original, changed));
        let fixture = Fixture::new(&source, &selected);
        let manifest_file = fixture
            .0
            .join("node_modules/.impeccable-live/ab12cd34/manifest.json");
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(&manifest_file).unwrap()).unwrap();
        manifest["originalMarkup"] = json!(markup);
        fs::write(manifest_file, manifest.to_string()).unwrap();
        let (_, result) = fixture.accept("1");
        assert_eq!(result["mode"], "error", "{original} -> {changed}: {result}");
        assert_eq!(fixture.source(), source);
    }
}

#[test]
fn audit_vue_rejects_session_directory_alias_before_cleanup() {
    if !compiler_configured() {
        return;
    }
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    let session = fixture.0.join("node_modules/.impeccable-live/ab12cd34");
    let target = fixture.0.join("components");
    fs::rename(&session, &target).unwrap();
    fs::write(target.join("user.txt"), "unrelated component data").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &session).unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(session.to_string_lossy().replace('/', "\\"))
            .arg(target.to_string_lossy().replace('/', "\\"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let mut manifest: Value =
        serde_json::from_str(&fs::read_to_string(target.join("manifest.json")).unwrap()).unwrap();
    manifest["componentDir"] = json!("components");
    fs::write(target.join("manifest.json"), manifest.to_string()).unwrap();
    let (_, result) = fixture.accept("1");
    assert_eq!(result["mode"], "error", "{result}");
    assert_eq!(fixture.source(), SOURCE);
    assert_eq!(
        fs::read_to_string(target.join("user.txt")).unwrap(),
        "unrelated component data"
    );
}

fn audit_scaffold(fixture: &Fixture, count: i64) -> impeccable_live::svelte_component::Scaffold {
    let start = SOURCE
        .lines()
        .position(|line| line.contains("<section"))
        .unwrap() as i64
        + 1;
    impeccable_live::vue_component::scaffold(
        "ab12cd34",
        count,
        "StatusCard.vue",
        start,
        start + 2,
        &MARKUP.lines().map(str::to_owned).collect::<Vec<_>>(),
        fixture.0.to_str().unwrap(),
    )
}

#[test]
fn audit_vue_scaffold_failure_can_be_retried() {
    if !compiler_configured() {
        return;
    }
    use impeccable_live::svelte_component::Scaffold;
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    let root = fixture.0.join("node_modules/.impeccable-live");
    fs::remove_dir_all(root.join("ab12cd34")).unwrap();
    fs::create_dir(root.join("__vue_runtime.js")).unwrap();
    assert!(matches!(audit_scaffold(&fixture, 1), Scaffold::Fallback(_)));
    fs::remove_dir(root.join("__vue_runtime.js")).unwrap();
    match audit_scaffold(&fixture, 1) {
        Scaffold::Session(_) => (),
        Scaffold::Fallback(error) => panic!("retry after repaired write failure: {error}"),
    }
}

#[test]
fn audit_vue_scaffold_rejects_incompatible_existing_session() {
    if !compiler_configured() {
        return;
    }
    use impeccable_live::svelte_component::Scaffold;
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
    assert!(matches!(audit_scaffold(&fixture, 1), Scaffold::Session(_)));
    let manifest_file = fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34/manifest.json");
    let original = fs::read_to_string(&manifest_file).unwrap();
    assert!(
        matches!(audit_scaffold(&fixture, 2), Scaffold::Fallback(_)),
        "changed count must not silently reuse a one-variant manifest"
    );
    assert_eq!(fs::read_to_string(manifest_file).unwrap(), original);
}

fn wrap(fixture: &Fixture) -> (i32, Value) {
    wrap_mode(fixture, true)
}

fn wrap_mode(fixture: &Fixture, deferred: bool) -> (i32, Value) {
    let env = HashMap::from([("IMPECCABLE_LIVE_VUE_COMPONENT".into(), "1".into())]);
    let (mut io, cap) = Io::captured("", fixture.0.clone(), env);
    let mut args = vec![
        "--id",
        "ab12cd34",
        "--count",
        "1",
        "--file",
        "StatusCard.vue",
        "--classes",
        "card",
        "--tag",
        "section",
    ];
    if deferred {
        args.push("--defer-source-write");
    }
    let code = impeccable_live::live_wrap::run(
        &args.into_iter().map(str::to_owned).collect::<Vec<_>>(),
        &mut io,
    );
    let text = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    (
        code,
        serde_json::from_str(&text).unwrap_or_else(|_| json!({"stdout":text})),
    )
}

#[test]
fn vue_scaffold_models_are_mutable_local_refs() {
    if !compiler_configured() {
        return;
    }
    let source = SOURCE.replace("<p>", "<p><input v-model=\"count\" />");
    let fixture = Fixture::new(&source, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
    let (code, result) = wrap(&fixture);
    assert_eq!(code, 0, "{result}");
    assert_eq!(result["previewMode"], "vue-component", "{result}");
    let file = fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34/v1.vue");
    let generated = fs::read_to_string(file).unwrap();
    let parsed = impeccable_live::vue_component::analyze(
        &generated,
        "StatusCard.vue",
        fixture.0.to_str().unwrap(),
    )
    .unwrap();
    assert_eq!(parsed["ok"], true);
    assert_eq!(fixture.source(), source);
    let (_, accepted) = fixture.accept("1");
    assert_ne!(accepted["mode"], "error", "{accepted}");
    assert!(fixture.source().contains("v-model=\"count\""));
    assert_eq!(
        fixture.source().split("<template>").next(),
        source.split("<template>").next()
    );
}

#[test]
fn vue_unsupported_scaffolds_use_deferred_normal_preview() {
    if !compiler_configured() {
        return;
    }
    for source in [
        SOURCE.replace("<style scoped>", "<style scoped lang=\"scss\">"),
        SOURCE
            .replace(
                "const count = ref(0);",
                "const count = ref(0); const form = ref({ label: '' });",
            )
            .replace("<p>", "<p><input v-model=\"form.label\" />"),
        format!("{SOURCE}\n<i18n>{{}}</i18n>"),
        SOURCE.replace("<script>", "<script src=\"./external.js\">"),
        SOURCE.replace("</template>", "</template><template>duplicate</template>"),
    ] {
        let fixture = Fixture::new(&source, &variant("scoped"));
        fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
        let (code, result) = wrap(&fixture);
        assert_eq!(code, 0, "{result}");
        assert_eq!(
            result["previewFallback"]["from"], "vue-component",
            "{result}"
        );
        assert_eq!(
            result["previewFallback"]["error"], "unsupported_vue_component_preview",
            "{result}"
        );
        assert!(result["wrapperBlock"]
            .as_str()
            .unwrap()
            .contains("data-impeccable-variants"));
        assert_eq!(result["sourceWritten"], false);
        assert_eq!(result["file"], "StatusCard.vue");
        assert_eq!(fixture.source(), source);
        assert!(!fixture
            .0
            .join("node_modules/.impeccable-live/ab12cd34")
            .exists());
    }
}

#[test]
fn vue_missing_compiler_uses_normal_preview_and_preserves_source() {
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules")).unwrap();
    let (code, result) = wrap(&fixture);
    assert_eq!(code, 0, "{result}");
    assert_eq!(
        result["previewFallback"]["from"], "vue-component",
        "{result}"
    );
    let block = result["wrapperBlock"].as_str().unwrap();
    assert!(block.contains("@click=\"increment\""));
    assert!(block.contains("{{ label }}: {{ count }}"));
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn vue_missing_compiler_fallback_can_publish_and_accept_an_ordinary_variant() {
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules")).unwrap();
    let (code, result) = wrap_mode(&fixture, false);
    assert_eq!(code, 0, "{result}");
    assert_eq!(
        result["previewFallback"]["from"], "vue-component",
        "{result}"
    );
    let wrapped = fixture.source();
    assert!(wrapped.contains("data-impeccable-variants=\"ab12cd34\""));
    let marker = "<!-- Variants: insert below this line -->";
    assert!(wrapped.contains(marker), "{wrapped}");
    fs::write(fixture.0.join("StatusCard.vue"), wrapped.replace(marker,
        &format!("{marker}\n<div data-impeccable-variant=\"1\"><section class=\"card chosen\">ordinary preview</section></div>"))).unwrap();
    let (code, accepted) = fixture.accept("1");
    assert_eq!(code, 0, "{accepted}");
    assert_eq!(accepted["handled"], true, "{accepted}");
    assert_ne!(accepted["mode"], "error", "{accepted}");
    let source = fixture.source();
    assert!(source.contains("ordinary preview"), "{source}");
    assert!(!source.contains("data-impeccable-"), "{source}");
    assert!(!source.contains("impeccable-variants-"), "{source}");
    assert_eq!(
        source.split("<template>").next(),
        SOURCE.split("<template>").next()
    );
    assert_eq!(
        source.split("<style scoped>").nth(1),
        SOURCE.split("<style scoped>").nth(1)
    );
}

fn replace_fixture_markup(fixture: &Fixture, markup: &str) {
    let file = fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34/manifest.json");
    let mut manifest: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    manifest["originalMarkup"] = json!(markup);
    fs::write(file, manifest.to_string()).unwrap();
}

#[test]
fn review_vue_preserves_native_behavior_attributes() {
    if !compiler_configured() {
        return;
    }
    let markup = "  <section class=\"card\" @click=\"increment\">\n    <form action=\"/submit\" method=\"post\"><input type=\"checkbox\" name=\"consent\" value=\"yes\" required v-model=\"enabled\" /></form>\n  </section>";
    let source = SOURCE.replace(MARKUP, markup).replace(
        "const count = ref(0);",
        "const count = ref(0); const enabled = ref(false);",
    );
    for (from, to) in [
        ("type=\"checkbox\"", "type=\"text\""),
        ("name=\"consent\"", "name=\"other\""),
        ("value=\"yes\"", "value=\"no\""),
        ("action=\"/submit\"", "action=\"/other\""),
        ("method=\"post\"", "method=\"get\""),
        (" required", ""),
    ] {
        let selected = variant("scoped").replace(MARKUP, &markup.replace(from, to));
        let fixture = Fixture::new(&source, &selected);
        replace_fixture_markup(&fixture, markup);
        let (_, result) = fixture.accept("1");
        assert_eq!(result["mode"], "error", "changed {from}: {result}");
        assert_eq!(fixture.source(), source);
    }
}

#[test]
fn review_vue_rejects_nested_rules_and_keeps_top_level_media() {
    if !compiler_configured() {
        return;
    }
    for css in [
        ".card { :deep(.child) { color: red } }",
        ".card { ::v-global(body) { color: red } }",
        ".card { @media (min-width: 1px) { :global(body) { color: red } } }",
    ] {
        let selected = format!("<template>\n{MARKUP}\n</template><style scoped>{css}</style>");
        let fixture = Fixture::new(SOURCE, &selected);
        let (_, result) = fixture.accept("1");
        assert_eq!(result["mode"], "error", "nested CSS accepted: {result}");
        assert_eq!(fixture.source(), SOURCE);
    }
    let selected = format!("<template>\n{MARKUP}\n</template><style scoped>@media (min-width: 1px) {{ .card {{ color: red; }} }}</style>");
    let fixture = Fixture::new(SOURCE, &selected);
    let (_, result) = fixture.accept("1");
    assert_eq!(result["handled"], true, "{result}");
}

#[test]
fn review_vue_padded_variants_use_canonical_parameter_defaults() {
    if !compiler_configured() {
        return;
    }
    for number in ["01", "001"] {
        for values in ["{}", "{\"space\":23,\"face\":\"serif\",\"bold\":true}"] {
            let selected = variant("scoped").replace("</style>", ".card[data-p-face=\"serif\"] { font-family: serif; }\n.card[data-p-bold] { font-weight: 700; }\n</style>");
            let fixture = Fixture::new(SOURCE, &selected);
            fs::write(
                fixture
                    .0
                    .join("node_modules/.impeccable-live/ab12cd34/params.json"),
                json!({"1":[
                    {"id":"space","kind":"range","default":8},
                    {"id":"face","kind":"steps","default":"serif"},
                    {"id":"bold","kind":"toggle","default":true}
                ]})
                .to_string(),
            )
            .unwrap();
            let (_, result) = fixture.accept_params(number, values);
            assert_eq!(result["handled"], true, "{number}: {result}");
            let source = fixture.source();
            assert!(
                source.contains(if values == "{}" {
                    "calc(8 * 1px)"
                } else {
                    "calc(23 * 1px)"
                }),
                "{source}"
            );
            assert!(source.contains("font-family: serif"), "{source}");
            assert!(source.contains("font-weight: 700"), "{source}");
            assert!(!source.contains("data-p-"), "{source}");
            let (_, repeated) = fixture.accept("1");
            assert_eq!(
                repeated["alreadyApplied"], true,
                "padded and canonical ids must share a Vue receipt: {repeated}"
            );
        }
    }
}

fn link_directory(target: &std::path::Path, link: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link.to_string_lossy().replace('/', "\\"))
            .arg(target.to_string_lossy().replace('/', "\\"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn discard(fixture: &Fixture) -> Value {
    let (mut io, cap) = Io::captured("", fixture.0.clone(), HashMap::new());
    live_accept::run(
        &["--id", "ab12cd34", "--discard"].map(str::to_owned),
        &mut io,
    );
    let result = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
    result
}

#[test]
fn review_vue_discard_rejects_parent_alias_without_deleting_data() {
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    let root = fixture.0.join("node_modules/.impeccable-live");
    let target = fixture.0.join("components");
    fs::rename(&root, &target).unwrap();
    fs::write(target.join("ab12cd34/user.txt"), "unrelated data").unwrap();
    link_directory(&target, &root);
    let result = discard(&fixture);
    assert!(
        target.join("ab12cd34/user.txt").exists(),
        "discard deleted unrelated data: {result}"
    );
    assert_eq!(result["mode"], "error", "{result}");
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn review_vue_discard_rejects_session_alias_without_deleting_data() {
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    let session = fixture.0.join("node_modules/.impeccable-live/ab12cd34");
    let target = fixture.0.join("components");
    fs::rename(&session, &target).unwrap();
    fs::write(target.join("user.txt"), "unrelated data").unwrap();
    link_directory(&target, &session);
    let result = discard(&fixture);
    assert_eq!(
        fs::read_to_string(target.join("user.txt")).unwrap(),
        "unrelated data"
    );
    assert_eq!(result["mode"], "error", "{result}");
    assert_eq!(fixture.source(), SOURCE);
}

#[test]
fn review_vue_compiler_resolves_from_app_root_in_another_directory() {
    if !compiler_configured() {
        return;
    }
    let fixture = Fixture::new(SOURCE, &variant("scoped"));
    assert_ne!(std::env::current_dir().unwrap(), fixture.0);
    let parsed = impeccable_live::vue_component::analyze(
        SOURCE,
        "StatusCard.vue",
        fixture.0.to_str().unwrap(),
    )
    .unwrap();
    assert_eq!(parsed["ok"], true);
    assert!(parsed["bindings"]
        .as_array()
        .unwrap()
        .contains(&json!("count")));
}

#[test]
fn review_vue_object_writing_events_use_ordinary_preview() {
    if !compiler_configured() {
        return;
    }
    for event in [
        "form.count++",
        "form.count = 2",
        "form.items.push(1)",
        "() => form.count++",
        "Object.assign(form, { count: 2 })",
    ] {
        let source = SOURCE
            .replace("import { ref }", "import { ref, reactive }")
            .replace(
                "const count = ref(0);",
                "const count = ref(0); const form = reactive({ count: 0, items: [] });",
            )
            .replace("@click=\"increment\"", &format!("@click=\"{event}\""));
        let fixture = Fixture::new(&source, &variant("scoped"));
        fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
        let (code, result) = wrap(&fixture);
        assert_eq!(code, 0, "{event}: {result}");
        assert_eq!(
            result["previewFallback"]["from"], "vue-component",
            "{event}: {result}"
        );
        assert!(result["wrapperBlock"].as_str().unwrap().contains(event));
        assert_eq!(fixture.source(), source);
    }
    let source = SOURCE.replace("@click=\"increment\"", "@click=\"increment()\"");
    let fixture = Fixture::new(&source, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
    let (_, result) = wrap(&fixture);
    assert_eq!(result["previewMode"], "vue-component", "{result}");
    let (_, result) = fixture.accept("1");
    assert_eq!(
        result["handled"], true,
        "direct callback call must remain acceptable: {result}"
    );
}

fn inline_selection_fixture() -> Fixture {
    let source = SOURCE.replace(
        MARKUP,
        "  <section class=\"card\">\n    <p> <span class=\"x\">a</span> </p>\n  </section>",
    );
    let fixture = Fixture::new(&source, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
    fixture
}

fn wrap_inline_selection(fixture: &Fixture, deferred: bool) -> (i32, Value) {
    let env = HashMap::from([("IMPECCABLE_LIVE_VUE_COMPONENT".into(), "1".into())]);
    let (mut io, cap) = Io::captured("", fixture.0.clone(), env);
    let mut args = vec![
        "--id",
        "ab12cd34",
        "--count",
        "1",
        "--file",
        "StatusCard.vue",
        "--classes",
        "x",
        "--tag",
        "span",
    ];
    if deferred {
        args.push("--defer-source-write");
    }
    let code = impeccable_live::live_wrap::run(
        &args.into_iter().map(str::to_owned).collect::<Vec<_>>(),
        &mut io,
    );
    let output = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    let error = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    (
        code,
        serde_json::from_str(&output)
            .unwrap_or_else(|_| json!({"stdout": output, "stderr": error})),
    )
}

#[test]
fn vue_inline_selection_can_generate_tune_and_accept_without_lost_edits() {
    if !compiler_configured() {
        return;
    }
    for deferred in [false, true] {
        let fixture = inline_selection_fixture();
        let original = fixture.source();
        let (code, result) = wrap_inline_selection(&fixture, deferred);
        assert_eq!(code, 0, "{result}");
        if result["previewMode"] == "vue-component" {
            // Baseline: generation and Tune compile, but isolation's synthetic
            // line numbers no longer identify the untouched original source.
            let file = fixture
                .0
                .join("node_modules/.impeccable-live/ab12cd34/v1.vue");
            let generated = fs::read_to_string(&file)
                .unwrap()
                .replace("class=\"x\"", "class=\"x chosen\"");
            let generated = generated.replace(
                "</style>",
                ".chosen { padding: calc(var(--p-space, 8) * 1px); }\n</style>",
            );
            fs::write(file, generated).unwrap();
            let compiled = impeccable_live::svelte_component::compile_check_variants(
                "ab12cd34",
                fixture.0.to_str().unwrap(),
            );
            assert_eq!(compiled["ok"], true, "generation/Tune: {compiled}");
            let (_, accepted) = fixture.accept("1");
            assert_eq!(
                fixture.source(),
                original,
                "failed accept must preserve source"
            );
            assert_ne!(
                accepted["mode"], "error",
                "generation/Tune compiled but Accept failed: {accepted}"
            );
        }
        assert_eq!(
            result["previewFallback"]["from"], "vue-component",
            "{result}"
        );
        assert_eq!(
            result["previewFallback"]["error"], "unsupported_vue_component_preview",
            "{result}"
        );
        assert!(result.get("previewMode").is_none(), "{result}");
        assert!(result.get("componentDir").is_none(), "{result}");
        assert!(!fixture
            .0
            .join("node_modules/.impeccable-live/ab12cd34")
            .exists());
        if deferred {
            assert_eq!(fixture.source(), original);
            let start = result["replaceStartLine"].as_u64().unwrap() as usize - 1;
            let end = result["replaceEndLine"].as_u64().unwrap() as usize;
            let mut lines: Vec<_> = original.split('\n').map(str::to_owned).collect();
            lines.splice(
                start..end,
                result["wrapperBlock"]
                    .as_str()
                    .unwrap()
                    .split('\n')
                    .map(str::to_owned),
            );
            fs::write(fixture.0.join("StatusCard.vue"), lines.join("\n")).unwrap();
        }
        let wrapped = fixture.source();
        let marker = "<!-- Variants: insert below this line -->";
        assert!(wrapped.contains(marker), "{wrapped}");
        let (_, missing) = fixture.accept("1");
        assert_eq!(missing["handled"], false, "{missing}");
        assert_eq!(fixture.source(), wrapped, "missing variant changed source");
        let style_tag = result["styleTag"]
            .as_str()
            .unwrap()
            .replace("SESSION_ID", "ab12cd34");
        let css = format!("{style_tag}\n@scope ([data-impeccable-variant=\"1\"]) {{ .chosen {{ padding: calc(var(--p-space, 8) * 1px); }} }}\n</component>");
        fs::write(fixture.0.join("StatusCard.vue"), wrapped.replace(marker,
            &format!("{marker}\n{css}\n<div data-impeccable-variant=\"1\"><span class=\"x chosen\">edited</span></div>"))).unwrap();
        let (code, accepted) = fixture.accept("1");
        assert_eq!(code, 0, "{accepted}");
        assert_eq!(accepted["handled"], true, "{accepted}");
        assert_ne!(accepted["mode"], "error", "{accepted}");
        assert_eq!(accepted["carbonize"], true, "{accepted}");
        let source = fixture.source();
        assert!(source.contains("chosen"), "{source}");
        assert!(source.contains("edited"), "{source}");
        assert!(
            source.contains("impeccable-param-values ab12cd34: {\"space\":23}"),
            "Tune value lost: {source}"
        );
        assert!(source.contains("<p>"), "{source}");
        assert!(source.contains("</p>"), "{source}");
        assert!(!source.contains("data-impeccable-variants="), "{source}");
        assert_eq!(
            source.split("<template>").next(),
            original.split("<template>").next()
        );
        assert_eq!(
            source.split("<style scoped>").nth(1),
            original.split("<style scoped>").nth(1)
        );
    }
}

#[test]
fn vue_inline_selection_fallback_does_not_require_a_compiler() {
    let fixture = inline_selection_fixture();
    fs::remove_dir_all(fixture.0.join("node_modules")).unwrap();
    let original = fixture.source();
    let (code, result) = wrap_inline_selection(&fixture, true);
    assert_eq!(code, 0, "{result}");
    assert_eq!(
        result["previewFallback"]["from"], "vue-component",
        "{result}"
    );
    assert_eq!(result["sourceWritten"], false, "{result}");
    assert_eq!(fixture.source(), original);
    assert!(!fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34")
        .exists());
}

#[test]
fn vue_inline_text_boundary_refusal_preserves_source_on_current_next() {
    let fixture = inline_selection_fixture();
    let original = fixture
        .source()
        .replace("<p> <span", "<p>Hi <span")
        .replace("</span> </p>", "</span></p>");
    fs::write(fixture.0.join("StatusCard.vue"), &original).unwrap();
    let (code, result) = wrap_inline_selection(&fixture, true);
    assert_eq!(code, 1, "{result}");
    assert!(
        result["stderr"].as_str().unwrap().contains("shared_line"),
        "{result}"
    );
    assert_eq!(fixture.source(), original);
    assert!(!fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34")
        .exists());
}

#[test]
fn svelte_inline_component_guard_remains_unchanged() {
    let fixture = inline_selection_fixture();
    let source = "<p> <span class=\"x\">a</span> </p>\n";
    fs::write(fixture.0.join("Card.svelte"), source).unwrap();
    let (mut io, cap) = Io::captured("", fixture.0.clone(), HashMap::new());
    let code = impeccable_live::live_wrap::run(
        &[
            "--id",
            "ab12cd34",
            "--count",
            "1",
            "--file",
            "Card.svelte",
            "--classes",
            "x",
            "--tag",
            "span",
        ]
        .map(str::to_owned),
        &mut io,
    );
    assert_eq!(code, 1);
    let error = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    assert!(error.contains("element_inline"), "{error}");
    assert_eq!(
        fs::read_to_string(fixture.0.join("Card.svelte")).unwrap(),
        source
    );
    assert!(!fixture
        .0
        .join("node_modules/.impeccable-live/ab12cd34")
        .exists());
}

#[test]
fn review_vue_slots_and_child_components_use_ordinary_preview() {
    if !compiler_configured() {
        return;
    }
    for child in [
        "<slot name=\"header\">fallback</slot>",
        "<slot />",
        "<AccountCard />",
    ] {
        let markup = format!("  <section class=\"card\">\n    {child}\n  </section>");
        let source = if child.contains("AccountCard") {
            format!("<script>\nimport AccountCard from './AccountCard.vue';\nexport default {{ components: {{ AccountCard }} }};\n</script>\n<template>\n{markup}\n</template>\n<style scoped>\n.card {{ color: blue; }}\n</style>")
        } else {
            SOURCE.replace(MARKUP, &markup)
        };
        for deferred in [false, true] {
            let fixture = Fixture::new(&source, &variant("scoped"));
            fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
            let (code, result) = wrap_mode(&fixture, deferred);
            assert_eq!(code, 0, "{result}");
            assert_eq!(
                result["previewFallback"]["from"], "vue-component",
                "{result}"
            );
            assert_eq!(
                result["previewFallback"]["error"], "unsupported_vue_component_preview",
                "{result}"
            );
            assert!(
                result["previewFallback"]["reason"]
                    .as_str()
                    .unwrap()
                    .contains("slots and child components"),
                "{result}"
            );
            assert!(result.get("previewMode").is_none(), "{result}");
            assert!(!fixture
                .0
                .join("node_modules/.impeccable-live/ab12cd34")
                .exists());
            assert!(!fixture
                .0
                .join("node_modules/.impeccable-live/__vue_runtime.js")
                .exists());
            if deferred {
                assert_eq!(fixture.source(), source);
                assert_eq!(result["sourceWritten"], false);
                assert!(result["wrapperBlock"].as_str().unwrap().contains(child));
                continue;
            }
            let wrapped = fixture.source();
            let marker = "<!-- Variants: insert below this line -->";
            assert!(wrapped.contains(marker), "{wrapped}");
            let chosen = markup.replace("class=\"card\"", "class=\"card chosen\"");
            fs::write(
                fixture.0.join("StatusCard.vue"),
                wrapped.replace(
                    marker,
                    &format!("{marker}\n<div data-impeccable-variant=\"1\">\n{chosen}\n</div>"),
                ),
            )
            .unwrap();
            let (code, accepted) = fixture.accept("1");
            assert_eq!(code, 0, "{accepted}");
            assert_eq!(accepted["handled"], true, "{accepted}");
            let accepted = fixture.source();
            assert!(accepted.contains("class=\"card chosen\""), "{accepted}");
            assert!(accepted.contains(child), "{accepted}");
            assert!(!accepted.contains("data-impeccable-"), "{accepted}");
            assert_eq!(
                accepted.split("<template>").next(),
                source.split("<template>").next()
            );
            assert_eq!(
                accepted.split("</template>").nth(1),
                source.split("</template>").nth(1)
            );
        }
    }
}

#[test]
fn review_vue_plain_selection_ignores_slots_outside_its_subtree() {
    if !compiler_configured() {
        return;
    }
    let source = SOURCE.replace(
        "</template>",
        "  <aside><slot name=\"header\" /></aside>\n</template>",
    );
    let fixture = Fixture::new(&source, &variant("scoped"));
    fs::remove_dir_all(fixture.0.join("node_modules/.impeccable-live/ab12cd34")).unwrap();
    let (code, result) = wrap(&fixture);
    assert_eq!(code, 0, "{result}");
    assert_eq!(result["previewMode"], "vue-component", "{result}");
    assert!(result.get("previewFallback").is_none(), "{result}");
    assert_eq!(fixture.source(), source);
}
