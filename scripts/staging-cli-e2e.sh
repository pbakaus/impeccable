#!/usr/bin/env bash
# Pro CLI end-to-end against Impeccable's staging service, unattended.
# Run by pristine's staging-only CI job (workflow_dispatch, staging-deploy environment), or locally.
#
# Sign-in consent is given as Platform's seeded staging test person through pristine's own
# fixed command `bun run staging-admin cli-login <url>`, run from a pristine checkout. No
# session, cookie or token passes through this script, and it prints none.
#
# Usage:  scripts/staging-cli-e2e.sh
# Env:
#   PRISTINE_DIR            required: pristine checkout whose `bun run staging-admin` works
#   E2E_IMPECCABLE_BIN      optional: engine binary (default: target/release/impeccable in this repo,
#                           built with `cargo build --release -p impeccable`)
#   E2E_ISSUER              optional, default https://api.staging.impeccable.style
#   E2E_DISPATCH_REQUIRED   optional, default 0; 1 makes Pro dispatch count toward the result:
#                           a Pro build installs and a Pro-only rule (pristine/placeholder-copy) fires.
#                           Needs a staging Pro build for the binary's engine version, and a binary
#                           that trusts the staging release key (built with --features
#                           test-release-keys, IMPECCABLE_PRO_RELEASE_KEYS = the staging keyring).
#
# Output: "PASS <check>", "FAIL <check>[: reason]" or "INFO ...", then "RESULT PASS|FAIL".
# Exit: 0 pass, 1 a check failed, 2 staging not ready, 3 bad inputs.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN=${E2E_IMPECCABLE_BIN:-$ROOT/target/release/impeccable}
# The scans run from a scratch repo: a relative path must not depend on where they run.
case "$BIN" in /*) ;; *) BIN="$PWD/$BIN" ;; esac
PRISTINE=${PRISTINE_DIR:-}
ISSUER=${E2E_ISSUER:-https://api.staging.impeccable.style}
[ -x "$BIN" ] || { echo "FAIL inputs: no engine binary at $BIN (cargo build --release -p impeccable)"; echo "RESULT FAIL"; exit 3; }
[ -d "$PRISTINE" ] || { echo "FAIL inputs: PRISTINE_DIR is not a directory"; echo "RESULT FAIL"; exit 3; }
for tool in curl jq git bun; do command -v "$tool" >/dev/null || { echo "FAIL inputs: $tool not on PATH"; echo "RESULT FAIL"; exit 3; }; done

H=$(mktemp -d "${TMPDIR:-/tmp}/impeccable-staging-e2e.XXXXXX")
login_pid=""
cleanup() { if [ -n "$login_pid" ]; then kill "$login_pid" 2>/dev/null; wait "$login_pid" 2>/dev/null; fi; rm -rf "$H"; }
trap cleanup EXIT
export IMPECCABLE_HOME="$H/home" IMPECCABLE_ACCOUNT_URL="$ISSUER" IMPECCABLE_TELEMETRY_CHANNEL=test
export IMPECCABLE_NO_UPDATE_CHECK=1 IMPECCABLE_QUESTION_DISABLED=1
# The file credential store on every OS, so the sibling section can copy a sign-in.
export IMPECCABLE_CREDENTIAL_STORE=file
# Design health is off by design whenever CI is set (GitHub Actions sets CI=true), so
# the scans below run as a person's terminal would: no CI, no opt-out variables.
unset CI IMPECCABLE_BIN IMPECCABLE_PRO DO_NOT_TRACK IMPECCABLE_NO_TELEMETRY

failed=0
# The Home URL the CLI names for staging's issuer; another issuer skips that check.
case "$ISSUER" in
  https://api.staging.impeccable.style) HOME_URL=https://app.staging.impeccable.style/app ;;
  *) HOME_URL="" ;;
esac
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1${2:+: $2}"; failed=1; }
check() { if eval "$2"; then pass "$1"; else fail "$1"; fi; }
info() { echo "INFO $*"; }
finish() { [ $failed = 0 ] && { echo "RESULT PASS"; exit 0; }; echo "RESULT FAIL"; exit "${1:-1}"; }

info "engine $("$BIN" --version 2>/dev/null | head -1)"

# 0. Staging serves what the CLI needs.
meta=$(curl -sf "$ISSUER/.well-known/oauth-authorization-server") || { fail "preflight: OAuth metadata at $ISSUER"; finish 2; }
scopes=" $(printf '%s' "$meta" | jq -r '.scopes_supported|join(" ")') "
case "$scopes" in *" rules:read "*) pass "preflight: staging offers rules:read" ;; *) fail "preflight: staging offers rules:read"; finish 2 ;; esac
health=0
case "$scopes" in *" health:write "*) pass "preflight: staging offers health:write"; health=1 ;; *) info "staging does not offer health:write; design health skipped" ;; esac
critiques=0
case "$scopes" in *" critiques:write "*) pass "preflight: staging offers critiques:write"; critiques=1 ;; *) info "staging does not offer critiques:write; critique saves skipped" ;; esac

# 1. Sign in: the CLI prints the authorize URL and waits on its loopback; pristine's
#    command approves it as the seeded person and delivers the code there. The host
#    approves one sign-in per run, so this one also carries the CLI-first checks
#    (REN-1918): it runs inside a fresh repository, which login scans and adds to the
#    account, naming Foundations. The repository has no remote, so it goes up unnamed
#    and staging's Foundations shows what such a repository is called (REN-2028).
R2="$H/first-repo"; mkdir -p "$R2"
printf '%s\n' '<!doctype html><html><head><title>first</title></head><body><h1>First</h1><p style="color:#9ca3af;background:#6d28d9">Grey on purple</p></body></html>' > "$R2/index.html"
git -C "$R2" init -q
git -C "$R2" add -A && git -C "$R2" -c user.email=e2e@example.invalid -c user.name=e2e commit -qm init
# A person installs before they sign in, so this run does too: the sign-in then reports this
# machine's setup, and Home's "Agent connected" line has a machine from this run to show.
(cd "$R2" && exec "$BIN" install --yes --providers=claude --scope=project) < /dev/null > "$H/install.out" 2>&1; rc=$?
check "install: the skill installs into the project" '[ $rc = 0 ] && [ -f "$R2/.claude/skills/impeccable/SKILL.md" ]'
# init's sign-in line reads context's account line, so the agent spends no call on whoami.
acct() { (cd "$R2" && IMPECCABLE_NO_UPDATE_CHECK=1 exec "$BIN" context) < /dev/null 2>/dev/null | grep '^ACCOUNT:'; }
check "context: says a fresh install is not signed in" '[ "$(acct)" = "ACCOUNT: not signed in" ]'
[ $rc = 0 ] || info "install said: $(tail -2 "$H/install.out" | tr '\n' ' ' | cut -c1-200)"
# Every upload kind starts off until a person turns it on at their terminal (REN-2530). The
# seeded test person's yes, saved as `impeccable uploads on all` saves it, so the sign-in's scan
# and the uploads below may go.
acct_dir="$IMPECCABLE_HOME/account/$(printf '%s' "$ISSUER" | { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi; } | cut -c1-16)"
mkdir -p "$acct_dir" && chmod 700 "$IMPECCABLE_HOME" "$IMPECCABLE_HOME/account" "$acct_dir"
(umask 077; printf '{"on":["scan","health","design","critiques","screenshots","prototypes","setup"]}' > "$acct_dir/uploads.json")
(cd "$R2" && exec "$BIN" login --no-browser) > "$H/login.out" 2> "$H/login.err" &
login_pid=$!
url=""
for _ in $(seq 1 100); do url=$(grep -m1 '^https://' "$H/login.out" 2>/dev/null); [ -n "$url" ] && break; sleep 0.2; done
[ -n "$url" ] || { fail "login: the CLI printed a sign-in link"; finish; }
pass "login: the CLI printed a sign-in link"
answer=$(cd "$PRISTINE" && bun run --silent staging-admin cli-login "$url" 2>&1 | grep -E '^(approved|refused:)' | tail -1)
[ "$answer" = approved ] || { fail "login: consent" "${answer:-no answer from staging-admin cli-login}"; finish; }
pass "login: consent approved as the seeded test person"
# After the approval, login also fetches the Pro build, which may take up to its own
# 600 s download deadline; wait a little past that, never forever.
for _ in $(seq 1 3100); do kill -0 "$login_pid" 2>/dev/null || break; sleep 0.2; done
if kill -0 "$login_pid" 2>/dev/null; then fail "login: the CLI finished signing in" "still running 620 s after the approval"; finish; fi
wait "$login_pid"; rc=$?; login_pid=""
check "login: the CLI finished signing in" '[ $rc = 0 ]'
check "context: says the install is signed in" '[ "$(acct)" = "ACCOUNT: signed in" ]'
if [ $health = 1 ] && [ -z "$HOME_URL" ]; then
  info "setup: the Home link check runs against staging's issuer only"
elif [ $health = 1 ]; then
  check "setup: the sign-in's first scan names Foundations" 'grep -q "^See it in Foundations:" "$H/login.err" && grep -qF "$HOME_URL/-/foundations" "$H/login.err" && grep -q "^Added this repository to your account: " "$H/login.err"'
  check "setup: a repository with no remote goes up under its folder's name" 'grep -q "Sent its name, finding counts and foundations checks" "$H/login.err"'
  grep -q "^Added this repository" "$H/login.err" || info "setup: login said: $(grep -v '^https://' "$H/login.err" | tr '\n' ' ' | cut -c1-300)"
fi

# 1b. The same repository, pushed (REN-2047): login's scan added it under its local key. Once
#     it has an origin, its next scan names that key as `was`, and the service's answer
#     settles it, so the saved local id is gone afterwards. The remote is new on every run,
#     so the service has nothing under the pushed key yet and moves the stream; its label
#     is printed for a check of Foundations from the app.
sha() { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -d" " -f1; }
local_id="$IMPECCABLE_HOME/health/repos/$(printf '%s' "$(cd "$R2" && pwd -P)" | sha)"
if [ $health = 1 ] && [ -f "$local_id" ]; then
  carry="carry-$(date -u +%Y%m%d%H%M%S)-$$"
  git -C "$R2" remote add origin "https://github.com/impeccable-e2e/$carry"
  # The open engine under test, not staging's Pro build (a Pro scan runs in that build,
  # which carries `was` only once it is built from an engine that has it).
  (cd "$R2" && IMPECCABLE_PRO=off "$BIN" detect .) > "$H/carry.out" 2> "$H/carry.err"; rc=$?
  check "carry: the pushed repository's scan runs" '[ $rc = 0 ] || [ $rc = 2 ]'
  check "carry: the service answered the scan naming its local key (saved id settled)" '[ ! -e "$local_id" ]'
  info "carry: repository label $carry"
  while IFS= read -r line; do info "carry stderr: $line"; done < <(grep -E "^(Saved|Not saved|Design health|Foundations|This scan|Impeccable|Couldn)" "$H/carry.err" | cut -c1-200)
elif [ $health = 1 ]; then
  fail "carry: login's scan left a local id for the repository with no remote"
fi

# 2. whoami.
"$BIN" whoami > "$H/whoami.out" 2>&1; rc=$?
check "whoami: exits 0" '[ $rc = 0 ]'
check "whoami: signed in to staging" 'grep -q "^Signed in to " "$H/whoami.out"'
info "whoami: $(grep -v '^Signed in to ' "$H/whoami.out" | tr '\n' ' ' | cut -c1-200)"

# 3. A full detect of a git repo: Pro dispatch, then the design-health upload.
R="$H/repo"; mkdir -p "$R"
cat > "$R/index.html" <<'HTML'
<!doctype html><html><head><title>e2e</title><style>
body{background:#f5f0e6;font-family:Inter,sans-serif}
.card{border-left:4px solid #6d28d9;border-radius:16px;padding:8px}
</style></head><body><h1>Pricing</h1><h4>Plans</h4>
<div class="card"><div class="card"><p style="color:#9ca3af;background:#6d28d9">Grey on purple</p></div></div>
<p>Lorem ipsum dolor sit amet, our plans start here.</p>
</body></html>
HTML
git -C "$R" init -q && git -C "$R" remote add origin https://github.com/impeccable-e2e/staging-site
git -C "$R" add -A && git -C "$R" -c user.email=e2e@example.invalid -c user.name=e2e commit -qm init
"$BIN" pro-refresh > "$H/refresh.out" 2>&1
info "pro-refresh: $(tail -1 "$H/refresh.out" | cut -c1-160)"
(cd "$R" && "$BIN" detect .) > "$H/detect.out" 2> "$H/detect.err"; rc=$?
check "detect: runs on the repo" '[ $rc = 0 ] || [ $rc = 2 ]'
installed=$(ls "$IMPECCABLE_HOME"/account/*/pro/*/current.json 2>/dev/null | head -1)
if [ "${E2E_DISPATCH_REQUIRED:-0}" = 1 ]; then
  check "dispatch: no 'Pro rules are off' or 'aren't ready' line" '! grep -qE "Pro rules are off|Pro rules aren.t ready" "$H/detect.err"'
  check "dispatch: a Pro build is installed" '[ -n "$installed" ]'
  # The proof that Pro rules ran: the page's filler text trips a rule only the Pro build has.
  (cd "$R" && "$BIN" detect --json .) > "$H/pro.json" 2>/dev/null
  check "dispatch: a Pro rule fired (pristine/placeholder-copy)" 'grep -q "pristine/placeholder-copy" "$H/pro.json"'
else
  info "dispatch (not required): $([ -n "$installed" ] && echo 'a Pro build is installed' || echo 'no Pro build installed'). $(grep -m1 'Pro rules' "$H/detect.err" | cut -c1-120)"
fi
# The scan's notices (no secrets: product lines only), so a failure shows its cause.
while IFS= read -r line; do info "detect stderr: $line"; done < <(grep -E "^(Design health|Pro rules)" "$H/detect.err" | cut -c1-200)
if [ $health = 1 ]; then
  # The notice is once per sign-in: step 1b's scan may have shown it first.
  check "health: the one-time notice was shown" 'cat "$H/detect.err" "$H/carry.err" 2>/dev/null | grep -q "^Saved this scan.s counts to "'
  # This scan's own save, whichever scan showed the notice: its JSON names where it went.
  (cd "$R" && "$BIN" detect --json .) > "$H/saved.json" 2> "$H/saved.err"
  check "health: this scan saved its counts" 'grep -q "\"savedTo\"" "$H/saved.json" && ! grep -qi "not saved" "$H/saved.err"'
  "$BIN" health status > "$H/health.out" 2>&1
  info "health status: $(head -1 "$H/health.out" | cut -c1-200)"
  check "health: status says on" 'grep -q "^Design health: on" "$H/health.out"'
fi

# 4. --json output stays free of notices.
(cd "$R" && "$BIN" detect --json .) > "$H/json.out" 2> "$H/json.err"
check "json: stdout parses as JSON" 'jq -e . "$H/json.out" >/dev/null'
# Paul's rule (REN-1553): the not-entitled line stays out of machine output.
# Lines that say something is wrong ("not ready", "didn't verify") still print, on stderr.
check "json: no not-entitled line on stderr" '! grep -q "this account doesn.t include them" "$H/json.err"'

# 4b. Worlds (REN-1763): `impeccable world <id>` seeds a fresh project from a catalog
#     world, never overwrites, and names why when it can't. Skipped where staging
#     doesn't offer worlds:read or the binary has no world verb yet.
case "$scopes" in *" worlds:read "*) worlds=1 ;; *) worlds=0; info "staging does not offer worlds:read; worlds skipped" ;; esac
if [ "$worlds" = 1 ] && ! "$BIN" world --help > /dev/null 2>&1; then worlds=0; info "this binary has no world verb; worlds skipped"; fi
if [ "$worlds" = 1 ]; then
  W="$H/world-project"; mkdir -p "$W"
  PUBLIC_WORLD=${E2E_WORLD_PUBLIC:-sd-seedbed-lobes}
  PRO_WORLD=${E2E_WORLD_PRO:-boutique-window-dressed-as-diagonal}
  (cd "$W" && "$BIN" world "$PUBLIC_WORLD" > "$H/world.out" 2> "$H/world.err"); rc=$?
  check "world: seeds a public world (exit 0)" '[ $rc = 0 ]'
  info "world: $(tr '\n' ' ' < "$H/world.out" | cut -c1-200) $(tr '\n' ' ' < "$H/world.err" | cut -c1-200)"
  check "world: says the world is now the design system" 'grep -q "is now this project.s design system\.$" "$H/world.out"'
  check "world: no colour codes in piped output" '! grep -q "$(printf "\033")" "$H/world.out"'
  check "world: DESIGN.md names the world in its frontmatter" 'grep -q "^world: \"\{0,1\}$PUBLIC_WORLD" "$W/DESIGN.md"'
  check "world: DESIGN.md carries a reference image" 'grep -q "^Reference image: https://" "$W/DESIGN.md"'
  check "world: the sidecar is marked as seeded" '[ "$(jq -r .seededFrom.world "$W/.impeccable/design.json" 2>/dev/null)" = "$PUBLIC_WORLD" ]'
  # The seed's fingerprint, so a local build from the same world can be shown to start from these exact files.
  fhash() { { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi; } 2>/dev/null | cut -d" " -f1; }
  info "world: seed sha256 DESIGN.md $(fhash "$W/DESIGN.md") design.json $(fhash "$W/.impeccable/design.json")"
  before=$(fhash "$W/DESIGN.md")
  (cd "$W" && "$BIN" world "$PUBLIC_WORLD" > "$H/world2.out" 2>&1); rc=$?
  check "world: a second run writes nothing and points at --print" '[ $rc = 0 ] && grep -q "already exists, so nothing was written" "$H/world2.out" && [ -n "$before" ] && [ "$(fhash "$W/DESIGN.md")" = "$before" ]'
  (cd "$W" && "$BIN" world "$PUBLIC_WORLD" --print > "$H/world-print.out" 2>/dev/null)
  check "world: --print hands over the seed as JSON" '[ "$(jq -r .id "$H/world-print.out" 2>/dev/null)" = "$PUBLIC_WORLD" ]'
  W2="$H/world-project-2"; mkdir -p "$W2"
  (cd "$W2" && "$BIN" world no-such-world-e2e > /dev/null 2> "$H/world404.err"); rc=$?
  check "world: an unknown id says so and writes nothing" '[ $rc = 1 ] && grep -q "^No world has the id no-such-world-e2e\." "$H/world404.err" && [ ! -e "$W2/DESIGN.md" ]'
  (cd "$W2" && "$BIN" world "$PRO_WORLD" > "$H/worldpro.out" 2> "$H/worldpro.err"); rc=$?
  # The account's own answer, not its display text: any paid plan (Enterprise too) has pro true.
  if [ "$("$BIN" whoami --json 2>/dev/null | jq -r .pro)" = true ]; then
    check "world: a Pro world seeds on a Pro plan" '[ $rc = 0 ] && [ -f "$W2/DESIGN.md" ]'
  else
    check "world: a Pro world on Free names Pro and the pricing page" '[ $rc = 1 ] && grep -q "needs Pro\. See impeccable.style/pricing" "$H/worldpro.err" && [ ! -e "$W2/DESIGN.md" ]'
  fi
fi

# 4c. Taste for the kind of work (REN-2325, REN-2326): focused reads and a recorded call.
#     Skipped where staging doesn't offer taste:write or the binary has no taste verb yet.
case "$scopes" in *" taste:write "*) taste=1 ;; *) taste=0; info "staging does not offer taste:write; taste skipped" ;; esac
if [ "$taste" = 1 ] && ! "$BIN" taste --help > /dev/null 2>&1; then taste=0; info "this binary has no taste verb; taste skipped"; fi
if [ "$taste" = 1 ]; then
  for kind in web slides motion; do
    (cd "$R" && "$BIN" taste --focus "$kind" --json) > "$H/taste-$kind.json" 2> "$H/taste-$kind.err"; rc=$?
    check "taste: --focus $kind reads (exit 0, JSON with a state, or taste is off)" '[ $rc = 0 ] && jq -e '"'"'(type == "object" and has("state")) or . == "Taste is off."'"'"' "$H/taste-$kind.json" >/dev/null'
    info "taste $kind: state $(jq -r .state "$H/taste-$kind.json" 2>/dev/null) rules $(jq -r '.rules|length' "$H/taste-$kind.json" 2>/dev/null) paused $(jq -r '.paused // false' "$H/taste-$kind.json" 2>/dev/null) $(head -c 160 "$H/taste-$kind.err")"
  done
  "$BIN" taste --focus nope > /dev/null 2> "$H/taste-bad.err"; rc=$?
  check "taste: an unknown kind is a usage error" '[ $rc != 0 ] && grep -q "web, slides or motion" "$H/taste-bad.err"'
  stamp="e2e $(date -u +%Y%m%dT%H%M%S) $$"
  note() { (cd "$R" && "$BIN" taste note --chose "Walk check $stamp: the plain list" --over "cards" --rule "Walk check $stamp: lists over cards in settings" --json) 2> "$H/taste-note.err"; }
  first=$(note | jq -r .outcome 2>/dev/null); second=$(note | jq -r .outcome 2>/dev/null)
  info "taste note: first $first, second $second $(head -c 160 "$H/taste-note.err")"
  check "taste note: records, or says taste is paused or full" 'case "$first" in recorded|paused|full) true ;; *) false ;; esac'
  check "taste note: the same call twice records once" '[ "$first" != recorded ] || [ "$second" = duplicate ]'
fi

# 5. Two sessions on one sign-in (pristine #4576): session B is a copy of A's stored
#    sign-in. Each forced refresh rotates the refresh token, so B's second refresh
#    presents a token A already used. Before #4576 that revoked the whole grant.
#    A refresh is forced by marking the stored access token expired; the CLI's own
#    refresh then runs. Tokens are never printed: only hashes of the refresh token
#    are compared.
creds() { ls "$1"/account/*/credentials.json 2>/dev/null | head -1; }
expire() { local f; f=$(creds "$1"); jq '.access_expires_at = 0' "$f" > "$f.tmp" && chmod 600 "$f.tmp" && mv "$f.tmp" "$f"; }
rhash() { jq -r '.refresh_token' "$(creds "$1")" | { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi; } | cut -c1-16; }
as_home() { local home=$1; shift; IMPECCABLE_HOME="$home" "$BIN" "$@"; }
A=$IMPECCABLE_HOME; B="$H/home-b"
cp -Rp "$A" "$B"
check "sibling: session B holds a copy of the sign-in" '[ -n "$(creds "$B")" ]'
r0=$(rhash "$A")
expire "$A"; as_home "$A" whoami > "$H/sa1.out" 2>&1; rc=$?
check "sibling: A refreshes and answers whoami" '[ $rc = 0 ] && grep -q "^Signed in to " "$H/sa1.out"'
check "sibling: A's refresh rotated its refresh token" '[ "$(rhash "$A")" != "$r0" ]'
expire "$B"; as_home "$B" whoami > "$H/sb1.out" 2>&1; rc=$?
check "sibling: B refreshes with the token A already used, and answers whoami" '[ $rc = 0 ] && grep -q "^Signed in to " "$H/sb1.out"'
check "sibling: B now holds its own refresh token" '[ "$(rhash "$B")" != "$(rhash "$A")" ] && [ "$(rhash "$B")" != "$r0" ]'
expire "$A"; as_home "$A" whoami > "$H/sa2.out" 2>&1; rc=$?
check "sibling: A refreshes again after B" '[ $rc = 0 ] && grep -q "^Signed in to " "$H/sa2.out"'
expire "$B"; as_home "$B" whoami > "$H/sb2.out" 2>&1; rc=$?
check "sibling: B refreshes again" '[ $rc = 0 ] && grep -q "^Signed in to " "$H/sb2.out"'
[ $rc = 0 ] || info "sibling B second refresh said: $(head -1 "$H/sb2.out" | cut -c1-160)"

