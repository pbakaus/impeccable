//! DeepSeek Harness: its home dir and the design-hook plugin a profile loads
//! (#1663). DSH has no hook manifest; hooks are in-process Cordis plugins, and
//! the Impeccable one ships inside the skill as `dsh-plugin`. A plugin does
//! nothing until the user adds it once from Plugins, which writes the profile's
//! bundle list, so the plugin copy on disk says nothing about coverage. The
//! profile is the authority here.

use crate::jsp;
use crate::util::Env;

pub const PLUGIN_NAME: &str = "impeccable-design-hook";
/// The bundle's directory name inside the skill payload.
pub const PLUGIN_DIR_NAME: &str = "dsh-plugin";

/// JS: dshHome(home): honor $DSH_HOME only when it sits under `home`
/// (resolved against cwd like `path.resolve`).
pub fn dsh_home(env: &Env, cwd: &str, home: &str) -> String {
    if let Some(env_home) = env.get("DSH_HOME").filter(|v| !v.is_empty()) {
        let resolved_env = jsp::resolve(cwd, &[env_home]);
        let resolved_home = jsp::resolve(cwd, &[home]);
        if resolved_env == resolved_home || resolved_env.starts_with(&format!("{resolved_home}{}", jsp::SEP)) {
            return resolved_env;
        }
    }
    jsp::join(&[home, ".dsh"])
}

/// `<dsh home>/profiles`
pub fn profiles_dir(dsh_home: &str) -> String {
    jsp::join(&[dsh_home, "profiles"])
}

/// A profile loads this plugin: its `package.json` lists the bundle under
/// `dsh.profile.bundles` (or as a dependency), or its patch layer inserts the
/// plugin by name or id. A profile this scan cannot read counts as not
/// enabled, so the manual detector fallback keeps firing.
pub fn plugin_enabled(dsh_home: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(profiles_dir(dsh_home)) else {
        return false;
    };
    let mut dirs: Vec<String> = entries
        .flatten()
        .map(|e| e.path().to_string_lossy().into_owned())
        .filter(|p| std::path::Path::new(p).is_dir())
        .collect();
    dirs.sort();
    dirs.iter().any(|dir| profile_loads_plugin(dir))
}

fn profile_loads_plugin(dir: &str) -> bool {
    // The patch layer is applied after the bundle list, so an entry that
    // switches the plugin off wins over a profile that lists it.
    if let Some(enabled) = patch_layer_state(dir) {
        return enabled;
    }
    if let Some(pkg) = std::fs::read_to_string(jsp::join(&[dir, "package.json"]))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    {
        // A local directory install records `link:<dir>`, and the alias DSH
        // derives for it can be renamed, so the linked bundle's own manifest
        // decides as well.
        if json_names_plugin(&pkg) || json_links_plugin(&pkg, dir) {
            return true;
        }
    }
    // The resolved profile config is the other place an install lands: loader
    // entries name the package. Not a YAML parser; it reads the shape DSH
    // writes.
    std::fs::read_to_string(jsp::join(&[dir, "cordis.yml"]))
        .ok()
        .is_some_and(|raw| yaml_names_plugin(&raw))
}

/// When the patch layer names the plugin, its last such entry decides whether
/// the bundle runs: the layer is applied in order, and a disable lands there.
fn patch_layer_state(dir: &str) -> Option<bool> {
    let raw = std::fs::read_to_string(jsp::join(&[dir, "cordis.patch.yml"])).ok()?;
    let lines: Vec<&str> = raw.lines().collect();
    let mut state = None;
    for (at, line) in lines.iter().enumerate() {
        if line_names_plugin(line) {
            state = Some(!entry_disabled(&lines, at));
        }
    }
    state
}

/// Whether any string in the profile package names the plugin, as a bundle id
/// (`impeccable-design-hook`), a package spec, or a path to the bundle dir.
fn json_names_plugin(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(s) => names_plugin(s),
        serde_json::Value::Array(items) => items.iter().any(json_names_plugin),
        serde_json::Value::Object(map) => map.values().any(json_names_plugin),
        _ => false,
    }
}

