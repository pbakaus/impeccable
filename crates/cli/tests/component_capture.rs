//! Offline native integration: actual browser pixels and declared dependency failures.
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Fixture {
    root: PathBuf,
    project: PathBuf,
    store: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "component-native-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let project = root.join("project");
        let store = root.join("store");
        fs::create_dir_all(&project).unwrap();
        let png = impeccable_comp::png_io::encode_png(
            &impeccable_comp::raster::create_image(100, 100, [25, 90, 65, 180]),
            &[],
        )
        .unwrap();
        fs::write(project.join("art.png"), &png).unwrap();
        fs::write(project.join("comp.png"), &png).unwrap();
        fs::write(project.join("component.html"),"<!doctype html><link rel='stylesheet' href='component.css'><body><button>Book</button><svg width='30' height='30'><circle cx='15' cy='15' r='12' fill='orange'/></svg><img src='art.png' width='24' height='24'></body>").unwrap();
        fs::write(
            project.join("component.css"),
            "body{margin:0;background:#faf5ec}button{color:green}",
        )
        .unwrap();
        Self {
            root,
            project,
            store,
        }
    }
    fn manifest(&self) -> Value {
        json!({"schemaVersion":1,"id":"components","title":"Capture fixture","comp":{"path":"comp.png","width":100,"height":100},"components":[{"id":"art","name":"Cutout","medium":"Raster","note":"PNG","box":{"x":0,"y":0,"w":1,"h":1},"preview":{"kind":"image","path":"art.png"},"dependencies":[]},{"id":"code","name":"Code","medium":"HTML/CSS/SVG","note":"Actual code","box":{"x":0,"y":0,"w":1,"h":1},"preview":{"kind":"page","path":"component.html"},"dependencies":["component.css","art.png"]}]})
    }
    fn capture(&self, input: &Value) -> Output {
        fs::write(
            self.project.join("review.json"),
            serde_json::to_vec(input).unwrap(),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_impeccable"))
            .current_dir(&self.project)
            .args([
                "component-review",
                "capture",
                "--manifest",
                "review.json",
                "--store",
            ])
            .arg(&self.store)
            .output()
            .unwrap()
    }
    fn state(&self, output: &Output) -> Value {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        serde_json::from_slice(
            &fs::read(
                self.store
                    .join(reply["session"].as_str().unwrap())
                    .join("current.json"),
            )
            .unwrap(),
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
fn captures_code_and_png_with_real_pixels_and_rejects_missing_inputs_without_replacing_review() {
    let f = Fixture::new();
    let input = f.manifest();
    let state = f.state(&f.capture(&input));
    assert_eq!(state["capture"]["schema"], "native-component-previews-v1");
    let proof = &state["capture"]["components"][1]["views"]["preview"];
    assert_eq!(proof["semanticControls"], 1);
    assert_eq!(proof["svgElements"], 1);
    assert_eq!(proof["rasterElements"], 1);
    assert!(proof["observedDependencies"]["component.css"].is_string());
    assert_eq!(state["packet"]["components"][1]["preview"]["kind"], "image");
    assert_eq!(
        state["packet"]["components"][1]["preview"]["sourceKind"],
        "page"
    );
    let view = state["packet"]["components"][1]["preview"]["url"]
        .as_str()
        .unwrap();
    let path = view.splitn(4, '/').nth(3).unwrap();
    assert!(path.starts_with("_review_captures/"));
    assert!(state["sources"].get(path).is_none());
    let repeated = f.state(&f.capture(&input));
    assert_eq!(state["packet"]["revision"], repeated["packet"]["revision"]);
    let mut missing = input.clone();
    missing["components"][1]["dependencies"] = json!(["art.png"]);
    let output = f.capture(&missing);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("component.css"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let id = fs::read_dir(&f.store)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let after: Value = serde_json::from_slice(&fs::read(id.join("current.json")).unwrap()).unwrap();
    assert_eq!(state, after);
    fs::write(f.project.join("component.html"),"<!doctype html><script>document.body.innerHTML='different'</script><button>Fallback</button>").unwrap();
    let script = f.capture(&input);
    assert!(!script.status.success());
    assert!(String::from_utf8_lossy(&script.stderr).contains("static HTML/CSS/SVG"));
}

#[test]
fn local_only_font_face_fallbacks_pass_while_url_font_failures_still_fail() {
    let f = Fixture::new();
    let font_bytes = include_bytes!("../../../ui/component-review/fonts/albertsans.ttf");
    fs::write(f.project.join("albertsans.ttf"), font_bytes).unwrap();
    fs::write(f.project.join("broken.woff2"), b"not a valid font").unwrap();

    // Helper manifest targeting component.html with specified dependencies.
    let manifest_with = |deps: Vec<&str>| {
        json!({
            "schemaVersion": 1,
            "id": "components",
            "title": "Font fallback fixture",
            "comp": { "path": "comp.png", "width": 100, "height": 100 },
            "components": [{
                "id": "code",
                "name": "Code",
                "medium": "HTML/CSS/SVG",
                "note": "Font test",
                "box": { "x": 0, "y": 0, "w": 1, "h": 1 },
                "preview": { "kind": "page", "path": "component.html" },
                "dependencies": deps,
            }]
        })
    };

    // 1. local()-only Astro-style metric fallback (also via @import) passes even when
    // Chromium marks the fallback face status === 'error' (unicode-range forces fallback on U+03A9).
    fs::write(
        f.project.join("fallback.css"),
        r#"@font-face {
  font-family: "Alegreya fallback: Missing Host Font";
  src: local("ImpeccableNonexistentHostFont 99999"), local("ImpeccableNonexistentHostFont2");
  font-display: swap;
  font-weight: 400 500;
  font-style: normal;
  size-adjust: 100.9231%;
}"#,
    )
    .unwrap();
    fs::write(
        f.project.join("component.html"),
        r#"<!doctype html>
<style>
@import url("fallback.css");
@font-face {
  font-family: "PrimaryWebFont";
  src: url("albertsans.ttf");
  unicode-range: U+0020-007E;
}
body { margin: 0; font-family: "PrimaryWebFont", "Alegreya fallback: Missing Host Font", sans-serif; }
</style>
<body><p>A&#x03A9;</p></body>"#,
    )
    .unwrap();
    let ok = f.capture(&manifest_with(vec!["fallback.css", "albertsans.ttf"]));
    assert!(
        ok.status.success(),
        "local()-only fallback face should pass: {}",
        String::from_utf8_lossy(&ok.stderr)
    );

    // 2. local() combined with a broken url() must still fail.
    fs::write(
        f.project.join("component.html"),
        r#"<!doctype html>
<style>
@font-face {
  font-family: "PrimaryWebFont";
  src: url("albertsans.ttf");
  unicode-range: U+0020-007E;
}
@font-face {
  font-family: "MixedFallback";
  src: local("ImpeccableNonexistentHostFont 99999"), url("broken.woff2") format("woff2");
}
body { margin: 0; font-family: "PrimaryWebFont", "MixedFallback", sans-serif; }
</style>
<body><p>A&#x03A9;</p></body>"#,
    )
    .unwrap();
    let mixed = f.capture(&manifest_with(vec!["albertsans.ttf", "broken.woff2"]));
    assert!(!mixed.status.success(), "local() + broken url() must fail");
    assert!(
        String::from_utf8_lossy(&mixed.stderr).contains("A component font failed to load."),
        "{}",
        String::from_utf8_lossy(&mixed.stderr)
    );

    // 3. Broken url()-only face must still fail.
    fs::write(
        f.project.join("component.html"),
        r#"<!doctype html>
<style>
@font-face {
  font-family: "PrimaryWebFont";
  src: url("albertsans.ttf");
  unicode-range: U+0020-007E;
}
@font-face {
  font-family: "BrokenUrlFont";
  src: url("broken.woff2") format("woff2");
}
body { margin: 0; font-family: "PrimaryWebFont", "BrokenUrlFont", sans-serif; }
</style>
<body><p>A&#x03A9;</p></body>"#,
    )
    .unwrap();
    let broken = f.capture(&manifest_with(vec!["albertsans.ttf", "broken.woff2"]));
    assert!(!broken.status.success(), "broken url() face must fail");
    assert!(
        String::from_utf8_lossy(&broken.stderr).contains("A component font failed to load."),
        "{}",
        String::from_utf8_lossy(&broken.stderr)
    );

    // 4. Script-created URL-backed FontFace colliding with a local()-only CSS fallback
    // on an assembled page must still fail (never blessed by the CSS rule).
    fs::write(
        f.project.join("add-font.js"),
        r#"const f = new FontFace("Alegreya fallback: Missing Host Font", 'url("broken.woff2")', { weight: "400 500", style: "normal" });
document.fonts.add(f);
f.load().catch(() => {});"#,
    )
    .unwrap();
    fs::write(
        f.project.join("component.html"),
        r#"<!doctype html>
<style>
@import url("fallback.css");
@font-face {
  font-family: "PrimaryWebFont";
  src: url("albertsans.ttf");
  unicode-range: U+0020-007E;
}
body { margin: 0; font-family: "PrimaryWebFont", "Alegreya fallback: Missing Host Font", sans-serif; }
</style>
<body><p>A&#x03A9;</p><script src="add-font.js"></script></body>"#,
    )
    .unwrap();
    let assembled_manifest = json!({
        "schemaVersion": 2,
        "id": "hero",
        "stage": "hero",
        "title": "Script font fallback fixture",
        "comp": { "path": "comp.png", "width": 100, "height": 100 },
        "components": [{
            "id": "hero",
            "name": "Hero",
            "medium": "HTML/CSS/SVG",
            "note": "Assembled script font test",
            "box": { "x": 0, "y": 0, "w": 1, "h": 1 },
            "preview": { "kind": "page", "path": "component.html" },
            "dependencies": ["fallback.css", "albertsans.ttf", "broken.woff2", "add-font.js"],
        }]
    });
    let scripted = f.capture(&assembled_manifest);
    assert!(
        !scripted.status.success(),
        "script-added broken FontFace colliding with local()-only CSS rule must fail"
    );
    assert!(
        String::from_utf8_lossy(&scripted.stderr).contains("A component font failed to load."),
        "{}",
        String::from_utf8_lossy(&scripted.stderr)
    );
}
