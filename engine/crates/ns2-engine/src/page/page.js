// NS2Upload's page. Names of games, users and files come from the console: they only ever become text nodes.
const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...children) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...children.filter((c) => c != null));
  return e;
};
const call = async (path, body) => {
  const r = await fetch(path, body === undefined ? {} : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  const text = await r.text();
  let data;
  try { data = JSON.parse(text); } catch { data = { error: text }; }
  if (!r.ok) throw new Error(data.error || `The engine answered ${r.status}`);
  return data;
};
const size = (n) => {
  const units = ['bytes', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1000 && i < 4) { n /= 1000; i++; }
  return `${n < 10 && i ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
};
const count = (n, one, many) => `${n.toLocaleString()} ${n === 1 ? one : many}`;
const time = (s) => new Date(s * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
const day = (s) => {
  const d = new Date(s * 1000), today = new Date(), ago = Math.round((new Date(today).setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 864e5);
  if (ago === 0) return 'Today';
  if (ago === 1) return 'Yesterday';
  return d.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long', ...(d.getFullYear() !== today.getFullYear() && { year: 'numeric' }) });
};

let state, versions = [], chosen, picked = false, seenJob, asked = false;
let upload; // a file on its way from this browser: { name, n, of }
let trouble; // what went wrong here, shown until the next job

// ---- now: the console and the running job

const sentences = {
  unset: () => ['Where is your Switch 2?', 'Open NS2Upload on the console. It shows its address on the TV: enter it in the settings.'],
  away: () => ['The console is not there', 'Open NS2Upload on the console. Its backups can still be looked at here.'],
  stranger: () => ['The console does not know this computer yet', 'Press Y, Pair a device, on the console. A code comes up on the TV.'],
  code: () => ['Pair with the console', 'It shows a code on the TV now. Type it here, once for this computer.'],
  here: (c) => [`${c.name} is here`, c.background ? `System ${c.firmware}. It is backed up also when NS2Upload is not open there. To put something back, open it.` : `System ${c.firmware}`],
};

function showNow() {
  const { console: c, job: j, settings } = state;
  const [title, more] = sentences[c.state](c);
  $('console').textContent = title;
  $('console-more').textContent = more;
  if ($('pair').hidden === (c.state === 'code')) { $('pair').hidden = c.state !== 'code'; if (c.state === 'code') $('code').focus(); }
  $('backup').disabled = $('open-send').disabled = c.state !== 'here' || j.running || !!upload;
  $('acts').hidden = c.state !== 'here' && c.state !== 'away';
  $('job').hidden = !j.running && !upload;
  $('job').classList.toggle('button', !!j.button);
  const nth = upload?.of > 1 ? ` (${upload.n} of ${upload.of})` : '';
  if (upload && !j.running) {
    $('job-line').textContent = `Reading ${upload.name}${nth}`;
    $('job-more').textContent = '';
    $('job-bar').hidden = false;
    $('job-bar').removeAttribute('value');
    $('stop').hidden = true;
  } else if (j.running) {
    const doing = { backup: 'Backing up', restore: `Putting back ${j.about}`, send: `Sending ${j.about}${nth}` }[j.kind];
    $('job-line').textContent = j.button ? 'Press X on the console' : doing;
    const bar = $('job-bar');
    bar.hidden = !!j.button;
    if (j.total) bar.value = j.bytes / j.total; else bar.removeAttribute('value');
    $('job-more').textContent = j.button
      ? `${count(j.button.written, 'file', 'files')} to write, ${j.button.deleted} to delete. B on the console stops it.`
      : j.total ? `${size(j.bytes)} of ${size(j.total)}, ${size(j.per_second)} a second` : j.line;
    $('stop').hidden = j.kind === 'restore';
  }
  if (trouble && trouble.job !== j.id) trouble = undefined;
  const ended = !j.running && !upload && (trouble?.text || j.error || j.result);
  $('done').hidden = !ended;
  $('done').textContent = ended || '';
  $('done').classList.toggle('bad', !!(trouble || j.error));
  if ($('ask').open) canPutBack();
  $('phone').hidden = !state.phone;
  if (c.state === 'unset' && !asked && !settings.console) { asked = true; openSettings(); }
}

async function look() {
  try {
    state = await call('/api/state');
    showNow();
    const job = `${state.job.id} ${state.job.running} ${state.settings.folder}`;
    if (job !== seenJob && await loadVersions()) seenJob = job;
  } catch (e) {
    $('console').textContent = 'NS2Upload is not running';
    $('console-more').textContent = 'Start it again on your computer, then this page goes on by itself.';
    $('acts').hidden = $('job').hidden = true;
  }
  setTimeout(look, document.hidden ? 5000 : 1000);
}

// ---- before: the versions

// In the middle of a sentence: "today", but "Friday".
const inner = (s) => /^(Today|Yesterday)$/.test(day(s)) ? day(s).toLowerCase() : day(s);
const what = (v) => {
  if (v.first) return `The first one: ${count(v.saves, 'save', 'saves')}, ${size(v.bytes)}`;
  const [a, b, ...rest] = v.changes.map(([item, how]) => `${item}: ${how}`);
  return [a, b].filter(Boolean).join(', ') + (rest.length ? `, and ${count(rest.length, 'other', 'others')}` : '');
};

const none = $('no-versions').textContent;
async function loadVersions() {
  let why;
  try { versions = await call('/api/versions'); } catch (e) { [versions, why] = [[], e.message]; }
  let last;
  $('versions').replaceChildren(...versions.flatMap((v) => {
    const button = el('button', { type: 'button', onclick: () => choose(v.name, true) }, el('b', {}, time(v.made)), el('span', {}, what(v)));
    button.dataset.name = v.name;
    const head = day(v.made) !== last && el('li', { className: 'day' }, last = day(v.made));
    return [head, el('li', {}, button)].filter(Boolean);
  }));
  $('no-versions').hidden = versions.length > 0;
  $('no-versions').textContent = why || none;
  $('no-versions').classList.toggle('error', !!why);
  if (!versions.some((v) => v.name === chosen)) { chosen = undefined; picked = false; $('version').replaceChildren(); }
  // The newest one, unless somebody chose another. On a narrow screen it would be far below.
  if (!picked && versions.length && versions[0].name !== chosen && !narrow.matches) choose(versions[0].name);
  mark();
  return !why;
}
const narrow = matchMedia('(max-width: 50rem)');
const mark = () => document.querySelectorAll('#versions button').forEach((b) => b.setAttribute('aria-current', b.dataset.name === chosen));

async function choose(name, byHand) {
  chosen = name;
  picked ||= !!byHand;
  mark();
  const box = $('version');
  let v;
  try { v = await call(`/api/version?name=${encodeURIComponent(name)}`); } catch (e) {
    box.replaceChildren(el('p', { className: 'error' }, e.message));
    return;
  }
  if (chosen !== name) return;
  const left = v.setup.reduce((n, i) => n + i.left_out.bytes, 0);
  const lost = (kind) => v.missing.filter((m) => m.id.startsWith(kind)).map((m) => el('li', {}, el('div', { className: 'thing' }, el('div', {}, el('b', {}, m.name), el('small', {}, `Not in this backup: ${m.why}`)))));
  const missing = [left && `${size(left)} of game copies and other very big files were left out.`, v.without.length && `Also left out, as you asked: ${v.without.join(', ')}.`];
  box.replaceChildren(
    el('h2', {}, `${day(v.made)}, ${time(v.made)}`),
    el('p', {}, ['This is how the console was then. Putting something back never loses what is there now: that is backed up first.', ...missing.filter(Boolean)].join(' ')),
    el('h3', {}, 'Saves'),
    v.saves.length || lost('save:').length ? el('ul', { className: 'things' }, ...v.saves.map((i) => save(v, i)), ...lost('save:')) : el('p', {}, 'None'),
    el('h3', {}, 'Homebrew and settings'),
    el('ul', { className: 'things' }, ...v.setup.map((i) => thing(v, i.folder, i.name, !i.single, i.files, i.bytes, i.old_because)), ...lost('setup:'),
      el('li', {}, el('div', { className: 'thing' }, el('div', {}, el('b', {}, 'All of it'), el('small', {}, 'The whole setup as it was. What was added since is removed.')), el('span'), putBack(v, 'setup', 'the whole setup')))),
  );
  if (byHand && narrow.matches) box.scrollIntoView({ behavior: 'smooth' });
}

function save(v, i) {
  const notes = [
    i.files === 0 ? 'Empty: the game never saved' : i.saved_at && `Saved ${inner(i.saved_at)}, ${time(i.saved_at)}`,
    i.old_because && `An older copy: ${i.old_because}`,
    i.too_deep && 'Something in it is nested too deep for the console to read',
  ];
  return el('li', {}, el('div', { className: 'thing' }, el('div', {}, el('b', {}, i.name), ...notes.filter(Boolean).map((n) => el('small', {}, n))),
    el('span', { className: 'size' }, size(i.bytes)), putBack(v, i.folder, i.name)));
}

function thing(v, path, name, folder, files, bytes, old) {
  const li = el('li');
  const title = folder ? el('button', { type: 'button', className: 'open', onclick: () => expand(v, path, li, title) }, name) : el('b', {}, name);
  if (folder) title.setAttribute('aria-expanded', false);
  li.append(el('div', { className: 'thing' }, el('div', {}, title, old && el('small', {}, `An older copy: ${old}`)),
    el('span', { className: 'size' }, folder ? `${count(files, 'file', 'files')}, ${size(bytes)}` : size(bytes)), putBack(v, path, path.replace(/^setup/, ''))));
  return li;
}

async function expand(v, path, li, title) {
  const open = title.getAttribute('aria-expanded') === 'true';
  title.setAttribute('aria-expanded', !open);
  if (open) { li.querySelector(':scope > .things')?.remove(); return; }
  li.querySelector(':scope > .error')?.remove();
  let list;
  try { list = await call(`/api/files?name=${encodeURIComponent(v.name)}&path=${encodeURIComponent(path)}`); } catch (e) {
    title.setAttribute('aria-expanded', false);
    li.append(el('p', { className: 'error' }, e.message));
    return;
  }
  list.sort((a, b) => b.folder - a.folder || a.name.localeCompare(b.name));
  if (title.getAttribute('aria-expanded') !== 'true') return;
  li.append(el('ul', { className: 'things' }, ...list.map((f) => thing(v, `${path}/${f.name}`, f.name, f.folder, f.files, f.bytes)), list.length ? null : el('li', {}, 'Empty')));
}

const putBack = (v, path, name) => {
  const b = el('button', { type: 'button', className: 'quiet', onclick: () => ask(v, path, name) }, 'Put back');
  b.setAttribute('aria-label', `Put back ${name}`);
  return b;
};

// ---- dialogs. One that fails stays open and says why.

function dialog(box, value, act) {
  box.querySelector('.error').textContent = '';
  box.querySelector('form').onsubmit = async (e) => {
    if (e.submitter?.value !== value) return;
    e.preventDefault();
    e.submitter.disabled = true;
    try { await act(); box.close(); } catch (err) { box.querySelector('.error').textContent = err.message; }
    e.submitter.disabled = false;
  };
  box.showModal();
}

let asking;
function canPutBack() {
  const { state: at, background } = state.console, here = at === 'here' && !background;
  $('ask-more').textContent = !here ? 'Open NS2Upload on the console first.' : asking.startsWith('saves/') ? 'Close the game first.' : '';
  $('ask').querySelector('[value=yes]').disabled = !here || state.job.running;
}
function ask(v, path, name) {
  $('ask-title').textContent = `Put back ${name} from ${inner(v.made)}, ${time(v.made)}?`;
  asking = path;
  canPutBack();
  dialog($('ask'), 'yes', async () => {
    await call('/api/restore', { version: v.name, what: path });
    scrollTo({ top: 0, behavior: 'smooth' });
  });
}

function openSettings() {
  const s = state.settings;
  $('set-console').value = s.console;
  $('set-folder').value = s.folder;
  $('set-auto').checked = s.auto;
  dialog($('settings'), 'save', () => call('/api/settings', { console: $('set-console').value, folder: $('set-folder').value, auto: $('set-auto').checked }));
}

const pause = (ms) => new Promise((r) => setTimeout(r, ms));
async function send(files, to) {
  trouble = undefined;
  try {
    for (const [i, f] of files.entries()) {
      upload = { name: f.name, n: i + 1, of: files.length };
      showNow();
      const r = await fetch(`/api/send?to=${encodeURIComponent(to)}&name=${encodeURIComponent(f.name)}`, { method: 'POST', body: f });
      const { job, error } = await r.json();
      if (error) throw new Error(`${f.name}: ${error}`);
      for (;;) {
        const { job: j } = await call('/api/state');
        if (j.id !== job || !j.running) { if (j.id === job && j.error) throw new Error(j.error); break; }
        await pause(500);
      }
    }
  } catch (e) { failed(e); }
  upload = undefined;
}
function openSend(files) {
  if (files) $('send-files').files = files;
  dialog($('send'), 'send', async () => {
    const chosenFiles = [...$('send-files').files], to = $('send-to').value.trim();
    if (!chosenFiles.length) throw new Error('Choose at least one file');
    if (!to.startsWith('/')) throw new Error('The folder starts with /, like /switch');
    $('send-files').value = '';
    send(chosenFiles, to); // the page shows how it goes on
  });
}

const failed = (e) => { trouble = { job: state.job.id, text: e.message }; };
$('open-settings').onclick = openSettings;
$('open-send').onclick = () => openSend();
$('backup').onclick = () => call('/api/backup', {}).catch(failed);
$('stop').onclick = () => call('/api/stop', {}).catch(failed);
$('pair').onsubmit = async (e) => {
  e.preventDefault();
  const error = $('pair').querySelector('.error');
  error.textContent = '';
  try { await call('/api/code', { code: $('code').value }); } catch { error.textContent = `That did not work. The TV shows a new code: type that one.`; }
  $('code').value = '';
};
addEventListener('dragover', (e) => { e.preventDefault(); document.body.classList.add('drop'); });
addEventListener('dragleave', (e) => { if (!e.relatedTarget) document.body.classList.remove('drop'); });
addEventListener('drop', (e) => {
  e.preventDefault();
  document.body.classList.remove('drop');
  if (!e.dataTransfer.files.length || !state || upload || document.querySelector('dialog[open]')) return;
  if ([...e.dataTransfer.items].some((i) => i.webkitGetAsEntry?.()?.isDirectory)) return failed(new Error('A browser cannot send a folder: use the command ns2 for that, or send its files.'));
  openSend(e.dataTransfer.files);
});
look();
