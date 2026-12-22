//! JS: lib/staleness.mjs (Tier 1)

use crate::artifact_schema::*;
use crate::context::{BriefSummary, Ctx, TargetCandidate};
use crate::jsp;
use crate::util::{exists, js_trim, mtime_ms, read_dir_entries, read_json, safe_read};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{Map, Value};

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Finding {
    pub id: String,
    pub artifact: String,
    pub path: Option<String>,
    pub severity: &'static str,
    pub summary: String,
    pub fix: String,
}

impl Finding {
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), Value::String(self.id.clone()));
        m.insert("artifact".into(), Value::String(self.artifact.clone()));
        m.insert("path".into(), self.path.clone().map(Value::String).unwrap_or(Value::Null));
        m.insert("severity".into(), Value::String(self.severity.to_string()));
        m.insert("summary".into(), Value::String(self.summary.clone()));
        m.insert("fix".into(), Value::String(self.fix.clone()));
        Value::Object(m)
    }
}

pub fn finding(id: &str, artifact: &str, path: Option<String>, severity: &'static str, summary: String, fix: String) -> Finding {
    Finding { id: id.to_string(), artifact: artifact.to_string(), path, severity, summary, fix }
}

const KNOWN_CONFIG_KEYS: [&str; 13] = [
    "hook",
    "detector",
    "updateCheck",
    "stalenessCheck",
    "projectRoots",
    "buildPath",
    "fingerprintScope",
    "polishAlign",
    "browser",
    "telemetry",
    "reports",
    "$schema",
    "version",
];
const BUILD_PATH_VALUES: [&str; 2] = ["comp", "code"];
const DIRECTION_WORK_PATHS: [&str; 2] = [".impeccable/surfaces", ".impeccable/mocks/decision"];
const KNOWN_DETECTOR_KEYS: [&str; 5] = ["ignoreRules", "ignoreFiles", "ignoreValues", "designSystem", "extensions"];

struct NativeEvidence {
    platform: &'static str,
    reason: &'static str,
}
const NATIVE_EVIDENCE_PATHS: [(&str, &str, &str); 5] = [
    ("pubspec.yaml", "adaptive", "a Flutter pubspec.yaml"),
    ("ios/Podfile", "ios", "an ios/Podfile"),
    ("android/build.gradle", "android", "an android/build.gradle"),
    ("android/build.gradle.kts", "android", "an android/build.gradle.kts"),
    ("ios/Runner.xcodeproj", "ios", "an ios/Runner.xcodeproj"),
];
const NATIVE_EVIDENCE_DEPENDENCIES: [(&str, &str, &str); 3] = [
    ("react-native", "adaptive", "a react-native dependency"),
    ("expo", "adaptive", "an expo dependency"),
    ("@react-native/metro-config", "adaptive", "a React Native metro config dependency"),
];

/// JS: designSidecarCandidatesFor(projectRoot, contextDir)
pub fn design_sidecar_candidates_for(project_root: &str, context_dir: Option<&str>) -> Vec<String> {
    let mut c = vec![jsp::join(&[project_root, ".impeccable", "design.json"]), jsp::join(&[project_root, "DESIGN.json"])];
    let ctx_legacy = jsp::join(&[context_dir.unwrap_or(project_root), "DESIGN.json"]);
    if !c.contains(&ctx_legacy) {
        c.push(ctx_legacy);
    }
    c
}

fn has_section(markdown: &str, heading: &str) -> bool {
    Regex::new(&format!(r"(?im)^##\s+{}\s*$", regex::escape(heading))).map(|r| r.is_match(markdown)).unwrap_or(false)
}

pub fn to_relative(file_path: Option<&str>, root: &str) -> Option<String> {
    let fp = file_path?;
    let rel = jsp::relative("/", root, fp);
    if !rel.is_empty() && !rel.starts_with("..") && !jsp::is_absolute(&rel) {
        Some(jsp::to_posix(&rel))
    } else {
        Some(fp.to_string())
    }
}

fn wrap_ticks(items: &[String]) -> String {
    items.iter().map(|k| format!("`{}`", k)).collect::<Vec<_>>().join(", ")
}

