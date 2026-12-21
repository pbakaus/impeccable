// What every door says when a journey is refused or ends early, keyed by the service's code: one row per code, one line
// per door. `cli` is the terminal, `panel` the side panel, `mcp` the person's agent. A null line is a door that never
// meets the code. `facts` names the shared facts every line of the row must state, as `{name}`. A `-no-page`,
// `-no-step` or `-pr` key is the same door's line for when that value is missing or the start was by pull request.
// `{name|fallback}` falls back when the door has no value for it.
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
      "panel": null,
      "mcp": "The person can't start journeys there. Ask them to get someone with access to add them, or start it in their own space (leave out workspace and repo)."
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
      "panel": "This persona’s repository isn’t connected to Impeccable any more. Pick another.",
      "mcp": "That repository isn't connected to Impeccable. Ask the person to set it up with `npx impeccable`, or start it in their own space (leave out workspace and repo)."
    },
    "no-app": {
      "cli": "{repo} has no app called {app}. Add --app <key>, the end of the app's address in Impeccable (…/apps/{repo-name}/<key>).",
      "panel": null,
      "mcp": "That repository has no app by that name. Ask the person which one to use; apps lists them."
    },
    "no-cast": {
      "cli": "{app} has no personas yet, so there's no one to take the journey. Add personas to it in Impeccable first.",
      "panel": null,
      "mcp": "This app has no personas yet. Create one with persona.create."
    },
    "no-persona": {
      "cli": "{app} has no persona called {persona}. See them with `{personas}`, or leave out --as.",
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
      "note": "The agent's door refuses an answer for it, in journey.answer's own words."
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
      "panel": "This workspace’s plan doesn’t include journeys. Ask an owner to add Team on its Plan page in Impeccable.",
      "mcp": "This workspace's plan doesn't include journeys. An owner can add Team on its Plan page, or start it in their own space (leave out workspace and repo)."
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
      "panel": "Impeccable couldn’t start the journey just now. Try again in a minute.",
      "mcp": "Impeccable couldn't start the journey just now. Try again in a minute.",
      "note": "The terminal meets it when the cast can't be read just now, so it says so."
    },
    "no-credits": {
      "cli": "This month's journey credits are used up. Buy more on the Plan page in Impeccable, then run this again.",
      "panel": null,
      "mcp": "This month's journey credits are used up. The person can buy more on the Plan page in Impeccable."
    },
    "wallet-frozen": {
      "cli": "Journeys are paused because of a payment hold on this account. Email support@impeccable.style to sort it out.",
      "panel": null,
      "mcp": "Journeys are paused because of a payment hold on this account. Ask the person to email support@impeccable.style to sort it out."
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
      "panel": null,
      "mcp": "{persona|That persona} isn't one of this app's personas any more, so nothing started. Ask the person to pick another, then start again."
    },
    "no-persona": {
      "cli": "{persona|That persona} isn't one of {app}'s personas any more, so nothing started. Pick another with --as, then run this again.",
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
      "panel": "The journey’s tab was closed, so it stopped.",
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
      "panel": "Partway through, your page sent the journey away from {host|the allowed address}, so it stopped there.",
      "mcp": "Partway through, the page sent the journey to another website, so it stopped there. Its steps are at {page}"
    },
    "held-too-long": {
      "facts": ["held-wait", "no-credit"],
      "cli": "The journey waited on you for over {held-wait} in all, so it ended. {no-credit} Run this again when you're ready.",
      "panel": null,
      "mcp": "The journey waited on the person for over {held-wait} in all, so it ended. {no-credit} Start it again when they're ready.",
      "note": "The panel never hears this code yet: its walk ends as a dropped connection."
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
      "cli": "The journey paused in Chrome before it could read the page, so it ended. {no-credit} Run this again.",
      "panel": null,
      "mcp": "The journey paused in Chrome before it could read the page, so it ended. {no-credit} Start it again."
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
      "panel": "Journeys were switched off for this workspace, so this one stopped.",
      "mcp": "Journeys were switched off for this workspace, so this one stopped. Nothing after that was run."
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
  }
};
