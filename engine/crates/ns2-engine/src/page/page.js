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
const time = (s) => new Date(s * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
const day = (s) => {
  const d = new Date(s * 1000), today = new Date(), ago = Math.round((new Date(today).setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 864e5);
  if (ago === 0) return 'Today';
  if (ago === 1) return 'Yesterday';
  return d.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long', ...(d.getFullYear() !== today.getFullYear() && { year: 'numeric' }) });
};

let state, versions = [], chosen, seenJob, asked = false;

// ---- now: the console and the running job

const sentences = {
  unset: () => ['Where is your Switch 2?', 'Open NS2Upload on the console. It shows its address on the TV: enter it in the settings.'],
  away: (c) => ['The console is not there', /pair/i.test(c.why) ? 'It does not know this computer yet. On the console press Y, Pair a device.' : 'Open NS2Upload on the console. Its backups can still be looked at here.'],
  unpaired: () => ['The console does not know this computer yet', 'On the console press Y, Pair a device. Then ask for a code.'],
  here: (c) => [`${c.name} is here`, `System ${c.firmware}`],
};

function showNow() {
  const { console: c, job: j, settings } = state;
  const [title, more] = sentences[c.state](c);
  $('console').textContent = title;
  $('console-more').textContent = more;
  $('pair').hidden = c.state !== 'unpaired';
  $('backup').disabled = $('open-send').disabled = c.state !== 'here' || j.running;
  $('acts').hidden = c.state === 'unset' || c.state === 'unpaired';
  $('job').hidden = !j.running;
  $('job').classList.toggle('button', !!j.button);
  if (j.running) {
    const doing = { backup: 'Backing up', restore: `Putting back ${j.about}`, send: `Sending ${j.about}` }[j.kind];
    $('job-line').textContent = j.button ? 'Press X on the console' : doing;
    const bar = $('job-bar');
    bar.hidden = !!j.button;
    if (j.total) bar.value = j.bytes / j.total; else bar.removeAttribute('value');
    $('job-more').textContent = j.button
      ? `${count(j.button.written, 'file is', 'files are')} written and ${j.button.deleted} deleted. B on the console stops it.`
      : j.total ? `${size(j.bytes)} of ${size(j.total)}, ${size(j.per_second)} a second` : j.line;
    $('stop').hidden = j.kind === 'restore';
  }
  const ended = !j.running && (j.error || j.result);
  $('done').hidden = !ended;
  $('done').textContent = ended || '';
  $('done').classList.toggle('bad', !!j.error);
  $('phone').hidden = !state.phone;
  if (c.state === 'unset' && !asked && !settings.console) { asked = true; openSettings(); }
}

async function look() {
  try {
    state = await call('/api/state');
    showNow();
    const job = `${state.job.id} ${state.job.running} ${state.settings.folder}`;
    if (job !== seenJob) { seenJob = job; await loadVersions(); }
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

async function loadVersions() {
  versions = await call('/api/versions');
  let last;
  $('versions').replaceChildren(...versions.flatMap((v) => {
    const button = el('button', { type: 'button', onclick: () => choose(v.name, true) }, el('b', {}, time(v.made)), el('span', {}, what(v)));
    button.dataset.name = v.name;
    const head = day(v.made) !== last && el('li', { className: 'day' }, last = day(v.made));
    return [head, el('li', {}, button)].filter(Boolean);
  }));
  $('no-versions').hidden = versions.length > 0;
  mark();
  if (chosen && !versions.some((v) => v.name === chosen)) { chosen = undefined; }
}
const mark = () => document.querySelectorAll('#versions button').forEach((b) => b.setAttribute('aria-current', b.dataset.name === chosen));

async function choose(name, scroll) {
  chosen = name;
  mark();
  const box = $('version');
  let v;
  try { v = await call(`/api/version?name=${encodeURIComponent(name)}`); } catch (e) {
    box.replaceChildren(el('p', { className: 'error' }, e.message));
    return;
  }
  if (chosen !== name) return;
  const left = v.setup.reduce((n, i) => n + i.left_out.bytes, 0);
  const missing = [left && `${size(left)} of game copies and other very big files were left out.`, v.without.length && `Also left out, as you asked: ${v.without.join(', ')}.`];
  box.replaceChildren(
    el('h2', {}, `${day(v.made)}, ${time(v.made)}`),
    el('p', {}, ['This is how the console was then. Putting something back never loses what is there now: that is backed up first.', ...missing.filter(Boolean)].join(' ')),
    el('h3', {}, 'Saves'),
    v.saves.length ? el('ul', { className: 'things' }, ...v.saves.map((i) => save(v, i))) : el('p', {}, 'None'),
    el('h3', {}, 'Homebrew and settings'),
    el('ul', { className: 'things' }, ...v.setup.map((i) => thing(v, i.folder, i.name, !i.single, i.files, i.bytes, i.old_because)),
      el('li', {}, el('div', { className: 'thing' }, el('div', {}, el('b', {}, 'All of it'), el('small', {}, 'The whole setup as it was. What was added since is removed.')), el('span'), putBack(v, 'setup', 'the whole setup')))),
  );
  if (scroll && matchMedia('(max-width: 50rem)').matches) box.scrollIntoView({ behavior: 'smooth' });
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
  const list = await call(`/api/files?name=${encodeURIComponent(v.name)}&path=${encodeURIComponent(path)}`);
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

function ask(v, path, name) {
  $('ask-title').textContent = `Put back ${name} from ${inner(v.made)}, ${time(v.made)}?`;
  $('ask-more').textContent = state.console.state === 'here' ? (path.startsWith('saves/') ? 'Close the game first.' : '') : 'The console is not there: open NS2Upload on it first.';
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
  for (const f of files) {
    const r = await fetch(`/api/send?to=${encodeURIComponent(to)}&name=${encodeURIComponent(f.name)}`, { method: 'POST', body: f });
    const { job, error } = await r.json();
    if (error) throw new Error(`${f.name}: ${error}`);
    for (;;) {
      const { job: j } = await call('/api/state');
      if (j.id !== job || !j.running) { if (j.id === job && j.error) throw new Error(`${f.name}: ${j.error}`); break; }
      await pause(500);
    }
  }
}
function openSend(files) {
  if (files) $('send-files').files = files;
  dialog($('send'), 'send', async () => {
    if (!$('send-files').files.length) throw new Error('Choose at least one file');
    await send([...$('send-files').files], $('send-to').value);
    $('send-files').value = '';
  });
}

const failed = (e) => { $('done').hidden = false; $('done').classList.add('bad'); $('done').textContent = e.message; };
$('open-settings').onclick = openSettings;
$('open-send').onclick = () => openSend();
$('backup').onclick = () => call('/api/backup', {}).catch(failed);
$('stop').onclick = () => call('/api/stop', {}).catch(failed);
$('ask-code').onclick = async () => {
  try {
    if (!(await call('/api/pair', {})).paired) { $('code-row').hidden = false; $('code').focus(); }
  } catch (e) { $('console-more').textContent = e.message; }
};
$('pair').onsubmit = async (e) => {
  e.preventDefault();
  try { await call('/api/code', { code: $('code').value }); } catch (err) { $('console-more').textContent = `${err.message}. Ask for a new code.`; }
  $('code').value = '';
  $('code-row').hidden = true;
};
addEventListener('dragover', (e) => { e.preventDefault(); document.body.classList.add('drop'); });
addEventListener('dragleave', (e) => { if (!e.relatedTarget) document.body.classList.remove('drop'); });
addEventListener('drop', (e) => {
  e.preventDefault();
  document.body.classList.remove('drop');
  if (e.dataTransfer.files.length && !document.querySelector('dialog[open]')) openSend(e.dataTransfer.files);
});
look();
