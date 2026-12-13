/**
 * The extension's options page (right-click the toolbar icon, then Options): who is signed in, Sign in or Sign out,
 * and, in a build loaded unpacked, the server it signs in to. It lives under popup/ so the account worker answers it
 * as it answers the popup. Firefox leaves it out. Until the server offers sign-in, nobody is signed in and the build
 * can't pick another server (the store's), it shows no account at all (REN-2932).
 */
(() => {
  const WORDS = globalThis.IMPECCABLE_WORDS.popup;
  const $ = (id) => document.getElementById(id);
  const ask = (account, extra = {}) => new Promise((resolve) => {
    chrome.runtime.sendMessage({ account, ...extra }, (answer) => resolve(chrome.runtime.lastError ? null : answer ?? null));
  });

  let status = null;
  function draw(next) {
    status = next;
    const signedIn = next?.signedIn === true;
    document.body.dataset.account = signedIn ? 'signed-in' : 'signed-out';
    const offered = signedIn || next?.available === true || typeof next?.server === 'string';
    $('account-label').hidden = !offered;
    $('account-label').textContent = signedIn ? WORDS.signedIn : WORDS.signedOut;
    $('account-email').textContent = next?.email ?? '';
    $('account-email').hidden = !signedIn || !next?.email;
    $('btn-account').textContent = signedIn ? WORDS.signOut : WORDS.signIn;
    $('btn-account').hidden = !next?.ok || !offered;
    // The store reviewer's way in: only while signed out and the server says its reviewer sign-in is open, so nobody
    // sees it outside a review window. The server decides the rest.
    $('btn-reviewer').textContent = WORDS.reviewer;
    $('btn-reviewer').hidden = signedIn || next?.available !== true || next?.reviewer !== true;
    $('account-server-row').hidden = typeof next?.server !== 'string';
    if (typeof next?.server === 'string') $('account-server').value = next.server;
  }
  const say = (text) => { $('account-error').textContent = text; };
  // A sign-in's answer. Signed in, yet the account didn't load: the server took the sign-in but refused the account a
  // moment later (a switch still reaching every server, say), so it says so rather than showing an empty sign-in.
  const signedInAs = (answer) => {
    if (!answer?.ok) { say(answer?.why === 'copy' ? WORDS.copy : WORDS.failed); return; }
    draw(answer);
    if (answer.signedIn === true && !answer.email) say(WORDS.unread);
  };

  // The Server field takes a new address on Return or when it loses focus. Sign in waits for that change, so it signs
  // in to the address shown, never the one before it. A refused address says so and the field shows the server again.
  // Changes run one after another, each compared with the server the one before it settled on.
  let changing = Promise.resolve(true);
  const changeServer = (value) => {
    changing = changing.then(async () => {
      const server = value.trim().replace(/\/+$/, '');
      if (server === status?.server) return true;
      const answer = await ask('server', { server });
      if (answer?.ok) { draw(answer); return true; }
      say(WORDS.serverRefused);
      if (typeof status?.server === 'string') $('account-server').value = status.server;
      return false;
    });
    return changing;
  };

  $('btn-account').addEventListener('click', async () => {
    say('');
    // What the button said when pressed is what it does: Sign in never becomes Sign out because the new server already
    // had a sign-in.
    const signingOut = status?.signedIn === true;
    if (!$('account-server-row').hidden && !(await changeServer($('account-server').value))) return;
    if (signingOut) { draw(await ask('sign-out')); return; }
    if (status?.signedIn === true) return;
    if (status?.available !== true) { say(WORDS.signInUnavailable); return; }
    const answer = await ask('sign-in');
    signedInAs(answer);
  });
  $('btn-reviewer').addEventListener('click', async () => {
    say('');
    // As Sign in does: a Server change still on its way lands first, so the sign-in opens the server it will answer to.
    if (!$('account-server-row').hidden && !(await changeServer($('account-server').value))) return;
    if (status?.signedIn === true) return;
    if (status?.available !== true || status?.reviewer !== true) { say(WORDS.signInUnavailable); return; }
    const answer = await ask('sign-in', { reviewer: true });
    signedInAs(answer);
  });
  $('account-server').addEventListener('change', (event) => { say(''); void changeServer(event.target.value); });
  void ask('status').then(draw);

  // The sites the person always lets their own agent use (walks/agent.js), each with Remove.
  const SITES = 'agentSites';
  async function drawSites() {
    const sites = (await chrome.storage.local.get(SITES))[SITES] ?? [];
    // Shown empty too: the person can see where the list will be before their agent asks for a site.
    $('agent-sites-label').textContent = WORDS.agentSites;
    $('agent-sites-none').textContent = WORDS.agentSitesNone;
    $('agent-sites-none').hidden = sites.length > 0;
    $('agent-sites-list').replaceChildren(...sites.map((origin) => {
      const row = document.createElement('li');
      const host = document.createElement('span');
      host.textContent = new URL(origin).host;
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.textContent = WORDS.remove;
      remove.setAttribute('aria-label', `${WORDS.remove} ${host.textContent}`);
      // Through the worker, the list's one writer: written here, it could undo an Always allow saved meanwhile, or be undone.
      remove.addEventListener('click', () => { void ask('forget-site', { origin }); });
      row.append(host, remove);
      return row;
    }));
  }
  chrome.storage.onChanged.addListener((changes, area) => { if (area === 'local' && changes[SITES]) void drawSites(); });
  void drawSites();
})();
