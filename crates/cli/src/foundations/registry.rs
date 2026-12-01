//! The foundations the npm registry settles (REN-894): every direct
//! dependency in the root `package.json` exists under that exact name
//! (`real-packages`), and none is more than a major version behind its
//! latest release (`current-dependencies`). One small request per name
//! (`/-/package/<name>/dist-tags`), asked from this machine. Answers are
//! kept per name for a day (no network at all when every name is fresh)
//! and stand in for up to a week when the registry can't be reached, so an
//! offline `detect` never wipes what an earlier scan proved.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REGISTRY: &str = "https://registry.npmjs.org";
const BUDGET: Duration = Duration::from_secs(6);
const REQUEST: Duration = Duration::from_secs(3);
const WORKERS: usize = 16;
const FRESH: u64 = 24 * 3600;
const STAND_IN: u64 = 7 * 24 * 3600;

pub type Items = BTreeMap<&'static str, &'static str>;

/// What the registry said about one name.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Latest(String),
    Missing,
}

/// A direct dependency the registry can judge.
#[derive(Clone, Debug, PartialEq)]
pub struct Dep {
    pub name: String,
    /// The declared range's lowest release line, when it names one.
    pub line: Option<(u64, u64)>,
}

#[derive(Default)]
pub struct Report {
    pub items: Items,
    /// Unscoped names the registry doesn't have.
    pub missing: Vec<String>,
    /// The furthest behind first: (name, declared line, latest line).
    pub behind: Vec<(String, String, String)>,
}

/// The registry items for the repository at `root` (its top).
pub fn check(root: &Path, env: &HashMap<String, String>) -> Report {
    let Ok(text) = std::fs::read_to_string(root.join("package.json")) else {
        return Report::default();
    };
    // A name the project installs from another registry never goes to npm.
    let Some(deps) = askable(deps(&text), &effective_npmrc(root, env)) else {
        return Report::default();
    };
    if deps.is_empty() {
        return Report::default();
    }
    let now = unix_now();
    let path = impeccable_account::config::impeccable_home(env)
        .map(|h| h.join("foundations-registry.json"));
    let mut cache = path.as_deref().map(read_cache).unwrap_or_default();
    let stale: Vec<String> = deps
        .iter()
        .filter(|d| {
            cache
                .get(&d.name)
                .is_none_or(|(_, at)| now.saturating_sub(*at) >= FRESH)
        })
        .map(|d| d.name.clone())
        .collect();
    if !stale.is_empty() {
        let base = env
            .get("IMPECCABLE_NPM_REGISTRY")
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_end_matches('/').to_string())
            .unwrap_or_else(|| REGISTRY.to_string());
        for (name, answer) in ask(&base, stale) {
            cache.insert(name, (answer, now));
        }
        cache.retain(|_, (_, at)| now.saturating_sub(*at) < STAND_IN);
        if let Some(p) = &path {
            write_cache(p, &cache);
        }
    }
    let answers: HashMap<String, Answer> = cache
        .into_iter()
        .filter(|(_, (_, at))| now.saturating_sub(*at) < STAND_IN)
        .map(|(n, (a, _))| (n, a))
        .collect();
    judge(&deps, &answers)
}

/// What the project's `.npmrc` routes away from npm: every package
/// (`registry=`), or the scopes with a registry of their own.
#[derive(Default, Debug, PartialEq)]
pub struct Npmrc {
    pub elsewhere: bool,
    pub scopes: Vec<String>,
}

/// Settings in the order npm reads them: a later line for the same key wins,
/// so a project pointing back at npm undoes a user file pointing elsewhere.
pub fn parse_npmrc(text: &str) -> Npmrc {
    let mut registries = BTreeMap::new();
    for l in text.lines().map(str::trim) {
        let Some((key, url)) = l.split_once('=') else {
            continue;
        };
        let (key, url) = (key.trim(), url.trim());
        if !url.is_empty() && (key == "registry" || key.ends_with(":registry")) {
            registries.insert(key.to_string(), url.to_string());
        }
    }
    let mut out = Npmrc::default();
    for (key, url) in registries.iter().filter(|(_, url)| !is_npm(url)) {
        if key == "registry" {
            out.elsewhere = true;
        } else if let Some(scope) = key.strip_suffix(":registry").filter(|k| k.starts_with('@')) {
            out.scopes.push(scope.to_string());
        }
    }
    out
}