/// A `link:` or `file:` dependency whose bundle manifest names the plugin,
/// whatever directory the user pointed it at. A `~` path cannot be resolved
/// here, and the plain string check above already covers the usual one.
fn json_links_plugin(pkg: &serde_json::Value, profile_dir: &str) -> bool {
    ["dependencies", "devDependencies"].iter().any(|section| {
        pkg.get(section)
            .and_then(serde_json::Value::as_object)
            .is_some_and(|deps| {
                deps.values().filter_map(serde_json::Value::as_str).any(|spec| {
                    let Some(path) = spec.strip_prefix("link:").or_else(|| spec.strip_prefix("file:")) else {
                        return false;
                    };
                    let resolved = jsp::resolve(profile_dir, &[path]);
                    std::fs::read_to_string(jsp::join(&[&resolved, "package.json"]))
                        .ok()
                        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                        .and_then(|manifest| manifest.get("name").and_then(serde_json::Value::as_str).map(|name| name == PLUGIN_NAME))
                        .unwrap_or(false)
                })
            })
    })
}

fn yaml_names_plugin(raw: &str) -> bool {
    let lines: Vec<&str> = raw.lines().collect();
    lines
        .iter()
        .enumerate()
        .any(|(at, line)| line_names_plugin(line) && !entry_disabled(&lines, at))
}

/// The plugin spec on this line, when the line is a `name:`, `id:`,
/// `package:` or `bundle:` key whose value names it. DSH's own bundle patches
/// write these as list items (`- id: ...`), so the dash is syntax, not a key.
fn line_names_plugin(line: &str) -> bool {
    let body = line.split(" #").next().unwrap_or("").trim();
    let Some((key, value)) = body.split_once(':') else {
        return false;
    };
    let key = key.trim();
    let key = key.strip_prefix("- ").map(str::trim).unwrap_or(key);
    matches!(key, "name" | "id" | "package" | "bundle") && names_plugin(&unquote(value.trim()))
}

/// A patch entry can name the plugin and still switch it off: the patch layer
/// is also where disables live, so an entry with `disabled: true` (or
/// `enabled: false`) in the same item is not coverage.
fn entry_disabled(lines: &[&str], at: usize) -> bool {
    fn indent(line: &str) -> usize {
        line.len() - line.trim_start().len()
    }
    let base = indent(lines[at]);
    for line in &lines[at + 1..] {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if indent(line) < base || (indent(line) == base && trimmed.starts_with("- ")) {
            break;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let key = key.strip_prefix("- ").map(str::trim).unwrap_or(key);
        let value = unquote(value.split(" #").next().unwrap_or("").trim());
        if (key == "disabled" && matches!(value.as_str(), "true" | "yes"))
            || (key == "enabled" && matches!(value.as_str(), "false" | "no"))
        {
            return true;
        }
    }
    false
}

fn unquote(value: &str) -> String {
    let trimmed = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = trimmed.strip_prefix(quote).and_then(|v| v.strip_suffix(quote)) {
            return inner.to_string();
        }
    }
    trimmed.to_string()
}