# 5b. Still signed in: status reads the account's setup, and a second login opens nothing.
(cd "$R2" && exec "$BIN" status) > "$H/status.out" 2> "$H/status.err"; rc=$?
# A finished setup has no Next line, so any of the setup read's lines will do.
check "setup: status reads the account's setup" '[ $rc = 0 ] && grep -qE "^(Connected|Not connected yet|Next): " "$H/status.err" "$H/status.out"'
[ $rc = 0 ] || info "setup: status said: $(head -2 "$H/status.err" | tr '\n' ' ' | cut -c1-200)"
# A second login must neither print a link nor wait: bounded at 30 s.
(cd "$R2" && exec "$BIN" login --no-browser) > "$H/login3.out" 2> "$H/login3.err" &
p=$!
for _ in $(seq 1 150); do kill -0 "$p" 2>/dev/null || break; sleep 0.2; done
if kill -0 "$p" 2>/dev/null; then kill "$p" 2>/dev/null; fi
wait "$p"; rc=$?
check "setup: a second login says so and opens nothing" '[ $rc = 0 ] && ! grep -q "^https://" "$H/login3.out" && grep -q "^Already signed in to " "$H/login3.err"'

# 5c. Journey 3: a saved critique says where it went, in one line after its path.
critique() {
  printf '# Critique\nThe header crowds the first screen.\n' > "$R2/critique-body.md"
  (cd "$R2" && IMPECCABLE_CRITIQUE_META='{"target":"the homepage","total_score":28,"max_score":40,"na_heuristics":"","p0_count":1,"p1_count":2}' \
    exec "$BIN" critique-storage write index.html critique-body.md) > "$H/$1.out" 2> "$H/$1.err"
}
if [ $critiques = 1 ]; then
  : > "$R2/index.html"
  critique critique1; rc=$?
  saved=$(sed -n 2p "$H/critique1.out")
  check "critique: a signed-in save prints its app link" '[ $rc = 0 ] && [ -f "$(sed -n 1p "$H/critique1.out")" ] && case "$saved" in "Saved to Impeccable: https://"*) true ;; *) false ;; esac'
  info "critique: the save said: ${saved:-nothing} $(head -c 200 "$H/critique1.err" | tr '\n' ' ')"