/// JS: checkProduct
pub fn check_product(product: Option<&str>, product_path: &str) -> Vec<Finding> {
    let Some(product) = product.filter(|p| !p.is_empty()) else { return vec![] };
    let mut out = Vec::new();
    for (heading, reason) in PRODUCT_DEPRECATED_SECTIONS {
        if !has_section(product, heading) {
            continue;
        }
        out.push(finding(
            &format!("product-deprecated-{}", heading.to_lowercase()),
            "PRODUCT.md",
            Some(product_path.to_string()),
            "mention",
            format!("PRODUCT.md still carries a `## {}` section. {}", heading, reason),
            format!(
                "Treat `## {}` as absent for every decision this session. Offer to delete the section; do not let its value influence the work either way.",
                heading
            ),
        ));
    }
    let stamped = read_product_schema_version(product);
    if stamped.is_none() && !PRODUCT_V4_SECTIONS.iter().any(|s| has_section(product, s)) {
        out.push(finding(
            "product-schema-legacy",
            "PRODUCT.md",
            Some(product_path.to_string()),
            "route",
            format!(
                "PRODUCT.md has no schema stamp and none of the sections the current record adds ({}), so it predates this version of the product record.",
                PRODUCT_V4_SECTIONS.join(", ")
            ),
            "Offer `init`, which preserves confirmed answers and fills the gaps by interview. Do not rewrite the file from inference.".to_string(),
        ));
    } else if let Some(v) = stamped {
        if v < PRODUCT_SCHEMA_VERSION {
            out.push(finding(
                "product-schema-outdated",
                "PRODUCT.md",
                Some(product_path.to_string()),
                "route",
                format!("PRODUCT.md is stamped product-schema {}; the current record is {}.", v, PRODUCT_SCHEMA_VERSION),
                "Offer `init` to bring the record current, preserving confirmed answers.".to_string(),
            ));
        }
    }
    out
}

/// Folders never searched for app markers: dependencies and build output.
const MARKER_SKIP_DIRS: [&str; 9] =
    ["node_modules", "Pods", "Carthage", "build", "DerivedData", "SourcePackages", ".build", "vendor", "dist"];

/// Where an app's project can sit: the root, each top-level folder, and one
/// more level under top-level folders whose name says ios, android or app
/// (`ios-app/Tivi/`, `android-app/app/`). Listings only, never a tree walk.
fn marker_dirs(dir: &str) -> Vec<String> {
    let mut dirs = vec![dir.to_string()];
    let Some(entries) = read_dir_entries(dir) else { return dirs };
    for e in entries.iter().filter(|e| e.is_dir && !e.name.starts_with('.') && !MARKER_SKIP_DIRS.contains(&e.name.as_str())) {
        if e.name.ends_with(".xcodeproj") || e.name.ends_with(".xcworkspace") {
            continue;
        }
        let child = jsp::join(&[dir, &e.name]);
        let lower = e.name.to_lowercase();
        if lower.contains("ios") || lower.contains("android") || lower.contains("app") {
            if let Some(grand) = read_dir_entries(&child) {
                for g in grand.iter().filter(|g| g.is_dir && !g.name.starts_with('.') && !g.name.ends_with(".xcodeproj")) {
                    dirs.push(jsp::join(&[&child, &g.name]));
                }
            }
        }
        dirs.push(child);
    }
    dirs
}