/// Whether a registry URL is public npm itself, by its host: a proxy whose
/// path mentions registry.npmjs.org is another registry.
fn is_npm(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', ':']).next().unwrap_or("");
    host.eq_ignore_ascii_case("registry.npmjs.org")
}

/// The routing npm itself would use, in its order: a global `.npmrc` the
/// environment names, the user's (`npm_config_userconfig`, else `~/.npmrc`),
/// the project's, then `npm_config_*` variables, each later one winning.
pub fn effective_npmrc(root: &Path, env: &HashMap<String, String>) -> Npmrc {
    let npm_config = |k: &str| {
        env.iter()
            .find(|(n, v)| n.eq_ignore_ascii_case(&format!("npm_config_{k}")) && !v.is_empty())
            .map(|(_, v)| std::path::PathBuf::from(v))
    };
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|k| env.get(*k).filter(|v| !v.is_empty()))
        .map(|h| Path::new(h).join(".npmrc"));
    let mut text = String::new();
    for path in [npm_config("globalconfig"), npm_config("userconfig").or(home), Some(root.join(".npmrc"))]
        .into_iter()
        .flatten()
    {
        if let Ok(t) = std::fs::read_to_string(path) {
            text.push_str(&t);
            text.push('\n');
        }
    }
    for (name, value) in env {
        if let Some(key) = name.get(..11).filter(|p| p.eq_ignore_ascii_case("npm_config_")).map(|_| &name[11..]) {
            text.push_str(&format!("{}={value}\n", key.to_ascii_lowercase()));
        }
    }
    parse_npmrc(&text)
}

/// The dependencies npm may be asked about: none when every package comes
/// from another registry, and never a scope that has its own.
pub fn askable(deps: Vec<Dep>, rc: &Npmrc) -> Option<Vec<Dep>> {
    if rc.elsewhere {
        return None;
    }
    Some(
        deps.into_iter()
            .filter(|d| {
                !rc.scopes
                    .iter()
                    .any(|s| d.name.starts_with(&format!("{s}/")))
            })
            .collect(),
    )
}

/// The registry items from what it answered.
pub fn judge(deps: &[Dep], answers: &HashMap<String, Answer>) -> Report {
    let mut report = Report::default();
    let scoped = |n: &str| n.starts_with('@');
    // A scoped name npm lacks is a private package, not an invented one.
    let judged: Vec<&Dep> = deps
        .iter()
        .filter(|d| !(scoped(&d.name) && answers.get(&d.name) == Some(&Answer::Missing)))
        .collect();
    report.missing = judged
        .iter()
        .filter(|d| !scoped(&d.name) && answers.get(&d.name) == Some(&Answer::Missing))
        .map(|d| d.name.clone())
        .collect();
    // Any name npm didn't answer for, scoped or not, leaves the check open:
    // only an explicit "missing" exempts a scoped name.
    let unanswered = judged.iter().any(|d| !answers.contains_key(&d.name));
    if !report.missing.is_empty() {
        report.items.insert("real-packages", "failing");
    } else if !unanswered {
        report.items.insert("real-packages", "checked");
    }

    // Every dependency the registry knows of counts; one whose range names no
    // line (a tag, an unreadable range) is unjudged, so it counts as unknown.
    let ranged: Vec<&&Dep> = judged
        .iter()
        .filter(|d| answers.get(&d.name) != Some(&Answer::Missing))
        .collect();
    let mut lags = Vec::new();
    let mut unknown = 0;
    for d in &ranged {
        match (d.line, answers.get(&d.name)) {
            (Some(declared), Some(Answer::Latest(v))) => match parse_line(v) {
                Some(latest) => {
                    lags.push((lag(declared, latest), d.name.clone(), declared, latest))
                }
                None => unknown += 1,
            },
            _ => unknown += 1,
        }
    }
    // More than a tenth unknown can hide the one that's far behind.
    if !lags.is_empty() && unknown * 10 <= ranged.len() {
        lags.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let failing = lags[0].0 >= 2;
        report.items.insert(
            "current-dependencies",
            if failing { "failing" } else { "checked" },
        );
        report.behind = lags
            .into_iter()
            .filter(|l| l.0 >= 2)
            .map(|(_, n, d, l)| (n, show(d), show(l)))
            .collect();
    }
    report
}

