# Chrome Web Store listing

Text for the Developer Dashboard, version 1.5.0, one section per field. Paste what is inside each block.
Keep it in step with `extension/manifest.json` and the code named beside each permission.
The release pull request sets the manifest to 1.5.0.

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

### Short description

From the package (`description` in `manifest.json`). You can't type it in the dashboard.

In the package now (105 of 132):

```text
The bar for what you ship when you build with AI agents. Find the slop, friction and clutter on any page.
```

Suggested, if the release PR changes the manifest (126 of 132):

```text
Check a page before you ship. See what looks vibe coded, what stands out and what's out of line. Copy the list for your agent.
```

### Description (3,415 of 16,000)

```text
Impeccable checks the design of the page you have open. Click its icon, pick a check in the side panel, and see what to fix on the page itself. Copy what you find and paste it into your coding agent.

THIS UPDATE ASKS FOR NEW PERMISSIONS
If you already use Impeccable, Chrome turns it off after this update until you accept the new permissions. They are for Impeccable Pro:
- The page debugger, tab groups and downloads are for journeys and your own coding agent: to click, type and take screenshots in one tab, name its tab group, and cancel any download it starts.
- Notifications tell you when your coding agent wants to start a journey or use a site.
- Cooperating native applications means Impeccable's own programs on your computer, the Loop app and the command line tool.
The free checks don't use any of these. Impeccable also moved to Chrome's side panel, so its DevTools panel is gone.

FREE CHECKS, NO ACCOUNT NEEDED
- Slop check finds what makes a page look vibe coded, like gradient text, nested cards and overused fonts. It also finds low contrast and tiny text. Findings are listed in the panel and outlined on the page.
- Focus check blurs the page or takes away its color, so you can see if your main message and main button still stand out.
- Align check finds edges, icons and corners that are slightly off.
- Heat map colors the page by what stands out. It is worked out from how the page looks. Nobody's eyes are tracked.

JOURNEYS, WITH IMPECCABLE PRO
Pick a persona and write a task. Approve the plan, then watch the persona try it in the tab you have open and see where it runs into trouble. It uses the site as you, signed in if you are. It pauses at a sign-in page so you can sign in yourself, and you can press Stop at any time.

ALSO WITH PRO
- Your own coding agent can use a site in your browser through the Impeccable command line tool, once you allow that site.
- Live tries new designs for a part you pick in an app running on your own computer. It needs the Impeccable Loop app.
- Once you're signed in, the design checks are under Scan.

WHAT LEAVES YOUR BROWSER
The checks run in your browser. They don't send us the page, pictures of it or what they find. Until you sign in or start a journey, the extension only asks our server if sign-in is open.

Signed in with Pro, the extension sends our server:
- The site you have open, while the journeys screen is showing, to list the personas for that site.
- Your task, the persona and the page's full address, to write the plan. This can happen while you are still writing the task.
- During a journey, screenshots, video, text and addresses of the pages it visits, and your browser and extension versions. We use the pages to run the journey and show you the replay, and send them to our AI provider. Password, card and one-time code fields that the page marks as such are covered in screenshots. Keep journeys off private sites, like banking or health.
- What you write and pick when you create a persona.
- Every 30 seconds, a question: does your agent want to start a journey? It carries no page data.
- In Live, the HTML and CSS of the part you pick, its page address and what you ask for.

What your own coding agent reads goes to that agent. If you talk instead of typing, Chrome sends your voice to Google's speech service.

Privacy policy: https://impeccable.style/privacy
Source code: https://github.com/pbakaus/impeccable
```

No rule count: the registry has 62 rules, but some can't fire in the extension, such as the four that need a
project's DESIGN.md.

### What's new (version notes for 1.5.0)

```text
Impeccable moves to Chrome's side panel (the old DevTools panel is retired) with a unified Check list for Slop, Focus, Align, and Heat map checks. Copy all findings in one click for your coding agent. Expanded local detection with open shadow-root support, straggler, unbalanced-heading, and hard-offset-shadow checks, grouped duplicate counts, and more reliable checks across client-side routes and extension reloads.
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

Fill in the password from the one-time output of the reviewer password script when you paste; it is never written
here or anywhere else. Sign-in for reviewers is
switched on for 14 days at most and every sign-in alerts us.

### Test instructions

```text
Most of Impeccable needs no account. To try it, open any website, click the Impeccable icon to open the side panel, and pick a check: Slop check, Focus check, Align check or Heat map. Each one runs in your browser and marks what it finds on the page.

Journeys and Live need Impeccable Pro. We made a reviewer account so you don't need a GitHub or Google account:
1. Right-click the Impeccable icon and choose Options.
2. Click "Chrome Web Store reviewer? Sign in here".
3. In the window that opens, sign in with username reviewer and password: <PASSWORD>
4. Open https://impeccable.style/lumina, our example page, then open the side panel.
5. Pick a persona, type a task such as "Find the pricing and start a trial", and press Start. Approve the plan. A label and a Stop button appear on the page while the persona works in that tab, and the side panel shows each step.

