//! `impeccable designer-hook`: PostToolUse shell hook that notices when an agent
//! starts a dev server and returns `additionalContext` instructing the agent to
//! run `npx impeccable designer --wait` in the background so Live edits in
//! Impeccable Loop reach the session.
//!
//! Installed for Claude Code by `impeccable loop connect` (macOS only) and
//! removed cleanly on `impeccable loop disconnect`. Always exits 0 so a hook
//! error never blocks a tool call.

use impeccable_common::Io;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The exact reminder injected into the agent's context when a dev-server start
/// is spotted and no designer is already running for the repository.
pub(crate) const REMINDER: &str = "A dev server was started. Run `npx impeccable designer --wait` in the background so Live edits in Impeccable Loop reach you; when it prints a request, do what its `do` field says, then run `npx impeccable designer --wait` in the background again.";

const MAX_STDIN_BYTES: usize = 256 * 1024;

pub(crate) fn run(io: &mut Io) -> i32 {
    if !cfg!(target_os = "macos") && !io.env_truthy("IMPECCABLE_TEST_DESIGNER_HOOK") {
        return 0;
    }
    let raw = io.stdin().to_string();
    if let Some(output) = handle_input(io, &raw) {
        io.out(&output);
        io.out("\n");
    }
    0
}

fn handle_input(io: &Io, raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > MAX_STDIN_BYTES {
        return None;
    }
    let input: Value = serde_json::from_str(raw).ok()?;
    let harness = detect_harness(io, &input);
    if !matches!(harness, "claude" | "antigravity") {
        return None;
    }
    if let Some(tool) = input.get("tool_name").and_then(Value::as_str) {
        if !matches!(tool, "Bash" | "bash" | "run_command") {
            return None;
        }
    }
    if tool_failed(&input) {
        return None;
    }
    let command = extract_command(&input)?;
    if !is_dev_server_command(command) {
        return None;
    }
    let cwd = input
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| io.cwd.clone());
    if designer_running(io, &cwd) {
        return None;
    }
    Some(format_payload(REMINDER))
}

fn format_payload(text: &str) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "additionalContext": text,
        }
    })
    .to_string()
}

fn tool_failed(input: &Value) -> bool {
    let Some(resp) = input.get("tool_response") else {
        return false;
    };
    if resp.get("is_error") == Some(&Value::Bool(true))
        || resp.get("interrupted") == Some(&Value::Bool(true))
    {
        return true;
    }
    let code = resp
        .get("exit_code")
        .or_else(|| resp.get("exitCode"))
        .and_then(Value::as_i64);
    code.is_some_and(|c| c != 0)
}