/// XcodeGen's `project.yml` targets iOS when it names the platform or an iOS
/// deployment target (generated projects often don't commit `project.pbxproj`).
static XCODEGEN_IOS_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?m)^\s*(platform:\s*\[?\s*iOS\b|iOS:\s*['"]?\d)"#).unwrap());

/// An Xcode project that builds for iPhone or iPad. A macOS-only project is
/// not iOS, so the project file has to say so.
fn has_ios_xcode_project(dirs: &[String]) -> bool {
    dirs.iter().any(|base| {
        safe_read(&jsp::join(&[base, "project.yml"])).is_some_and(|y| XCODEGEN_IOS_RE.is_match(&y))
            || read_dir_entries(base).is_some_and(|entries| {
                entries.iter().any(|e| {
                    e.is_dir
                        && e.name.ends_with(".xcodeproj")
                        && safe_read(&jsp::join(&[base, &e.name, "project.pbxproj"])).is_some_and(|pbx| {
                            pbx.contains("SDKROOT = iphoneos")
                                || pbx.contains("iphoneos iphonesimulator")
                                || pbx.contains("IPHONEOS_DEPLOYMENT_TARGET")
                        })
                })
            })
    })
}

/// An Android app module: a manifest that declares an activity is an app with
/// screens (a library module's manifest usually declares none).
fn has_android_app_manifest(dirs: &[String]) -> bool {
    dirs.iter().any(|base| {
        safe_read(&jsp::join(&[base, "src/main/AndroidManifest.xml"])).is_some_and(|m| m.contains("<activity"))
    })
}

/// Native project markers in `dir`: the files and package.json dependencies
/// that say a codebase is native.
fn native_evidence_at(dir: &str) -> Vec<NativeEvidence> {
    let mut evidence: Vec<NativeEvidence> = Vec::new();
    for (rel, platform, reason) in NATIVE_EVIDENCE_PATHS {
        let path = jsp::join(&[dir, rel]);
        // Every Dart package has a pubspec.yaml; only a Flutter one is an app with screens.
        let present = if rel == "pubspec.yaml" {
            safe_read(&path).is_some_and(|body| crate::context::is_flutter_pubspec(&body))
        } else {
            exists(&path)
        };
        if present {
            evidence.push(NativeEvidence { platform, reason });
        }
    }
    let dirs = marker_dirs(dir);
    if !evidence.iter().any(|e| e.platform == "ios") && has_ios_xcode_project(&dirs) {
        evidence.push(NativeEvidence { platform: "ios", reason: "an Xcode project that builds for iOS" });
    }
    if !evidence.iter().any(|e| e.platform == "android") && has_android_app_manifest(&dirs) {
        evidence.push(NativeEvidence { platform: "android", reason: "an Android app manifest" });
    }
    if let Some(pkg) = read_json(&jsp::join(&[dir, "package.json"])) {
        // JS: { ...pkg.dependencies, ...pkg.devDependencies } then deps[name] truthy
        let dep_truthy = |name: &str| -> bool {
            let mut v: Option<&Value> = None;
            if let Some(d) = pkg.get("dependencies").and_then(|d| d.as_object()) {
                if let Some(x) = d.get(name) {
                    v = Some(x);
                }
            }
            if let Some(d) = pkg.get("devDependencies").and_then(|d| d.as_object()) {
                if let Some(x) = d.get(name) {
                    v = Some(x);
                }
            }
            match v {
                None => false,
                Some(x) => js_truthy(x),
            }
        };
        if pkg.is_object() || pkg.is_array() || (!pkg.is_null() && js_truthy(&pkg)) {
            for (name, platform, reason) in NATIVE_EVIDENCE_DEPENDENCIES {
                if dep_truthy(name) {
                    evidence.push(NativeEvidence { platform, reason });
                }
            }
        }
    }
    evidence
}

/// Whether `dir` carries native project markers, counting a native peer
/// dependency, which a React Native component package declares (#1644).
pub(crate) fn has_native_evidence(dir: &str) -> bool {
    !native_evidence_at(dir).is_empty()
        || read_json(&jsp::join(&[dir, "package.json"])).is_some_and(|pkg| {
            NATIVE_EVIDENCE_DEPENDENCIES.iter().any(|(name, _, _)| pkg.get("peerDependencies").and_then(|d| d.get(name)).is_some())
        })
}

/// The native platform `dir`'s project markers point to, and the markers
/// themselves (for the line that says why). `None` when there are none.
pub fn infer_native_platform(dir: &str) -> Option<(&'static str, Vec<&'static str>)> {
    if dir.is_empty() {
        return None;
    }
    // A hybrid web app (Capacitor, Ionic, Cordova) carries the same android/
    // and ios/ folders, but its screens are web: a web UI dependency without
    // React Native or Expo keeps the project web.
    if let Some(pkg) = read_json(&jsp::join(&[dir, "package.json"])) {
        let has_dep = |name: &str| {
            ["dependencies", "devDependencies"]
                .iter()
                .any(|f| pkg.get(*f).and_then(|d| d.get(name)).is_some_and(js_truthy))
        };
        if !has_dep("react-native") && !has_dep("expo") && crate::context::has_ui_dependency(&pkg) {
            return None;
        }
    }
    let evidence = native_evidence_at(dir);
    let first = evidence.first()?.platform;
    let mixed = evidence.iter().any(|e| e.platform != first);
    let platform = if mixed || first == "adaptive" { "adaptive" } else { first };
    Some((platform, evidence.iter().map(|e| e.reason).collect()))
}

/// JS: checkNativePlatformEvidence. With no `## Platform` the platform is
/// inferred from the markers, so only a declared `web`, or a value this
/// version doesn't recognize, can disagree with them.
pub fn check_native_platform_evidence(
    project_root: &str,
    platform: Option<&str>,
    product: Option<&str>,
    product_path: Option<&str>,
) -> Vec<Finding> {
    let unrecognized = match platform {
        Some(_) => None,
        None => crate::context::extract_section_value(product, "Platform").filter(|raw| !raw.trim().is_empty()),
    };
    if platform != Some("web") && unrecognized.is_none() {
        return vec![];
    }
    let inferred = infer_native_platform(project_root);
    let (summary, suggested) = match (&unrecognized, &inferred) {
        (Some(raw), Some((suggested, reasons))) => (
            format!(
                "PRODUCT.md's `## Platform` is `{}`, which isn't a platform value, so the project is treated as `{}` from its markers ({}).",
                raw.trim(),
                suggested,
                reasons.join(" and ")
            ),
            *suggested,
        ),
        // An unrecognized value is worth saying even with no native markers.
        (Some(raw), None) => (
            format!(
                "PRODUCT.md's `## Platform` is `{}`, which isn't a platform value, so the project is treated as `web`.",
                raw.trim()
            ),
            "web",
        ),
        (None, Some((suggested, reasons))) => (
            format!(
                "PRODUCT.md declares `## Platform: web`, but the project carries {}. Web guidance is being applied to a native codebase, and the iOS and Android references never load.",
                reasons.join(" and ")
            ),
            *suggested,
        ),
        (None, None) => return vec![],
    };
    vec![finding(
        "platform-native-evidence",
        "PRODUCT.md",
        product_path.map(|s| s.to_string()),
        "mention",
        summary,
        if suggested == "web" {
            "Ask the user which design language the app renders (`web`, `ios`, `android`, or `adaptive`) and write that value.".to_string()
        } else {
            format!(
                "Ask the user whether `## Platform` should be `{}`. If it should, write the value and load the matching native reference before designing.",
                suggested
            )
        },
    )]
}

pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS: checkDesignSidecar
pub fn check_design_sidecar(
    design_path: Option<&str>,
    design_source: Option<&[u8]>,
    sidecar_candidates: &[String],
    project_root: &str,
) -> Vec<Finding> {
    let mut out = Vec::new();
    let canonical = sidecar_candidates.first();
    let Some(present) = sidecar_candidates.iter().find(|c| exists(c)) else { return out };
    let rel_present = to_relative(Some(present), project_root).unwrap();
    if let Some(canon) = canonical {
        if jsp::resolve(present, &[]) != jsp::resolve(canon, &[]) {
            out.push(finding(
                "design-sidecar-legacy-path",
                "design.json",
                Some(rel_present.clone()),
                "auto",
                format!("The design sidecar sits at {}, a location kept only for backward compatibility.", rel_present),
                format!(
                    "Move it to {} the next time the sidecar is written. No user decision is needed.",
                    to_relative(Some(canon), project_root).unwrap()
                ),
            ));
        }
    }
    let sidecar = read_json(present);
    let schema_version = read_sidecar_schema_version(sidecar.as_ref());
    if let Some(sc) = &sidecar {
        if js_truthy(sc) && (schema_version.is_none() || schema_version.unwrap() < DESIGN_SIDECAR_SCHEMA_VERSION) {
            out.push(finding(
                "design-sidecar-schema-outdated",
                "design.json",
                Some(rel_present.clone()),
                "route",
                format!(
                    "{} is schemaVersion {}; the current sidecar is {}. Token primitives moved to the DESIGN.md frontmatter, so the old shape carries values that are now read from two places.",
                    rel_present,
                    schema_version.map(|v| v.to_string()).unwrap_or_else(|| "unset".to_string()),
                    DESIGN_SIDECAR_SCHEMA_VERSION
                ),
                "Offer `document` to regenerate the sidecar. It reads the existing DESIGN.md, so no interview is needed.".to_string(),
            ));
        }
    }
    if let Some(dp) = design_path {
        // Reuse the DESIGN.md bytes already loaded by boot/doctor without
        // reopening the file, and avoid hashing for legacy unstamped sidecars.
        let verified = sidecar
            .as_ref()
            .and_then(|s| s.get("designMdFingerprint"))
            .and_then(|stamp| {
                design_source
                    .and_then(|bytes| crate::design_sidecar::matches_source(Some(stamp), bytes))
            });
        match verified {
            Some(true) => {}
            Some(false) => out.push(finding(
                "design-sidecar-stale",
                "design.json",
                Some(rel_present.clone()),
                "mention",
                format!(
                    "DESIGN.md content differs from the fingerprint recorded in {}, so the sidecar's ramps, shadows, motion tokens, and component snippets may contradict it.",
                    rel_present
                ),
                "Offer `document` to refresh the sidecar, preserving DESIGN.md.".to_string(),
            )),
            None => {
                let dm = mtime_ms(dp);
                let sm = mtime_ms(present);
                if let (Some(d), Some(s)) = (dm, sm) {
                    if d > s {
                        out.push(finding(
                            "design-sidecar-stale",
                            "design.json",
                            Some(rel_present.clone()),
                            "mention",
                            format!(
                                "DESIGN.md was edited after {} was generated, so the sidecar's ramps, shadows, motion tokens, and component snippets may contradict it.",
                                rel_present
                            ),
                            "Offer `document` to refresh the sidecar, preserving DESIGN.md.".to_string(),
                        ));
                    }
                }
            }
        }
    }
    out
}

pub fn unique_roots(a: &str, b: Option<&str>) -> Vec<String> {
    let mut roots = vec![jsp::resolve(a, &[])];
    if let Some(b) = b {
        if !b.is_empty() {
            let r = jsp::resolve(b, &[]);
            if !roots.contains(&r) {
                roots.push(r);
            }
        }
    }
    roots
}

/// JS: checkConfig
pub fn check_config(project_root: &str, repo_root: Option<&str>) -> Vec<Finding> {
    let mut out = Vec::new();
    for root in unique_roots(project_root, repo_root) {
        for name in ["config.json", "config.local.json"] {
            let fp = jsp::join(&[&root, ".impeccable", name]);
            let Some(raw) = read_json(&fp) else { continue };
            let Some(obj) = raw.as_object() else { continue };
            let rel = to_relative(Some(&fp), if project_root.is_empty() { &root } else { project_root }).unwrap();
            let unknown: Vec<String> = obj.keys().filter(|k| !KNOWN_CONFIG_KEYS.contains(&k.as_str())).cloned().collect();
            if !unknown.is_empty() {
                out.push(finding(
                    "config-unknown-keys",
                    "config.json",
                    Some(rel.clone()),
                    "mention",
                    format!(
                        "{} has top-level key(s) nothing reads: {}. Recognized keys are {}.",
                        rel,
                        wrap_ticks(&unknown),
                        wrap_ticks(&KNOWN_CONFIG_KEYS.iter().map(|s| s.to_string()).collect::<Vec<_>>())
                    ),
                    "Report the exact keys to the user. A near-miss of a real key is a setting that has never applied.".to_string(),
                ));
            }
            if let Some(bp) = obj.get("buildPath") {
                let ok = bp.as_str().map(|s| BUILD_PATH_VALUES.contains(&s)).unwrap_or(false);
                if !ok {
                    out.push(finding(
                        "config-invalid-build-path",
                        "config.json",
                        Some(rel.clone()),
                        "mention",
                        format!(
                            "{} sets `buildPath` to {}, which nothing reads. The values are {}.",
                            rel,
                            js_json_stringify(bp),
                            BUILD_PATH_VALUES.iter().map(|v| format!("`{}`", v)).collect::<Vec<_>>().join(" and ")
                        ),
                        "Report the value. An unread `buildPath` does not fall back to the other path; it falls back to the default, so a project meaning `code` has been building comp-led.".to_string(),
                    ));
                }
            }
            if let Some(det) = obj.get("detector").and_then(|d| d.as_object()) {
                let unknown_d: Vec<String> = det.keys().filter(|k| !KNOWN_DETECTOR_KEYS.contains(&k.as_str())).cloned().collect();
                if !unknown_d.is_empty() {
                    out.push(finding(
                        "config-unknown-detector-keys",
                        "config.json",
                        Some(rel.clone()),
                        "mention",
                        format!(
                            "{} has `detector` key(s) nothing reads: {}. Recognized keys are {}.",
                            rel,
                            wrap_ticks(&unknown_d),
                            wrap_ticks(&KNOWN_DETECTOR_KEYS.iter().map(|s| s.to_string()).collect::<Vec<_>>())
                        ),
                        "Report the exact keys. `ignoreRule` for `ignoreRules` is the common one, and it silences nothing.".to_string(),
                    ));
                }
            }
        }
    }
    out
}

/// `JSON.stringify(v)` for a single value (undefined -> "undefined" never occurs here since key present).
pub fn js_json_stringify(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

/// JS: checkBuildPathUnset
pub fn check_build_path_unset(project_root: &str, repo_root: Option<&str>, product: Option<&str>) -> Vec<Finding> {
    if project_root.is_empty() || !product.map(|p| !p.is_empty()).unwrap_or(false) {
        return vec![];
    }
    for root in unique_roots(project_root, repo_root) {
        for name in ["config.json", "config.local.json"] {
            if let Some(raw) = read_json(&jsp::join(&[&root, ".impeccable", name])) {
                if js_truthy(&raw) && raw.as_object().map(|o| o.contains_key("buildPath")).unwrap_or(false) {
                    return vec![];
                }
            }
        }
    }
    let evidence: Vec<&str> = DIRECTION_WORK_PATHS.iter().copied().filter(|rel| exists(&jsp::join(&[project_root, rel]))).collect();
    if evidence.is_empty() {
        return vec![];
    }
    vec![finding(
        "config-build-path-unset",
        "config.json",
        Some(".impeccable/config.json".to_string()),
        "mention",
        "This project has run visual direction work but records no `buildPath`, so Persuade and Experience rounds take the comp-first default without anyone having chosen it.".to_string(),
        "Only when image generation exists in your tool surface, offer the choice once, saying it covers landing pages and showcase surfaces (app screens and documents build code-first either way): **comp-first** (an image sets the bar before any code; bolder composition, slower) or **code-first** (build directly; ambition carried by the direction contract; leaner, faster). Write the answer to `.impeccable/config.json` as `\"buildPath\": \"comp\"` or `\"buildPath\": \"code\"`, merging with the keys already there. Without image generation there is no choice to record: stay silent.".to_string(),
    )]
}

/// JS: checkSurfaceBriefs
pub fn check_surface_briefs(candidates: &[BriefSummary], project_root: &str) -> Vec<Finding> {
    if project_root.is_empty() {
        return vec![];
    }
    let mut orphaned: Vec<&BriefSummary> = Vec::new();
    for b in candidates {
        let Some(t) = b.primary_target.as_deref() else { continue };
        if t.is_empty() {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") || t.starts_with("route:") {
            continue;
        }
        if !exists(&jsp::join(&[project_root, t])) {
            orphaned.push(b);
        }
    }
    if orphaned.is_empty() {
        return vec![];
    }
    let paths: Vec<String> = orphaned.iter().map(|b| b.path.clone()).filter(|p| !p.is_empty()).collect();
    vec![finding(
        "surface-brief-orphaned",
        "surface brief",
        if paths.is_empty() { None } else { Some(paths.join(", ")) },
        "mention",
        format!(
            "{} persisted surface brief(s) name a primary target that no longer exists: {}.",
            orphaned.len(),
            orphaned
                .iter()
                .map(|b| format!("{} → {}", b.path, b.primary_target.as_deref().unwrap_or("")))
                .collect::<Vec<_>>()
                .join("; ")
        ),
        "Ask whether the surface moved (repoint the brief) or was removed (delete the brief). Until then the brief is authority for a file that is gone.".to_string(),
    )]
}

/// JS: checkProjectRoots
pub fn check_project_roots(patterns: &[String], candidates_len: usize) -> Vec<Finding> {
    let positive: Vec<&String> = patterns.iter().filter(|p| !p.is_empty() && !js_trim(p).starts_with('!')).collect();
    if positive.is_empty() || candidates_len > 0 {
        return vec![];
    }
    vec![finding(
        "config-project-roots-match-nothing",
        "config.json",
        Some(".impeccable/config.json".to_string()),
        "mention",
        format!(
            "`projectRoots` declares {}, but no directory matches any of them, so the repo root is being treated as the active project.",
            positive.iter().map(|p| format!("`{}`", p)).collect::<Vec<_>>().join(", ")
        ),
        "Report the patterns and ask which directories they should name. A renamed workspace folder is the usual cause.".to_string(),
    )]
}

pub struct BootExtras {
    pub abs_design_path: Option<String>,
    pub sidecar_candidates: Vec<String>,
    pub project_root_patterns: Option<Vec<String>>,
    pub target_candidates: Vec<TargetCandidate>,
}

/// JS: collectBootFindingGroups(ctx, extras) — the boot artifact checks
/// grouped by artifact, so deeper reports (doctor) can interleave their own
/// checks without rebuilding this policy (upstream 80997663).
pub struct BootFindingGroups {
    pub product: Vec<Finding>,
    pub native_platform: Vec<Finding>,
    pub design_sidecar: Vec<Finding>,
    /// Files DESIGN.md names that are gone (staleness_deep.rs `check_design_dead_paths`): existence checks only.
    pub design_drift: Vec<Finding>,
    pub config: Vec<Finding>,
    pub build_path: Vec<Finding>,
    pub surface_briefs: Vec<Finding>,
    pub project_roots: Vec<Finding>,
}

pub fn collect_boot_finding_groups(ctx: &Ctx, cwd: &str, extras: &BootExtras) -> BootFindingGroups {
    let project_root = if ctx.project_root.is_empty() { cwd.to_string() } else { ctx.project_root.clone() };
    BootFindingGroups {
        product: check_product(ctx.product.as_deref(), ctx.product_path.as_deref().unwrap_or("PRODUCT.md")),
        // Only checked once a PRODUCT.md exists. Without one the boot already
        // emits NO_PRODUCT_MD and routes into init, which asks for the
        // platform directly; a second signal saying the same thing is noise.
        native_platform: if ctx.product.as_deref().map(|p| !p.is_empty()).unwrap_or(false) {
            check_native_platform_evidence(
                &project_root,
                ctx.declared_platform.as_deref(),
                ctx.product.as_deref(),
                ctx.product_path.as_deref(),
            )
        } else {
            Vec::new()
        },
        design_sidecar: check_design_sidecar(
            extras.abs_design_path.as_deref(),
            ctx.design_bytes.as_deref(),
            &extras.sidecar_candidates,
            &project_root,
        ),
        design_drift: crate::staleness_deep::check_design_dead_paths(ctx.design.as_deref(), extras.abs_design_path.as_deref(), &project_root, Some(&ctx.repo_root)),
        config: check_config(&project_root, Some(&ctx.repo_root)),
        build_path: check_build_path_unset(&project_root, Some(&ctx.repo_root), ctx.product.as_deref()),
        surface_briefs: check_surface_briefs(&ctx.surface_brief_candidates, &project_root),
        project_roots: match &extras.project_root_patterns {
            Some(patterns) => check_project_roots(patterns, extras.target_candidates.len()),
            None => Vec::new(),
        },
    }
}

/// JS: collectBootFindings(ctx, extras)
pub fn collect_boot_findings(ctx: &Ctx, cwd: &str, extras: &BootExtras) -> Vec<Finding> {
    let groups = collect_boot_finding_groups(ctx, cwd, extras);
    let mut out = Vec::new();
    out.extend(groups.product);
    out.extend(groups.native_platform);
    out.extend(groups.design_sidecar);
    out.extend(groups.design_drift);
    out.extend(groups.config);
    out.extend(groups.build_path);
    out.extend(groups.surface_briefs);
    out.extend(groups.project_roots);
    out
}

pub static _UNUSED: Lazy<()> = Lazy::new(|| ());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_config_recognizes_fingerprint_scope_and_still_flags_unknown_keys() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-staleness-cfg-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_dir = dir.join(".impeccable");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::write(
            cfg_dir.join("config.json"),
            r#"{"fingerprintScope":"site"}"#,
        )
        .unwrap();
        let root = dir.to_string_lossy().into_owned();
        let ok = check_config(&root, None);
        assert!(
            ok.is_empty(),
            "fingerprintScope must not trigger config-unknown-keys: {ok:?}"
        );

        std::fs::write(
            cfg_dir.join("config.json"),
            r#"{"fingerprintScope":"site","notARealKey":true}"#,
        )
        .unwrap();
        let bad = check_config(&root, None);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert_eq!(bad[0].id, "config-unknown-keys");
        assert!(bad[0].summary.contains("`notARealKey`"), "{}", bad[0].summary);
        assert!(bad[0].summary.contains("`fingerprintScope`"), "{}", bad[0].summary);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