fi

# 5b. Loop's first minute (REN-2886): signed in, `loop connect --mcp-only` gives the agent the
#     local server; the agent posts a card through it; the person answers it on the web (the
#     host does, as the seeded test person, through `staging-admin loop-answer <id>`); the agent
#     reads the answer. The agent here is this script speaking MCP to the server connect wrote,
#     exactly as the agent's harness would start it.
LH="$H/loop-home"; mkdir -p "$LH/.claude" "$H/loop-bin"
cat > "$H/loop-bin/claude" <<'SH'
#!/bin/sh
if [ "$1" = mcp ] && [ "$2" = add-json ]; then printf '{"mcpServers":{"%s":%s}}\n' "$5" "$6" > "$HOME/.claude.json"; fi
SH
chmod +x "$H/loop-bin/claude"
t0=$SECONDS
env -u CLAUDE_CONFIG_DIR HOME="$LH" PATH="$H/loop-bin:$PATH" IMPECCABLE_CLAUDE_BIN="$H/loop-bin/claude" IMPECCABLE_CODEX_BIN="$H/loop-bin/no-codex" \
  "$BIN" loop connect --mcp-only --agent claude --json > "$H/loop-connect.out" 2> "$H/loop-connect.err"; rc=$?
check "loop: connect gives the agent Impeccable" '[ $rc = 0 ] && [ "$(jq -r ".agents[0].result" "$H/loop-connect.out" 2>/dev/null)" = connected ]'
info "loop: connect took $((SECONDS - t0)) s"
server=$(jq -c '.mcpServers.impeccable' "$LH/.claude.json" 2>/dev/null)
if [ -z "$server" ] || [ "$server" = null ]; then
  fail "loop: connect wrote the agent's server"