fn extract_command(input: &Value) -> Option<&str> {
    input
        .get("tool_input")
        .and_then(|t| {
            t.get("command")
                .or_else(|| t.get("cmd"))
                .or_else(|| t.get("CommandLine"))
        })
        .or_else(|| input.get("command"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn detect_harness<'a>(io: &'a Io, input: &Value) -> &'a str {
    if let Some(h) = io.env("IMPECCABLE_HOOK_HARNESS").filter(|s| !s.is_empty()) {
        return h;
    }
    if let Some(ev) = input.as_object() {
        let hook_event = ev.get("hook_event_name").and_then(Value::as_str);
        if matches!(hook_event, Some("BeforeTool" | "AfterAgent")) {
            return "gemini";
        }
        if hook_event == Some("postToolUse")
            || ev.get("conversation_id").and_then(Value::as_str).is_some()
        {
            return "cursor";
        }
        if ev.get("turn_id").and_then(Value::as_str).is_some() {
            return "codex";
        }
        if ev.get("conversationId").and_then(Value::as_str).is_some() {
            return "antigravity";
        }
        if (ev.get("toolName").and_then(Value::as_str).is_some() || ev.contains_key("toolArgs"))
            && !ev.contains_key("tool_name")
            && !ev.contains_key("tool_input")
        {
            return "other";
        }
    }
    "claude"
}

/// Whether `cmd` starts a local web dev server. Strips heredoc bodies, splits
/// shell chains (`&&`, `||`, `;`, `\n`, `&`, subshells), and strips leading env
/// assignments and wrappers (`nohup`, `npx`, `bunx`, `bash -lc`, etc.) before
/// matching known dev-server commands.
pub(crate) fn is_dev_server_command(cmd: &str) -> bool {
    is_dev_server_command_depth(cmd, 0)
}

fn is_dev_server_command_depth(cmd: &str, depth: u8) -> bool {
    let stripped = strip_heredocs(cmd);
    if stripped.to_ascii_lowercase().contains("impeccable designer") {
        return false;
    }
    for segment in split_segments(&stripped) {
        let words = shell_words(&segment);
        if segment_starts_dev_server(&words, depth) {
            return true;
        }
    }
    false
}

/// Remove heredoc bodies (`<<EOF ... EOF`, `<<'EOF' ... EOF`, `<<-EOF ... \tEOF`)
/// and shell `#` comments so file contents written via heredocs are never mistaken
/// for executed commands.
fn strip_heredocs(cmd: &str) -> String {
    let mut out = String::with_capacity(cmd.len());
    let mut quote: Option<char> = None;
    let mut pending: Vec<(String, bool)> = Vec::new();
    let bytes = cmd.as_bytes();
    let mut idx = 0;

    while idx < cmd.len() {
        let ch = cmd[idx..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        match quote {
            Some(q) => {
                if ch == '\\' && q == '"' {
                    out.push(ch);
                    idx += ch_len;
                    if idx < cmd.len() {
                        let next = cmd[idx..].chars().next().unwrap();
                        out.push(next);
                        idx += next.len_utf8();
                    }
                } else {
                    if ch == q {
                        quote = None;
                    }
                    out.push(ch);
                    idx += ch_len;
                }
            }
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    out.push(ch);
                    idx += ch_len;
                }
                '\\' => {
                    out.push(ch);
                    idx += ch_len;
                    if idx < cmd.len() {
                        let next = cmd[idx..].chars().next().unwrap();
                        out.push(next);
                        idx += next.len_utf8();
                    }
                }
                '#' if out.is_empty()
                    || out.ends_with(|c: char| {
                        c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | '{')
                    }) =>
                {
                    // Skip comment text up to (but not including) the newline.
                    while idx < cmd.len() && bytes[idx] != b'\n' {
                        idx += 1;
                    }
                }
                '<' if cmd[idx..].starts_with("<<<") => {
                    out.push_str("<<<");
                    idx += 3;
                }
                '<' if cmd[idx..].starts_with("<<") => {
                    out.push_str("<<");
                    idx += 2;
                    let mut strip_tabs = false;
                    if cmd[idx..].starts_with('-') {
                        strip_tabs = true;
                        out.push('-');
                        idx += 1;
                    }
                    while idx < cmd.len() && matches!(bytes[idx], b' ' | b'\t') {
                        out.push(bytes[idx] as char);
                        idx += 1;
                    }
                    let mut delim = String::new();
                    let mut dquote: Option<char> = None;
                    while idx < cmd.len() {
                        let dc = cmd[idx..].chars().next().unwrap();
                        let dlen = dc.len_utf8();
                        match dquote {
                            Some(dq) => {
                                if dc == '\\' && dq == '"' {
                                    idx += dlen;
                                    if idx < cmd.len() {
                                        let next = cmd[idx..].chars().next().unwrap();
                                        delim.push(next);
                                        out.push('\\');
                                        out.push(next);
                                        idx += next.len_utf8();
                                    }
                                } else if dc == dq {
                                    dquote = None;
                                    out.push(dc);
                                    idx += dlen;
                                } else {
                                    delim.push(dc);
                                    out.push(dc);
                                    idx += dlen;
                                }
                            }
                            None => match dc {
                                '\'' | '"' => {
                                    dquote = Some(dc);
                                    out.push(dc);
                                    idx += dlen;
                                }
                                '\\' => {
                                    out.push(dc);
                                    idx += dlen;
                                    if idx < cmd.len() {
                                        let next = cmd[idx..].chars().next().unwrap();
                                        delim.push(next);
                                        out.push(next);
                                        idx += next.len_utf8();
                                    }
                                }
                                c if c.is_whitespace()
                                    || matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')') =>
                                {
                                    break;
                                }
                                _ => {
                                    delim.push(dc);
                                    out.push(dc);
                                    idx += dlen;
                                }
                            },
                        }
                    }
                    if !delim.is_empty() {
                        pending.push((delim, strip_tabs));
                    }
                }
                '\n' => {
                    out.push('\n');
                    idx += 1;
                    if !pending.is_empty() {
                        for (delim, strip_tabs) in std::mem::take(&mut pending) {
                            while idx < cmd.len() {
                                let line_end = cmd[idx..]
                                    .find('\n')
                                    .map(|rel| idx + rel)
                                    .unwrap_or(cmd.len());
                                let raw_line = cmd[idx..line_end].trim_end_matches('\r');
                                idx = if line_end < cmd.len() { line_end + 1 } else { cmd.len() };
                                let candidate = if strip_tabs {
                                    raw_line.trim_start_matches('\t')
                                } else {
                                    raw_line
                                };
                                if candidate == delim {
                                    break;
                                }
                            }
                        }
                    }
                }
                _ => {
                    out.push(ch);
                    idx += ch_len;
                }
            },
        }
    }
    out
}

