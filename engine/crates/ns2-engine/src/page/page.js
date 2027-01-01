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

let state, versions = [], chosen, picked = false, seenJob;
let upload; // files on their way from this browser: { name, bytes, of }
let onCard = false; // the right side shows the SD card, not a backup
let wanted; // the job that copies something for this browser
let trouble; // what went wrong here, shown until the next job

// ---- now: the console and the running job

const sentences = {
  unset: () => ['Where is your Switch 2?', 'Open NS2Upload on the console. A moment later it shows up here.'],
  away: () => ['The console is not there', 'Open NS2Upload on the console. Its backups can still be looked at here.'],
  stranger: () => ['The console does not know this computer yet', 'Press Y, Pair a device, on the console. A code comes up on the TV.'],
  code: () => ['Pair with the console', 'It shows a code on the TV now. Type it here, once for this computer.'],
  here: (c) => [`${c.name} is here`, c.background ? `System ${c.firmware}. It is backed up also when NS2Upload is not open there. To put something back, open it.` : `System ${c.firmware}`],
};

function showNow() {
  const { console: c, job: j } = state;
  const [title, more] = sentences[c.state](c);
  $('console').textContent = title;
  $('console-more').textContent = more;
  if ($('pair').hidden === (c.state === 'code')) { $('pair').hidden = c.state !== 'code'; if (c.state === 'code') $('code').focus(); }
  const free = c.state === 'here' && !j.running && !upload;
  $('backup').disabled = $('open-send').disabled = $('open-card').disabled = !free;
  document.querySelectorAll('#version .card button:not(.open), #version .card input').forEach((b) => { b.disabled = !free; });
  $('acts').hidden = c.state !== 'here' && c.state !== 'away';
  $('job').hidden = !j.running && !upload;
  $('job').classList.toggle('button', !!j.button);
  if (upload && !j.running) {
    $('job-line').textContent = `Reading ${upload.name}`;
    $('job-more').textContent = `${size(upload.bytes)} of ${size(upload.of)}`;
    $('job-bar').hidden = false;
    $('job-bar').value = upload.of ? upload.bytes / upload.of : 1;
    $('stop').hidden = false;
  } else if (j.running) {
    const doing = { backup: 'Backing up', restore: `Putting back ${j.about}`, send: `Sending ${j.about}`, get: `Copying ${j.about}`, console: 'Updating NS2Upload on the console', update: 'Starting the new version' }[j.kind];
    $('job-line').textContent = j.button ? 'Press X on the console' : doing;
    const bar = $('job-bar');
    bar.hidden = !!j.button;
    if (j.total) bar.value = j.bytes / j.total; else bar.removeAttribute('value');
    $('job-more').textContent = j.button
      ? `${count(j.button.written, 'file', 'files')} to write, ${j.button.deleted} to delete. B on the console stops it.`
      : j.total ? `${size(j.bytes)} of ${size(j.total)}, ${size(j.per_second)} a second` : j.line;
    $('stop').hidden = j.kind === 'restore' || j.kind === 'update';
  }
  if (trouble && trouble.job !== j.id) trouble = undefined;
  const ended = !j.running && !upload && (trouble?.text || j.error || j.result);
  $('done').hidden = !ended;
  $('done').textContent = ended || '';
  $('done').classList.toggle('bad', !!(trouble || j.error));
  if (wanted === j.id && !j.running) {
    wanted = undefined;
    if (j.file) el('a', { href: `/api/ready?job=${j.id}`, download: j.file }).click();
  }
  if ($('ask').open) canPutBack();
  showUpdate();
  $('phone').hidden = !state.phone;
  $('found').hidden = c.state !== 'unset';
  if (c.state === 'unset') seek();
}

// ---- new versions of NS2Upload