else
  mapfile -t sargs < <(jq -r '.args[]' <<<"$server")
  senv=(); while IFS= read -r kv; do senv+=("$kv"); done < <(jq -r '(.env // {}) | to_entries[] | "\(.key)=\(.value)"' <<<"$server")
  coproc MCP { exec env HOME="$LH" "${senv[@]}" "$(jq -r .command <<<"$server")" "${sargs[@]}" 2> "$H/loop-mcp.err"; }
  mcp_send() { printf '%s\n' "$1" >&"${MCP[1]}"; }
  # The reply to request $1 within $2 seconds; replies may come in any order.
  mcp_reply() {
    local want=$1 until=$((SECONDS + $2)) line
    while [ $SECONDS -lt $until ]; do
      IFS= read -r -t 5 line <&"${MCP[0]}" || { [ -n "${MCP_PID:-}" ] && kill -0 "$MCP_PID" 2>/dev/null && continue; return 1; }
      [ "$(jq -r '.id // empty' <<<"$line" 2>/dev/null)" = "$want" ] && { printf '%s' "$line"; return 0; }
    done
    return 1
  }
  # A tool result's JSON: structured content when given, else the first text block.
  mcp_result() { jq -c '.result.structuredContent // (.result.content[0].text | fromjson? ) // .result' 2>/dev/null; }
  call() { jq -nc --argjson id "$1" --arg name "$2" --argjson args "$3" '{jsonrpc:"2.0",id:$id,method:"tools/call",params:{name:$name,arguments:$args}}'; }
  mcp_send '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"e2e"}}}'
  r=$(mcp_reply 1 60); check "loop: the agent's server starts" '[ -n "$r" ] && [ "$(jq -r ".result.serverInfo.name // empty" <<<"$r")" != "" ]'
  mcp_send '{"jsonrpc":"2.0","method":"notifications/initialized"}'
  mcp_send '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
  r=$(mcp_reply 2 60); names=$(jq -r '[.result.tools[]?.name] | join(" ")' <<<"$r" 2>/dev/null)
  check "loop: the agent is offered loop.post and loop.answer" '[[ " $names " == *" loop.post "* && " $names " == *" loop.answer "* ]]'
  key="e2e-first-minute-$(date +%s)-$RANDOM"
  post=$(jq -nc --arg key "$key" '{title:"Which accent should the first page use?",notes:"Both pass contrast on white. Violet matches the logo; teal reads calmer.",priority:"normal",target:{type:"none"},question_key:$key,request_id:$key,from:"first-minute",model:"e2e",effort_minutes:1,interaction:{kind:"choose",options:[{id:"violet",label:"Violet"},{id:"teal",label:"Teal"}],recommended:"violet"}}')
  t1=$SECONDS
  mcp_send "$(call 3 loop.post "$post")"
  r=$(mcp_reply 3 60); posted=$(mcp_result <<<"$r"); card=$(jq -r '.id // empty' <<<"$posted" 2>/dev/null)
  check "loop: the agent posts a card" '[[ "$card" =~ ^[0-9a-f-]{36}$ ]]'
  [ -n "$card" ] || info "loop: post said: $(jq -c '.result // .error' <<<"$r" 2>/dev/null | cut -c1-300)"
  info "loop: post took $((SECONDS - t1)) s; Loop connected: $(jq -r '.loop.connected | tostring' <<<"$posted" 2>/dev/null)"
  if [[ "$card" =~ ^[0-9a-f-]{36}$ ]]; then
    # The person answers on the web (the host, in the background) while the agent waits as it does after posting:
    # loop.answer with wait_seconds, no id, again until it hears. The answer's own answeredAt, against the moment the
    # wait returned, is how late the agent heard.
    t2=$SECONDS
    (cd "$PRISTINE" && bun run --silent staging-admin loop-answer "$card" 2>&1 | grep -E '^(answered|refused:)' | tail -1) > "$H/loop-answer.out" &
    answer_pid=$!
    waited=""; heard_at=""
    for i in 1 2 3 4 5 6; do
      mcp_send "$(call $((20 + i)) loop.answer "$(jq -nc '{from:"first-minute",wait_seconds:25}')")"
      r=$(mcp_reply $((20 + i)) 40); waited=$(mcp_result <<<"$r")
      tr -d '\n' <<<"$waited" | grep -q '"violet"' && { heard_at=$(date -u +%s.%N); break; }
    done
    wait "$answer_pid"; host_done=$(date -u +%s.%N); answer=$(cat "$H/loop-answer.out")
    # The host shoots the answered page (about 2 s) after the answer is accepted, so hearing up to then is hearing at once.
    [ -n "$heard_at" ] && info "loop: the agent heard $(awk -v a="$host_done" -v b="$heard_at" 'BEGIN{d=b-a; printf "%.1f s %s", (d<0?-d:d), (d<0?"before":"after")}') the host finished answering"
    check "loop: the person answers it on the web" '[ "${answer%% *}" = answered ]'
    info "loop: web said: ${answer:-nothing}; took $((SECONDS - t2)) s"
    check "loop: the agent's wait hears the answer" '[ -n "$heard_at" ]'
    answered_at=$(jq -r '[.. | objects | (.answeredAt? // .answered_at? // .at?) // empty | strings] | first // empty' <<<"$waited" 2>/dev/null)
    info "loop: the wait's reply has fields $(jq -c '[.. | objects | keys[]] | unique' <<<"$waited" 2>/dev/null | cut -c1-300)"
    if [ -n "$heard_at" ] && [ -n "$answered_at" ]; then
      info "loop: the agent heard $(awk -v a="$(date -u -d "$answered_at" +%s.%N)" -v b="$heard_at" 'BEGIN{printf "%.1f", b-a}') s after the answer was saved"
    fi
    # Then by id, as an agent does to read one card in full.
    t3=$SECONDS; got=""
    for i in 1 2 3 4 5 6; do
      mcp_send "$(call $((10 + i)) loop.answer "$(jq -nc --arg id "$card" '{id:$id,from:"first-minute",wait_seconds:20}')")"
      r=$(mcp_reply $((10 + i)) 40); got=$(mcp_result <<<"$r")
      tr -d '\n' <<<"$got" | grep -q '"violet"' && break
    done
    check "loop: the agent reads the person's answer" 'tr -d "\n" <<<"$got" | grep -q "\"violet\""'
    info "loop: reading the card by id took $((SECONDS - t3)) s; it said $(jq -c '[.. | objects | select(has("state")) | .state] | unique' <<<"$got" 2>/dev/null | cut -c1-120)"
    info "loop: first minute took $((SECONDS - t0)) s from connect to the agent holding the answer"
  fi
  exec {MCP[1]}>&-
  wait "$MCP_PID" 2>/dev/null
