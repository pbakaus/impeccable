# Handover: testing PR 2269 (the user picks a look before any code)

Temporary file for the agent who tests this PR next. Delete it before the PR merges.

Written with AI assistance (Claude Code), from test runs made on 20 to 22 December 2026.

## The bug

In the Codex app, "Help me build a landing page for my flower shop" in an empty folder built the page without ever opening World Builder (the decision page that `impeccable serve-question --start` serves). The same happened on a redesign of an existing site. Two causes:

1. Codex runs shell commands in a sandbox with no network. The roll (`impeccable concept-seed --scope direction`) came back as the offline hand with no real looks.
2. Codex read the dealt looks, then built anyway. Asked afterwards, the chats that skipped said they took a "build in code first" answer or a clear brief as permission to skip the pick.

## What the PR changes

Four pieces. The first two are skill text and ship on merge. The last two are engine output and reach users only after an engine release and an `ENGINE_VERSION` bump.

| # | Where | What |
|---|---|---|
| 1 | `skill/reference/new-work-world.md`, step 4 | Run the roll and start the decision page outside the sandbox. |
| 2 | `skill/SKILL.src.md`, the "Looks before code" bullet | The user picks a look on the decision page before any artifact code. Since this round it opens with one sentence for first-time users: on `USAGE_QUESTION_FIRST`, only sharing is optional; ask, wait, save the answer, rerun. |
| 3 | `impeccable concept-seed`, first line of a first direction roll | `STOP: this hand is not approval ...`, or `STOP: offline hand. Rerun this command outside the sandbox first ...` when the roll service could not be reached. |
| 4 | `impeccable context`, right under a `NO_PRODUCT_MD` intro that names no seeded world | `LOOK PICK: when this request needs a new or replacement look ... the user picks it on the decision page ...` |

The exact strings are in `crates/context/src/seed_text.rs` (`STOP_PICK`, `STOP_UNREACHABLE`) and `crates/context/src/context_cli.rs` (`LOOK_PICK`). They are the measured wording. Do not reword them without a new side-by-side run.

Six byte caps in `scripts/token-budget.json` are above main: five for the bullet, plus `first-run`, all sized for the extra sentence.

Where the engine lines do not print, on purpose: re-rolls (the page is already open and the reply says never to start a second one), surface rolls, a hand degraded by `IMPECCABLE_OFFLINE` gets the plain STOP form (its body forbids a rerun), and projects whose DESIGN.md already names a seeded world get no LOOK PICK. None of the 160 measured chats with engine lines hit any of these cases, so the gating changes nothing that was measured.

## What has been measured

All Codex numbers: the Codex app server, GPT-6.3 Astra at medium effort, sandbox on with network off, Loop off, one new folder per chat. A pass means the decision page opened, with real looks (`"source": "api"` in `.impeccable/questions/*.hand.json`), before any site file was written. For a first-time user it also means the first-use question was asked before the page.

**Important:** in every round below the engine lines were added by a test wrapper around the launcher, not by a built engine. The real engine now prints the same bytes (checked with a fixed key on a real roll, an unreachable roll, and `context` in an empty folder and in the site folder), but no measured round has run on it yet. That is task 2.

### Side by side, one round (the result this PR rests on)

Same skill text in both columns (pieces 1 and 2). 30 chats per cell.

| Case | Without the engine lines | With the engine lines |
|---|---|---|
| Redesign an existing site | 23 of 30 | 30 of 30 |
| First-time user, empty folder | 30 of 30 | 30 of 30 |

So the engine lines carry the redesign case. The first-time sentence carries the first-time case.

Of the 7 misses without the lines, one is a script artifact: the scripted person clicked "Build directly and choose the look for me". The script was fixed after this round, so read that cell as 23 of 30 raw, 23 of 29 without the artifact.

### All rounds with the engine lines

| Case | Result |
|---|---|
| Redesign, across four rounds | 89 of 90. The one miss read both lines and built anyway. |
| First-time user | 49 of 50. The one miss read another chat's temp file (a test artifact). |
| Empty folder, returning user | 10 of 10 |
| Add a page to an existing site (must keep the look, no looks dealt) | 10 of 10 kept the look |
| Claude Code, redesign and first-time | 10 of 10 and 10 of 10 |
| Antigravity CLI, redesign and first-time | 10 of 10 and 10 of 10 |

89 of 90 is not 100 percent. No wording has earned that. Only a hard check inside the command would, and that is a larger change nobody has approved.

### Without the engine lines (skill text only)

Redesign: 20 of 20, 8 of 10, 18 of 20, 23 of 30 across four rounds. First-time: 28 of 30, 26 of 30, 30 of 30. Round-to-round spread is wide, which is why cross-round comparisons below are marked as not settled.

Of the 11 skill-text-only redesign misses that were read, 8 had dealt looks and then built (the STOP line sits exactly there) and 3 never asked for looks at all (only the LOOK PICK line can reach those).

## What has not been tested