fn split_segments(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = cmd.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' && q == '"' {
                    cur.push(c);
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    if c == q {
                        quote = None;
                    }
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '\\' => {
                    cur.push(c);
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                ';' | '\n' | '|' => {
                    if c == '|' && chars.peek() == Some(&'|') {
                        chars.next();
                    }
                    if !cur.trim().is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                '(' | ')' => {
                    // Split subshells like `(npm run dev) &`, but leave `$(...)` intact.
                    if c == '(' && cur.ends_with('$') {
                        cur.push(c);
                    } else if !cur.trim().is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                '&' => {
                    // Don't split redirections like `2>&1` or `&>`.
                    let prev_redir = cur.ends_with('>') || cur.ends_with('<');
                    let next_redir = chars.peek() == Some(&'>');
                    if prev_redir || next_redir {
                        cur.push(c);
                    } else {
                        if chars.peek() == Some(&'&') {
                            chars.next();
                        }
                        if !cur.trim().is_empty() {
                            out.push(std::mem::take(&mut cur));
                        }
                    }
                }
                _ => cur.push(c),
            },
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn shell_words(segment: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = segment.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else if c == q {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                c if c.is_whitespace() => {
                    if !cur.is_empty() {
                        words.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(c),
            },
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn is_env_assignment(word: &str) -> bool {
    let Some((k, _)) = word.split_once('=') else {
        return false;
    };
    !k.is_empty()
        && k.bytes()
            .enumerate()
            .all(|(i, b)| (i == 0 && (b.is_ascii_alphabetic() || b == b'_')) || (i > 0 && (b.is_ascii_alphanumeric() || b == b'_')))
}

fn basename(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn segment_starts_dev_server(words: &[String], depth: u8) -> bool {
    if words.is_empty() {
        return false;
    }
    if words.iter().any(|w| matches!(w.as_str(), "--help" | "-h" | "--version" | "-v" | "-V")) {
        return false;
    }

    // Strip leading env assignments, command-group braces, and common wrappers.
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if w == "{" || is_env_assignment(w) {
            i += 1;
            continue;
        }
        let b = basename(w);
        match b {
            "nohup" | "exec" | "command" | "time" | "caffeinate" | "env" => {
                i += 1;
                while i < words.len() && words[i].starts_with('-') {
                    i += 1;
                }
            }
            "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => {
                let mut j = i + 1;
                let mut saw_c = false;
                while j < words.len() {
                    let arg = words[j].as_str();
                    if arg == "--" {
                        j += 1;
                        break;
                    }
                    if arg.starts_with('-') && arg.len() > 1 {
                        if arg == "-c"
                            || (!arg.starts_with("--")
                                && arg[1..].bytes().all(|ch| ch.is_ascii_alphabetic())
                                && arg[1..].contains('c'))
                        {
                            saw_c = true;
                        }
                        j += 1;
                        if saw_c {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if saw_c {
                    if words.get(j).map(String::as_str) == Some("--") {
                        j += 1;
                    }
                    if let Some(script) = words.get(j) {
                        return depth < 4 && is_dev_server_command_depth(script, depth + 1);
                    }
                }
                return false;
            }
            "npx" | "bunx" | "pnpx" => {
                i += 1;
                while i < words.len() && words[i].starts_with('-') {
                    // Flags like `-y`, `--yes`, `--no-install`, or `-p pkg`.
                    let takes_val = matches!(words[i].as_str(), "-p" | "--package" | "-c" | "--call");
                    i += 1;
                    if takes_val && i < words.len() {
                        i += 1;
                    }
                }
            }
            "bundle" if words.get(i + 1).map(String::as_str) == Some("exec") => {
                i += 2;
            }
            "uv" | "poetry" | "pipenv" if words.get(i + 1).map(String::as_str) == Some("run") => {
                i += 2;
            }
            "yarn" | "pnpm" if words.get(i + 1).map(String::as_str) == Some("dlx") => {
                i += 2;
            }
            _ => break,
        }
    }

    let rest = &words[i..];
    let Some(first) = rest.first() else {
        return false;
    };
    let bin = basename(first).to_ascii_lowercase();
    let args: Vec<String> = rest[1..].iter().map(|s| s.to_ascii_lowercase()).collect();
    let first_non_flag = args.iter().find(|a| !a.starts_with('-')).map(String::as_str);

    // Package managers: npm / pnpm / yarn / bun.
    if matches!(bin.as_str(), "npm" | "pnpm" | "yarn" | "bun") {
        // Skip global flags like `--cwd dir`, `--prefix dir`, `-C dir`, `--filter pkg`.
        let mut idx = 0;
        while idx < args.len() && args[idx].starts_with('-') {
            let takes_val = matches!(
                args[idx].as_str(),
                "--cwd" | "--prefix" | "-c" | "--filter" | "-f" | "--dir" | "--workspace" | "-w"
            );
            idx += 1;
            if takes_val && idx < args.len() {
                idx += 1;
            }
        }
        let sub = args.get(idx).map(String::as_str);
        let script = match sub {
            Some("run" | "run-script") => args.get(idx + 1).map(String::as_str),
            // `npm start`, `pnpm dev`, `yarn dev`, `bun dev`, `bun start`, etc.
            Some(s) => Some(s),
            None => None,
        };
        if let Some(name) = script {
            if is_dev_script_name(name) {
                return true;
            }
        }
        // `npm exec <tool>` / `pnpm exec <tool>` / `bun x <tool>`
        if matches!(sub, Some("exec" | "x")) {
            let next_start = i + 1 + idx + 1;
            if next_start < words.len() {
                return segment_starts_dev_server(&words[next_start..], depth);
            }
        }
        return false;
    }

    match bin.as_str() {
        // Direct JS/TS framework dev servers.
        "vite" | "parcel" => {
            !matches!(first_non_flag, Some("build" | "optimize" | "watch"))
        }
        "next" | "astro" | "nuxt" | "nuxi" | "svelte-kit" | "remix" | "react-router" => {
            matches!(first_non_flag, Some("dev" | "start" | "preview"))
        }
        "gatsby" => matches!(first_non_flag, Some("develop" | "serve")),
        "ng" | "trunk" | "mkdocs" | "jekyll" => matches!(first_non_flag, Some("serve" | "s")),
        "hugo" => matches!(first_non_flag, Some("server" | "serve")),
        "webpack" => matches!(first_non_flag, Some("serve" | "s")),
        "webpack-dev-server" | "live-server" | "http-server" | "start-storybook" | "uvicorn" | "gunicorn" | "browser-sync" => true,
        "serve" => true,
        "storybook" => matches!(first_non_flag, None | Some("dev")),
        "wrangler" | "vercel" | "netlify" | "expo" => matches!(first_non_flag, Some("dev" | "start")),
        "eleventy" | "@11ty/eleventy" => args.iter().any(|a| a == "--serve"),
        "esbuild" => args.iter().any(|a| a == "--serve" || a.starts_with("--serve=")),
        "flask" => matches!(first_non_flag, Some("run")),
        "rails" => matches!(first_non_flag, Some("s" | "server")),
        "php" => {
            rest[1..].iter().any(|a| a == "-S" || a.starts_with("-S"))
                || (first_non_flag == Some("artisan") && args.iter().any(|a| a == "serve"))
        }
        "caddy" => matches!(first_non_flag, Some("file-server" | "run")),
        "python" | "python3" => {
            // `python -m http.server` / `python -m flask run` / `python -m uvicorn ...` / `python manage.py runserver`
            let mod_server = args.windows(2).any(|w| {
                w[0] == "-m" && matches!(w[1].as_str(), "http.server" | "simplehttpserver" | "uvicorn" | "gunicorn" | "flask")
            });
            let django = args.iter().any(|a| a.ends_with("manage.py"))
                && args.iter().any(|a| a == "runserver");
            mod_server || django
        }
        "ruby" => args.iter().any(|a| a == "-run") && args.iter().any(|a| a == "httpd"),
        _ => false,
    }
}

fn is_dev_script_name(name: &str) -> bool {
    matches!(
        name,
        "dev" | "start" | "serve" | "preview" | "storybook" | "develop"
    ) || name.starts_with("dev:")
        || name.starts_with("start:")
        || name.starts_with("serve:")
        || name.starts_with("preview:")
}

/// Read-only check whether a live `impeccable designer` serve is already running
/// for `cwd`'s git worktree, without creating any directories.
#[cfg(target_os = "macos")]
fn designer_running(io: &Io, cwd: &Path) -> bool {
    use sha2::{Digest, Sha256};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let Some(tree) = git_worktree_root(cwd) else {
        return false;
    };
    let Some(home) = impeccable_account::config::impeccable_home(&io.env) else {
        return false;
    };
    let Ok(home) = std::fs::canonicalize(&home) else {
        return false;
    };
    let key = Sha256::digest(tree.to_string_lossy().as_bytes());
    let hex: String = key.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let dir = home.join("designer").join(hex);
    let Ok(secret) = std::fs::read_to_string(dir.join("token")) else {
        return false;
    };
    let Ok(mut conn) = UnixStream::connect(dir.join("serve.sock")) else {
        return false;
    };
    let (mut uid, mut gid) = (0 as libc::uid_t, 0 as libc::gid_t);
    let me = unsafe { libc::getuid() };
    if unsafe { libc::getpeereid(conn.as_raw_fd(), &mut uid, &mut gid) } != 0 || uid != me {
        return false;
    }
    let _ = conn.set_write_timeout(Some(Duration::from_millis(200)));
    let _ = conn.set_read_timeout(Some(Duration::from_millis(200)));
    let req = format!(
        "{}\n",
        serde_json::json!({ "op": "ping", "token": secret.trim() })
    );
    if conn.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut line = String::new();
    let Ok(n) = BufReader::new(conn).read_line(&mut line) else {
        return false;
    };
    n > 0 && serde_json::from_str::<Value>(&line).is_ok_and(|v| v["ok"] == true)
}

#[cfg(not(target_os = "macos"))]
fn designer_running(_io: &Io, _cwd: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn git_worktree_root(start: &Path) -> Option<PathBuf> {
    let mut cur = std::fs::canonicalize(start).ok()?;
    loop {
        if cur.join(".git").exists() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn recognizes_common_dev_server_commands_and_ignores_non_servers() {
        for yes in [
            "npm run dev",
            "npm start",
            "npm run dev:web",
            "pnpm dev",
            "pnpm --filter web dev",
            "yarn dev",
            "yarn start",
            "bun run dev",
            "bun dev",
            "PORT=3000 npm run dev",
            "cd apps/web && nohup vite --port 5173 > /tmp/vite.log 2>&1 &",
            "npx vite",
            "npx next dev -p 3001",
            "npx astro dev",
            "npx nuxt dev",
            "npx svelte-kit dev",
            "npx storybook dev -p 6006",
            "npx live-server .",
            "npx http-server -p 8080",
            "npx serve dist",
            "npx wrangler dev",
            "python3 -m http.server 8000",
            "python manage.py runserver",
            "flask run --port 5000",
            "uvicorn app:app --reload",
            "bundle exec rails s",
            "php -S localhost:8000",
            "php artisan serve",
            "hugo server -D",
            "trunk serve",
            "npm exec vite",
            "(npm run dev) &",
            "(cd apps/web && npm run dev) &",
            "{ npm run dev; } &",
            "bash -lc 'npm run dev'",
            "sh -c \"cd app && vite --port 5173\"",
            "zsh -l -c 'pnpm dev'",
            "nohup bash -c 'npm run dev' >/tmp/dev.log 2>&1 &",
            "cat <<EOF > .env\nPORT=3000\nEOF\nnpm run dev",
            "cat <<-EOF > .env\n\tPORT=3000\n\tEOF\nvite --port 5173",
            "cat <<< 'hello'\nnpm run dev",
        ] {
            assert!(is_dev_server_command(yes), "expected dev server: {yes}");
        }

        for no in [
            "npx impeccable designer --wait",
            "impeccable designer",
            "bash -lc 'npx impeccable designer --wait'",
            "bash -lc 'npm test'",
            "cat > dev.sh <<EOF\nnpm run dev\nEOF",
            "cat <<'EOF' > start.sh\n#!/bin/sh\nvite --port 5173\nEOF\necho done",
            "cat <<-EOF > dev.sh\n\tnpm run dev\n\tEOF",
            "cat <<A; cat <<B\nnpm run dev\nA\nvite\nB",
            "bash -lc \"cat > dev.sh <<EOF\nnpm run dev\nEOF\"",
            "# npm run dev",
            "echo '(npm run dev)'",
            "cat <<< 'npm run dev'",
            "npm install",
            "npm ci",
            "npm test",
            "npm run build",
            "npm run lint",
            "npm run typecheck",
            "pnpm build",
            "bun test",
            "bun run build",
            "vite build",
            "vite --help",
            "next build",
            "astro check",
            "git status",
            "cargo test --workspace",
            "curl http://localhost:3000",
            "lsof -i :3000",
            "pkill -f vite",
            "echo 'npm run dev'",
            "python3 script.py",
        ] {
            assert!(!is_dev_server_command(no), "expected non-server: {no}");
        }
    }

    #[test]
    fn emits_claude_additional_context_for_dev_server_and_stays_silent_otherwise() {
        let dir = std::env::temp_dir().join(format!("impeccable-designer-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env = HashMap::from([
            ("HOME".to_string(), dir.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), dir.join(".impeccable").display().to_string()),
            ("IMPECCABLE_TEST_DESIGNER_HOOK".to_string(), "1".to_string()),
        ]);

        // 1. Bash tool starting `npm run dev` -> emits exact `npx impeccable designer --wait` reminder.
        let payload = serde_json::json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "npm run dev" },
            "cwd": dir.display().to_string()
        })
        .to_string();
        let (mut io, cap) = Io::captured(&payload, dir.clone(), env.clone());
        assert_eq!(run(&mut io), 0);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        let v: Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PostToolUse");
        let ctx = v["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
        assert!(ctx.contains("npx impeccable designer --wait"), "{ctx}");
        assert!(ctx.contains("background"), "{ctx}");

        // 2. Non-dev-server command -> silent.
        let payload = serde_json::json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "npm test" },
            "cwd": dir.display().to_string()
        })
        .to_string();
        let (mut io, cap) = Io::captured(&payload, dir.clone(), env.clone());
        assert_eq!(run(&mut io), 0);
        assert_eq!(String::from_utf8(cap.stdout.borrow().clone()).unwrap(), "");

        // 3. Failed tool call (exit_code != 0) -> silent.
        let payload = serde_json::json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "npm run dev" },
            "tool_response": { "exit_code": 1 },
            "cwd": dir.display().to_string()
        })
        .to_string();
        let (mut io, cap) = Io::captured(&payload, dir.clone(), env.clone());
        assert_eq!(run(&mut io), 0);
        assert_eq!(String::from_utf8(cap.stdout.borrow().clone()).unwrap(), "");

        // 4. Non-shell tool -> silent.
        let payload = serde_json::json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Edit",
            "tool_input": { "command": "npm run dev" },
            "cwd": dir.display().to_string()
        })
        .to_string();
        let (mut io, cap) = Io::captured(&payload, dir.clone(), env.clone());
        assert_eq!(run(&mut io), 0);
        assert_eq!(String::from_utf8(cap.stdout.borrow().clone()).unwrap(), "");

        // 5. Antigravity payload (conversationId + run_command + CommandLine) -> fires.
        let payload = serde_json::json!({
            "conversationId": "conv-1",
            "tool_name": "run_command",
            "tool_input": { "CommandLine": "npx vite --port 5173" },
            "cwd": dir.display().to_string()
        })
        .to_string();
        let (mut io, cap) = Io::captured(&payload, dir.clone(), env.clone());
        assert_eq!(run(&mut io), 0);
        let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
        let v: Value = serde_json::from_str(out.trim()).unwrap();
        assert!(
            v["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap()
                .contains("npx impeccable designer --wait")
        );

        // 6. Codex and Cursor harnesses/payloads -> strictly silent.
        for (harness_env, payload) in [
            (
                Some("codex"),
                serde_json::json!({
                    "hook_event_name": "PostToolUse",
                    "tool_name": "Bash",
                    "tool_input": { "command": "npm run dev" },
                    "cwd": dir.display().to_string()
                }),
            ),
            (
                None,
                serde_json::json!({
                    "turn_id": "turn-1",
                    "hook_event_name": "PostToolUse",
                    "tool_name": "Bash",
                    "tool_input": { "command": "npm run dev" },
                    "cwd": dir.display().to_string()
                }),
            ),
            (
                Some("cursor"),
                serde_json::json!({
                    "hook_event_name": "PostToolUse",
                    "tool_name": "Bash",
                    "tool_input": { "command": "npm run dev" },
                    "cwd": dir.display().to_string()
                }),
            ),
            (
                None,
                serde_json::json!({
                    "hook_event_name": "postToolUse",
                    "conversation_id": "c-1",
                    "tool_name": "Shell",
                    "tool_input": { "command": "npm run dev" },
                    "cwd": dir.display().to_string()
                }),
            ),
            (
                None,
                serde_json::json!({
                    "hook_event_name": "PostToolUse",
                    "tool_name": "Shell",
                    "tool_input": { "command": "npm run dev" },
                    "cwd": dir.display().to_string()
                }),
            ),
        ] {
            let mut e = env.clone();
            if let Some(h) = harness_env {
                e.insert("IMPECCABLE_HOOK_HARNESS".to_string(), h.to_string());
            }
            let (mut io, cap) = Io::captured(&payload.to_string(), dir.clone(), e);
            assert_eq!(run(&mut io), 0);
            assert_eq!(
                String::from_utf8(cap.stdout.borrow().clone()).unwrap(),
                "",
                "must stay silent for {harness_env:?} {payload}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn stays_silent_when_designer_is_already_running_for_repo() {
        use sha2::{Digest, Sha256};
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;

        let root = PathBuf::from(format!("/tmp/imp-dh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        let home = root.join("home");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let canon_repo = std::fs::canonicalize(&repo).unwrap();
        let canon_home = std::fs::canonicalize(&home).unwrap();
        let key = Sha256::digest(canon_repo.to_string_lossy().as_bytes());
        let hex: String = key.iter().take(8).map(|b| format!("{b:02x}")).collect();
        let dir = canon_home.join("designer").join(hex);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("token"), "tok123\n").unwrap();
        let listener = UnixListener::bind(dir.join("serve.sock")).unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
            let v: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(v["op"], "ping");
            assert_eq!(v["token"], "tok123");
            s.write_all(b"{\"ok\":true}\n").unwrap();
        });

        let env = HashMap::from([
            ("HOME".to_string(), root.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), home.display().to_string()),
        ]);
        let payload = serde_json::json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "npm run dev" },
            "cwd": repo.display().to_string()
        })
        .to_string();
        let (mut io, cap) = Io::captured(&payload, repo.clone(), env);
        assert_eq!(run(&mut io), 0);
        t.join().unwrap();
        assert_eq!(String::from_utf8(cap.stdout.borrow().clone()).unwrap(), "");
        let _ = std::fs::remove_dir_all(&root);
    }
}