function showUpdate() {
  const { update: u, job: j, console: c } = state;
  const text = u.doing || u.error || (u.newest && `NS2Upload ${u.newest} is out. You have ${state.engine}.`);
  // Not being able to ask matters only to somebody who asked, in the settings.
  $('update').hidden = !u.doing && !u.newest;
  $('update-line').textContent = u.doing === 'Downloading' ? `Downloading NS2Upload ${u.newest}` : text || '';
  $('update-line').classList.toggle('error', !u.doing && !!u.error);
  $('update-bar').hidden = u.doing !== 'Downloading';
  if (u.total) $('update-bar').value = u.bytes / u.total; else $('update-bar').removeAttribute('value');
  $('update-go').hidden = !!u.doing;
  $('update-go').textContent = u.error ? 'Try again' : 'Update';
  $('update-more').hidden = !!u.doing;
  $('update-more').href = u.from === 'SourceForge' ? `https://sourceforge.net/projects/phantomptr/files/NS2Upload/${u.newest}/` : `https://github.com/phantomptr/ns2upload/releases/tag/v${u.newest}`;
  $('update-more').textContent = u.error || u.from === 'SourceForge' ? 'Download it yourself' : 'What is new';
  // Sent, and only still to be opened again there: the job's last line says so.
  $('behind').hidden = !state.console_behind || !!u.newest || !!upload || (j.kind === 'console' && (j.running || !j.error));
  $('behind-line').textContent = `NS2Upload on the console is ${c.helper}, here it is ${state.engine}. They belong together.`;
}

// Looks through the home network for as long as somebody waits here for the first console.
let seeking = false;
async function seek() {
  if (seeking || document.hidden || document.querySelector('dialog[open]')) return;
  seeking = true;
  const use = (console) => call('/api/settings', { ...state.settings, console }).catch(failed);
  const type = el('button', { type: 'button', className: 'quiet', onclick: openSettings }, 'Type its address');
  if (!$('found').children.length) $('found').append(type);
  try {
    const found = await call('/api/find', {});
    // Only when it changed: a button that is replaced loses the focus.
    if ($('found').dataset.found !== `${found}`) {
      $('found').dataset.found = found;
      $('found').replaceChildren(...found.map((a) => el('button', { type: 'button', onclick: () => use(a) }, `Use the one at ${a}`)), type);
    }
  } catch { /* the next one says it, or the page that NS2Upload is not running */ }
  setTimeout(() => { seeking = false; }, 3000);
}

async function look() {
  try {
    const before = state?.engine;
    state = await call('/api/state');
    if (before && before !== state.engine) return location.reload(); // it was updated: so is this page
    showNow();
    const job = `${state.job.id} ${state.job.running} ${state.settings.folder}`;
    if (job !== seenJob && await loadVersions()) seenJob = job;
  } catch (e) {
    const again = state?.update.doing; // it only starts again
    $('console').textContent = again ? 'One moment' : 'NS2Upload is not running';
    $('console-more').textContent = again ? 'The new version is starting.' : 'Start it again on your computer, then this page goes on by itself.';
    $('acts').hidden = $('job').hidden = true;
  }
  setTimeout(look, document.hidden ? 5000 : 1000);
}

// ---- before: the versions

// In the middle of a sentence: "today", but "Friday".
const inner = (s) => /^(Today|Yesterday)$/.test(day(s)) ? day(s).toLowerCase() : day(s);
const what = (v) => {
  if (v.first) return `The first one: ${count(v.saves, 'save', 'saves')}, ${size(v.bytes)}`;
  if (!v.changes.length) return 'No file changed';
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
    // The newest is at the top: an update stands below the first backup after it, and above the last one before.
    const update = v.updated.map(([name, from, to]) => el('li', { className: 'update' }, el('b', {}, `${name} ${to}`), el('span', {}, `Updated from ${from}. The backup below is the last one before.`)));
    return [head, el('li', {}, button), ...update].filter(Boolean);
  }));
  $('no-versions').hidden = versions.length > 0;
  $('no-versions').textContent = why || none;
  $('no-versions').classList.toggle('error', !!why);
  if (!onCard && !versions.some((v) => v.name === chosen)) { chosen = undefined; picked = false; $('version').replaceChildren(); }
  // The newest one, unless somebody chose another. On a narrow screen it would be far below.
  if (!picked && !onCard && versions.length && versions[0].name !== chosen && !narrow.matches) choose(versions[0].name);
  mark();
  return !why;
}
const narrow = matchMedia('(max-width: 50rem)');
const mark = () => { $('open-card').setAttribute('aria-pressed', onCard); document.querySelectorAll('#versions button').forEach((b) => b.setAttribute('aria-current', b.dataset.name === chosen)); };