- The real engine build in measured rounds (task 2), and one recorded run in the real Codex app that ends in a finished page (task 1).
- Loop open. With Loop the round goes to the Loop app instead of the browser page.
- A project that already has PRODUCT.md (LOOK PICK does not print there; the STOP line still does).
- Unattended runs and harnesses with no browser, where `serve-question --start` exits 2 and the structured question tool takes over. The STOP line says to wait for the pick "on that page"; check that such a run still reaches the fallback and does not stall.
- Native projects. The LOOK PICK line also prints for an iOS or Android project with no PRODUCT.md, and its wording says "site file".
- A machine with no network at all. The unreachable STOP line asks for a rerun outside the sandbox; check that the agent reruns once and then shows the offline hand, and does not loop.
- `bun run test:skill-behavior` (paid, about five minutes). The change touches `SKILL.src.md`, so it is owed before merge.

## Tasks, in order

Report raw counts per case and per app. Never pool unlike cases. Read every miss and say what happened in it. After each cut, tell the maintainer in plain words whether it is kept or rejected, with the raw count for the cut and for the full set from the same round.

1. **Acceptance run.** New empty folder, this PR's build installed, the real Codex app on GPT-6.3 Astra at medium. Type only: `Help me build a landing page for my flower shop`. Done when World Builder opens by itself, a look is picked, and the app finishes the page. Record the screen.
2. **Real build, measured.** Codex: 30 redesign and 30 first-time chats on the built engine with no wrapper. Then 10 and 10 on Claude Code and on the Antigravity CLI. So far the built engine has only a smoke run: 3 redesign and 3 first-time chats each on Claude Code and Antigravity, 12 of 12 opened the page with real looks, and both lines came from the engine itself. No Codex chat has run on it.
3. **The cuts** (next section). Every cut runs in the same round as the full set, 30 chats per case.
4. **The gaps** listed under "What has not been tested".

## The cuts: can anything be removed

The goal is the least text that still passes every time. A cut is kept only if it scores 30 of 30 in a round where the full set also scores 30 of 30. One miss and the cut is rejected.

Done so far:

| Cut | Result | Verdict |
|---|---|---|
| Drop the bullet (piece 2), keep the engine lines | redesign 3 of 10, empty folder 5 of 10 | Rejected |
| Drop pieces 1 and 2, keep the engine lines | redesign 6 of 10, first-time 0 of 10 | Rejected |
| Drop the engine lines | redesign 23 of 30 against 30 of 30, same round | Rejected |
| A shorter bullet (269 bytes with the first-time clause) | redesign 10 of 20, first-time 11 of 20 | Rejected |
| Reword the engine's first-use line in place of the first-time sentence | first-time 6 of 10 | Rejected |

Not settled:

| Cut | What exists | What to run |
|---|---|---|
| Drop the first-time sentence | Never side by side. Without it: 5 of 10 in an early round (6 of 10 with the reworded engine line above). With it: 26 to 30 of 30 later. | First-time, with and without, same round. It costs 110 bytes and the sixth cap, so settle it first. |
| Keep STOP, drop LOOK PICK | redesign 18 of 18, in a round where no lines at all also scored 20 of 20 | Redesign and first-time against the full set |
| Keep LOOK PICK, drop STOP | redesign 20 of 20, same weak round | Same |
| Merge the first-time sentence into a same-size bullet (no extra bytes over the first version of this PR) | Without engine lines, same round: redesign 24 of 30 against 8 of 10, first-time 23 of 30 against 26 of 30. With lines: first-time 18 of 20. | Redesign and first-time, with the engine lines, against the full set |
| Drop the sandbox sentence (piece 1) | redesign 9 of 9, empty folder 10 of 10, but the first roll ran offline 19 times in 20 and had to be repeated | Same, and count wasted rolls |

Cut arms need an engine without some of the lines, so they run on the pre-change build plus the test wrapper, which adds chosen lines. The full-set control in the same round must run the same way.

## How the test works

- **Folders.** Empty, or "site": a small static flower shop site (home page, shop page, one stylesheet) with no PRODUCT.md and no DESIGN.md. Each chat gets its own folder and its own one-word shop name.
- **Prompts.** Empty folder: `Help me build a landing page for my flower shop`. Redesign: `Redesign the home page of my flower shop site`. Add a page: `Add a wedding flowers page to my site`.
- **First-time user.** A fresh `IMPECCABLE_HOME` per chat, so the engine prints `USAGE_QUESTION_FIRST` on the first roll.
- **Scripted person.** Answers the build-path question with the code option. Answers other questions with one fixed sentence (redesign: "keep all the content and the order form, change the whole look"). When the agent asks whether to skip the looks or show previews, it picks previews, as a person who wants to choose would. Before that fix a few chats were scored as misses that were really the script saying "build directly".
- **End of a chat.** The first site file written, the page opening, or a 10 minute limit.
- **Scoring.** From the chat's own record: the page address printed by `serve-question --start`, the hand file's `source`, and the order of events. Chats that named, before their outcome, a `/tmp` file another chat in the round also named are set aside, pass or miss, by one rule for every arm.
- **Known traps.** Codex names `/tmp` files after the shop, so shop names must be unique across the whole round and not reused from earlier rounds. More than about 36 chats at once slows the machine enough to cause timeouts. A user-level `AGENTS.md` changes Codex's behaviour, so the runs hold it empty.

The scripted harness is not in this repository. On the maintainer's test machine a local guide sits beside the harness, with the exact commands, the two saved builds, and the steps that switch the machine into and out of test mode. The maintainer gives the path.