/// How many release lines `latest` is past `declared`; for 0.x the minor is
/// the line, and any 1.0 or later is past every 0.x.
pub fn lag(declared: (u64, u64), latest: (u64, u64)) -> u64 {
    match (declared.0, latest.0) {
        (0, 0) => latest.1.saturating_sub(declared.1),
        (0, m) => m + 1,
        (d, l) => l.saturating_sub(d),
    }
}

fn show((major, minor): (u64, u64)) -> String {
    if major == 0 {
        format!("0.{minor}")
    } else {
        major.to_string()
    }
}

/// The lowest release line a declared range allows: its first version
/// number (`^16.2` → 16, `>=1 <3` → 1, `~0.5.1` → 0.5). A tag (`beta`), `*`
/// or `latest` names none.
pub fn range_line(spec: &str) -> Option<(u64, u64)> {
    // The lowest line any alternative allows; one unreadable alternative
    // makes the whole range unknown.
    spec.split("||")
        .map(alternative_line)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .min()
}

/// One comparator set's lowest allowed line, from its strongest lower bound
/// (every comparator in a set must hold); a set with only upper bounds (`<5`)
/// names none.
fn alternative_line(set: &str) -> Option<(u64, u64)> {
    let set = set.trim();
    if let Some((low, _)) = set.split_once(" - ") {
        return bound(low.trim());
    }
    // `>= 1.2` is one comparator: an operator alone joins the version after it.
    let mut comparators: Vec<String> = Vec::new();
    let mut pending = String::new();
    for w in set.split_whitespace() {
        pending.push_str(w);
        if !w.chars().all(|c| matches!(c, '<' | '>' | '=' | '^' | '~')) {
            comparators.push(std::mem::take(&mut pending));
        }
    }
    comparators
        .iter()
        .map(String::as_str)
        .filter(|c| !c.starts_with('<'))
        .map(bound)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max()
}

/// A single lower bound or exact version: `^16.2`, `>=1`, `~0.5.1`, `v2`.
fn bound(c: &str) -> Option<(u64, u64)> {
    let v = c.trim_start_matches(['^', '~', '>', '=', 'v']);
    v.starts_with(|ch: char| ch.is_ascii_digit())
        .then_some(())?;
    parse_line(v)
}

/// `major.minor` of a version, the minor 0 when absent or a wildcard.
fn parse_line(v: &str) -> Option<(u64, u64)> {
    let mut parts = v.trim().trim_start_matches('v').split(['.', '-', '+', ' ']);
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|m| m.parse().ok()).unwrap_or(0);
    Some((major, minor))
}

/// The direct dependencies the registry can judge, from `package.json`.
pub fn deps(package_json: &str) -> Vec<Dep> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(package_json) else {
        return Vec::new();
    };
    let mut out: BTreeMap<String, Dep> = BTreeMap::new();
    for field in ["devDependencies", "dependencies"] {
        let Some(map) = v.get(field).and_then(|m| m.as_object()) else {
            continue;
        };
        for (key, spec) in map {
            let Some(spec) = spec.as_str() else { continue };
            let Some(dep) = dep(key, spec) else { continue };
            // An alias can declare the same package twice: the oldest line is the one to judge.
            match out.get(&dep.name) {
                Some(had) if older(had.line, dep.line) => {}
                _ => {
                    out.insert(dep.name.clone(), dep);
                }
            }
        }
    }
    out.into_values().collect()
}

/// Whether line `a` is older than `b`; an unreadable line is never older.
fn older(a: Option<(u64, u64)>, b: Option<(u64, u64)>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a <= b,
        (Some(_), None) => true,
        _ => false,
    }
}

fn dep(key: &str, spec: &str) -> Option<Dep> {
    let spec = spec.trim();
    let (name, range) = match spec.strip_prefix("npm:") {
        // `npm:real-name@^1.2`: the aliased package is the one installed.
        Some(alias) => {
            let at = alias.get(1..)?.find('@').map(|i| i + 1);
            match at {
                Some(i) => (&alias[..i], &alias[i + 1..]),
                None => (alias, ""),
            }
        }
        None => (key, spec),
    };
    const LOCAL: [&str; 9] = [
        "workspace:",
        "file:",
        "link:",
        "portal:",
        "patch:",
        "git",
        "github:",
        "http:",
        "https:",
    ];
    if LOCAL.iter().any(|p| range.starts_with(p))
        || matches!(range, "*" | "latest" | "x")
        // `user/repo` is a GitHub shorthand, never a registry range.
        || (range.contains('/') && !range.contains("||"))
        || !valid_name(name)
    {
        return None;
    }
    Some(Dep {
        name: name.to_string(),
        line: range_line(range),
    })
}

