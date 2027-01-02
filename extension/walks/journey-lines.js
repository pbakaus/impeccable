// What every door says when a journey is refused or ends early, keyed by the service's code: one row per code, one line
// per door. `refused` is a start refused, `ended` a journey that ended early, `chrome` why Chrome never took one that
// ended `no-browser` (the service's `why`), and `answer` an answer that couldn't be used. `cli` is the terminal,
// `panel` the side panel, `mcp` the person's agent. A null line is a door that never meets the code. `facts` names the
// shared facts every line of the row must state, as `{name}`. A `-no-page`, `-no-step`, `-no-status` or `-pr` key is
// the same door's line when that value is missing or the start or list was by pull request, `-own` for one outside a
// repository, in the person's own space, and `-held-too-long` for a journey that ended that way; `mcp-repo`,
// `mcp-owner` and `mcp-apps` are the agent's line when it has that value to name, `cli-personas` and `cli-saved` the
// terminal's line when that list was refused, where nothing was being started, and `cli-no-workspace` and `cli-moved`
// the terminal's line for the service's `why` on `no-access`. `{name|fallback}` falls back when the door has no value
// for it. `aliases` names, per door, the row a code an older service sends is read as.
//
// Read by the engine (crates/account/src/journeys/lines.rs), the extension (walks/panel/copy.js) and the service, which
// keeps a copy. Everything after `export default` is plain JSON, so all three parse it the same way: keep it that way.
export default {
  "facts": {
    "answer-wait": "five minutes",
    "held-wait": "ten minutes",
    "chrome-wait": "five minutes",
    "plan-life": "30 minutes",
    "spend-pause": "24 hours",
    "trial": "14-day trial",
    "no-credit": "No credit was used.",
    "store": "https://chromewebstore.google.com/detail/impeccable/bdkgmiklpdmaojlpflclinlofgjfpabf"
  },
  "refused": {
    "not-enabled": {
      "cli": "Journeys aren't on for this workspace yet.",
      "panel": "Journeys aren’t on for this workspace yet.",
      "mcp": "Journeys aren't on for this workspace yet. Omit workspace and repo to run in your own space with Pro, or check Settings › Plan and billing."
    },
    "not-signed-in": {
      "cli": null,
      "panel": null,
      "mcp": null,
      "note": "The terminal says its sign-in line instead. The other doors sign in before they ask."
    },
    "no-access": {
      "cli": "You can't start journeys in {repo}. Ask someone with access to add you.",
      "cli-list-pr": "You can't see the journeys on {repo}#{pr}: you can't read that repository on GitHub, or it isn't connected to Impeccable.",
      "cli-personas": "You can't see {repo|that repository}'s personas with this sign-in. If the repository moved or was renamed, name it with --repo owner/name. Otherwise ask someone with access to add you.",
      "cli-saved": "You can't see {repo|that repository}'s saved journeys with this sign-in. If the repository moved or was renamed, name it with --repo owner/name. Otherwise ask someone with access to add you.",
      "cli-no-workspace": "None of your Impeccable workspaces is {owner|that repository's owner}, so journeys can't reach {repo|that repository}. If the repository moved or was renamed, name it with --repo owner/name. Otherwise ask someone at {owner|the owner} to add you.",
      "cli-moved": "{repo|That repository} has moved or been renamed on GitHub. Name it as it is now with --repo owner/name.",
      "panel": null,
      "mcp": "The person can't start journeys there. Ask them to get someone with access to add them, or start it in their own space (leave out workspace and repo).",
      "mcp-repo": "The person can't start journeys in {repo}. Ask them to get someone with access to add them, or start it in their own space (leave out workspace and repo).",
      "note": "`mcp-repo` when the agent named the repository. The terminal reads `cli-no-workspace` and `cli-moved` when the service's `why` is `no-workspace` or `moved`, for a start and a list alike; for `no-push` or `no-read`, or no `why`, its command's own line."
    },
    "no-github": {
      "cli": "This sign-in has no GitHub access to {repo|that repository}, so journeys can't reach it. 1. Run `{login}` and sign in with GitHub. 2. Run this again.",
      "panel": null,
      "mcp": null,
      "note": "The terminal's own."
    },
    "bad-request": {
      "cli": "This version of Impeccable is out of date. Update it, or use `npx impeccable@latest`, then run this again.",
      "panel": null,
      "mcp": "Check the inputs: url is an http or https page, task a line or two."
    },
    "no-repo": {
      "cli": "{repo} isn't connected to Impeccable yet. Run `{setup}` to set it up, then run this again.",
      "panel": "This persona’s repository isn’t connected any more. Pick another.",
      "mcp": "{repo|That repository} isn't connected to Impeccable. Ask the person to set it up with `npx impeccable`, or start it in their own space (leave out workspace and repo)."
    },
    "no-app": {
      "cli": "{repo} has no app called {app}. Add --app <key>, the end of the app's address in Impeccable (…/apps/{repo-name}/<key>).",
      "panel": null,
      "mcp": "That repository has no app by that name. Ask the person which one to use; apps lists them.",
      "mcp-apps": "{repo|That repository} has no app called {app}. Its apps are {apps}. Ask the person which one to use.",
      "note": "`mcp-apps` when the service sent the repository's apps."
    },
    "no-cast": {
      "cli": "{app} has no personas yet, so there's no one to take the journey. Add personas to it in Impeccable first.",
      "cli-own": "You have no personas yet, so there's no one to take the journey. Make one in Impeccable first.",
      "panel": null,
      "mcp": "This app has no personas yet. Create one with persona.create."
    },
    "no-persona": {
      "cli": "{app} has no persona called {persona}. See them with `{personas}`, or leave out --as.",
      "cli-own": "You have no persona called {persona}. See yours with `{personas}`, or leave out --as.",
      "panel": "This persona isn’t in an app you can reach. Pick another.",
      "mcp": "No persona by that name. Ask the person which one, or make a new one with persona.create."
    },
    "ambiguous-persona": {
      "cli": "Two of your personas are called {persona}. Pick one by its short name with --as, or rename one in Impeccable.",
      "panel": null,
      "mcp": null,
      "note": "The terminal's own. The agent's door says `ambiguous`."
    },
    "ambiguous": {
      "cli": null,
      "panel": null,
      "mcp": "Two personas have that name. Ask the person which one they mean."
    },
    "no-errand": {
      "cli": "{app} has no saved journey called {workflow}. Run `{saved}` to see them.",
      "panel": null,
      "mcp": null
    },
    "slug-taken": {
      "cli": "{app} already has a saved journey called {save}. Save this one under another name.",
      "panel": null,
      "mcp": null
    },
    "errands-full": {
      "cli": "{app} has as many saved journeys as it can hold. Archive one in Impeccable, then save this one again.",
      "panel": null,
      "mcp": null
    },
    "no-browser": {
      "cli": "Impeccable can't run journeys right now. That's on Impeccable's side. Try again later.",
      "panel": null,
      "mcp": "Impeccable can't run journeys right now. The problem is on Impeccable's side. Tell the person to try again later.",
      "note": "Refused at the start, it is the service that has no way to Chrome just now, never the person's extension."
    },
    "not-built": {
      "cli": "Impeccable can't run journeys right now. That's on Impeccable's side. Try again later.",
      "panel": null,
      "mcp": "Impeccable can't run journeys right now. The problem is on Impeccable's side. Tell the person to try again later."
    },
    "bad-url": {
      "cli": "A journey can't open {url}. It opens public websites, your previews and localhost. Check the address, then run this again.",
      "cli-pr": "Impeccable can't open the preview of pull request #{pr} for a journey. Give --url with an address to start on instead.",
      "cli-cloud": "A cloud journey can't open {url}. It opens your previews only. For a public website or localhost, leave out --cloud so it runs in your Chrome.",
      "panel": "A journey can’t open this page. It opens public sites and localhost, not private network addresses or Impeccable’s own pages.",
      "mcp": "A journey can't open {url|that address}. It opens public websites, previews Impeccable knows, and localhost. Ask the person for an address like that."
    },
    "private-url": {
      "cli": "A journey can't open {url}. It never opens private network addresses or ones with a password in them. Use a public address or localhost.",
      "panel": null,
      "mcp": "A journey can't open {url|that address}. It never opens private network addresses or ones with a password in them. Ask the person for a public address or localhost.",
      "note": "The agent's door sends `bad-url` for these addresses, with this line."
    },
    "needs-plan": {
      "cli": "Journeys can't open {url} on their own: they open the previews your host deploys for {repo}. Give --url with another address.",
      "panel": null,
      "mcp": "Impeccable doesn't recognize this preview, so the person must OK the plan first. Start again, and when the answer says needs_confirm, ask them."
    },
    "no-preview": {
      "cli": "Pull request #{pr} has no preview yet. Wait for it, or give --url.",
      "panel": null,
      "mcp": null
    },
    "no-outing": {
      "cli": "No journey of yours has that id. Check the id, or start a new journey.",
      "panel": null,
      "mcp": "No journey of yours has that id. Check the id."
    },
    "own-site": {
      "cli": "That site is one of Impeccable's own, so a journey can't open it in your Chrome. Start the journey at another address of your app.",
      "panel": null,
      "mcp": null,
      "note": "The agent's door refuses an answer for it instead (`answer`)."
    },
    "no-terms": {
      "cli": "This workspace hasn't accepted Impeccable's terms yet. Ask an owner to accept them in Impeccable, then run this again.",
      "panel": null,
      "mcp": "This workspace hasn't accepted Impeccable's terms. Ask the person to have an owner accept them in Impeccable, then ask you again."
    },
    "no-own-terms": {
      "cli": "You haven't accepted Impeccable's terms yet. Accept them in Impeccable, then run this again.",
      "panel": null,
      "mcp": null
    },
    "spent": {
      "facts": ["spend-pause"],
      "cli": "Journeys are paused in this workspace. They start again within {spend-pause}.",
      "panel": null,
      "mcp": "Journeys are paused in this workspace. They start again within {spend-pause}."
    },
    "too-many": {
      "cli": "That's a lot of journeys this hour. Try again later this hour.",
      "panel": "That’s a lot of journeys for now. Try again later.",
      "mcp": "That's a lot of journeys this hour. Try again later this hour.",
      "note": "The panel reads any 429 as this, so it names no hour."
    },
    "not-team": {
      "cli": "{owner}'s workspace doesn't include journeys. Ask an owner to add Team on its Plan page in Impeccable.",
      "panel": "Journeys in this workspace need Impeccable Team.",
      "mcp": "This workspace's plan doesn't include journeys. An owner can add Team on its Plan page, or start it in their own space (leave out workspace and repo).",
      "mcp-owner": "{owner}'s workspace plan doesn't include journeys. An owner can add Team on its Plan page, or start it in their own space (leave out workspace and repo).",
      "note": "`mcp-owner` when the agent's door knows whose workspace it is."
    },
    "not-pro": {
      "facts": ["trial"],
      "cli": "Journeys come with Impeccable Pro. Start your {trial} at {plan-page}",
      "panel": "Journeys come with Impeccable Pro. Start your {trial} on the Plan page in Impeccable.",
      "mcp": "The person's plan doesn't include journeys. They come with Impeccable Pro: the person can start a {trial} on the Plan page in Impeccable."
    },
    "bad-device": {
      "cli": "Journeys run on a phone, a tablet or a desktop. Pick one or more of those with --device.",
      "panel": null,
      "mcp": "device is desktop, mobile or tablet."
    },
    "screen-reader": {
      "cli": "{persona|This persona} uses a screen reader, and a journey in your Chrome can't do that yet. Pick another persona with --as.",
      "panel": null,
      "mcp": "That persona uses a screen reader, and a journey in Chrome can't do that yet. Ask the person to pick another persona."
    },
    "not-started": {
      "cli": "Impeccable is still reading {app}'s personas. Try again in a minute.",
      "panel": "Couldn’t start it on our side. Try again in a minute.",
      "mcp": "Impeccable couldn't start the journey just now. Try again in a minute.",
      "note": "The terminal meets it when the cast can't be read just now, so it says so."
    },
    "busy": {
      "cli": null,
      "panel": "A journey is already running. Wait for it to finish.",
      "mcp": null,
      "note": "Sent only to the side panel's own start."
    },
    "no-plan": {
      "cli": null,
      "panel": "Couldn’t make a plan. Try again.",
      "mcp": null,
      "note": "The side panel's own, when Impeccable couldn't write the plan it asked for (a 502)."
    },
    "no-credits": {
      "cli": "You're out of journey credits. The Plan page in Impeccable shows how to get more. Then run this again.",
      "panel": null,
      "mcp": "The person is out of journey credits. The Plan page in Impeccable shows how to get more."
    },
    "wallet-frozen": {
      "cli": "Journeys are paused because of a payment hold on this account. Email support@impeccable.style to sort it out.",
      "panel": null,
      "mcp": "Journeys are paused because of a payment hold on this account. Email support@impeccable.style to resolve it."
    },
    "seat-held": {
      "cli": "You're waiting for a Team seat, so nothing started. Ask an owner to sort it out on the Plan page in Impeccable.",
      "panel": null,
      "mcp": "The person is waiting for a Team seat, so nothing started. Ask them to have an owner sort it out on the Plan page."
    },
    "seats-full": {
      "cli": "All of your team's seats are in use this month. Ask an owner to add a seat.",
      "panel": null,
      "mcp": "All of the team's seats are in use this month. Ask the person to have an owner add a seat."
    },
    "bad-plan": {
      "facts": ["plan-life"],
      "cli": "That plan has run out or is for another journey (plans last {plan-life} and start one journey). Run the journey again without --plan for a new one.",
      "panel": "That plan has run out or is for another journey (plans last {plan-life} and start one journey). Send the task again.",
      "mcp": "That plan has run out or is for another journey (plans last {plan-life} and start one journey). Call journey.start without plan for a new one.",
      "mcp-used": "That plan has already started a journey (plans last {plan-life} and start one journey). Call journey.start without plan for a new one.",
      "note": "Only the agent's door can tell a plan already used from one that ran out."
    },
    "no-extension": {
      "cli": null,
      "panel": null,
      "mcp": "The person's Chrome doesn't have the Impeccable extension set up. Ask the person to: 1. Install it: {store} 2. Sign in to it with this same account. 3. Ask you again.",
      "note": "The terminal says it from the start answer's `chrome`."
    },
    "no-scope": {
      "cli": null,
      "panel": null,
      "mcp": "This connection isn't allowed to run journeys. Ask the person to: 1. Type /mcp in Claude Code. 2. Choose Impeccable, then Re-authenticate. 3. Ask you again.",
      "note": "The terminal and the panel ask for a fresh sign-in instead."
    },
    "no-share": {
      "cli": null,
      "panel": null,
      "mcp": "That link doesn't open a journey. It may have been turned off or run out; ask whoever shared it for a new one."
    }
  },
  "ended": {
    "paused": {
      "cli": "Impeccable was paused when this journey was asked for, so it didn't start. Run it again in a few minutes.",
      "panel": null,
      "mcp": "Impeccable was paused when this journey was asked for, so it didn't start. Start it again in a few minutes."
    },
    "plan": {
      "cli": "The journey didn't start because your plan no longer includes journeys. Check the Plan page in Impeccable.",
      "panel": null,
      "mcp": "The journey didn't start because the person's plan no longer includes journeys. They can check the Plan page in Impeccable."
    },
    "no-cast": {
      "cli": "{persona|That persona} isn't one of {app}'s personas any more, so nothing started. Pick another with --as, then run this again.",
      "cli-own": "{persona|That persona} isn't one of your personas any more, so nothing started. Pick another with --as, then run this again.",
      "panel": null,
      "mcp": "{persona|That persona} isn't one of this app's personas any more, so nothing started. Ask the person to pick another, then start again."
    },
    "no-persona": {
      "cli": "{persona|That persona} isn't one of {app}'s personas any more, so nothing started. Pick another with --as, then run this again.",
      "cli-own": "{persona|That persona} isn't one of your personas any more, so nothing started. Pick another with --as, then run this again.",
      "panel": null,
      "mcp": "{persona|That persona} isn't one of this app's personas any more, so nothing started. Ask the person to pick another, then start again."
    },
    "bad-url": {
      "cli": "A journey can't open {url|that address}. It opens public websites, your previews and localhost. Check the address, then run this again.",
      "panel": null,
      "mcp": "A journey can't open {url|that address}. It opens public websites, previews Impeccable knows, and localhost. Ask the person for an address like that.",
      "note": "Refused before any page loaded, so never that the site is down."
    },
    "unreachable": {
      "cli": "{url|The start page} didn't load, so the journey couldn't begin. Check the site is up, then run this again.",
      "panel": null,
      "mcp": "{url|The start page} didn't load, so the journey couldn't begin. Ask the person to check the site is up, then start again."
    },
    "no-browser": {
      "facts": ["chrome-wait"],
      "cli": "The journey didn't begin in your Chrome within {chrome-wait}, so it ended. Open Chrome, and check the Impeccable extension is on at chrome://extensions and signed in with this same account, then run this again.",
      "panel": null,
      "mcp": "The journey didn't begin in the person's Chrome within {chrome-wait}, so it ended. Ask the person to open Chrome, and check Impeccable is installed and on at chrome://extensions and signed in with this same account, then start it again.",
      "note": "The line when the service doesn't say why Chrome never took it."
    },
    "protocol": {
      "facts": ["store"],
      "cli": "Your Impeccable extension is too old for this journey. 1. Update it: {store} 2. Run this again.",
      "panel": null,
      "mcp": "The person's Impeccable extension is too old for this journey. Ask the person to: 1. Update it: {store} 2. Ask you again."
    },
    "no-cover": {
      "facts": ["store"],
      "cli": "Your Impeccable extension is too old for this journey. 1. Update it: {store} 2. Run this again.",
      "panel": null,
      "mcp": "The person's Impeccable extension is too old for this journey. Ask the person to: 1. Update it: {store} 2. Ask you again."
    },
    "screen-reader": {
      "facts": ["store"],
      "cli": "Your Impeccable extension is too old for this journey. 1. Update it: {store} 2. Run this again.",
      "panel": null,
      "mcp": "The person's Impeccable extension is too old for this journey. Ask the person to: 1. Update it: {store} 2. Ask you again."
    },
    "browser-gone": {
      "cli": "Chrome was closed, or went offline, before the journey finished. Keep Chrome open, then run this again.",
      "panel": null,
      "mcp": "Chrome was closed, or went offline, before the journey finished. Ask the person to keep Chrome open, then start it again."
    },
    "hub-closed": {
      "cli": "Chrome was closed, or went offline, before the journey finished. Keep Chrome open, then run this again.",
      "panel": null,
      "mcp": "Chrome was closed, or went offline, before the journey finished. Ask the person to keep Chrome open, then start it again."
    },
    "tab-closed": {
      "cli": "The journey's tab was closed, so it stopped. Leave the tab open, then run this again.",
      "panel": "The tab was closed.",
      "mcp": "The journey's tab was closed, so it stopped. Ask the person to leave the tab open, then start it again."
    },
    "debugger-busy": {
      "cli": "Chrome already has DevTools or another debugger open on that tab. Close DevTools on that tab, then run this again.",
      "panel": null,
      "mcp": "Chrome already has DevTools or another debugger open on that tab. Ask the person to close DevTools on that tab, then start the journey again."
    },
    "bad-parts": {
      "cli": "Something went wrong on Impeccable's side partway through. Run this again.",
      "panel": null,
      "mcp": "Something went wrong on Impeccable's side partway through. Start it again."
    },
    "session-failed": {
      "cli": "Something went wrong on Impeccable's side partway through. Run this again.",
      "panel": null,
      "mcp": "Something went wrong on Impeccable's side partway through. Start it again."
    },
    "hub-refused": {
      "cli": "Impeccable lost the journey on its side. Run this again.",
      "panel": null,
      "mcp": "Impeccable lost the journey on its side. Start it again."
    },
    "not-stored": {
      "cli": "Impeccable lost the journey on its side. Run this again.",
      "panel": null,
      "mcp": "Impeccable lost the journey on its side. Start it again."
    },
    "job-lost": {
      "cli": "Impeccable lost the journey on its side. Run this again.",
      "panel": null,
      "mcp": "Impeccable lost the journey on its side. Start it again."
    },
    "left-site": {
      "cli": "Partway through, your page sent the journey to another website, so it stopped there. See where: {page}",
      "cli-no-page": "Partway through, your page sent the journey to another website, so it stopped there.",
      "panel": "The page left {host|the allowed address}.",
      "mcp": "Partway through, the page sent the journey to another website, so it stopped there. Its steps are at {page}"
    },
    "held-too-long": {
      "facts": ["held-wait", "no-credit"],
      "cli": "The journey waited on you for over {held-wait} in all, so it ended. {no-credit} Run this again when you're ready.",
      "panel": "The journey waited on you for over {held-wait} in all, so it ended. {no-credit}",
      "mcp": "The journey waited on the person for over {held-wait} in all, so it ended. {no-credit} Start it again when they're ready."
    },
    "unanswered": {
      "facts": ["no-credit"],
      "cli": "No answer within {answer-wait}, so {persona|the persona} stopped. {no-credit} See the steps so far: {page}",
      "cli-no-page": "No answer within {answer-wait}, so {persona|the persona} stopped. {no-credit}",
      "panel": "No answer within {answer-wait}, so {persona|your persona} stopped. {no-credit}",
      "mcp": "Nobody answered {persona|the persona}'s question in time, so the journey ended. {no-credit} The steps so far are at {page}",
      "note": "The agent's line names no wait: an extension from before the five-minute change waits two minutes."
    },
    "walk-paused": {
      "facts": ["no-credit"],
      "cli": "We lost the connection to Chrome.\nThis doesn't mean your site is broken. {no-credit}\nAnother extension, like a password manager, can cause this. Turn your others off for this site, then run this again.\nStill happening? Email support@impeccable.style.",
      "panel": "We lost the connection to Chrome.\nThis doesn’t mean your site is broken. {no-credit}\nAnother extension, like a password manager, can cause this. Turn your others off for this site, then try again.\nStill happening? Write to us.",
      "mcp": "We lost the connection to Chrome. This doesn't mean the site is broken. {no-credit} Another extension, like a password manager, can cause this: ask the person to turn their others off for this site, then start it again. Still happening? Offer to tell Impeccable with feedback.send."
    },
    "sign-in": {
      "cli": "The first page asked to sign in, and {persona|the persona} had no working sign-in for it. 1. Add or check the app's sign-in in Impeccable. 2. Run this again.",
      "panel": null,
      "mcp": "The first page asked to sign in, and {persona|the persona} had no working sign-in for it. Ask the person to: 1. Add or check the app's sign-in in Impeccable. 2. Ask you again."
    },
    "sign-in-wall": {
      "cli": "The first page asked to sign in, and {persona|the persona} had no working sign-in for it. 1. Add or check the app's sign-in in Impeccable. 2. Run this again.",
      "panel": null,
      "mcp": "The first page asked to sign in, and {persona|the persona} had no working sign-in for it. Ask the person to: 1. Add or check the app's sign-in in Impeccable. 2. Ask you again."
    },
    "host-wall": {
      "cli": "The preview host's deployment protection (such as Vercel's) kept {persona|the persona} out before any page opened. 1. Save the host's bypass in the app's settings in Impeccable. 2. Run this again.",
      "panel": null,
      "mcp": "The preview host's deployment protection (such as Vercel's) kept {persona|the persona} out before any page opened. Ask the person to: 1. Save the host's bypass in the app's settings in Impeccable. 2. Ask you again."
    },
    "off-plan": {
      "cli": "At step {step} the page tried a change the plan didn't include, so the journey stopped there. Nothing was sent.",
      "cli-no-step": "Partway through, the page tried a change the plan didn't include, so the journey stopped there. Nothing was sent.",
      "panel": null,
      "mcp": "At step {step} the page tried a change the plan didn't include, so the journey stopped there. Nothing was sent.",
      "mcp-no-step": "Partway through, the page tried a change the plan didn't include, so the journey stopped there. Nothing was sent."
    },
    "person-gone": {
      "cli": "This journey ended because its account was turned off.",
      "panel": null,
      "mcp": "This journey ended because its account was turned off."
    },
    "switched-off": {
      "cli": "Journeys were switched off for this workspace, so this one stopped. Nothing after that was run.",
      "panel": "Journeys were switched off, so this one stopped.",
      "mcp": "Journeys were switched off under it, so it stopped."
    },
    "busy": {
      "cli": "Impeccable was too busy to start the journey. Run it again in a few minutes.",
      "panel": null,
      "mcp": "Impeccable was too busy to start the journey. Start it again in a few minutes."
    },
    "not-built": {
      "cli": "Impeccable can't finish this kind of journey yet. Try again after an update.",
      "panel": null,
      "mcp": null,
      "note": "Sent by older services only."
    }
  },
  "chrome": {
    "no-extension": {
      "facts": ["store"],
      "cli": "Your Chrome doesn't have the Impeccable extension set up yet. Journeys need it. 1. Install it: {store} 2. Sign in to it with this same account. 3. Run this again.",
      "panel": null,
      "mcp": "The person's Chrome doesn't have the Impeccable extension set up. Ask the person to: 1. Install it: {store} 2. Sign in to it with this same account. 3. Ask you again."
    },
    "extension-offline": {
      "facts": ["chrome-wait"],
      "cli": "Your Impeccable extension didn't check in from Chrome within {chrome-wait}, so the journey didn't begin and ended. Chrome may be closed, or the extension turned off, removed, or signed in with another account. 1. Open Chrome. 2. Check Impeccable is installed and on at chrome://extensions. 3. Check it's signed in with this same account. 4. Run this again.",
      "panel": null,
      "mcp": "The journey didn't begin in the person's Chrome within {chrome-wait}, so it ended. Ask the person to open Chrome, and check Impeccable is installed and on at chrome://extensions and signed in with this same account, then start it again.",
      "note": "The service can't tell Chrome closed from the extension turned off, removed, or signed in with another account, so the line names the fix for each."
    },
    "extension-outdated": {
      "facts": ["store"],
      "cli": "Your Impeccable extension is too old for this journey. 1. Update it: {store} 2. Run this again.",
      "panel": null,
      "mcp": "The person's Impeccable extension is too old for a journey started from chat: it asked about the site in Chrome instead of starting it, and nobody answered. Ask the person to: 1. Update it: {store} 2. Ask you again.",
      "note": "Chrome asked about the site after the start had already allowed it, which only an extension from before that yes does."
    },
    "site-unanswered": {
      "cli": "Your Impeccable extension asked about the site in Chrome and nobody answered, so the journey ended. Run this again and answer it in Chrome.",
      "panel": null,
      "mcp": "Their extension asked them about the site in Chrome and nobody answered. Start it again with journey.start.",
      "note": "Chrome asked about a site the start hadn't allowed, and no answer came."
    },
    "not-picked-up": {
      "facts": ["chrome-wait"],
      "cli": "Your Chrome had the journey but didn't begin it within {chrome-wait}, so it ended. Check it isn't busy with another journey, then run this again.",
      "panel": null,
      "mcp": "The person's Chrome had the journey but didn't begin it within {chrome-wait}, so it ended. Ask the person to check Chrome isn't busy with another journey, then start it again."
    }
  },
  "answer": {
    "nothing-needed": {
      "cli": "That journey isn't waiting on you: it has started, ended, or was answered already. See where it stands with `{status}`.",
      "panel": null,
      "mcp": "That journey isn't waiting for that now. Call journey.status to see what it needs, if anything."
    },
    "ended": {
      "cli": "Too late: the journey had already {how|ended}, so the answer wasn't used. See how it went with `{status}`.",
      "cli-no-status": "Too late: the journey had already {how|ended}, so the answer wasn't used.",
      "cli-held-too-long": "Too late: the journey had already ended after waiting on you for over {held-wait} in all, so the answer wasn't used. See how it went with `{status}`.",
      "panel": null,
      "mcp": "That journey had already ended, so the answer wasn't used.",
      "note": "The service says `nothing-needed`; a door that reads the journey again and finds it over says this. The agent's line goes on with how it ended, as journey.status says it."
    },
    "bad-request": {
      "cli": "Impeccable couldn't take that answer. Check the command and try again.",
      "panel": null,
      "mcp": "Give id and answer: yes, no or continue, with q (needs.q) for a question asked mid-walk."
    },
    "question-changed": {
      "cli": "The journey moved on to another question, so that answer wasn't used.",
      "panel": null,
      "mcp": "That question isn't the one waiting now, so nothing was kept. needs says what waits now, if anything: ask the person about that one."
    },
    "answer-in-chrome": {
      "cli": "This question can't be answered from here. Answer it in the Impeccable side panel in Chrome.",
      "panel": null,
      "mcp": "Nothing was kept. This Yes/No can only be answered in Chrome's side panel with their version of the extension. Ask the person to answer it there (or update the Impeccable extension), then call journey.status again."
    },
    "own-site": {
      "cli": null,
      "panel": null,
      "mcp": "That page is one of Impeccable's own, which Chrome never starts by itself, so it can't be allowed."
    },
    "not-started": {
      "cli": "That didn't go through. Try again in a minute.",
      "panel": null,
      "mcp": "That didn't go through just now. Try again in a minute."
    },
    "not-built": {
      "cli": "Impeccable can't take answers from the terminal yet. Answer in Chrome, on the journey's page.",
      "panel": null,
      "mcp": null,
      "note": "The terminal's own, when the service has no answer route."
    }
  },
  "aliases": {
    "chrome": {
      "site-not-allowed": {
        "cli": "extension-outdated",
        "mcp": "site-unanswered",
        "note": "The one code older services sent for both, read by each door as it read it then."
      }
    }
  }
};