/// `impeccable-design-hook`, `@local/impeccable-hook` pointing at the bundle,
/// or an absolute path ending in `dsh-plugin`.
fn names_plugin(spec: &str) -> bool {
    let spec = spec.trim();
    if spec.is_empty() {
        return false;
    }
    // A Windows path arrives with backslashes, and a trailing separator is the
    // same directory: the check is about the final component either way.
    let normalized = spec.replace('\\', "/");
    let normalized = normalized.trim_end_matches('/');
    normalized == PLUGIN_NAME
        || normalized.ends_with(&format!("/{PLUGIN_NAME}"))
        || normalized.ends_with(&format!("/{PLUGIN_DIR_NAME}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway `$DSH_HOME` per call: the per-process counter keeps the
    /// parallel test runner from sharing one directory.
    fn temp_home(name: &str) -> String {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("impeccable-dsh-{}-{}-{}", name, std::process::id(), seq));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("profiles/web")).unwrap();
        dir.to_string_lossy().into_owned()
    }

    fn write(path: std::path::PathBuf, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn a_profile_bundle_list_is_what_makes_the_plugin_enabled() {
        // The bundle is what the profile loads, so the copy of `dsh-plugin`
        // that always ships inside the skill proves nothing on its own.
        let home = temp_home("bundles");
        let profile = std::path::Path::new(&home).join("profiles/web");
        write(profile.join("package.json"), r#"{"dsh":{"profile":{"bundles":["@deepseek-ai/dsh-base","impeccable-design-hook"]}}}"#);
        assert!(plugin_enabled(&home));

        let home = temp_home("dependency");
        let profile = std::path::Path::new(&home).join("profiles/web");
        write(
            profile.join("package.json"),
            r#"{"dependencies":{"@local/impeccable-hook":"link:/home/u/.dsh/skills/impeccable/dsh-plugin"}}"#,
        );
        assert!(plugin_enabled(&home), "a path dependency names the bundle dir");

        let home = temp_home("absent");
        write(
            std::path::Path::new(&home).join("profiles/web/package.json"),
            r#"{"dsh":{"profile":{"bundles":["@deepseek-ai/dsh-base"]}}}"#,
        );
        assert!(!plugin_enabled(&home), "the skill alone is not coverage");
    }

    #[test]
    fn a_linked_bundle_is_found_by_its_own_manifest_name() {
        // DSH records a directory install as `link:<dir>` and derives an alias
        // from the directory, so a renamed copy still counts when the bundle's
        // manifest is the plugin's.
        let home = temp_home("link");
        let bundle = std::path::Path::new(&home).join("elsewhere/my-hook");
        write(bundle.join("package.json"), r#"{"name":"impeccable-design-hook","type":"module"}"#);
        write(
            std::path::Path::new(&home).join("profiles/web/package.json"),
            r#"{"dependencies":{"@local/my-hook":"link:../../elsewhere/my-hook"}}"#,
        );
        assert!(plugin_enabled(&home));

        let home = temp_home("link-other");
        let bundle = std::path::Path::new(&home).join("elsewhere/other");
        write(bundle.join("package.json"), r#"{"name":"some-other-plugin"}"#);
        write(
            std::path::Path::new(&home).join("profiles/web/package.json"),
            r#"{"dependencies":{"@local/other":"link:../../elsewhere/other"}}"#,
        );
        assert!(!plugin_enabled(&home));
    }

    #[test]
    fn a_patch_disable_overrides_a_listed_bundle() {
        // The patch layer applies after the bundle list, so listing the bundle
        // and switching it off there means the hook is off.
        let home = temp_home("disable");
        write(
            std::path::Path::new(&home).join("profiles/web/package.json"),
            r#"{"dsh":{"profile":{"bundles":["impeccable-design-hook"]}}}"#,
        );
        write(
            std::path::Path::new(&home).join("profiles/web/cordis.patch.yml"),
            "- id: impeccable-design-hook\n  disabled: true\n",
        );
        assert!(!plugin_enabled(&home));

        // Re-enabling it later in the same layer wins, as it would in DSH.
        write(
            std::path::Path::new(&home).join("profiles/web/cordis.patch.yml"),
            "- id: impeccable-design-hook\n  disabled: true\n- id: impeccable-design-hook\n  disabled: false\n",
        );
        assert!(plugin_enabled(&home));
    }

    #[test]
    fn a_windows_style_path_still_names_the_bundle() {
        // CI runs this suite on Windows too, where the profile records the
        // install as a backslashed path.
        let home = temp_home("windows");
        write(
            std::path::Path::new(&home).join("profiles/web/package.json"),
            r#"{"dependencies":{"@local/hook":"link:C:\\Users\\me\\.dsh\\skills\\impeccable\\dsh-plugin\\"}}"#,
        );
        assert!(plugin_enabled(&home));
    }

    #[test]
    fn a_patch_layer_entry_counts_and_an_unreadable_profile_does_not() {
        let home = temp_home("patch");
        write(
            std::path::Path::new(&home).join("profiles/web/cordis.patch.yml"),
            "- insert:\n    - id: impeccable-design-hook\n      name: impeccable-design-hook\n",
        );
        assert!(plugin_enabled(&home));

        let home = temp_home("unreadable");
        write(std::path::Path::new(&home).join("profiles/web/package.json"), "{not json");
        write(
            std::path::Path::new(&home).join("profiles/web/cordis.patch.yml"),
            "# no entries here\n",
        );
        assert!(!plugin_enabled(&home));

        let missing = std::path::Path::new(&temp_home("none")).join("nope").to_string_lossy().into_owned();
        assert!(!plugin_enabled(&missing), "a home without profiles is not enabled");
    }

    fn fake_env(pairs: &[(&str, &str)]) -> Env {
        Env::from(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Env>())
    }

    #[test]
    fn dsh_home_honors_an_env_override_under_home() {
        // Compared through `jsp` so the same assertions hold on Windows, where
        // the joined paths come back with backslashes.
        let default = jsp::join(&["/home/u", ".dsh"]);
        assert_eq!(dsh_home(&fake_env(&[]), "/p", "/home/u"), default);
        assert_eq!(
            dsh_home(&fake_env(&[("DSH_HOME", "/home/u/custom")]), "/p", "/home/u"),
            jsp::resolve("/p", &["/home/u/custom"])
        );
        assert_eq!(
            dsh_home(&fake_env(&[("DSH_HOME", "/elsewhere/dsh")]), "/p", "/home/u"),
            default,
            "an override outside home is ignored, as the Hermes one is"
        );
    }
}