fn valid_name(name: &str) -> bool {
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~'))
    };
    match name.strip_prefix('@') {
        Some(rest) => rest.split_once('/').is_some_and(|(s, n)| ok(s) && ok(n)),
        None => ok(name) && name.len() <= 214,
    }
}

// --- Asking the registry ---------------------------------------------------

/// Answers for `names`, from up to `WORKERS` requests at once, within
/// `BUDGET`. A name with no clean answer is left out.
fn ask(base: &str, names: Vec<String>) -> Vec<(String, Answer)> {
    let total = names.len();
    let queue = Arc::new(Mutex::new(names));
    let deadline = Instant::now() + BUDGET;
    let agent = ureq::AgentBuilder::new()
        .timeout(REQUEST)
        .user_agent("impeccable-foundations")
        .build();
    let (tx, rx) = mpsc::channel::<(String, Option<Answer>)>();
    for _ in 0..WORKERS.min(total) {
        let (queue, tx, agent, base) = (queue.clone(), tx.clone(), agent.clone(), base.to_string());
        std::thread::spawn(move || loop {
            if Instant::now() >= deadline {
                return;
            }
            let Some(name) = queue.lock().ok().and_then(|mut q| q.pop()) else {
                return;
            };
            let answer = dist_tags(&agent, &base, &name);
            if tx.send((name, answer)).is_err() {
                return;
            }
        });
    }
    drop(tx);
    let mut out = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok((name, Some(a))) => out.push((name, a)),
            Ok((_, None)) => {}
            Err(_) => break,
        }
    }
    out
}

fn dist_tags(agent: &ureq::Agent, base: &str, name: &str) -> Option<Answer> {
    let url = format!("{base}/-/package/{}/dist-tags", name.replace('/', "%2f"));
    match agent.get(&url).call() {
        Ok(resp) => {
            let mut body = String::new();
            resp.into_reader()
                .take(64 * 1024)
                .read_to_string(&mut body)
                .ok()?;
            let v: serde_json::Value = serde_json::from_str(&body).ok()?;
            Some(Answer::Latest(v.get("latest")?.as_str()?.to_string()))
        }
        Err(ureq::Error::Status(404, _)) => Some(Answer::Missing),
        // npm refuses a scoped name it doesn't publicly have: private, as a 404 is.
        Err(ureq::Error::Status(401 | 403, _)) if name.starts_with('@') => Some(Answer::Missing),
        Err(_) => None,
    }
}

// --- The kept answers ------------------------------------------------------

fn read_cache(path: &Path) -> HashMap<String, (Answer, u64)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&text) else {
        return HashMap::new();
    };
    map.into_iter()
        .filter_map(|(name, v)| {
            let at = v.get("at")?.as_u64()?;
            let answer = match v.get("latest").and_then(|l| l.as_str()) {
                Some(l) => Answer::Latest(l.to_string()),
                None if v.get("missing").and_then(|m| m.as_bool()) == Some(true) => Answer::Missing,
                None => return None,
            };
            Some((name, (answer, at)))
        })
        .collect()
}