async function choose(name, byHand) {
  [chosen, onCard] = [name, false];
  picked ||= !!byHand;
  mark();
  const box = $('version');
  let v;
  try { v = await call(`/api/version?name=${encodeURIComponent(name)}`); } catch (e) {
    box.replaceChildren(el('p', { className: 'error' }, e.message));
    return;
  }
  if (chosen !== name) return;
  const about = versions.find((o) => o.name === name);
  const system = [about?.firmware && `System ${about.firmware}`, about?.kaihen && `kaiHEN ${about.kaihen}`].filter(Boolean).join(', ');
  const left = v.setup.reduce((n, i) => n + i.left_out.bytes, 0);
  const lost = (kind) => v.missing.filter((m) => m.id.startsWith(kind)).map((m) => el('li', {}, el('div', { className: 'thing' }, el('div', {}, el('b', {}, m.name), el('small', {}, `Not in this backup: ${m.why}`)))));
  const missing = [left && `${size(left)} of game copies and other very big files were left out.`, v.without.length && `Left out, as you asked: ${v.without.join(', ')}.`];
  box.replaceChildren(
    el('h2', {}, `${day(v.made)}, ${time(v.made)}`),
    el('p', {}, [system && `${system}.`, 'This is how the console was then. Putting something back never loses what is there now: that is backed up first.', ...missing].filter(Boolean).join(' ')),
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
  // Its picture from the HOME menu, once a backup has brought it along.
  const cover = el('img', { src: `/cover/${i.folder.split('/').pop().slice(0, 16)}`, alt: '', width: 56, height: 56, loading: 'lazy', onerror: () => cover.replaceWith(el('span', { className: 'cover' }, [...i.name][0])) });
  return el('li', {}, el('div', { className: 'thing game' }, cover, el('div', {}, el('b', {}, i.name), ...notes.filter(Boolean).map((n) => el('small', {}, n))),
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

// ---- now, on the card

const cardCall = (path) => call(`/api/card?path=${encodeURIComponent(path)}`);
async function showCard() {
  [onCard, chosen] = [true, undefined];
  mark();
  const box = $('version'), list = el('div', { className: 'card' }, el('p', {}, 'Asking the console'));
  box.replaceChildren(el('h2', {}, 'On the SD card now'),
    el('p', {}, 'Download copies something to this device; a folder comes as one .zip file. The ticks say what is in the next backups. Saves always are, games never.'), list);
  if (narrow.matches) box.scrollIntoView({ behavior: 'smooth' });
  try {
    const found = await cardCall('/');
    list.replaceChildren(el('ul', { className: 'things' }, ...found.map((f) => onCardNow(`/${f.name}`, f))));
  } catch (e) { list.replaceChildren(el('p', { className: 'error' }, e.message)); }
  showNow();
}

function onCardNow(path, f) {
  const li = el('li');
  const title = f.folder ? el('button', { type: 'button', className: 'open', onclick: () => expandCard(path, li, title) }, f.name) : el('b', {}, f.name);
  if (f.folder) { title.setAttribute('aria-expanded', false); title.dataset.path = path; }
  const tick = f.left_out !== undefined && el('input', { type: 'checkbox', checked: !f.left_out, onchange: async () => {
    try { await call('/api/leave-out', { name: f.name, out: !tick.checked }); } catch (e) { tick.checked = !tick.checked; failed(e); }
  } });
  const much = f.bytes === undefined ? null : f.folder ? `${count(f.files, 'file', 'files')}, ${size(f.bytes)}` : size(f.bytes);
  const get = el('button', { type: 'button', className: 'quiet', onclick: () => download(path) }, 'Download');
  get.setAttribute('aria-label', `Download ${path}`);
  li.append(el('div', { className: 'thing' }, el('div', {}, title),
    tick ? el('label', { className: 'check size' }, tick, 'Back up') : el('span', { className: 'size' }, much), get));
  return li;
}

async function expandCard(path, li, title) {
  const open = title.getAttribute('aria-expanded') === 'true';
  li.querySelectorAll(':scope > .things, :scope > .error').forEach((e) => e.remove());
  title.setAttribute('aria-expanded', !open);
  if (open) return;
  title.setAttribute('aria-busy', true);
  const wait = el('p', { className: 'wait' }, 'Reading. Thousands of files take some seconds.');
  const slow = setTimeout(() => li.append(wait), 700);
  try {
    const list = await cardCall(path);
    if (title.getAttribute('aria-expanded') !== 'true') return;
    const here = el('button', { type: 'button', className: 'quiet', onclick: () => openSend([], path) }, 'Send files here');
    here.setAttribute('aria-label', `Send files to ${path}`);
    li.append(el('ul', { className: 'things' }, ...list.map((f) => onCardNow(`${path}/${f.name}`, f)),
      el('li', {}, el('div', { className: 'thing' }, el('div', {}, list.length ? '' : 'Empty'), el('span'), here))));
  } catch (e) {
    title.setAttribute('aria-expanded', false);
    li.append(el('p', { className: 'error' }, e.message));
  } finally { clearTimeout(slow); wait.remove(); title.removeAttribute('aria-busy'); }
  showNow();
}

async function download(path) {
  trouble = undefined;
  try { wanted = (await call('/api/get', { path })).job; } catch (e) { failed(e); }
}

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
  const { settings: s, autostart } = state;
  $('set-console').value = s.console;
  $('find-more').hidden = $('find-found').hidden = true;
  $('set-folder').value = s.folder;
  $('set-auto').checked = s.auto;
  $('autostart').hidden = autostart === null;
  $('set-autostart').checked = !!autostart;
  $('set-updates').checked = !s.no_updates;
  $('set-from').value = s.update_from;
  $('look-more').textContent = `This is ${state.engine}.`;
  dialog($('settings'), 'save', async () => {
    await call('/api/settings', { console: $('set-console').value, folder: $('set-folder').value, auto: $('set-auto').checked, no_updates: !$('set-updates').checked, update_from: $('set-from').value });
    if (autostart !== null && $('set-autostart').checked !== autostart) await call('/api/autostart', { on: $('set-autostart').checked });
  });
}
$('find').onclick = async () => {
  const more = $('find-more'), list = $('find-found');
  $('find').disabled = true;
  list.hidden = true;
  more.hidden = false;
  more.textContent = 'Looking through your home network';
  try {
    const found = await call('/api/find', {});
    more.textContent = !found.length ? 'No console answers. Open NS2Upload on it, in the same network as this computer, and look again.'
      : found.length === 1 ? `Found it at ${found[0]}. Save to use it.` : 'Several consoles answer. The TV says which address is whose.';
    if (found.length === 1) $('set-console').value = found[0];
    list.hidden = found.length < 2;
    list.replaceChildren(...found.map((a) => el('button', { type: 'button', className: 'quiet', onclick: () => { $('set-console').value = a; } }, a)));
  } catch (e) { more.textContent = e.message; }
  $('find').disabled = false;
};
$('look').onclick = async () => {
  const more = $('look-more');
  $('look').disabled = true;
  more.textContent = 'Looking';
  try {
    // Who to ask is chosen right above, and may not be saved yet.
    await call('/api/settings', { ...state.settings, update_from: $('set-from').value });
    await call('/api/update/look', {});
    state = await call('/api/state');
    const { newest, from } = state.update;
    more.textContent = newest ? `NS2Upload ${newest} is out, says ${from}. Close the settings to install it.` : `${from} says: ${state.engine} is the newest.`;
  } catch (e) { more.textContent = `Could not look. ${e.message}`; }
  $('look').disabled = false;
};
$('update-go').onclick = () => call('/api/update', {}).catch(failed);
$('behind-go').onclick = () => call('/api/update/console', {}).catch(failed);
$('quit').onclick = async () => {
  try { await call('/api/quit', {}); $('settings').close(); } catch (e) { $('settings').querySelector('.error').textContent = e.message; }
};

// What a computer leaves in folders, and nobody wants on a console.
const clutter = /(^|\/)(\.DS_Store|\._[^/]*|Thumbs\.db|desktop\.ini)$/i;
// Sends them together: [{ path: 'app/lib/x', file }].
async function send(files, to) {
  trouble = undefined;
  files = files.filter((f) => !clutter.test(f.path));
  const stop = new AbortController();
  let lot;
  try {
    if (!files.length) throw new Error('There is nothing to send in there');
    upload = { name: files[0].path, bytes: 0, of: files.reduce((n, f) => n + f.file.size, 0), stop };
    showNow();
    ({ lot } = await call('/api/incoming', {}));
    const waiting = [...files];
    // A few at a time: a folder can have thousands of small files.
    const worker = async () => {
      for (let f; (f = waiting.shift());) {
        upload.name = f.path;
        const r = await fetch(`/api/incoming/file?lot=${lot}&path=${encodeURIComponent(f.path)}`, { method: 'POST', body: f.file, signal: stop.signal });
        if (!r.ok) throw new Error((await r.json()).error);
        upload.bytes += f.file.size;
      }
    };
    await Promise.all([1, 2, 3, 4].map(worker));
    const { job } = await call('/api/send', { lot, to });
    upload = undefined;
    for (;;) {
      const { job: j } = await call('/api/state');
      if (j.id !== job || !j.running) break;
      await new Promise((r) => setTimeout(r, 500));
    }
    refresh(to);
  } catch (e) {
    const stopped = stop.signal.aborted && e.name === 'AbortError';
    stop.abort();
    if (lot && upload) call('/api/incoming/drop', { lot }).catch(() => {});
    failed(stopped ? new Error('Stopped. Nothing was sent') : e);
  }
  upload = undefined;
}
// What was sent shows up where its folder is open.
function refresh(folder) {
  const at = folder.replace(/\/+$/, '').toLowerCase();
  const title = [...document.querySelectorAll('#version .card .open[aria-expanded=true]')].find((b) => b.dataset.path.toLowerCase() === at);
  if (title) { title.click(); title.click(); }
}

const listed = (input) => [...input.files].map((file) => ({ path: file.webkitRelativePath || file.name, file }));
// `files`: those that were dropped here; with none the person chooses.
function openSend(files = [], to) {
  $('send-files').value = $('send-folder').value = '';
  $('send-pick').hidden = files.length > 0;
  $('send-pick-folder').hidden = files.length > 0 || !('webkitdirectory' in $('send-folder'));
  $('send-what').hidden = !files.length;
  if (files.length) {
    const tops = [...new Set(files.map((f) => f.path.split('/')[0]))];
    $('send-what').textContent = `${tops.slice(0, 3).join(', ')}${tops.length > 3 ? ` and ${tops.length - 3} more` : ''}: ${count(files.length, 'file', 'files')}, ${size(files.reduce((n, f) => n + f.file.size, 0))}`;
  }
  if (to) $('send-to').value = to;
  dialog($('send'), 'send', async () => {
    const all = files.length ? files : [...listed($('send-files')), ...listed($('send-folder'))], folder = $('send-to').value.trim();
    if (!all.length) throw new Error('Choose files or a folder');
    if (!folder.startsWith('/')) throw new Error('The folder starts with /, like /switch');
    send(all, folder); // the page shows how it goes on
  });
}
// Everything in what was dropped: a browser gives a folder's contents in pieces.
async function dropped(entry, at = '') {
  const path = at + entry.name;
  if (entry.isFile) return [{ path, file: await new Promise((yes, no) => entry.file(yes, no)) }];
  const reader = entry.createReader(), all = [];
  for (;;) {
    const some = await new Promise((yes, no) => reader.readEntries(yes, no));
    if (!some.length) return all;
    for (const e of some) all.push(...await dropped(e, `${path}/`));
  }
}

const failed = (e) => { trouble = { job: state.job.id, text: e.message }; };
$('open-settings').onclick = openSettings;
$('open-send').onclick = () => openSend();
$('backup').onclick = () => call('/api/backup', {}).catch(failed);
$('open-card').onclick = showCard;
$('stop').onclick = () => (upload && !state.job.running ? upload.stop.abort() : call('/api/stop', {}).catch(failed));
$('pair').onsubmit = async (e) => {
  e.preventDefault();
  const error = $('pair').querySelector('.error');
  error.textContent = '';
  try { await call('/api/code', { code: $('code').value }); } catch { error.textContent = `That did not work. The TV shows a new code: type that one.`; }
  $('code').value = '';
};
addEventListener('dragover', (e) => { e.preventDefault(); document.body.classList.add('drop'); });
addEventListener('dragleave', (e) => { if (!e.relatedTarget) document.body.classList.remove('drop'); });
addEventListener('drop', async (e) => {
  e.preventDefault();
  document.body.classList.remove('drop');
  if (!e.dataTransfer.files.length || !state || upload || document.querySelector('dialog[open]')) return;
  // Asked for before the first wait: after it they are gone.
  const entries = [...e.dataTransfer.items].map((i) => i.webkitGetAsEntry?.()).filter(Boolean);
  const plain = [...e.dataTransfer.files].map((file) => ({ path: file.name, file }));
  try { openSend(entries.length ? (await Promise.all(entries.map((i) => dropped(i)))).flat() : plain); } catch (why) { failed(why); }
});
look();