fi

# 6. Sign out (A). That revokes the grant, so B's next refresh must fail too.
"$BIN" logout > "$H/logout.out" 2>&1; rc=$?
check "logout: exits 0" '[ $rc = 0 ]'
"$BIN" whoami > "$H/whoami2.out" 2>&1
check "logout: whoami says not signed in" 'grep -q "^Not signed in" "$H/whoami2.out"'
if [ $critiques = 1 ]; then
  critique critique2; rc=$?
  check "critique: a signed-out save suggests signing in" '[ $rc = 0 ] && [ "$(sed -n 2p "$H/critique2.out")" = "Keep this critique'"'"'s history: npx impeccable login" ]'
  critique critique3
  check "critique: the suggestion is once a day per project" '[ -z "$(sed -n 2p "$H/critique3.out")" ]'
fi
expire "$B"; as_home "$B" whoami > "$H/sb3.out" 2>&1; rc=$?
check "sibling: after sign-out, B's refresh is refused" '[ $rc != 0 ] && grep -q "^Your sign-in expired" "$H/sb3.out"'
info "sibling B after sign-out said: $(head -1 "$H/sb3.out" | cut -c1-160)"

# 7. CLI-first setup (REN-1918, REN-2507): `loop connect --mcp-only` gives an agent the local
#    server, pinned to staging, without the Loop app. It needs no sign-in of the agent's own.
# A stand-in `claude` in a home of its own: it records its arguments and writes the entry
# as Claude Code does. Nothing reaches this machine's real agents.
AH="$H/agent-home"; mkdir -p "$AH/.claude" "$H/bin"
cat > "$H/bin/claude" <<'SH'
#!/bin/sh
printf '%s\t' "$@" >> "$HOME/claude.calls"; echo >> "$HOME/claude.calls"
if [ "$1" = mcp ] && [ "$2" = add-json ]; then printf '{"mcpServers":{"%s":%s}}\n' "$5" "$6" > "$HOME/.claude.json"; fi
SH
chmod +x "$H/bin/claude"
env -u CLAUDE_CONFIG_DIR HOME="$AH" PATH="$H/bin:$PATH" IMPECCABLE_CLAUDE_BIN="$H/bin/claude" IMPECCABLE_CODEX_BIN="$H/bin/no-codex" \
  "$BIN" loop connect --mcp-only --agent claude --json > "$H/mcp.out" 2> "$H/mcp.err"; rc=$?
check "setup: --mcp-only connects Claude Code without Loop" '[ $rc = 0 ] && [ "$(jq -r ".agents[0].result" "$H/mcp.out" 2>/dev/null)" = connected ]'
check "setup: the server is the local one, on this issuer" '[ "$(jq -r ".mcpServers.impeccable.args[0]" "$AH/.claude.json" 2>/dev/null)" = mcp ] && [ "$(jq -r ".mcpServers.impeccable.env.IMPECCABLE_ACCOUNT_URL" "$AH/.claude.json" 2>/dev/null)" = "$ISSUER" ]'
launcher=$(jq -r '.mcpServers.impeccable.command' "$AH/.claude.json" 2>/dev/null)
check "setup: its launcher runs this engine" '[ -x "$launcher" ] && "$launcher" --version 2>/dev/null | grep -q .'
[ $rc = 0 ] || info "setup: --mcp-only said: $(cat "$H/mcp.out" "$H/mcp.err" | tr '\n' ' ' | cut -c1-300)"

finish