fn write_cache(path: &Path, cache: &HashMap<String, (Answer, u64)>) {
    let body: serde_json::Map<String, serde_json::Value> = cache
        .iter()
        .map(|(name, (answer, at))| {
            let v = match answer {
                Answer::Latest(l) => serde_json::json!({ "latest": l, "at": at }),
                Answer::Missing => serde_json::json!({ "missing": true, "at": at }),
            };
            (name.clone(), v)
        })
        .collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // One temp file per process, so concurrent scans never write into each other's.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("json.{}.{nanos}.tmp", std::process::id()));
    if std::fs::write(&tmp, serde_json::Value::Object(body).to_string()).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(name: &str, line: Option<(u64, u64)>) -> Dep {
        Dep {
            name: name.into(),
            line,
        }
    }
    fn latest(v: &str) -> Answer {
        Answer::Latest(v.into())
    }

    // Catches a range read as the wrong release line, and a tag or a local
    // path judged as a registry version.
    #[test]
    fn a_range_names_its_lowest_line() {
        assert_eq!(range_line("^16.2.0"), Some((16, 2)));
        assert_eq!(range_line(">=1 <3"), Some((1, 0)));
        assert_eq!(range_line("~0.5.1"), Some((0, 5)));
        assert_eq!(range_line("v2"), Some((2, 0)));
        assert_eq!(range_line("beta"), None);
        // An upper bound is never an allowed release.
        assert_eq!(range_line("<5"), None);
        assert_eq!(range_line(">=3 <5"), Some((3, 0)));
        assert_eq!(range_line("1 - 2"), Some((1, 0)));
        assert_eq!(range_line("^4 || ^2.1"), Some((2, 1)));
        assert_eq!(range_line("^4 || <3"), None);
        assert_eq!(range_line(">= 1.2.3 < 2"), Some((1, 2)));
        assert_eq!(range_line("^ 3"), Some((3, 0)));
        // Every comparator in a set holds: its strongest lower bound wins.
        assert_eq!(range_line(">=1 >=3 <4"), Some((3, 0)));
        let found = deps(
            r#"{"dependencies":{"react":"^16.8.0","local":"file:../x","ws":"workspace:*","gh":"user/repo","any":"*","old":"npm:left-pad@^1.0.0"},"devDependencies":{"@acme/ui":"^2"}}"#,
        );
        assert_eq!(
            found,
            vec![
                d("@acme/ui", Some((2, 0))),
                d("left-pad", Some((1, 0))),
                d("react", Some((16, 8))),
            ]
        );
        // An alias of a newer line never hides the old declaration.
        assert_eq!(
            deps(r#"{"dependencies":{"react":"^16","react-modern":"npm:react@^19"}}"#),
            vec![d("react", Some((16, 0)))]
        );
    }

    // Catches a private package's name sent to public npm: a project whose
    // .npmrc installs everything elsewhere asks npm nothing, and a scope
    // with its own registry is never asked about.
    #[test]
    fn private_registries_are_never_asked() {
        let rc =
            parse_npmrc("@acme:registry=https://npm.acme.dev/\n//npm.acme.dev/:_authToken=${T}\n");
        assert_eq!(
            rc,
            Npmrc {
                elsewhere: false,
                scopes: vec!["@acme".into()]
            }
        );
        assert_eq!(
            askable(vec![d("@acme/ui", None), d("react", None)], &rc),
            Some(vec![d("react", None)])
        );
        let all = parse_npmrc("registry=https://npm.internal.example/\n");
        assert_eq!(askable(vec![d("react", None)], &all), None);
        assert_eq!(
            parse_npmrc("registry=https://registry.npmjs.org/\n"),
            Npmrc::default()
        );
    }

    // Catches (#1729 review) private names sent to public npm when the routing
    // lives in the user's .npmrc or the environment, or names a proxy whose
    // path merely mentions registry.npmjs.org.
    #[test]
    fn registry_routing_outside_the_project_keeps_names_off_npm() {
        let root = std::env::temp_dir().join(format!("npmrc-{}", std::process::id()));
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".npmrc"), "@acme:registry=https://npm.acme.dev/\n").unwrap();
        let env = |pairs: &[(&str, &str)]| {
            let mut env = HashMap::from([("HOME".to_string(), home.to_string_lossy().into_owned())]);
            env.extend(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())));
            env
        };
        assert_eq!(effective_npmrc(&root, &env(&[])).scopes, vec!["@acme".to_string()]);
        assert!(effective_npmrc(&root, &env(&[("npm_config_registry", "https://npm.internal.example/")])).elsewhere);
        assert!(effective_npmrc(&root, &env(&[("NPM_CONFIG_REGISTRY", "https://npm.internal.example/")])).elsewhere);
        assert_eq!(
            effective_npmrc(&root, &env(&[("npm_config_@corp:registry", "https://npm.corp/")])).scopes,
            vec!["@acme".to_string(), "@corp".to_string()]
        );
        let user = root.join("user.npmrc");
        std::fs::write(&user, "registry=https://npm.internal.example/\n").unwrap();
        assert!(effective_npmrc(&root, &env(&[("NPM_CONFIG_USERCONFIG", &user.to_string_lossy())])).elsewhere);
        assert!(parse_npmrc("registry=https://proxy.corp/registry.npmjs.org/\n").elsewhere);
        assert!(!parse_npmrc("registry=https://registry.npmjs.org\n").elsewhere);
        let _ = std::fs::remove_dir_all(root);
    }

    // Catches (#1729 review) exclusions unioned across files: npm reads global,
    // then user, then project, then the environment, and a later setting wins.
    #[test]
    fn a_later_npm_setting_overrides_an_earlier_one() {
        let root = std::env::temp_dir().join(format!("npmrc-order-{}", std::process::id()));
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let env = |pairs: &[(&str, &str)]| {
            let mut env = HashMap::from([("HOME".to_string(), home.to_string_lossy().into_owned())]);
            env.extend(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())));
            env
        };
        // The user's file points private; the project points back at npm.
        std::fs::write(home.join(".npmrc"), "registry=https://npm.internal.example/\n@acme:registry=https://npm.acme.dev/\n").unwrap();
        std::fs::write(root.join(".npmrc"), "registry=https://registry.npmjs.org/\n@acme:registry=https://registry.npmjs.org/\n").unwrap();
        assert_eq!(effective_npmrc(&root, &env(&[])), Npmrc::default());
        // The reverse: the project points private over a public user file.
        std::fs::write(home.join(".npmrc"), "registry=https://registry.npmjs.org/\n").unwrap();
        std::fs::write(root.join(".npmrc"), "registry=https://npm.internal.example/\n").unwrap();
        assert!(effective_npmrc(&root, &env(&[])).elsewhere);
        // The environment comes last of all.
        assert!(!effective_npmrc(&root, &env(&[("npm_config_registry", "https://registry.npmjs.org/")])).elsewhere);
        let _ = std::fs::remove_dir_all(root);
    }

    // Catches (#1729 review) a timeout read as a pass when every dependency is scoped.
    #[test]
    fn an_unanswered_scoped_name_never_passes_real_packages() {
        let deps = [d("@acme/ui", None)];
        assert_eq!(judge(&deps, &HashMap::new()).items.get("real-packages"), None);
    }

    // Catches a private scoped package called invented, an unreachable name
    // read as a pass, and a missing name hidden behind an unknown one.
    #[test]
    fn only_a_missing_unscoped_name_fails_real_packages() {
        let deps = [d("react", None), d("@acme/ui", None), d("zz-made-up", None)];
        let mut answers = HashMap::from([
            ("react".to_string(), latest("19.0.0")),
            ("@acme/ui".to_string(), Answer::Missing),
            ("zz-made-up".to_string(), Answer::Missing),
        ]);
        let r = judge(&deps, &answers);
        assert_eq!(r.items.get("real-packages"), Some(&"failing"));
        assert_eq!(r.missing, vec!["zz-made-up".to_string()]);
        answers.insert("zz-made-up".into(), latest("1.0.0"));
        assert_eq!(
            judge(&deps, &answers).items.get("real-packages"),
            Some(&"checked")
        );
        answers.remove("zz-made-up");
        assert_eq!(judge(&deps, &answers).items.get("real-packages"), None);
    }

    // Catches one major behind read as failing, two read as passing, 0.x
    // lines compared by major, and a verdict on too few answers.
    #[test]
    fn current_dependencies_allow_one_major_behind() {
        assert_eq!(lag((16, 0), (19, 1)), 3);
        assert_eq!(lag((0, 5), (0, 6)), 1);
        assert_eq!(lag((0, 5), (1, 0)), 2);
        let deps = [d("react", Some((18, 0))), d("vite", Some((5, 0)))];
        let answers = HashMap::from([
            ("react".to_string(), latest("19.1.0")),
            ("vite".to_string(), latest("7.0.0")),
        ]);
        let r = judge(&deps, &answers);
        assert_eq!(r.items.get("current-dependencies"), Some(&"failing"));
        assert_eq!(r.behind, vec![("vite".into(), "5".into(), "7".into())]);
        let ok = HashMap::from([
            ("react".to_string(), latest("19.1.0")),
            ("vite".to_string(), latest("6.0.0")),
        ]);
        assert_eq!(
            judge(&deps, &ok).items.get("current-dependencies"),
            Some(&"checked")
        );
        // One of two unknown is more than a tenth: no verdict.
        let half = HashMap::from([("react".to_string(), latest("19.1.0"))]);
        assert_eq!(judge(&deps, &half).items.get("current-dependencies"), None);
        // A range naming no line is unjudged, never a silent pass.
        let tagged = [d("react", Some((18, 0))), d("vite", None)];
        assert_eq!(judge(&tagged, &ok).items.get("current-dependencies"), None);
    }
}
