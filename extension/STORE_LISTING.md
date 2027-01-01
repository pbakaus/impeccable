# Chrome Web Store listing

Text for the Developer Dashboard, version 1.5.9, one section per field. Paste what is inside each block.
Keep it in step with `extension/manifest.json` and the code named beside each permission.

> Draft: the repository owner reviews this text before any of it is pasted.

It describes the store build (`dist/extension.zip`, from `bun run build:extension`) **with sign-in open in
production** (`impeccable_sign_in_open`). With sign-in closed, the side panel shows only Scan this page, and this
text must not be used.

Limits: [75 for the name](https://developer.chrome.com/docs/extensions/reference/manifest/name) and [132 for the short description](https://developer.chrome.com/docs/extensions/reference/manifest/description) are in Chrome's written docs. 16,000 for the description and 1,000 for the privacy fields are the counters in Google's screenshots of the [listing](https://developer.chrome.com/docs/webstore/cws-dashboard-listing) and [privacy](https://developer.chrome.com/docs/webstore/cws-dashboard-privacy) tabs. Check the counter when you paste.

## Store listing tab

### Name (10 of 75)

From the package. You can't type it in the dashboard.

```text
Impeccable
```

### Short description (126 of 132)

From the package (`description` in `manifest.json`). You can't type it in the dashboard.

```text
Check a page before you ship. See what looks vibe coded, what stands out and what's out of line. Copy the list for your agent.
```

### Description (2,390 of 16,000)

```text
Impeccable is the design bar for what you ship when you build with AI agents. Click the icon on any page to spot visual slop, check visual hierarchy, catch misaligned elements, and send clean fixes straight to your coding agent, all from Chrome's side panel.

Five instant design checks (free, no account needed)
Every check runs locally in your browser on any page, including localhost:

• Slop check: Catches the telltale signs of vibe-coded UI, including gradient text, nested cards, overused fonts, low contrast, and tiny type. Findings are listed in the panel and highlighted right on the page.
• Squint test: Blurs the page and takes out its color so you can see what stands out first, and whether it's the thing you meant.
• Notan test: Flattens the page into light, middle and dark tones so you can see whether your main button still stands out.
• Align check: Finds edges, icons, and corners that are slightly out of line.
• Heat map: Shows what draws attention first, calculated from the page's layout and contrast (no eye tracking).

Copy what you find in one click and paste it straight into Claude Code, Cursor, Codex, or any coding agent.

Go further with Impeccable Pro
Sign in with Impeccable Pro (starts with 14 days of everything in Pro) to close the whole design loop around your agent:

• Journeys with Personas: Pick a persona, describe a task, approve the plan, and watch them try your site live in your tab. See where real people get stuck or drop off, with a full replay and a Stop button always in reach.
• Browser tools for your coding agent: Let your own coding agent open, click, hover, drag, take screenshots, and read redacted console errors on sites you allow, through the Impeccable CLI.
• Live design previews: Pick any part of your local app and try new visual directions right in the browser, paired with the Impeccable Loop app.

Privacy and permissions
Free checks run locally in your browser and never upload your pages, screenshots, or findings. Extra Chrome permissions (debugger, tab groups, native messaging) are only used for Impeccable Pro features and never by free checks. When you run a Pro Journey, marked password, payment card, and one-time code fields are masked in screenshots; keep Journeys off private sites like banking or health.

Privacy policy: https://app.impeccable.style/privacy
Open source: https://github.com/pbakaus/impeccable
```

No rule count: the registry has 62 rules, but some can't fire in the extension, such as the four that need a
project's DESIGN.md.

### What's new (version notes for 1.5.9)

```text
Journeys now work on a site that is open inside a Claude artifact: the artifact loads, and your persona can click, scroll and type in it. If nothing a persona tries works, the side panel says they got stuck and what to do. If Chrome drops the connection partway, the side panel says so, makes clear your site isn't broken, and offers Try again and Write to us.
```

### What's new (version notes for 1.5.8)

```text
On a phone-size Journey, the question before deleting, paying or sending now stays on screen: long questions wrap, with No, Yes and Stop in reach. If a question is still too long for the page, the pill tells you how to open the side panel and answer there. Questions about a button with a long label now show its words instead of saying the page doesn't name it. If a page stops responding, your next Journey still starts. Journeys also recognize more kinds of cookie banner.
```

### What's new (version notes for 1.5.7)

```text
Confirmation prompts now stay on screen on narrow pages: longer prompts direct you to answer in the side panel, and the on-page pill uses the system font. Error messages are plainer and say what to try next. Journeys also ask before navigating to another site, clean up tabs reliably when a run ends, and restart the extension worker cleanly if Chrome stops it. Heat map now ends with a Did you know card, and checks clear when you switch tabs or close the panel.
```

### What's new (version notes for 1.5.6)

```text
Focus check is now two tests, each with its own page: Squint test shows what stands out first, and Notan test shows whether your main button still stands out in flat light and dark tones. Journeys opens with a clear question and an example task, and its tile shows a persona trying a site. Journeys also hide more one-time codes and copied secrets in screenshots.
```

### What's new (version notes for 1.5.5)

```text
Quieter in the background when you are not signed in: stops repeating background checks on startup or while idle, and backs off cleanly when a session expires. Includes all Journeys and Live improvements from 1.5.4.
```

### What's new (version notes for 1.5.4)

```text
When you ask your coding agent for a Journey, it now starts in Chrome by itself, with no second question about the site, and Chrome no longer shows notifications for Journeys. You can answer a Journey's Yes/No questions, or tell it to go on after a sign-in, in that chat or in the side panel. A Journey that arrives while Chrome is walking another one waits its turn instead of being called off. Live mode can Check the pick on its own. Clicks scroll the control into view at once, Copy all works on single-page app sub-pages, and password, card and code fields stay hidden in what Journeys read.
```

### What's new (version notes for 1.5.3)

```text
Stops showing the Impeccable Loop install prompt when Loop is already installed or dismissed. Adds a focused site-approval popup when your coding agent asks to use a tab, with clearer timeout and refusal feedback. Improves Journey handling of new tabs, same-origin frames, confirmation dialogs, and History updates, plus sharper purple-gradient, Arabic tracking, and footer-heading checks.
```

### What's new (version notes for 1.5.2)

```text
The Impeccable side panel now stays on the tab where you opened it instead of opening across every other tab. Your coding agent can also hover, drag, and read redacted console errors and failed requests in the browser. Includes sharper alignment and page checks.
```

### What's new (version notes for 1.5.1)

```text
Bug fixes and more reliable checks.
```

### What's new (version notes for 1.5.0)

```text
Impeccable moves to Chrome's side panel (the old DevTools panel is retired) with Slop, Focus, Align, and Heat map checks. Copy all findings in one click for your coding agent. Expanded local detection with open shadow-root support, straggler, unbalanced-heading, and hard-offset-shadow checks, grouped duplicate counts, and more reliable checks across client-side routes and extension reloads.
```

### Category

```text
Developer Tools
```

### Language

```text
English
```

## Test instructions tab

Username: `reviewer`. Password: from the one-time output of the reviewer password script. It is never written here or
anywhere else. Sign-in for reviewers is switched on for 14 days at most and every sign-in alerts us.

### Additional instructions (461 of 500)

```text
1. Open www.w3.org/WAI/demos/bad/before/home.html (W3C's demo site) and click the Impeccable icon.
2. No login: try Slop check, Squint test, Notan test, Align check, Heat map. In Squint test and Heat map, click a headline.
3. Right-click the icon, choose Options, then "Chrome Web Store reviewer? Sign in here". Use the login above.
4. Return to the W3C tab. Click Got it, Let's go. Pick a persona, type "Find a concert ticket", click Start, then Start journey.
```

Journeys can't run on our own sites, so the steps use W3C's demo page. Live needs the Impeccable Loop app, so a
reviewer can't try it.

### What's free and what needs Pro

For the description and any reviewer question:

```text
Free, no account: Slop check, Squint test, Notan test, Align check and Heat map, on any page, run in your browser.
Impeccable Pro: journeys (a persona tries a task on your site in one tab, with Stop), your own coding agent using sites you allow in this browser, and Live (redesigns of a part of your own app, with the Impeccable Loop app).
```

## Privacy tab

### Single purpose (349 of 1,000)

```text
Impeccable helps people who build websites find and fix design problems on the pages they open in Chrome. The checks find problems in how a page looks. Journeys find problems in how it works for people, by having a persona try a task on it. Live tries a fix on the person's own app, and the person's coding agent can open the site to check its work.
```

### Permission reasons

#### scripting (315 of 1,000)

```text
Adds the extension's own packaged scripts to the page the person is checking, to read its layout and styles and to draw the results on it. In a journey, it covers password, card and one-time code fields before a screenshot. In Live, it adds the tools for picking and previewing a part of the person's own local app.
```

Code: `background/service-worker.js` (`ensureContentScriptInjected`, `heatOf`, `focusOn`), `walks/driver.js` (`coverSecrets`), `account/live/worker.js` (`inject`)

#### storage (308 of 1,000)

```text
Saves the person's choices: rules turned off and display settings (in Chrome sync), findings they removed from a list (as short codes), sites they always allow their coding agent to use, the app they picked for a site, and the screen size for journeys. It also keeps a journey's progress until Chrome closes.
```

Code: `popup/popup.js`, `walks/panel/issue-cards.js` (`removed`), `walks/agent.js` (`agentSites`), `walks/panel/panel.js` (`appForSite`, `walkWidth`), `walks/store.js`

#### webNavigation (349 of 1,000)

```text
Clears old results when a page loads, so findings from the last page are never shown on a new one. In a journey, it lists the frames in the page so that password, card and one-time code fields in each can be covered before a screenshot. In Live, it checks that the tab still shows the same local page. It is not used to keep a list of visited pages.
```

Code: `background/service-worker.js` (`onCompleted`), `walks/driver.js` (`getAllFrames`), `account/live/worker.js` (`getFrame`, `onCommitted`)

#### offscreen (218 of 1,000)

```text
Runs the packaged WebAssembly that does the checks, in a hidden extension page. Many sites' security rules block WebAssembly in the page itself. The hidden page works on the page snapshot or picture inside the browser.
```

Code: `background/service-worker.js` (`ensureOffscreenDocument`)

#### debugger (583 of 1,000)

```text
Needed for journeys and for the person's own coding agent, both part of Impeccable Pro. It clicks, types, scrolls, reads the page and takes screenshots in one tab, and stops that tab from leaving the sites it is allowed on. It attaches only when the person starts a journey, when their agent uses a site they allowed, or when their agent starts a journey on a site they chose to always allow. It is on that one tab only, with a label and a Stop button on the page, and it detaches when the journey or the agent's session ends or the person presses Stop. The free checks never use it.
```

Code: `walks/driver.js` (`open`, `adopt`, `send`), `walks/guard.js`, `walks/agent.js`, `walks/badge.js`

#### tabs (370 of 1,000)

```text
Reads the address of the tab in front, to know which page a check's results belong to and whether the page can be checked. In a journey, it reads the journey tab's address and title, and the address of any tab that page opens, so the extra tab can be closed. Signed in with Pro, the address of the tab in front is used to list that site's personas and to plan a journey.
```

Code: `popup/popup.js`, `walks/panel/panel.js` (`look`), `walks/driver.js` (`addressOf`), `account/worker.js` (`asked`). Probably not needed: Chrome says all-sites access already gives these fields.

#### tabGroups (170 of 1,000)

```text
Names and colors the tab group a journey or the person's coding agent works in, so they can tell that tab from their others. It changes only the group the extension made.
```

Code: `walks/driver.js` (`tabGroups.update`, `tabGroups.get`)

#### sidePanel (158 of 1,000)

```text
The side panel is the extension's main screen. It opens when the person clicks the icon and holds the checks, sign-in and journeys, including the Stop button.
```

Code: `walks/toolbar.js`, `walks/link.js`, `walks/agent.js`, `account/worker.js`

#### downloads (203 of 1,000)

```text
Cancels and removes a file that a journey's tab, or the tab the person's coding agent is using, starts to download. It finds that one download by its address. The person's other downloads are left alone.
```

Code: `walks/guard.js` (`refuseDownload`)

#### identity (212 of 1,000)

```text
Opens Chrome's sign-in window when the person presses Sign in with Pro, and brings the answer back to the extension. It signs in to an Impeccable account. It does not read the person's Google account from Chrome.
```

Code: `account/worker.js` (`launchWebAuthFlow`, `getRedirectURL`)

#### alarms (391 of 1,000)

```text
Used only while the person is signed in with Impeccable Pro. Every 30 seconds it asks our server if the person's coding agent wants to start a journey. On a site the person chose to always allow, that journey then starts by itself. On any other site, they are asked first. Every minute it checks that they still have Pro and tries to reach the Impeccable command line tool on their computer.
```

Code: `account/waiting.js` (`PERIOD`), `walks/agent.js` (`HOST_ALARM`)

#### declarativeNetRequestWithHostAccess (525 of 1,000)

```text
Keeps a journey from changing things it shouldn't. While a journey may not change anything, it blocks requests that could, such as form posts. When changes are allowed, it still blocks them to any site other than the ones the journey may change. It covers requests the debugger can't hold: from frames of other sites, from tabs the journey opens, and from background workers. The person's own sign-in is let through. The rules are removed when the person takes over or the journey ends, and never outlast the browser session.
```

Code: `walks/net-hold.js`

#### nativeMessaging (301 of 1,000)

```text
Talks to two Impeccable programs on the person's own computer, and only while they are signed in with Impeccable Pro. The Impeccable Loop app works with Live on the person's own local app. The Impeccable command line tool lets their coding agent use a site in this browser, after they allow that site.
```

Code: `account/live/loop.js` (`hostFor`), `walks/agent.js` (`connect`, `admit`)

#### Host permission, all sites (602 of 1,000)

```text
People check whatever site they are building or looking at, so the extension can't know the sites in advance. It reads a page only when the person opens a check on it, starts a journey on it, lets their coding agent use it, or uses Live on their own local app. While a check is open in the side panel, it also runs on the next page the person brings to the front. A few small packaged scripts load by themselves: on Impeccable's own journey, sign-in and welcome pages, to say the extension is installed and start journeys, and on localhost pages, to keep clicks on a Live preview from reaching the app.
```

Code: `host_permissions` and `content_scripts` in `manifest.json`, cut to production hosts and localhost by
`storeManifest` in `scripts/lib/extension-manifests.js`.

### Remote code: Yes, I am using remote code (751 of 1,000)

```text
All of the extension's own code and its WebAssembly are in the package. Nothing from the network runs in the extension's own pages or worker. Two Impeccable Pro features use code from our server. 1) Journeys: our server tells the extension what to do in the journey's tab through the Debugger API. It normally names a script that is in the package. An older version of our server can send a short script instead, which runs only in that tab, through the Debugger API. 2) Live: our server sends new HTML and CSS for the part of the page the person picked. The extension removes scripts and new files to load and turns links off, then shows it as a preview on the person's own local app. The designs are made on request, so they can't be in the package.
```

Why Yes: the dashboard counts any JS, Wasm or CSS that is not in the package. `serverExpression` in `walks/driver.js` runs a server's script when that server named no helpers, and `account/live/render.js` shows CSS from our server. Chrome [allows remote logic through the Debugger API](https://developer.chrome.com/docs/webstore/program-policies/mv3-requirements).

### Data usage

"Tick" is what the code shows. The publisher decides the open boxes and confirms the whole list before it is submitted.

| Box | Answer | Why |
|---|---|---|
| Personally identifiable information | Tick | The account's email address and name. A persona's description can also hold personal details. |
| Health information | Not decided | Create a persona asks "Who are you" and offers a disability (low vision, blind, colour-blind). Both go to our server. A journey can also visit a page with health details. |
| Financial and payment information | Not decided | Not asked for. A journey can visit a page that shows it. Card fields are covered only when the page marks them. |
| Authentication information | Tick | Impeccable sign-in tokens and a journey's one-time ticket. Passwords for other sites are not collected on purpose, and marked password fields are covered. |
| Personal communications | Not decided | Not asked for. A journey can visit a page that shows messages. |
| Location | Not decided | The extension never asks for it. Google's example includes IP address, which our server receives with every request. |
| Web history | Tick | The site in front while the journeys screen shows, the full address used for a plan, and the addresses a journey visits. |
| User activity | Not decided | A journey records the persona's clicks, typing and scrolling, and tells our server when the person pauses, continues, answers or stops. The person's own clicks and keys on pages are not logged. |
| Website content | Tick | A journey's screenshots, video and page text, and the HTML and CSS of the part picked in Live. |

### Certifications

Chrome requires all three. Tick them once the publisher has confirmed.

| Statement | What we know |
|---|---|
| I do not sell user data to third parties | Nothing in the extension does. The publisher confirms for the company. |
| I do not use or transfer user data for purposes that are unrelated to my item's single purpose | The extension sends data only for the features above. The publisher confirms what the server and the AI provider do with it. |
| I do not use or transfer user data to determine creditworthiness or for lending purposes | Nothing in the extension does. The publisher confirms for the company. |

### Privacy policy URL

```text
https://app.impeccable.style/privacy
```

The page must cover this version before it is submitted.