Live needs the Impeccable Loop app on your computer, so it can't be tried in a review copy.
```

### What's free and what needs Pro

For the description and any reviewer question:

```text
Free, no account: Slop check, Focus check, Align check and Heat map, on any page, run in your browser.
Impeccable Pro: journeys (a persona tries a task on your site in one tab, with Stop), your own coding agent using sites you allow in this browser, and Live (redesigns of a part of your own app, with the Impeccable Loop app).
```

## Privacy tab

### Single purpose (349 of 1,000)

```text
Impeccable helps people who build websites find and fix design problems on the pages they open in Chrome. The checks find problems in how a page looks. Journeys find problems in how it works for people, by having a persona try a task on it. Live tries a fix on the person's own app, and the person's coding agent can open the site to check its work.
```

### Permission reasons

#### activeTab (185 of 1,000)

```text
Covers the page in front when the person clicks the Impeccable icon to check it. Version 1.4.0 had this permission too. The extension's access to all sites already covers the same page.
```

Nothing uses it. No file names it, and `<all_urls>` already allows every script and screenshot call.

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

#### debugger (520 of 1,000)

```text
Needed for journeys and for the person's own coding agent, both part of Impeccable Pro. It clicks, types, scrolls, reads the page and takes screenshots in one tab, and stops that tab from leaving the sites it is allowed on. It attaches only after the person starts a journey, or after their agent asks to use a site they allowed. It is on that one tab only, with a label and a Stop button on the page, and it detaches when the journey or the agent's session ends or the person presses Stop. The free checks never use it.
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

#### alarms (270 of 1,000)

```text
Used only while the person is signed in with Impeccable Pro. Every 30 seconds it asks our server if the person's coding agent wants to start a journey. Every minute it checks that they still have Pro and tries to reach the Impeccable command line tool on their computer.
```

Code: `account/waiting.js` (`PERIOD`), `walks/agent.js` (`HOST_ALARM`)

#### notifications (194 of 1,000)

```text
Tells the person that their coding agent wants to start a journey, with Start and Not now, or that it wants to use a site, so they can answer in the side panel. There are no other notifications.
```

Code: `account/waiting.js`, `walks/agent.js` (`notice`)

#### declarativeNetRequestWithHostAccess (386 of 1,000)

```text
While a journey is not allowed to change anything, blocks requests that could change something, such as form posts. It covers requests the debugger can't hold: from frames of other sites in the journey's tab, from tabs the journey opens, and from the site's background workers. The rules last for the browser session at most and are removed when changes are allowed or the journey ends.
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
https://impeccable.style/privacy
```

The page must cover this version before it is submitted.

## The walks-held build (`dist/extension-no-walks.zip`)

The fallback submission, if journeys aren't cleared for the store in time: the same checks and sign-in, with Live,
but no journeys and no agent in this browser. Its manifest has no `debugger`, `tabGroups`, `downloads`,
`declarativeNetRequestWithHostAccess`, `alarms` or `notifications`, and the dashboard refuses a reason for a
permission the package doesn't ask for. Paste the blocks above, with these changes.

### Description

Leave out THIS UPDATE ASKS FOR NEW PERMISSIONS and JOURNEYS, WITH IMPECCABLE PRO. Use these in place of ALSO WITH PRO
and WHAT LEAVES YOUR BROWSER:

```text
WITH IMPECCABLE PRO
Live tries new designs for a part you pick in an app running on your own computer. It needs the Impeccable Loop app. Once you're signed in, the design checks are under Scan.

WHAT LEAVES YOUR BROWSER
The checks run in your browser. They don't send us the page, pictures of it or what they find. Until you sign in, the extension only asks our server if sign-in is open. In Live, signed in with Pro, it sends our server the HTML and CSS of the part you pick, its page address and what you ask for.
```

### Single purpose

```text
Impeccable helps people who build websites find and fix design problems on the pages they open in Chrome. The checks find problems in how a page looks, and Live tries a fix on the person's own app.
```

### Permission reasons

Paste activeTab, storage, webNavigation, offscreen, identity and the host permission as above. Leave out debugger,
tabGroups, downloads, alarms, notifications and declarativeNetRequestWithHostAccess. Use these for the rest:

#### scripting

```text
Adds the extension's own packaged scripts to the page the person is checking, to read its layout and styles and to draw the results on it. In Live, it adds the tools for picking and previewing a part of the person's own local app.
```

#### tabs

```text
Reads the address of the tab in front, to know which page a check's results belong to and whether the page can be checked, and so Live knows the page it's on.
```

#### sidePanel

```text
The side panel is the extension's main screen. It opens when the person clicks the icon and holds the checks and sign-in.
```

#### nativeMessaging

```text
Talks to the Impeccable Loop app on the person's own computer, and nothing else, so Live can work on the person's own local app. Only while they are signed in with Impeccable Pro.
```

### Remote code

Yes, for Live alone:

```text
All of the extension's own code and its WebAssembly are in the package. Nothing from the network runs in the extension's own pages or worker. Live, part of Impeccable Pro, uses code from our server: new HTML and CSS for the part of the page the person picked. The extension removes scripts and new files to load and turns links off, then shows it as a preview on the person's own local app. The designs are made on request, so they can't be in the package.
```

### Data usage

As above, but Web history and Website content cover only Live's page address and the HTML and CSS of the part
picked, and there are no journey screenshots, video or page text.
