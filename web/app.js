// Prospect web client: one ES module, no dependencies, no build step. The contract is
// docs/API.md. Untrusted text only ever goes through textContent; only http(s) links are
// rendered, always with rel="noopener noreferrer".

const BRAND = '#1d6b57';
const SVGNS = 'http://www.w3.org/2000/svg';
const doc = document;
const $ = (sel, root = doc) => root.querySelector(sel);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const reduced = matchMedia('(prefers-reduced-motion: reduce)'), phone = matchMedia('(max-width: 640px)');
const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;
// Feature switches: hidden for now, with the code kept. Set one to true to show it again.
// The AI model picker (header chip and Settings): runs use the server's default model, unnamed.
const SHOW_MODEL_PICKER = false;
// Connected tools (Slack, Microsoft 365, Confluence): the Settings section, the access log and
// every mention in the copy.
const SHOW_CONNECTORS = false;

/* ------------------------------------------------------------------ DOM helpers */

const PROPS = new Set(['value', 'checked', 'disabled', 'hidden', 'open']);
function h(tag, props, ...kids) {
  const el = doc.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k === 'text') el.textContent = v;
    else if (k === 'on') for (const [ev, fn] of Object.entries(v)) el.addEventListener(ev, fn);
    else if (PROPS.has(k)) el[k] = v;
    else el.setAttribute(k, v === true ? '' : String(v));
  }
  return add(el, kids);
}
function add(el, kids) {
  for (const k of kids.flat(9)) if (k != null && k !== false) el.append(k instanceof Node ? k : String(k));
  return el;
}
function svgUse(id, cls) {
  const s = doc.createElementNS(SVGNS, 'svg');
  s.setAttribute('class', cls);
  s.setAttribute('aria-hidden', 'true');
  s.setAttribute('focusable', 'false');
  if (cls === 'logo') s.setAttribute('viewBox', '0 0 32 32');
  const u = doc.createElementNS(SVGNS, 'use');
  u.setAttribute('href', '#' + id);
  s.append(u);
  return s;
}
const icon = (name, cls) => svgUse('i-' + name, cls ? 'i ' + cls : 'i');
let uidN = 0;
const uid = (p = 'u') => `${p}${++uidN}`;

function Btn(label, { kind = 'primary', type = 'button', icon: ic, after, small, block, onClick, attrs } = {}) {
  const b = h('button', { type, class: `btn btn-${kind}${small ? ' btn-sm' : ''}${block ? ' btn-block' : ''}`, ...attrs },
    ic && !after ? icon(ic) : null, h('span', { text: label }), ic && after ? icon(ic) : null);
  if (onClick) b.addEventListener('click', onClick);
  return b;
}
function setLabel(btn, text) { const s = btn.querySelector('span:not(.spinner)'); if (s) s.textContent = text; }

// Runs fn while showing a spinner on the button; ignores clicks while busy (without blurring it).
async function busy(btn, fn) {
  if (btn.getAttribute('aria-busy') === 'true') return;
  btn.setAttribute('aria-busy', 'true');
  const sp = h('span', { class: 'spinner', 'aria-hidden': 'true' });
  btn.append(sp);
  try { return await fn(); } finally { btn.removeAttribute('aria-busy'); sp.remove(); }
}

function safeHref(url) {
  if (typeof url !== 'string' || !url.trim()) return null;
  try {
    const u = new URL(url.trim());
    return u.protocol === 'https:' || u.protocol === 'http:' ? u.href : null;
  } catch { return null; }
}
function outLink(url, kids, cls) {
  const href = safeHref(url);
  return href ? h('a', { href, target: '_blank', rel: 'noopener noreferrer', class: cls }, kids) : h('span', { class: cls }, kids);
}
function hostOf(url) { try { return new URL(url).hostname.replace(/^www\./, ''); } catch { return url; } }
function appLink(path, kids, cls = 'link') {
  return h('a', { href: path, class: cls, on: { click: (e) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button) return;
    e.preventDefault();
    go(path);
  } } }, kids);
}
function Wordmark() { return appLink('/', [svgUse('logo', 'logo'), h('span', { text: 'Prospect' })], 'wordmark'); }

/* ------------------------------------------------------------------ API */

class ApiError extends Error {
  constructor(status, code, message, field) { super(message); Object.assign(this, { status, code, field }); }
}
// The server writes straight apostrophes, the page curly ones: what it says to a person is changed to match. Never their
// own words: a profile comes back as they wrote it.
const curly = (x) => JSON.parse(JSON.stringify(x).replace(/'/g, '’'));
const toPerson = (data) => (data && data.user ? data.user.kind === 'individual' : doc.documentElement.classList.contains('is-me'));
async function api(method, path, body) {
  const opts = { method, credentials: 'same-origin', headers: { Accept: 'application/json' } };
  if (S.me) opts.headers['X-Account'] = String(S.me.user.id);
  if (method !== 'GET') { opts.headers['Content-Type'] = 'application/json'; opts.body = JSON.stringify(body || {}); }
  const unreached = () => { const say = "We can't reach Prospect right now. Check your connection and try again."; return new ApiError(0, 'network', toPerson() ? curly(say) : say); };
  let res;
  try { res = await fetch(path, opts); } catch { throw unreached(); }
  let data = null;
  if (res.status !== 204) { try { data = await res.json(); } catch { data = null; } }
  if (data && toPerson(data)) for (const k of ['error', 'run', 'last_run']) if (data[k]) data[k] = curly(data[k]);
  if (!res.ok) {
    const e = (data && data.error) || {};
    const err = new ApiError(res.status, e.code || 'server_error', e.message || 'Something went wrong on our side. Please try again.', e.field || null);
    // A 401 that names a field is a wrong password, not an expired session.
    if (res.status === 401 && !err.field && S.me && !path.startsWith('/api/auth/')) sessionEnded();
    // Someone signed in to another account in another tab. Nothing was done, and nothing here may go on: boot() opens that one.
    if (err.code === 'other_account') { S.leaving = true; history.replaceState(err.code, '', '/'); location.reload(); await new Promise(() => {}); }
    throw err;
  }
  if (!data && res.status !== 204) throw unreached(); // the page of a public network that wants a sign-in first, say
  return data;
}

/* ------------------------------------------------------------------ state + formatting */

const S = {
  meta: null, me: null, items: [], saved: [], counts: { active: 0, saved: 0, new: 0 },
  lastRefresh: null, nextRefresh: null, itemsLoaded: false, notes: null,
  view: 'all', category: 'all', tab: 'opportunities', notice: null, gone: new Set(),
};
let screen = null;

const rtf = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });
function relTime(unix) {
  const diff = unix - Date.now() / 1000;
  const abs = Math.abs(diff);
  if (abs < 60) return diff < 0 ? 'just now' : 'in a moment';
  let unit = 'minute', size = 60;
  for (const [u, s] of [['hour', 3600], ['day', 86400], ['week', 604800], ['month', 2629800], ['year', 31557600]]) if (abs >= s) { unit = u; size = s; }
  return rtf.format(Math.round(diff / size), unit);
}
const dayOf = (ymd) => { const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(ymd || ''); return m && new Date(+m[1], +m[2] - 1, +m[3]); };
const daysTo = (ymd) => Math.round((dayOf(ymd) - new Date().setHours(0, 0, 0, 0)) / 86400000);
function deadlineInfo(ymd) {
  const due = dayOf(ymd), today = new Date(), days = daysTo(ymd);
  if (!due) return null;
  const date = due.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: due.getFullYear() === today.getFullYear() ? undefined : 'numeric' });
  if (days < 0) return { text: T('Closed', `Closed ${date}`), level: 'urgent', date, closed: true };
  if (days === 0) return { text: 'Closes today', level: 'urgent', date };
  if (days === 1) return { text: 'Closes tomorrow', level: 'urgent', date };
  if (days <= 45) return { text: isMe() ? `Closes ${due.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}, in ${days} days` : `Closes in ${days} days`, level: days <= 3 ? 'urgent' : days <= 10 ? 'soon' : '', date };
  return { text: `Closes ${date}`, level: '', date };
}
const isMe = () => !!(S.me && S.me.user && S.me.user.kind === 'individual');
const firstName = () => (S.me && S.me.user && S.me.user.first_name) || '';
const isFounder = () => isMe() && S.meta.individual.stages.some((s) => s.founder && s.id === (S.me.profile || {}).stage);
// Host without www, path without a closing slash, and the query: whether two links are the same page.
const pageKey = (url) => { try { const u = new URL(url); return u.hostname.replace(/^www\./, '') + u.pathname.replace(/\/+$/, '') + u.search; } catch { return url; } };
const T = (biz, me) => (isMe() ? me : biz);
// When a person's next search is. A time that has passed is never printed: it starts within minutes of its time.
const nextLook = (unix) => `look again ${unix * 1000 > Date.now() ? relTime(unix) : 'soon'}`;
const initials = (u) => String((u && (u.first_name || u.business_name)) || '').split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).slice(0, 2).map((w) => [...w][0]).join('').toUpperCase() || '?';
const allTypes = () => (isMe() ? S.meta.individual.focus_areas : S.meta.opportunity_types);
const typeLabel = (id) => (allTypes().find((t) => t.id === id) || { label: 'Opportunity' }).label;

// Keeps the theme accent readable: darkens it until white text on it passes WCAG AA.
function readableAccent(hex) {
  if (!/^#[0-9a-f]{6}$/i.test(hex || '')) return BRAND;
  let rgb = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const lum = (c) => c.map((v) => v / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((a, v, i) => a + v * [0.2126, 0.7152, 0.0722][i], 0);
  for (let k = 0; k < 20 && 1.05 / (lum(rgb) + 0.05) < 4.6; k++) rgb = rgb.map((v) => Math.round(v * 0.92));
  return '#' + rgb.map((v) => v.toString(16).padStart(2, '0')).join('');
}
function applyAccent(hex) { doc.documentElement.style.setProperty('--accent', readableAccent(hex || BRAND)); }
const photoUrl = (t) => (t && typeof t.image_url === 'string' && (/^\/(?!\/)/.test(t.image_url) || /^https:\/\//i.test(t.image_url)) ? t.image_url : null);

/* ------------------------------------------------------------------ feedback */

// `next` is for an action that takes the focus because the keyboard asked for it: where to go on after it.
function toast(message, { action, onAction, error, timeout = 5200, next } = {}) {
  const box = $('#toasts');
  const el = h('div', { class: 'toast' + (error ? ' is-error' : '') }, h('span', { text: message }));
  let timer = 0;
  const close = () => {
    clearTimeout(timer);
    el.classList.add('is-leaving');
    setTimeout(() => { const back = el.contains(doc.activeElement) && ((next && next()) || $('#app h1')); el.remove(); if (back) back.focus({ preventScroll: !next }); }, 260);
  };
  if (action) el.append(h('button', { type: 'button', text: action, on: { click: (e) => { close(); if (onAction) onAction(e); } } }));
  box.append(el);
  announce(action && !next ? `${message} ${action}` : message);
  while (box.children.length > 3) box.firstElementChild.remove();
  const arm = (ms) => { clearTimeout(timer); timer = setTimeout(close, ms); };
  arm(action ? Math.max(timeout, 8000) : timeout);
  el.addEventListener('mouseenter', () => clearTimeout(timer));
  el.addEventListener('mouseleave', () => { if (!el.contains(doc.activeElement)) arm(3000); });
  el.addEventListener('focusin', () => clearTimeout(timer));
  el.addEventListener('focusout', () => arm(3000));
  if (next) {
    el.addEventListener('keydown', (e) => { if (e.key === 'Tab' || e.key === 'Escape') { e.preventDefault(); close(); } });
    el.querySelector('button').focus();
  }
  return { close };
}
// Emptied first and filled a moment later, so that the same words are said again. For a second they may not have been
// heard yet: a dialog that closes takes them along (see follow).
let sayTimer = 0, saying = '';
function announce(msg) {
  const a = $('#announcer');
  a.textContent = '';
  clearTimeout(sayTimer);
  saying = msg;
  sayTimer = setTimeout(() => {
    a.textContent = msg;
    sayTimer = setTimeout(() => { saying = ''; }, 1000);
  }, 100);
}

/* ------------------------------------------------------------------ keyboard, pointing, listening */

const onTop = () => [...doc.querySelectorAll('dialog[open]')].pop();
// Nothing outside an open dialog can be reached or is read out, so the messages move into the one on top, and out again.
function follow() {
  const to = onTop() || doc.body;
  if ($('#toasts').parentNode !== to) {
    to.append($('#toasts'), $('#announcer'));
    if (saying) announce(saying); else $('#announcer').textContent = '';
  }
  retitle();
}
// The browser's tab and history say where they are, in the words of the page. Never a name: others may see those.
function retitle() {
  const dlg = onTop();
  const words = dlg ? $('h2', dlg).textContent : screen && (screen.title ? screen.title() : $('h1', screen.el).textContent);
  doc.title = words ? `${words} · Prospect` : 'Prospect';
}
doc.addEventListener('focusin', (e) => { if (e.target.matches('h1')) retitle(); }); // what replaces a screen gets the focus
// Enter on a tick, a choice or a switch does what Space does, instead of sending the form.
addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' || !e.target.matches('[type=checkbox], [type=radio]')) return;
  e.preventDefault();
  if (!e.repeat) e.target.click();
});
// A tip can be pointed at, but a click on it isn't a click on its button.
addEventListener('click', (e) => {
  const btn = e.detail && e.target.closest('[data-tip]');
  const box = btn && btn.getBoundingClientRect();
  if (box && (e.clientY < box.top || e.clientY > box.bottom)) { e.preventDefault(); e.stopPropagation(); }
}, true);
// The browser's own jump to #main is a step in the history: route() would draw the page again and empty a form.
$('.skip').addEventListener('click', (e) => {
  e.preventDefault();
  const to = [$('#main'), ...doc.querySelectorAll('#app h1')].find((n) => n && n.getClientRects().length > 0);
  if (!to) return;
  to.tabIndex = -1;
  to.focus({ preventScroll: true });
  to.scrollIntoView();
});

/* ------------------------------------------------------------------ form pieces */

function Field({ name, label, type = 'text', value = '', hint, placeholder, autocomplete, optional, textarea, rows, maxlength, extra, inputmode }) {
  const id = uid('f');
  const hintId = hint ? id + '-h' : null;
  const input = textarea
    ? h('textarea', { class: 'textarea', id, name, rows: rows || 3, placeholder, maxlength, 'aria-describedby': hintId })
    : h('input', { class: 'input', id, name, type, placeholder, autocomplete, maxlength, inputmode, 'aria-describedby': hintId,
      spellcheck: type === 'email' || type === 'password' ? 'false' : null, autocapitalize: type === 'email' ? 'off' : null });
  input.value = value || '';
  const lab = h('label', { class: 'label', for: id }, label, optional ? h('span', { class: 'optional', text: ' (optional)' }) : null);
  const el = h('div', { class: 'field' }, extra ? h('div', { class: 'label-row' }, lab, extra) : lab, input,
    hint ? h('p', { class: 'hint', id: hintId, text: hint }) : null);
  return { el, input };
}
function PasswordField(opts) {
  const f = Field({ ...opts, type: 'password' });
  const btn = h('button', { type: 'button', class: 'icon-btn', 'aria-label': 'Show password', 'aria-pressed': 'false' }, icon('eye'));
  btn.addEventListener('click', () => {
    const show = f.input.type === 'password';
    f.input.type = show ? 'text' : 'password';
    btn.setAttribute('aria-pressed', String(show));
    btn.replaceChildren(icon(show ? 'eye-off' : 'eye'));
  });
  const wrap = h('div', { class: 'pw' });
  f.input.replaceWith(wrap);
  wrap.append(f.input, btn);
  return f;
}
// Chips. `headings` puts them in labelled groups, `rows` shows each one on its own line with its hint in view.
function Picks({ name, type, label, options, value = [], hint, liveHint, segment, headings, rows, optional }) {
  const hintId = uid('h');
  const hintEl = hint ? h('p', { class: 'hint pick-hint', id: hintId, text: hint }) : null;
  const inputs = [], descs = h('div', { hidden: true });
  let base = hint, held = ''; // a person keeps what they read last: a line that goes when they press something below would move that away
  const rest = () => { hintEl.textContent = (isMe() && held) || base; };
  const words = (o, id) => [h('b', { text: o.label }), h('small', { id, 'aria-hidden': 'true', text: o.hint })];
  const chip = (o) => {
    const input = h('input', { type, name, value: o.id, checked: value.includes(o.id) });
    const d = (liveHint || rows) && o.hint ? uid('d') : null;
    if (d) input.setAttribute('aria-describedby', d);
    inputs.push(input);
    const lab = h('label', { class: 'pick' }, input, rows ? h('span', null, words(o, d)) : h('span', { text: o.label }));
    if (liveHint && o.hint) {
      descs.append(h('span', { id: d, text: o.hint }));
      const line = `${o.label}: ${o.hint}`;
      lab.addEventListener('mouseenter', () => { hintEl.textContent = line; }); lab.addEventListener('mouseleave', rest);
      input.addEventListener('focus', () => { held = hintEl.textContent = line; }); input.addEventListener('blur', () => { if (!isMe()) rest(); });
    }
    return lab;
  };
  const wrap = headings
    ? h('div', { class: 'pick-headings' }, headings.map((g) => {
      const gid = uid('g');
      return h('div', { role: 'group', 'aria-labelledby': gid }, h('p', { class: 'snap-k', id: gid, text: g.label }), h('div', { class: 'picks' }, options.filter((o) => g.ids.includes(o.id)).map(chip)));
    }))
    : h('div', { class: segment ? 'segment' : 'picks' }, options.map(chip));
  const el = h('fieldset', { class: 'field', 'data-field': name, 'aria-describedby': hint ? hintId : null },
    h('legend', { class: 'label' }, label, optional ? h('span', { class: 'optional', text: ' (optional)' }) : null), rows ? [hintEl, wrap] : [wrap, hintEl], descs);
  return {
    el, inputs,
    get value() { return inputs.filter((i) => i.checked).map((i) => i.value); },
    set value(v) { inputs.forEach((i) => { i.checked = v.includes(i.value); }); },
    say(text) { base = text; held = ''; rest(); },
    relabel(list) { inputs.forEach((i, n) => i.nextSibling.replaceChildren(...words(list[n], i.getAttribute('aria-describedby')))); },
  };
}
// A text area for someone's own words. It never cuts what they paste: from 800 characters it counts, and the server
// says when it is too much.
function OwnWords({ name, label, examples, hint, value }) {
  const f = Field({ name, label, hint, value, textarea: true, rows: 4 });
  const ids = [f.input.getAttribute('aria-describedby')];
  if (examples) { const ex = h('p', { class: 'hint eg', id: uid('x') }, examples.map((text) => h('span', { text }))); f.input.before(ex); ids.unshift(ex.id); }
  const count = h('p', { class: 'hint', id: uid('n') });
  f.input.after(count);
  f.input.setAttribute('aria-describedby', [...ids, count.id].join(' '));
  const spaced = (n) => String(n).replace(/(\d)(?=(\d{3})+$)/g, '$1\u00a0');
  const show = () => { const n = [...f.input.value.trim()].length; count.hidden = n < 800; count.textContent = n < 800 ? '' : `${spaced(n)} of ${spaced(1000)} characters`; };
  f.input.addEventListener('input', show);
  show();
  return f;
}
const squash = (s) => String(s || '').replace(/\s+/g, ' ').trim();
function normUrl(v) {
  if (/^https?:\/\//i.test(v)) return safeHref(v) ? v : '';
  return /^[\w-]+(\.[\w-]+)+([/?#].*)?$/.test(v) ? 'https://' + v : '';
}
function TagInput({ name, label, values = [], placeholder, hint, optional, max = 20, maxLen = 60, normalize }) {
  let tags = [...(values || [])], refused = '';
  const id = uid('t');
  const list = h('ul', { class: 'tags-list' });
  const input = h('input', { class: 'tags-input', id, type: 'text', placeholder, autocomplete: 'off', enterkeyhint: 'enter', 'aria-describedby': hint ? id + '-h' : null });
  const box = h('div', { class: 'tags', 'data-field': name }, list, input);
  const errSlot = h('div', { class: 'error-slot' });
  box.addEventListener('click', (e) => { if (e.target === box) input.focus(); });
  const chip = (t) => h('li', { class: 'tag' }, h('span', { text: t }),
    h('button', { type: 'button', 'aria-label': `Remove ${t}`, on: { click: () => { drop(tags.indexOf(t)); input.focus(); } } }, icon('x')));
  // What can't be kept stays in the field, with the reason.
  function commit(stay) {
    const added = [], left = [];
    let why = '';
    for (let part of input.value.split(/[,\n]/)) {
      part = squash(part).slice(0, maxLen);
      if (!part) continue;
      const v = normalize ? normalize(part) : part;
      if (v && tags.some((t) => t.toLowerCase() === v.toLowerCase())) continue;
      if (v && tags.length < max) { tags.push(v); added.push(v); continue; }
      left.push(part);
      why = v ? 'That’s the most we can keep. Remove one to add another.' : 'That doesn’t look like a web address. Try something like example.com.';
    }
    input.value = left.join(', ');
    if (added.length) { list.append(...added.map(chip)); announce(`Added: ${added.join(', ')}.`); }
    if (why) showError(el, { field: name, message: why, stay }); else if (refused) clearErrors(el);
    refused = why && input.value;
    return !why;
  }
  const told = () => refused && input.value === refused; // the reason is there already: once is enough
  function drop(i) {
    const [gone] = tags.splice(i, 1);
    list.children[i].remove();
    if (refused) clearErrors(el);
    refused = '';
    announce(`Removed: ${gone}.`);
  }
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || (e.key === ',' && input.value.trim())) { e.preventDefault(); commit(); }
    else if (e.key === 'Backspace' && !input.value && tags.length) drop(tags.length - 1);
  });
  input.addEventListener('blur', () => told() || commit(true));
  list.append(...tags.map(chip));
  const el = h('div', { class: 'field' },
    h('label', { class: 'label', for: id }, label, optional ? h('span', { class: 'optional', text: ' (optional)' }) : null),
    box, errSlot, hint ? h('p', { class: 'hint', id: id + '-h', text: hint }) : null);
  return {
    el,
    get value() { if (!told()) commit(true); return [...tags]; },
    // Before a form is sent: false, with the focus here, while something in the field can't be kept.
    check() {
      if (!told() && commit()) return true;
      const more = el.closest('details');
      if (more) more.open = true;
      input.focus();
      return false;
    },
  };
}

function clearErrors(form) {
  form.querySelectorAll('.field-error, .form-error.is-api').forEach((e) => e.remove());
  form.querySelectorAll('[aria-invalid]').forEach((e) => {
    e.removeAttribute('aria-invalid');
    const d = (e.getAttribute('aria-describedby') || '').split(' ').filter((x) => x && !x.endsWith('-err')).join(' ');
    if (d) e.setAttribute('aria-describedby', d); else e.removeAttribute('aria-describedby');
  });
  form.querySelectorAll('.is-invalid').forEach((e) => e.classList.remove('is-invalid'));
}
// Shows an API error next to the field it names (error.field), or at the top of the form. The focus goes to the field, which
// reads the error out; if it's there already, or has just left (error.stay), an alert does.
function showError(form, err, slot) {
  clearErrors(form);
  const f = err.field && CSS.escape(err.field);
  const target = f && (form.querySelector(`[data-field="${f}"]`) || form.querySelector(`[name="${f}"]`));
  if (target) {
    const fieldEl = target.closest('.field') || target.parentElement;
    const input = target.matches('input, textarea') ? target : target.querySelector('input, textarea');
    const id = (input && input.id ? input.id : uid('e')) + '-err';
    ($('.error-slot', fieldEl) || fieldEl).append(h('p', { class: 'field-error', id, role: err.stay || (input && input === doc.activeElement) ? 'alert' : null }, icon('alert'), h('span', { text: err.message })));
    if (target.classList.contains('tags')) target.classList.add('is-invalid');
    if (input) {
      input.setAttribute('aria-invalid', 'true');
      input.setAttribute('aria-describedby', [input.getAttribute('aria-describedby'), id].filter(Boolean).join(' '));
      if (!err.stay) input.focus();
    }
  } else {
    const box = h('div', { class: 'form-error is-api', role: 'alert' }, icon('alert'), h('span', { text: err.message }));
    (slot || form).replaceChildren(box);
  }
}
const Notice = (text) => h('div', { class: 'notice', role: 'status' }, icon('check'), h('span', { text }));

/* ------------------------------------------------------------------ split-flap board */

const FLAPS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';
function Board(n, cls = '') {
  const el = h('div', { class: ('board ' + cls).trim(), 'aria-hidden': 'true' });
  const cells = [];
  for (let i = 0; i < n; i++) {
    const parts = ['top', 'bottom', 'flap-top', 'flap-bottom'].map((c) => { const t = h('span'); return [h('span', { class: c }, t), t]; });
    el.append(h('span', { class: 'cell' }, parts.map((p) => p[0])));
    cells.push({ ch: ' ', top: parts[0][1], bot: parts[1][1], ft: parts[2][0], ftT: parts[2][1], fb: parts[3][0], fbT: parts[3][1], seq: 0 });
  }
  let timer = 0, alive = true;
  const paint = (c, ch) => { c.ch = ch; c.top.textContent = c.bot.textContent = c.ftT.textContent = c.fbT.textContent = ch; };
  paint.all = (t) => cells.forEach((c, i) => paint(c, t[i]));
  function flipOnce(c, next) {
    const cur = c.ch;
    c.top.textContent = next; c.ftT.textContent = cur; c.bot.textContent = cur; c.fbT.textContent = next;
    const a = c.ft.animate([{ transform: 'rotateX(0deg)' }, { transform: 'rotateX(-90deg)' }], { duration: 85, easing: 'ease-in', fill: 'forwards' });
    const b = c.fb.animate([{ transform: 'rotateX(90deg)' }, { transform: 'rotateX(0deg)' }], { duration: 85, delay: 85, easing: 'ease-out', fill: 'forwards' });
    return b.finished.catch(() => {}).then(() => { paint(c, next); a.cancel(); b.cancel(); });
  }
  async function flipTo(c, target, delay) {
    const my = ++c.seq;
    if (delay) await wait(delay);
    if (my !== c.seq || target === c.ch) return;
    const hops = c.ch === ' ' || target === ' ' ? 1 : 1 + Math.floor(Math.random() * 3);
    for (let k = 0; k < hops && alive && my === c.seq; k++) await flipOnce(c, FLAPS[Math.floor(Math.random() * 26)]);
    if (alive && my === c.seq) await flipOnce(c, target);
  }
  function show(text, instant) {
    let t = String(text).toUpperCase().slice(0, n);
    const pad = Math.floor((n - t.length) / 2);
    t = ' '.repeat(pad) + t + ' '.repeat(n - t.length - pad);
    if (instant || reduced.matches || doc.hidden) { cells.forEach((c) => c.seq++); paint.all(t); return; }
    cells.forEach((c, i) => flipTo(c, t[i], i * 38));
  }
  function cycle(words, { every = 2600, end } = {}) {
    clearTimeout(timer);
    const list = words.filter(Boolean);
    if (end && reduced.matches) return show(end, true);
    let i = 0;
    const step = () => {
      if (!alive) return;
      if (end && i >= list.length) return show(end);
      show(list[i % list.length]);
      i++;
      timer = setTimeout(step, every);
    };
    step();
  }
  return { el, show, cycle, stop() { alive = false; clearTimeout(timer); }, pause() { clearTimeout(timer); } };
}
// Up to 12 characters: whole words only, and none that would come apart with one character in each cell, as emoji and
// joined-up scripts do.
const APART = /[\p{M}\p{Cf}\p{Script=Arabic}\p{Script=Syriac}]|[^\0-\uffff]/u;
function boardWord(s) {
  let out = '';
  for (const w of String(s || '').normalize('NFC').toUpperCase().split(/\s+/)) {
    if (!w || APART.test(w)) continue;
    const next = out ? out + ' ' + w : w;
    if (next.length > 12) break;
    out = next;
  }
  return out;
}
const SHORT = { sales: 'SALES LEADS', partners: 'PARTNERS', funding: 'FUNDING', regulation: 'REGULATION', market: 'MARKETS',
  visibility: 'EVENTS', talent: 'TALENT', operations: 'SUPPLIERS', other: 'OPENINGS',
  backing: 'GRANTS', programmes: 'PROGRAMMES', tools: 'FREE TOOLS', customers: 'CUSTOMERS', work: 'JOBS', study: 'BURSARIES', claims: 'CLAIMS', home: 'HOME', health: 'HEALTH', community: 'COMMUNITY' };
function searchWords() {
  const p = (S.me && S.me.profile) || {};
  const types = ((p.seeking && p.seeking.length) ? p.seeking : T(['sales', 'partners', 'funding', 'market', 'visibility'], allTypes().map((t) => t.id).filter((id) => id !== 'other'))).map((id) => SHORT[id] || boardWord(id));
  const town = (p.location || '').split(',')[0].trim();
  const own = (isMe() ? [town.length > 12 ? '' : town, 'OPEN NOW'] : [p.industry, ...(p.interests || []).slice(0, 2), (p.location || '').split(',')[0]]).map(boardWord).filter(Boolean);
  if (isMe()) return [...types, ...own];
  const out = [];
  for (let i = 0; i < Math.max(types.length, own.length); i++) { if (types[i]) out.push(types[i]); if (own[i]) out.push(own[i]); }
  return out;
}

function Feed() {
  const el = h('ol', { class: 'feed' });
  let shown = [];
  function update(run, finalMsg) {
    const log = run && run.log && run.log.length ? run.log : run && run.progress && run.progress.message ? [run.progress] : [];
    let steps = log.map((s) => s.message).filter(Boolean);
    if (finalMsg) steps = [...steps, finalMsg];
    const recent = steps.slice(-4);
    if (recent.join('\n') === shown.join('\n')) return;
    const prevLast = shown[shown.length - 1];
    el.replaceChildren(...recent.map((msg, i) => {
      const last = i === recent.length - 1;
      const current = last && !finalMsg;
      const li = h('li', { class: current ? 'is-current' : '' }, current ? h('span', { class: 'feed-dot' }) : icon('check'), h('span', { text: msg }));
      if (last && msg !== prevLast) li.classList.add('is-entering');
      return li;
    }));
    shown = recent;
  }
  return { el, update };
}
function Meter() {
  const fill = h('i');
  const bar = h('div', { class: 'progress', role: 'progressbar', 'aria-label': 'Progress', 'aria-valuemin': '0', 'aria-valuemax': '100' }, fill);
  const pct = h('span', { class: 'meter-pct' });
  const el = h('div', { class: 'meter' }, bar, pct);
  function update(p) {
    const known = typeof p === 'number' && p > 0;
    bar.classList.toggle('is-indeterminate', !known);
    if (known) { bar.setAttribute('aria-valuenow', String(p)); fill.style.setProperty('--p', String(Math.min(p, 100) / 100)); } else bar.removeAttribute('aria-valuenow');
    pct.textContent = known ? `${p}%` : '';
  }
  return { el, bar, update };
}

// The background of the hero and the stages: a gradient of the accent, with the theme photo
// fading in over it once it has loaded.
const seenPhotos = new Set();
function Media() {
  const scrim = h('div', { class: 'media-scrim' });
  const el = h('div', { class: 'media' }, h('div', { class: 'media-gradient' }), scrim);
  let current = null, img = null;
  function set(url) {
    if (url === current) return;
    current = url;
    if (!url) { if (img) img.remove(); img = null; return; }
    const next = h('img', { class: 'media-photo', alt: '', decoding: 'async' });
    next.addEventListener('load', () => {
      const old = img;
      img = next;
      if (seenPhotos.has(url) && !old) { next.classList.add('is-in'); next.style.setProperty('transition', 'none'); }
      else requestAnimationFrame(() => requestAnimationFrame(() => next.classList.add('is-in')));
      seenPhotos.add(url);
      if (old) setTimeout(() => old.remove(), 1800);
    }, { once: true });
    next.addEventListener('error', () => next.remove(), { once: true });
    next.src = url;
    scrim.before(next);
  }
  return { el, set };
}

/* ------------------------------------------------------------------ dialogs */

// `changed` says whether closing would lose something. Then it asks first.
function openDialog({ cls, title, body, onClose, changed }) {
  const opener = doc.activeElement;
  const id = uid('d');
  const closeBtn = h('button', { type: 'button', class: 'icon-btn', 'aria-label': 'Close' }, icon('x'));
  const dlg = h('dialog', { class: cls, 'aria-labelledby': id },
    h('div', { class: 'dialog-box' },
      h('div', { class: 'dialog-head' }, h('h2', { class: 'h3', id, text: title }), closeBtn),
      h('div', { class: 'dialog-body' }, body)));
  const loses = () => !!changed && changed(), leave = () => (loses() ? askToLeave(dlg) : dlg.close());
  Object.assign(dlg, { leave, loses, at: location.pathname + location.search });
  closeBtn.addEventListener('click', leave);
  // Beside it means pressed and let go there: selecting text can end outside. A double click on what opened it doesn't count.
  let beside = false;
  dlg.addEventListener('mousedown', (e) => { beside = e.target === dlg; if (beside) e.preventDefault(); });
  dlg.addEventListener('click', (e) => { if (e.target === dlg && beside && e.detail < 2) leave(); });
  // The key as well: a browser may close a dialog on the second Escape without asking the page.
  for (const ev of ['keydown', 'cancel']) dlg.addEventListener(ev, (e) => { if ((ev === 'cancel' || e.key === 'Escape') && loses()) { e.preventDefault(); leave(); } });
  dlg.addEventListener('close', () => {
    follow();
    dlg.remove();
    if (!doc.querySelector('dialog[open]')) doc.documentElement.classList.remove('has-dialog');
    if (onClose) onClose();
    const back = opener && opener.isConnected ? opener : $('#app h1');
    if (back) back.focus({ preventScroll: true });
  });
  doc.body.append(dlg);
  doc.documentElement.classList.add('has-dialog');
  dlg.showModal();
  follow();
  return dlg;
}
function askToLeave(dlg) {
  const ask = openDialog({ cls: 'modal ask', title: 'Leave without saving?', body: h('div', { class: 'dialog-actions' },
    Btn('Leave', { kind: 'secondary', onClick: () => { ask.close(); dlg.close(); } }),
    Btn('Keep editing', { onClick: () => ask.close(), attrs: { autofocus: true } })) });
  dlg.addEventListener('close', () => ask.close()); // a save that was on its way has arrived
}
// Everything on a form in one string, to tell whether it has been changed.
const filledIn = (form) => JSON.stringify([...form.querySelectorAll('input, textarea, .tag > span')].map((i) => (['checkbox', 'radio'].includes(i.type) ? i.checked : i.value ?? i.textContent)));

/* ------------------------------------------------------------------ routing */

function go(path, replace) {
  if (location.pathname + location.search !== path) history[replace ? 'replaceState' : 'pushState'](null, '', path);
  route();
}
function mount(name, build) {
  if (screen && screen.destroy) screen.destroy();
  const s = build();
  s.name = name;
  $('#app').replaceChildren(s.el);
  screen = s;
  retitle();
  window.scrollTo(0, 0);
  const f = s.focus ? s.focus() : $('h1', s.el);
  if (f) f.focus({ preventScroll: true });
}
function show(name, build, update) {
  if (screen && screen.name === name) { if (update) update(screen); retitle(); return; }
  mount(name, build);
}
let routeSeq = 0;
async function route() {
  const seq = ++routeSeq;
  const path = location.pathname;
  const fix = (p) => { if (location.pathname !== p || (p !== '/' && location.search)) history.replaceState(null, '', p); };
  if (path === '/reset' || (S.me && path === '/forgot')) return show('auth', () => AuthScreen(path.slice(1)), (s) => s.setMode(path.slice(1)));
  if (!S.me) {
    const mode = path === '/signup' || path === '/signup/me' ? 'signup' : path === '/forgot' ? 'forgot' : 'signin';
    if (!['/', '/signup', '/signup/me', '/forgot', '/saved', '/settings'].includes(path)) fix('/'); // where they were going, once they've signed in
    applyAccent(BRAND);
    return show('auth', () => AuthScreen(mode), (s) => s.setMode(mode));
  }
  applyAccent(S.me.theme && S.me.theme.accent);
  doc.documentElement.classList.toggle('is-me', isMe());
  if (S.me.run) startPolling();
  const ob = S.me.user.onboarding;
  const wantSettings = path === '/settings' && (ob === 'ready' || isMe());
  const settings = () => { if (wantSettings && !doc.querySelector('dialog.drawer[open]')) openSettings(); };
  if (ob !== 'ready') {
    fix('/');
    if (ob === 'researching') show('research', ResearchScreen); else show('review', ReviewScreen);
    return settings();
  }
  S.view = path === '/saved' ? 'saved' : 'all';
  if (!['/', '/saved'].includes(path)) fix('/');
  const qs = new URLSearchParams(location.search);
  S.category = qs.get('category') || 'all';
  S.tab = S.view === 'saved' ? 'opportunities' : qs.get('tab') || 'opportunities';
  if (!S.itemsLoaded) {
    let failed = null;
    try { await loadItems(); } catch (e) { failed = e; }
    if (seq !== routeSeq || !S.me) return;
    if (failed) return show('offline', () => ({ el: CantLoad(failed, route) }));
  }
  show('dashboard', DashboardScreen, (s) => s.update('route'));
  settings();
}
// Back closes what's open on top. The page behind it stays as it is.
addEventListener('popstate', () => {
  const dlg = [...doc.querySelectorAll('dialog[open]')].pop();
  if (!dlg) return route();
  history.pushState(null, '', dlg.at);
  dlg.leave();
});
// Leaving the site would lose a changed form, so the browser asks.
addEventListener('beforeunload', (e) => { if (!S.leaving && [...doc.querySelectorAll('dialog[open]')].some((d) => d.loses())) e.preventDefault(); });

async function loadItems() {
  const [all, saved] = await Promise.all([api('GET', '/api/opportunities'), api('GET', '/api/opportunities?view=saved')]);
  S.items = all.items || [];
  S.saved = saved.items || [];
  S.counts = all.counts || { active: 0, saved: 0, new: 0 };
  S.lastRefresh = all.last_refresh || null;
  S.nextRefresh = all.next_refresh || null;
  S.itemsLoaded = true;
}
async function refreshMe() {
  const before = S.me && S.me.theme;
  const me = await api('GET', '/api/me');
  if (!S.me) throw new ApiError(0, 'left', ''); // they signed out while it was on its way
  S.me = { ...me, run: S.me.run || me.run }; // only a poll ends a run: that is what tells the screens
  if (S.me.run) startPolling();
  applyAccent(S.me.theme && S.me.theme.accent);
  const t = S.me.theme || {};
  if (!before || before.image_url !== t.image_url || before.status !== t.status || before.label !== t.label) {
    if (screen && screen.update) screen.update('theme');
  }
}
function resetState() {
  stopPolling();
  Object.assign(S, { me: null, items: [], saved: [], counts: { active: 0, saved: 0, new: 0 }, lastRefresh: null, nextRefresh: null, itemsLoaded: false, notes: null, view: 'all', category: 'all', tab: 'opportunities', gone: new Set() });
  doc.querySelectorAll('dialog[open]').forEach((d) => d.close());
  $('#toasts').replaceChildren();
  applyAccent(BRAND);
}
function sessionEnded() {
  if (!S.me) return;
  resetState();
  S.notice = 'You were signed out. Sign in again to carry on.';
  go('/', true);
}
async function signOut() {
  try { await api('POST', '/api/auth/logout', {}); } catch (err) {
    // The session is still open: whoever reloads this page would be in.
    if (err.status !== 401) return toast('We couldn’t sign you out, so you’re still signed in here. Check your connection and try again.', { error: true });
  }
  resetState();
  go('/', true);
}
async function enter() {
  S.me = null; // a reset link can be for another account than the one that was open here
  S.me = await api('GET', '/api/me');
  S.again = null;
  if (['/signup', '/signup/me', '/forgot', '/reset'].includes(location.pathname)) go('/', true); else route();
}

/* ------------------------------------------------------------------ polling */

let pollTimer = 0, pollBusy = false, pollCount = 0, lastStage = '', lastSaid = '', saidAt = 0;
function startPolling() { if (!pollTimer && !pollBusy) pollTimer = setTimeout(pollOnce, 1500); }
function stopPolling() { clearTimeout(pollTimer); pollTimer = 0; }
async function pollOnce() {
  pollTimer = 0;
  if (!S.me) return;
  pollBusy = true;
  const before = S.me.run;
  try {
    const r = await api('GET', '/api/runs/current');
    if (!S.me) return;
    S.me.run = r.run;
    S.me.last_run = r.last_run;
    pollCount++;
    if (before && (r.run || {}).id !== before.id) { // over, even if the next one began at once
      lastStage = '';
      await afterRun(before);
    } else if (r.run) {
      const { stage, message = '' } = r.run.progress || {};
      // A draft and a guide have one long stage, so for a person a new message is news too, at most every 5 seconds.
      const moved = isMe() && r.run.kind !== 'discover' && message !== lastSaid && Date.now() - saidAt >= 5000;
      if (stage && (stage !== lastStage || moved)) { lastStage = stage; lastSaid = message; saidAt = Date.now(); announce(message); }
      if ((!S.me.theme || S.me.theme.status !== 'ready') && pollCount % 2 === 0) await refreshMe();
      if (screen && screen.update) screen.update('progress');
    }
  } catch (e) { // asked again below
    if (e instanceof ApiError && S.me && !S.me.run) S.me.run = before;
  } finally {
    pollBusy = false;
    if (S.me && S.me.run && !pollTimer) pollTimer = setTimeout(pollOnce, doc.hidden ? 5000 : 1500);
  }
}
async function afterRun(run) {
  await refreshMe();
  if (S.me.user.onboarding !== 'ready' || !screen || screen.name !== 'dashboard') return route();
  if (run.kind === 'discover') await loadItems();
  const done = S.me.last_run && S.me.last_run.id === run.id ? S.me.last_run : run;
  if (screen && screen.update) screen.update('run-ended', done);
}

// A person's page can stay open for days while their searches start on their own. So it asks once a minute when one is due,
// and on coming back after more than ten minutes. (One long timer wouldn't do: it can't hold more than 24 days.)
let lookingIn = false, hiddenAt = 0;
const lookDue = () => !!S.nextRefresh && S.nextRefresh * 1000 <= Date.now();
async function lookIn() {
  if (lookingIn || doc.hidden || !isMe() || S.me.run || !screen || screen.name !== 'dashboard') return;
  lookingIn = true;
  try {
    await refreshMe();
    await loadItems();
    if (screen && screen.update) screen.update('items');
  } catch { /* asked again in a minute, or when they come back */ } finally { lookingIn = false; }
}
setInterval(() => { if (lookDue()) lookIn(); }, 60000);
doc.addEventListener('visibilitychange', () => {
  if (doc.hidden) hiddenAt = Date.now();
  else if (!S.me || !S.me.run) { if (lookDue() || Date.now() - hiddenAt > 600000) lookIn(); }
  else if (!pollBusy) { stopPolling(); pollOnce(); }
});

/* ------------------------------------------------------------------ auth */

const AUTH_WORDS = ['TENDERS', 'PARTNERS', 'GRANTS', 'CUSTOMERS', 'INCENTIVES', 'MARKETS', 'SUPPLIERS', 'AWARDS', 'TALENT'];
const AUTH_WORDS_ME = ['GRANTS', 'BURSARIES', 'MENTORS', 'JOBS', 'FREE TOOLS', 'REFUNDS', 'FELLOWSHIPS', 'REBATES', 'VOLUNTEERS'];
const AUTH_WORDS_BOTH = ['TENDERS', 'BURSARIES', 'PARTNERS', 'GRANTS', 'JOBS', 'CUSTOMERS', 'MENTORS', 'REBATES', 'AWARDS'];
const BRAND_COPY = {
  both: ['Find what’s worth acting on, while it’s still open.', 'For a business: customers, partners, funding and rules that are changing. For you: grants, work, bursaries and money to claim. We read the public sources and keep what fits.', 'Every finding links to its source.'],
  business: ['Prospect your market. Find the opportunities worth acting on.', 'Give us your business name and website. We research your products, customers, competitors, market and regulation from public sources, then find the leads, partners, funding and openings worth acting on.', 'Every finding links to its source.'],
  individual: ['Find what’s open to you, before it closes.', 'Tell us what you’re working on, or what would help. We read official pages and public sources for the grants, programmes, work, bursaries and support that fit, and show you only what’s still open.', 'Every find links to its source. We never look you up by name.'],
};
function AuthScreen(mode) {
  const board = Board(12, 'auth-board');
  const panel = h('main', { class: 'auth-panel', id: 'main' });
  const statement = h('p', { class: 'auth-statement' }), caption = h('p', { class: 'auth-caption' }), foot = h('p', { class: 'auth-foot' });
  const short = h('p', { class: 'auth-short', text: 'Customers and funding for a business. Grants, work and bursaries for you.' }); // on the front page of a phone, which has no caption
  let kindNow = '';
  function setBrand(kind) {
    if (kind === kindNow) return;
    kindNow = kind;
    doc.documentElement.classList.toggle('is-me', kind === 'individual');
    [statement.textContent, caption.textContent, foot.textContent] = BRAND_COPY[kind];
    board.cycle({ individual: AUTH_WORDS_ME, business: AUTH_WORDS, both: AUTH_WORDS_BOTH }[kind], { every: 2300, end: 'PROSPECT' });
  }
  const el = h('div', { class: 'auth' },
    h('section', { class: 'auth-brand on-dark' },
      h('div', null, Wordmark()),
      h('div', null,
        statement,
        short,
        board.el,
        caption),
      foot),
    panel);
  const forms = { signin: SignInForm, signup: SignUpForm, forgot: ForgotForm, reset: ResetForm };
  function setMode(m) {
    el.dataset.mode = m;
    const kind = location.pathname === '/signup/me' ? 'individual' : 'business';
    setBrand(m === 'signup' ? kind : 'both');
    panel.replaceChildren((forms[m] || SignInForm)(kind, setBrand));
    const f = $('h1', panel);
    if (f && screen && screen.el === el) f.focus({ preventScroll: true });
  }
  setMode(mode);
  return { el, setMode, destroy: board.stop };
}
function SignInForm() {
  const slot = h('div');
  const email = Field({ name: 'email', label: 'Email', type: 'email', autocomplete: 'email', inputmode: 'email' });
  const pw = PasswordField({ name: 'password', label: 'Password', autocomplete: 'current-password', extra: appLink('/forgot', 'Forgot password?') });
  const submit = Btn('Sign in', { type: 'submit', block: true });
  const form = h('form', { class: 'form auth-form', novalidate: true },
    h('h1', { class: 'h1', tabindex: '-1', text: 'Welcome back' }),
    h('p', { class: 'lede', text: 'Sign in to your account.' }),
    S.notice ? Notice(S.notice) : null, slot, email.el, pw.el, submit,
    h('p', { class: 'auth-switch', text: 'New here?' }),
    appLink('/signup', 'Create an account for a business', 'btn btn-secondary btn-block'),
    appLink('/signup/me', 'Create an account for yourself', 'btn btn-secondary btn-block'));
  S.notice = null;
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    busy(submit, async () => {
      try { await api('POST', '/api/auth/login', { email: email.input.value.trim(), password: pw.input.value }); await enter(); }
      catch (err) { showError(form, err, slot); }
    });
  });
  return form;
}
const withScheme = (v) => (v && !/^https?:\/\//i.test(v) ? 'https://' + v : v);
function SignUpForm(kind0, setBrand) {
  let kind = kind0;
  const again = S.again || {};
  const slot = h('div');
  const pick = Picks({ name: 'kind', type: 'radio', label: 'Who is this account for?', options: [{ id: 'business', label: 'For a business' }, { id: 'individual', label: 'For me' }], value: [kind], segment: true });
  pick.el.querySelector('legend').classList.add('sr-only');
  pick.el.querySelector('.segment').classList.add('segment-row');
  const lede = h('p', { class: 'lede' });
  const other = h('p', { class: 'hint', text: 'Just an idea, or looking for yourself? Choose “For me”.' });
  const name = Field({ name: 'business_name', label: 'Business name', autocomplete: 'organization', maxlength: 120, value: again.business_name });
  const site = Field({ name: 'website', label: 'Website', type: 'url', autocomplete: 'url', inputmode: 'url', placeholder: 'acme.co.za', value: again.website });
  const hints = Field({ name: 'hints', label: 'Anything that helps us research', optional: true, maxlength: 300, placeholder: 'e.g. Catering company in Cape Town', value: again.hints });
  const first = Field({ name: 'first_name', label: 'First name', autocomplete: 'given-name', maxlength: 40, value: again.first_name });
  const about = OwnWords({ name: 'about', label: 'What are you working on, or what would help?', value: again.about,
    examples: ['“A booking app for clinics, nights and weekends”', '“Retrenched in March, looking for bookkeeping work”', '“Help paying for my grandson’s first year at varsity”'],
    hint: 'A line or two is plenty. Add your town, and a link if you have one. Leave out ID numbers and health details. We never search for your name.' });
  const email = Field({ name: 'email', label: 'Work email', type: 'email', autocomplete: 'email', inputmode: 'email', value: again.email });
  const pw = PasswordField({ name: 'password', label: 'Password', autocomplete: 'new-password', hint: 'At least 8 characters.' });
  const submit = Btn('Create account', { type: 'submit', block: true });
  const age = h('p', { class: 'hint', text: 'You need to be 18 or older. Younger? Ask a parent or guardian to sign up and look for you.' });
  const terms = h('p', { class: 'auth-terms' }, h('button', { type: 'button', class: 'link', text: 'What we do with this', on: { click: openPrivacy } }));
  const top = h('div', { class: 'form' }), rest = h('div', { class: 'form' });
  function sync() {
    const me = kind === 'individual';
    lede.textContent = me ? 'Starting something, looking for work, studying, or sorting things out at home: tell us, and we’ll find what’s open to you.' : 'Your business name and website are all we need. We research the rest.';
    other.hidden = me;
    email.el.querySelector('label').textContent = me ? 'Email' : 'Work email';
    top.replaceChildren(...(me ? [first.el, about.el] : [name.el, site.el]));
    rest.replaceChildren(...(me ? [age, submit, terms] : [hints.el, submit]));
  }
  sync();
  pick.inputs.forEach((i) => i.addEventListener('change', () => {
    kind = i.value;
    clearErrors(form);
    slot.replaceChildren();
    sync();
    setBrand(kind);
    history.replaceState(null, '', kind === 'individual' ? '/signup/me' : '/signup');
  }));
  const form = h('form', { class: 'form auth-form', novalidate: true },
    h('h1', { class: 'h1', tabindex: '-1', text: 'Create your account' }),
    pick.el, lede, other, slot, top, email.el, pw.el, rest,
    h('p', { class: 'auth-switch' }, 'Already have an account? ', appLink('/', 'Sign in')));
  // Still here when they come back from another screen, in memory only and never the password.
  form.addEventListener('input', () => { S.again = Object.fromEntries([name, site, hints, first, about, email].map((f) => [f.input.name, f.input.value])); });
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    busy(submit, async () => {
      const common = { email: email.input.value.trim(), password: pw.input.value };
      try {
        await api('POST', '/api/auth/signup', kind === 'individual'
          ? { kind, first_name: first.input.value.trim(), about: about.input.value.trim(), ...common }
          : { business_name: name.input.value.trim(), website: withScheme(site.input.value.trim()), hints: hints.input.value.trim(), ...common });
        await enter();
      } catch (err) { showError(form, err, slot); }
    });
  });
  return form;
}
const PRIVACY = [
  ['What you write', 'We use it to draft your profile and decide what to search for. To do that we send it, without your name or email address, to a search and writing service in another country, where the law may protect it less than South African law does. Leave out ID numbers, health details and other people’s names.'],
  ['Links you give us', 'The same service opens and reads those pages. Don’t link to a CV or a private document. We never search for your name.'],
  ['Your name and email', 'We use them to sign you in, greet you and write to you. The service that sends our email gets them for that. Nobody else does.'],
  ['Groups you belong to', 'You don’t have to tell us. If you do, your ticks stay on our server and are compared there with what each page says. Some of them, never race or disability, also add a general search. What they bring in shows on your page like any other find, and no email names it.'],
  ['Your background photo', 'It comes from public photo libraries. We search them for your field or your town, and nothing else.'],
  ['How long we keep it', 'Until you delete your account, or for 30 days if you never finish setting it up. Backups go within a week after that. The record of each search goes after 90 days, and the list of emails we sent after 180. Our server log keeps the address you connect from. If you don’t come back for 60 days, we stop searching until you do.'],
  ['Changing your mind', 'You can change or clear any of it in your profile. Settings lets you download everything we hold, or delete your account and everything in it.'],
  ['If we get it wrong', ['You can complain to South Africa’s Information Regulator at ', outLink('https://inforegulator.org.za', 'inforegulator.org.za', 'link'), '.']],
];
function openPrivacy() {
  openDialog({ cls: 'modal modal-sm', title: 'What we do with this', body: h('dl', { class: 'plain' }, PRIVACY.map(([k, v]) => h('div', null, h('dt', { text: k }), h('dd', null, v)))) });
}
function ForgotForm() {
  const slot = h('div');
  const email = Field({ name: 'email', label: 'Email', type: 'email', autocomplete: 'email', inputmode: 'email' });
  const submit = Btn('Send reset link', { type: 'submit', block: true });
  const form = h('form', { class: 'form auth-form', novalidate: true },
    h('h1', { class: 'h1', tabindex: '-1', text: 'Reset your password' }),
    h('p', { class: 'lede', text: 'Enter the account email and we’ll send a link to choose a new password.' }),
    slot, email.el, submit, h('p', { class: 'auth-switch' }, appLink('/', 'Back to sign in')));
  const send = (btn, sent) => busy(btn, async () => {
    try { await api('POST', '/api/auth/forgot', { email: email.input.value.trim() }); } catch (err) { return showError(form, err, slot); }
    sent();
  });
  const again = h('button', { type: 'button', class: 'link', text: 'Send it again' });
  again.addEventListener('click', () => send(again, () => slot.replaceChildren(Notice('If there’s an account for that address, another link is on its way.'))));
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    send(submit, () => {
      slot.replaceChildren();
      form.replaceChildren(h('div', { class: 'auth-sent' },
        h('h1', { class: 'h1', tabindex: '-1', text: 'Check your inbox' }),
        h('p', { class: 'lede', text: 'If there’s an account for that address, a reset link is on its way. It works for one hour.' }),
        slot,
        h('p', { class: 'auth-switch' }, 'Nothing after a few minutes? ', again, '.'),
        h('p', { class: 'auth-switch' }, appLink('/', 'Back to sign in'))));
      $('h1', form).focus();
    });
  });
  return form;
}
function ResetForm() {
  const token = new URLSearchParams(location.search).get('token');
  if (!token) {
    return h('div', { class: 'form auth-form' },
      h('h1', { class: 'h1', tabindex: '-1', text: 'This link is incomplete' }),
      h('p', { class: 'lede', text: 'Reset links only work when they’re opened in full. Ask for a new one and use the link in the email.' }),
      appLink('/forgot', 'Send me a new link', 'btn btn-primary btn-block'));
  }
  const slot = h('div');
  const pw = PasswordField({ name: 'password', label: 'New password', autocomplete: 'new-password', hint: 'At least 8 characters.' });
  const submit = Btn('Save and sign in', { type: 'submit', block: true });
  const form = h('form', { class: 'form auth-form', novalidate: true },
    h('h1', { class: 'h1', tabindex: '-1', text: 'Choose a new password' }),
    h('p', { class: 'lede', text: 'You’ll be signed in straight away, and other sessions will be signed out.' }),
    slot, pw.el, submit, h('p', { class: 'auth-switch' }, appLink('/forgot', 'Need a new link?')));
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    busy(submit, async () => {
      try { await api('POST', '/api/auth/reset', { token, password: pw.input.value }); await enter(); }
      catch (err) { showError(form, err, slot); }
    });
  });
  return form;
}

/* ------------------------------------------------------------------ onboarding */

function AppBar(dark) {
  const link = (label, onClick) => Btn(label, { kind: dark ? 'glass' : 'quiet', small: true, onClick });
  return h('header', { class: 'appbar wrap' }, Wordmark(),
    h('div', { class: 'appbar-actions' }, isMe() ? link('Settings', () => openSettings()) : link('Start again', () => startAgain('')), link('Sign out', signOut)));
}
// The only way an account goes. What happens next is up to `after`.
function DeleteForm({ text, label, after }) {
  const slot = h('div');
  const pw = PasswordField({ name: 'password', label: 'Your password', autocomplete: 'current-password' });
  const b = Btn(label, { kind: 'danger', type: 'submit', small: true });
  const form = h('form', { class: 'set-form', novalidate: true }, slot, h('p', { class: 'hint', text }), pw.el, h('div', { class: 'actions' }, b));
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    busy(b, async () => {
      try { await api('DELETE', '/api/account', { password: pw.input.value }); } catch (err) { return showError(form, err, slot); }
      resetState();
      after();
    });
  });
  return form;
}
// Someone who picked the wrong side at sign-up, or mistyped the address. What they wrote last is kept for the next try.
function startAgain(about) {
  const again = { email: S.me.user.email, about };
  openDialog({ cls: 'modal modal-sm', title: 'Start again?', body: DeleteForm({
    text: 'This deletes this account and everything in it. Then you can sign up again, for a business or for yourself.', label: 'Delete and start again',
    after: () => { S.again = again; go('/signup/me', true); } }) });
}
const bizName = () => (S.me && S.me.user && S.me.user.business_name) || 'your business';
function ResearchScreen() {
  const board = Board(12), feed = Feed(), meter = Meter();
  const el = h('div', { class: 'stage on-dark' },
    h('div', { class: 'media' }, h('div', { class: 'media-gradient' }), h('div', { class: 'media-scrim' })),
    AppBar(true),
    h('main', { class: 'stage-body', id: 'main' },
      h('p', { class: 'eyebrow', text: T('Researching your business', 'Drafting your profile') }),
      board.el,
      h('h1', { class: 'stage-title', tabindex: '-1', text: T(`Getting to know ${bizName()}.`, `Getting to know you, ${firstName()}.`) }),
      feed.el, meter.el),
    h('p', { class: 'stage-foot', text: T('This takes about a minute. You’ll review everything before we use it.', 'Usually under a minute. We only start searching once you’ve checked it.') }));
  board.cycle(isMe() ? [boardWord(firstName()), 'YOUR WORDS', ...(((S.me.profile || {}).links || []).length ? ['YOUR LINKS'] : []), 'YOUR PLANS'] : [boardWord(bizName()), 'WEBSITE', 'PRODUCTS', 'CUSTOMERS', 'COMPETITORS', 'MARKET', 'REGULATION', 'NEWS'], { every: 2400 });
  const update = () => { const run = S.me.run; feed.update(run); meter.update(run && run.progress ? run.progress.percent : 0); };
  update();
  startPolling();
  return { el, update, destroy: board.stop, title: () => $('.eyebrow', el).textContent };
}
// What the business can learn from. Its own overview, products and customers stay background data:
// they steer the searches, but telling a business about itself is never shown.
const INTEL_TABS = [
  ['competitors', 'Competitors', (i) => (i.competitors || []).length],
  ['trends', 'Market', (i) => (i.trends || []).length],
  ['regulation', 'Regulation', (i) => (i.regulation || []).length],
  ['news', 'News', (i) => (i.news || []).length],
];
const FOUND = { competitors: ['competitor', 'competitors'],
  trends: ['market trend', 'market trends'], regulation: ['regulation', 'regulations'], news: ['news item', 'news items'] };
function ReviewScreen() {
  const p = S.me.profile || {};
  const intel = S.me.intel || {};
  const last = S.me.last_run;
  const failed = last && last.kind === 'research' && last.status === 'failed' ? last.error || T('We couldn’t finish researching your business.', 'We couldn’t finish drafting your profile. What you wrote is still here, further down.') : null;
  const draft = isMe() && !failed && !!(p.headline || p.location || (p.seeking || []).length);
  const read = isMe() ? ReadLines(p.research || {}) : [];
  const brief = draft ? h('section', { class: 'research-note', 'aria-label': 'What we’ll search with' })
    : read.length ? h('section', { class: 'research-note', 'aria-label': 'What we read' }, read) : null;
  const form = (isMe() ? MeForm : ProfileForm)(p, {
    brief: draft && brief, read,
    submitLabel: T('Looks right, start prospecting', draft ? 'Looks right, start looking' : 'Start looking'),
    note: 'You can change all of this later.',
    onSaved: (r) => {
      Object.assign(S.me, { profile: r.profile, user: r.user, run: r.run });
      S.itemsLoaded = false;
      S.items = []; S.saved = [];
      if (r.run) startPolling();
      go('/', true);
    },
  });
  // The offer goes once they fill the form in themselves: going back would lose that.
  const again = h('button', { type: 'button', class: 'link', text: 'Try again' });
  again.addEventListener('click', () => busy(again, async () => {
    try {
      S.me.run = (await api('POST', '/api/onboarding/research', {})).run;
      S.me.user.onboarding = 'researching';
      route();
    } catch (err) { toast(err.message, { error: true }); }
  }));
  form.addEventListener('input', () => again.remove(), { once: true });
  const hasIntel = intel.overview && intel.overview.summary;
  const el = h('div', { class: 'page profile-page' }, AppBar(),
    h('main', { class: 'page-main', id: 'main' }, h('div', { class: 'wrap' }, h('div', { class: 'pf' },
      h('div', { class: 'pf-head' },
        h('h1', { class: 'h1', tabindex: '-1', text: isMe() ? (draft ? 'Does this look right?' : 'Tell us about you') : hasIntel ? 'Does this look right?' : 'Tell us about your business' }),
        h('p', { class: 'lede', text: isMe() ? (draft ? 'We drafted this from what you gave us. Change anything, then we’ll start looking.' : 'Fill in the essentials and we’ll take it from there.') : hasIntel ? `We researched ${bizName()} from public sources. Check the profile, change anything, then we’ll start prospecting.` : 'Fill in the essentials and we’ll take it from there.' }),
        failed ? h('div', { class: 'form-error', role: 'alert' }, icon('alert'), h('span', null, failed, ' ', again)) : null,
        brief || (hasIntel ? FoundNote(intel) : null)),
      form))));
  return { el };
}
function confidenceLine(c) {
  c = Math.max(0, Math.min(1, Number(c) || 0));
  const level = c >= 0.75 ? 3 : c >= 0.45 ? 2 : 1;
  const words = ['', 'Low confidence: please check carefully.', 'Medium confidence.', 'High confidence.'][level];
  return h('p', { class: 'confidence' },
    h('span', { class: 'bars', 'aria-hidden': 'true' }, [1, 2, 3].map((i) => h('i', { class: i <= level ? 'on' : '' }))),
    h('span', { text: `${words} ${Math.round(c * 100)}% sure these facts hold.` }));
}
function FoundNote(intel) {
  const o = intel.overview || {};
  const counts = Object.entries(FOUND).map(([k, [one, many]]) => [(intel[k] || []).length, one, many]).filter(([n]) => n);
  return h('section', { class: 'research-note', 'aria-label': 'What research found' },
    h('p', { class: 'note-title', text: 'Here’s what we found. Change anything below, then continue.' }),
    counts.length ? h('ul', { class: 'found' }, counts.map(([n, one, many]) => h('li', null, h('b', { text: String(n) }), ' ', n === 1 ? one : many))) : null,
    confidenceLine(intel.confidence),
    (o.sources || []).length ? h('div', null, h('p', { class: 'hint', text: 'Sources' }), h('ul', { class: 'sources' }, o.sources.slice(0, 8).map((src) => h('li', null, SourceLink(src))))) : null);
}
// What we read besides their own words, as lines: one entry for each site, linked to its first page, and the sites we
// couldn't open.
function ReadLines({ sources = [], missed = [] }) {
  const sites = new Map();
  for (const url of sources) if (safeHref(url)) sites.set(hostOf(url), [...(sites.get(hostOf(url)) || []), url]);
  const links = [...sites].map(([host, urls], i) => [!i ? '' : i === sites.size - 1 ? ' and ' : ', ',
    SourceLink({ url: urls[0], title: urls.length > 1 ? `${host} (${urls.length} pages)` : pageKey(urls[0]) })]);
  return [links.length ? h('p', null, 'We also read ', links) : null,
    ...missed.map((host) => h('p', { text: `We couldn’t read ${host}. Sites that need a sign-in are closed to us, so add what matters from it in your own words below.` }))].filter(Boolean);
}
// The server's own rule (`in_south_africa` in crates/model/src/life.rs), with its lists.
function inSouthAfrica(place) {
  const { south_africa: names, towns, after_town: after } = S.meta.individual.places;
  const plain = (t) => (t.toLowerCase().match(/[\p{L}\p{N}]+/gu) || []).join(' ');
  const all = ` ${plain(place)} `, last = plain(place.split(',').pop()), has = (list) => list.some((x) => all.includes(` ${x} `));
  return has(names) || (has(towns) && (!place.includes(',') || towns.includes(last) || after.includes(last)));
}
function MeForm(p, { submitLabel, note, onSaved, brief, read, groups }) {
  const M = S.meta.individual, ready = S.me.user.onboarding === 'ready';
  const stageOf = (id) => M.stages.find((x) => x.id === id);
  const drafted = stageOf(p.stage);
  const slot = h('div');

  // 01
  const first = Field({ name: 'first_name', label: 'First name', value: firstName(), maxlength: 40, autocomplete: 'given-name' });
  const place = Field({ name: 'location', label: 'Where are you based?', value: p.location, placeholder: 'e.g. Soweto, South Africa', hint: 'Your town or city, and the country.', maxlength: 120, autocomplete: 'off' });
  // The line is always there, so asking for the country moves nothing.
  const placeHint = place.el.querySelector('.hint'), town = placeHint.textContent;
  const lacksCountry = () => { const t = place.input.value.trim(); return !!t && !t.includes(',') && !inSouthAfrica(t); };
  const askCountry = () => { placeHint.textContent = lacksCountry() ? 'Which country is that in? Add it after a comma.' : town; };
  place.input.addEventListener('change', () => { askCountry(); if (lacksCountry()) announce(placeHint.textContent); });
  place.input.addEventListener('input', () => { if (!lacksCountry()) askCountry(); });
  askCountry();
  const headline = Field({ name: 'headline', label: 'Who are you, in a line?', value: p.headline, maxlength: 200, textarea: true, rows: 2, placeholder: 'e.g. Engineer building an app for clinics', hint: 'Anything works: “Second-year nursing student”, “Retired teacher who tutors maths”.' });
  const inALine = () => squash(headline.input.value);
  const builds = (x) => x.headings[0] === 'venture';
  const sides = [['Building something', M.stages.filter(builds)], ['Work, study and home', M.stages.filter((x) => !builds(x))]].map(([label, list]) => ({ label, ids: list.map((x) => x.id) }));
  if (drafted && !builds(drafted)) sides.reverse();
  const stage = Picks({ name: 'stage', type: 'radio', label: 'What best describes you right now?', optional: true, options: M.stages, value: [p.stage], liveHint: true, headings: sides,
    hint: 'Pick the closest. If you have a job and you’re building something, pick the building one. You can change it whenever things change.' });
  const org = Field({ name: 'organization', label: 'Startup or project name', optional: true, value: p.organization, maxlength: 120, autocomplete: 'organization' });
  const site = Field({ name: 'website', label: 'Its website', type: 'url', optional: true, value: p.website, maxlength: 300, inputmode: 'url', placeholder: 'myproject.co.za', hint: 'We read links once, when we first draft your profile.' });
  const field = Field({ name: 'industry', label: 'What field is it in?', optional: true, value: p.industry, maxlength: 80, placeholder: 'e.g. Clinic software' });
  const registered = Picks({ name: 'registered', type: 'radio', label: 'Is it a registered company?', options: [{ id: 'false', label: 'Not yet' }, { id: 'true', label: 'Yes' }], value: [String(p.registered)], segment: true,
    hint: 'Most public funding asks for one. If you’re not there yet, we’ll look for what’s open without it.' });
  registered.el.querySelector('.segment').classList.add('segment-row');
  const project = h('div', { class: 'form' }, h('div', { class: 'row-2' }, org.el, site.el), field.el, registered.el);
  // What is wrong stands above the hint, right under the field: with large text on a small phone only that much is in view.
  for (const f of [place, site]) f.el.querySelector('.hint').before(h('div', { class: 'error-slot' }));
  // Without a stage that builds something, these are for whoever names a project. "Registered" says nothing by itself.
  const hasProject = () => { const x = stageOf(stage.value[0]); return !!(x && builds(x)) || [org, site, field].some((f) => f.input.value.trim()); };
  const showProject = () => {
    project.hidden = !hasProject();
    org.el.querySelector('label').firstChild.textContent = stage.value[0] === 'self' ? 'Trading name' : 'Startup or project name';
  };
  showProject();

  // 02
  const FOCUS_HINT = 'Pick the ones that matter. Leave them all off and we’ll look across every one.';
  const seeking = Picks({ name: 'seeking', type: 'checkbox', label: 'What would help?', options: M.focus_areas, value: p.seeking || [], hint: FOCUS_HINT, liveHint: true,
    headings: (drafted ? drafted.headings : M.headings.map((x) => x.id)).map((id) => ({ label: M.headings.find((x) => x.id === id).label, ids: M.focus_areas.filter((f) => f.heading === id).map((f) => f.id) })) });
  const labels = (ids) => M.focus_areas.filter((f) => ids.includes(f.id)).map((f) => f.label).join(', ');
  const reach = Picks({ name: 'reach', type: 'radio', label: 'How far should we look?', options: M.reach, value: [p.reach || 'national'], segment: true });
  // A stage adds its focus areas. It only takes back what an earlier stage added here, or the mix a draft without a stage
  // begins with, and stops once they choose.
  let added = !p.stage && String(p.seeking) === String(M.no_stage) ? [...p.seeking] : [], theirs = ready;
  seeking.inputs.forEach((i) => i.addEventListener('change', () => { theirs = true; }));
  stage.inputs.forEach((i) => i.addEventListener('change', () => {
    showProject();
    if (theirs) return;
    const keep = seeking.value.filter((id) => !added.includes(id));
    added = stageOf(i.value).focus.filter((id) => !keep.includes(id));
    seeking.value = [...keep, ...added];
    seeking.say(added.length ? 'We’ve added what usually helps at this stage. Untick anything you don’t need.' : FOCUS_HINT);
    if (added.length) announce(`Added: ${labels(added)}.`);
  }));

  // 03
  const leadId = uid('g');
  const groupWords = () => M.facts.map((f) => ({ id: f.id, ...(!place.input.value.trim() || inSouthAfrica(place.input.value) ? f.south_africa : f.elsewhere) }));
  const facts = Picks({ name: 'facts', type: 'checkbox', label: 'Which apply to you, or to someone you’re asking for?', options: groupWords(), value: p.facts || [], rows: true,
    hint: 'Tick only what you’re happy to share. If it’s for someone else, ask them first. For a child, only if you’re their parent or guardian.' });
  place.input.addEventListener('input', () => facts.relabel(groupWords()));
  const sw = h('input', { type: 'checkbox', role: 'switch', id: uid('sw'), name: 'facts_on', checked: !!p.facts || !!groups, 'aria-describedby': leadId });
  const inner = h('div', { class: 'form', hidden: !sw.checked },
    h('p', { class: 'set-note' }, icon('lock'), h('span', { text: 'Your ticks stay on our server and are compared there with what each page says. What they bring in shows on your page like any other find, and no email names it. Switch this off and save, and they’re deleted.' })),
    facts.el, h('p', { class: 'hint', text: 'If none of these apply, save with nothing ticked and we won’t mention it again.' }));
  sw.addEventListener('change', () => { inner.hidden = !sw.checked; });
  const box = h('div', { class: 'share-box' },
    h('label', { class: 'switch', for: sw.id }, h('span', { class: 'switch-text' }, h('b', { text: 'Include what’s only open to certain groups' }), h('span', { class: 'hint', text: 'Your choice. Everything else works the same without it.' })), sw), inner);

  // 04
  const goals = OwnWords({ name: 'goals', label: 'What you’re working on, or what would help', value: p.goals,
    hint: (ready ? 'What you told us, in your own words. Keep it up to date: it steers every search. Leave out ID numbers and health details.' : 'This is what you wrote. Add anything else we should know, but leave out ID numbers and health details.')
      + ` We try to keep what you say about your health out of our searches. For help with it, tick “${labels(['health'])}” above, or add what you need as a topic.`
      + (isFounder() ? ' Have a deck? Paste the words from its summary page.' : '') });
  const interests = TagInput({ name: 'interests', label: 'Topics you care about', values: p.interests, placeholder: 'Type one and press Enter', hint: 'Like healthcare, gardening or maths teaching.' });
  const skills = TagInput({ name: 'skills', label: 'Skills, or what you offer', values: p.skills, placeholder: 'e.g. Python, bookkeeping, isiZulu' });
  const avoid = Field({ name: 'avoid', label: 'Anything to avoid?', value: p.avoid, maxlength: 600, placeholder: 'e.g. No unpaid work, nothing far away' });
  const links = TagInput({ name: 'links', label: 'Links', values: p.links, max: 10, maxLen: 300, normalize: normUrl, placeholder: 'GitHub, portfolio or anything you’ve made', hint: 'We read links once, when we first draft your profile. Say what matters from a new one in your own words.' });
  const langs = TagInput({ name: 'languages', label: 'Languages you’re comfortable in', values: p.languages, max: 8, maxLen: 40, placeholder: 'e.g. English, isiZulu', hint: 'For jobs, courses and services in those languages. We write to you in English for now.' });
  const inside = h('span', { class: 'hint' });
  const sayInside = () => {
    const said = [...interests.value, ...skills.value, avoid.input.value.trim(), ...langs.value].filter(Boolean).join(', ');
    inside.textContent = [said && said[0].toUpperCase() + said.slice(1), ...links.value.map(pageKey)].filter(Boolean).join(', ') || 'Topics, skills, things to avoid, links, languages';
  };
  sayInside();
  const more = h('details', { on: { toggle: sayInside } },
    h('summary', null, h('span', null, 'More details', h('span', { class: 'optional', text: ' (optional)' }), inside), icon('chevron')),
    h('div', null, interests.el, skills.el, avoid.el, links.el, langs.el));

  const submit = Btn(submitLabel, { type: 'submit' });
  const form = h('form', { class: 'pf-form', novalidate: true }, slot,
    Section('01', 'About you', h('div', { class: 'row-2' }, first.el, place.el), headline.el, stage.el, project),
    Section('02', 'What to look for', seeking.el, reach.el),
    Section('03', 'Only open to certain groups', h('p', { class: 'pf-lead', id: leadId, text: 'Some funding, bursaries and support are only open to certain people, like young people, pensioners or women who own a business. Tell us which apply and we’ll show those too.' }), box),
    Section('04', 'In your words', goals.el, more),
    ready ? null : h('p', { class: 'hint' }, `We’ll write to ${S.me.user.email}. Wrong address, or wrong kind of account? `, h('button', { type: 'button', class: 'link', text: 'Start again', on: { click: () => startAgain(goals.input.value) } }), '.'),
    h('div', { class: 'pf-foot' }, h('p', { class: 'hint', text: note }), submit));
  if (brief) {
    const lines = h('dl', { class: 'note-lines' }), line = (label, ...said) => h('div', null, h('dt', { text: label }), h('dd', null, said));
    const show = () => {
      const town = place.input.value.trim();
      lines.replaceChildren(inALine() ? line('You', inALine()) : '',
        town ? line('Near', town) : line('Near', h('button', { type: 'button', class: 'link', text: 'Add your town', on: { click: () => place.input.focus() } }), ', so we only show what’s open to you there'),
        line('Looking for', labels(seeking.value) || 'Everything that could help'));
    };
    add(brief, [h('p', { class: 'note-title', text: 'What we’ll search with' }), lines, read.length ? h('div', { class: 'note-foot' }, read) : null]);
    show();
    form.addEventListener('input', show);
    form.addEventListener('change', show); // after a stage has added its areas
  }
  const filled = () => ({ headline: inALine(), location: place.input.value.trim(), stage: stage.value[0] || '',
    organization: org.input.value.trim(), website: withScheme(site.input.value.trim()), industry: field.input.value.trim(), registered: hasProject() && registered.value.length ? registered.value[0] === 'true' : null,
    seeking: seeking.value, reach: reach.value[0] || '', facts: sw.checked ? facts.value : null, goals: goals.input.value.trim(),
    interests: interests.value, skills: skills.value, avoid: avoid.input.value.trim(), links: links.value, languages: langs.value });
  // Only what they changed here is sent: this form may be older than what they last saved elsewhere. How far to look and
  // the switch can show something that isn't stored yet.
  const was = { ...filled(), reach: p.reach || '', facts: p.facts || null }, called = firstName();
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    if (![interests, skills, links, langs].every((t) => t.check())) return;
    busy(submit, async () => {
      const profile = Object.fromEntries(Object.entries(filled()).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(was[k])));
      const name = first.input.value.trim();
      try { onSaved(await api('PUT', '/api/profile', { ...(name !== called && { first_name: name }), profile })); }
      catch (err) {
        if (err.field && more.querySelector(`[name="${CSS.escape(err.field)}"], [data-field="${CSS.escape(err.field)}"]`)) more.open = true;
        showError(form, err, slot);
        if (!err.field) slot.scrollIntoView({ block: 'center' });
      }
    });
  });
  return form;
}
function Section(num, title, ...kids) {
  return h('section', { class: 'pf-section' },
    h('div', { class: 'pf-section-head' }, h('span', { class: 'pf-num', text: num }), h('h2', { class: 'h2', text: title })), kids);
}
function ProfileForm(p, { submitLabel, note, onSaved }) {
  const M = S.meta;
  const slot = h('div');
  const org = Field({ name: 'organization', label: 'Business name', value: p.organization || bizName(), maxlength: 120, autocomplete: 'organization' });
  const site = Field({ name: 'website', label: 'Website', type: 'url', value: p.website || (S.me.user && S.me.user.website) || '', maxlength: 300, inputmode: 'url' });
  const headline = Field({ name: 'headline', label: 'What does your business do?', value: p.headline, maxlength: 200, placeholder: 'e.g. Catering for weddings and corporate events in Cape Town' });
  const industry = Field({ name: 'industry', label: 'Industry', value: p.industry, maxlength: 80, placeholder: 'e.g. Catering and events' });
  const stage = Picks({ name: 'stage', type: 'radio', label: 'Stage', options: M.stages, value: [p.stage] });
  const location = Field({ name: 'location', label: 'Where are you based?', value: p.location, placeholder: 'City, country', maxlength: 120, autocomplete: 'off' });
  const reach = Picks({ name: 'reach', type: 'radio', label: 'Where do you sell?', options: M.reach, value: [p.reach || 'national'], segment: true });
  const seekHint = 'Pick the areas that matter. Leave them all off and we’ll look across every area.';
  const seeking = Picks({ name: 'seeking', type: 'checkbox', label: 'Focus areas', options: M.opportunity_types, value: p.seeking || [], hint: seekHint, liveHint: true });
  const interests = TagInput({ name: 'interests', label: 'Markets and topics to watch', values: p.interests, placeholder: 'Type one and press Enter', hint: 'Segments, regions or themes, like corporate events or export to the EU.' });
  const skills = TagInput({ name: 'skills', label: 'Products, services and strengths', values: p.skills, placeholder: 'e.g. event catering' });
  const goals = Field({ name: 'goals', label: 'Goals for the next year', textarea: true, rows: 3, value: p.goals, maxlength: 1000, placeholder: 'e.g. Win more corporate contracts and open a second kitchen' });
  const avoid = Field({ name: 'avoid', label: 'Anything to avoid?', optional: true, value: p.avoid, maxlength: 600, placeholder: 'e.g. Nothing that needs a liquor licence' });
  const links = TagInput({ name: 'links', label: 'Other links', optional: true, values: p.links, max: 10, maxLen: 300, normalize: normUrl, placeholder: 'LinkedIn, catalogue or case studies' });
  const langs = TagInput({ name: 'languages', label: 'Languages you work in', optional: true, values: p.languages, max: 8, maxLen: 40, placeholder: 'e.g. English, isiXhosa' });
  const submit = Btn(submitLabel, { type: 'submit' });
  const more = h('details', { open: !!((p.links && p.links.length) || (p.languages && p.languages.length)) },
    h('summary', null, 'More details', h('span', { class: 'optional', text: ' (optional)' }), icon('chevron')),
    h('div', null, links.el, langs.el));
  const form = h('form', { class: 'pf-form', novalidate: true }, slot,
    Section('01', 'Your business', h('div', { class: 'row-2' }, org.el, site.el), headline.el, h('div', { class: 'row-2' }, industry.el, location.el), stage.el, reach.el),
    Section('02', 'What to look for', seeking.el, interests.el, skills.el),
    Section('03', 'Goals', goals.el, avoid.el, more),
    h('div', { class: 'pf-foot' }, h('p', { class: 'hint', text: note }), submit));
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    if (![interests, skills, links, langs].every((t) => t.check())) return;
    busy(submit, async () => {
      const profile = {
        organization: org.input.value.trim(), website: withScheme(site.input.value.trim()), headline: headline.input.value.trim(),
        industry: industry.input.value.trim(), stage: stage.value[0] || '', location: location.input.value.trim(), reach: reach.value[0] || '',
        seeking: seeking.value, interests: interests.value, skills: skills.value, goals: goals.input.value.trim(), avoid: avoid.input.value.trim(),
        links: links.value, languages: langs.value, research: p.research || null,
      };
      try { onSaved(await api('PUT', '/api/profile', { profile })); }
      catch (err) { showError(form, err, slot); if (!err.field) slot.scrollIntoView({ block: 'center', behavior: reduced.matches ? 'auto' : 'smooth' }); }
    });
  });
  return form;
}

/* ------------------------------------------------------------------ business intelligence tabs */

function fmtDate(ymd, short) {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(ymd || '');
  if (!m) return '';
  return new Date(+m[1], +m[2] - 1, +m[3]).toLocaleDateString('en-GB', { day: 'numeric', month: short ? 'short' : 'long', year: 'numeric' });
}
function SourceLink(src) {
  if (!src || !safeHref(src.url)) return null;
  return h('span', { class: 'src' }, outLink(src.url, [h('span', { text: src.title || hostOf(src.url) }), icon('out')]),
    src.date ? h('span', { class: 'src-date', text: fmtDate(src.date, true) }) : null);
}
const srcFoot = (src) => { const l = SourceLink(src); return l ? h('footer', { class: 'icard-foot' }, l) : null; };
// A person's cards have one link that is a button, named after what it opens, and the site's address beside it to check.
function OpenPage(url, title) {
  if (!safeHref(url)) return null;
  const a = outLink(url, 'Open the page', 'card-go');
  a.setAttribute('aria-label', `Open the page: ${title}`);
  return a;
}
function siteFoot(src, title, dated) {
  const open = OpenPage(src.url, title);
  return open && h('footer', { class: 'icard-foot icard-go' }, open, h('p', { class: 'hint', text: hostOf(src.url) + (dated && fmtDate(src.date) ? ` · Page from ${fmtDate(src.date, true)}` : '') }));
}
const pill = (text, kind) => h('span', { class: `pill pill-${kind}`, text });

const GUIDE_TABS = [
  ['people', 'Who can help', (g) => (g.people || []).length],
  ['claims', 'Worth claiming', (g) => (g.claims || []).length],
  ['dates', 'Key dates', (g) => allDates(g).length],
];
// A saved find joins the timeline until it closes; the guide's own copy of the same page gives way, and so does one of a
// find they just removed.
function allDates(g) {
  const saved = (S.saved || []).filter((i) => i.deadline && daysTo(i.deadline) >= 0).map((i) => ({ title: i.title, kind: 'closes', date: i.deadline, place: i.location, summary: i.action, saved: true, source: { url: i.url } }));
  const seen = new Set([...saved.map((d) => pageKey(d.source.url)), ...S.gone]);
  return [...saved, ...(g.dates || []).filter((d) => !seen.has(pageKey(d.source.url)))];
}
const GUIDE_EMPTY = {
  people: () => ['We haven’t found the right people yet', 'We only list who we can link to an official page. Tell us more about ' + (isFounder() ? 'what you’re working on' : 'what would help') + ', or refresh your guide to look again.'],
  claims: () => ['Nothing confirmed yet', 'We only list what an official page confirms.'],
  dates: () => ['No dates to watch yet', 'When something that matters to you opens, closes or falls due, it shows here in order. Save a find and its closing date joins in.'],
};
// What only some groups may have is left out until they say which apply to them, and counted: finds and guide together.
function LeftOut() {
  const n = isMe() && !(S.me.profile || {}).facts ? S.me.left_out || 0 : 0;
  return n ? h('p', { class: 'thin thin-top' }, n === 1 ? 'We left out one thing that’s only open to a certain group. ' : `We left out ${n} things that are only open to certain groups. `,
    h('button', { type: 'button', class: 'link', text: 'Choose which apply to you', on: { click: () => openProfileEditor('groups') } })) : null;
}
const WHEN = { now: ['Now', 'good', 0, 'hi'], next: ['Next', 'status', 1, 'mid'], later: ['Later', 'status', 2, 'lo'] };
function GuidePanel(tab, refresh) {
  const g = S.me.guide || {};
  const n = GUIDE_TABS.find(([id]) => id === tab)[2](g);
  if (!S.me.guide && !n) {
    const going = !!S.me.run && ['discover', 'guide'].includes(S.me.run.kind);
    const again = Btn('Try again', { icon: 'refresh', onClick: refresh });
    again.disabled = !!S.me.run;
    return h('div', { class: 'state intel-empty' + (going ? '' : ' is-error') }, h('div', { class: 'state-icon' }, icon(going ? 'search' : 'alert')),
      h('h2', { class: 'h2', text: going ? 'Building your guide' : 'We couldn’t build your guide this time' }),
      h('p', { text: going ? 'It shows here when this search finishes, usually in a minute or two.' : 'Something went wrong on our side. Try again and we’ll check the official pages.' }),
      going ? null : h('div', { class: 'state-actions' }, again));
  }
  if (!n) {
    const [t, d] = GUIDE_EMPTY[tab]();
    const share = tab === 'claims' && !(S.me.profile || {}).facts;
    return h('div', { class: 'state intel-empty' }, h('div', { class: 'state-icon' }, icon('search')), h('h2', { class: 'h2', text: t }),
      h('p', { text: d + (share ? ' A lot of support is only open to certain groups, and we’ve left that out for now.' : '') }),
      share ? h('div', { class: 'state-actions' }, Btn('Choose which apply to you', { kind: 'secondary', icon: 'pencil', onClick: () => openProfileEditor('groups') })) : null);
  }
  const panel = { people: PeoplePanel, claims: ClaimsPanel, dates: DatesPanel }[tab](g);
  return tab === 'claims' ? h('div', null, LeftOut(), panel) : panel;
}
function PeoplePanel(g) {
  const list = g.people.slice().sort((a, b) => WHEN[a.when][2] - WHEN[b.when][2]);
  const f = isFounder(), n = list.length;
  const tally = Object.keys(WHEN).map((k) => [k, list.filter((p) => p.when === k).length]).filter(([, c]) => c);
  const chart = Bullseye(list.map((p) => ({ name: p.short || p.name, overlap: { now: 'high', next: 'medium', later: 'low' }[p.when] })), { rings: ['Now', 'Next', 'Later'], label: 'Who to approach, from soonest at the centre to later at the edge' });
  chart.classList.add('bullseye-wide');
  return h('div', { class: 'intel' },
    n < 3 ? null : h('section', { class: 'sit' },
      h('div', { class: 'sit-text' }, h('p', { class: 'eyebrow', text: 'Where to start' }),
        h('h3', { class: 'h2', text: f ? `${plural(n, 'place', 'places')} to go, in the order we’d approach them` : `${plural(n, 'place', 'places')} that can help, in the order we’d try them` }),
        h('p', { class: 'icard-text', text: f ? 'Start with the ones marked Now. The rest make more sense once you’re further along.' : 'Start with the ones marked Now. The rest are good to know about.' }),
        h('ul', { class: 'sit-tally' }, tally.map(([k, c]) => h('li', null, h('i', { class: `key key-${WHEN[k][3]}` }), h('b', { text: String(c) }), ` ${WHEN[k][0].toLowerCase()}`)))),
      chart),
    h('div', { class: 'igrid' }, list.map((p) => h('article', { class: 'icard' },
      h('div', { class: 'icard-row' }, h('h3', { class: 'icard-title', text: p.name }), pill(WHEN[p.when][0], WHEN[p.when][1])),
      p.kind ? h('p', { class: 'hint', text: p.kind }) : null,
      p.summary ? h('p', { class: 'icard-text', text: p.summary }) : null,
      p.start ? h('div', { class: 'diff' }, h('p', { class: 'snap-k', text: 'How to start' }), h('p', { text: p.start })) : null,
      siteFoot(p.source, p.name, true)))));
}
function ClaimsPanel(g) {
  return h('div', { class: 'igrid' }, g.claims.map((c) => h('article', { class: 'icard' },
    h('div', { class: 'icard-row' }, h('h3', { class: 'icard-title', text: c.title }), c.value ? pill(c.value, 'good pill-value') : null),
    h('p', null, h('b', { text: c.who })),
    c.summary ? h('p', { class: 'icard-text', text: c.summary }) : null,
    h('div', { class: 'diff' }, h('p', { class: 'snap-k', text: 'How to claim' }), h('p', { text: c.how })),
    siteFoot(c.source, c.title, true))));
}
const DATE_KIND = { opens: 'Opens', closes: 'Closes', due: 'Due', happens: 'Happens', rule: 'Rule change' };
function DatesPanel(g) {
  const inDays = (ymd) => { const d = daysTo(ymd); return d <= 0 ? 'today' : d === 1 ? 'tomorrow' : `in ${d} days`; };
  const LAST = { opens: 'Last time it opened on', closes: 'Last time it closed on', due: 'Last time it was due on', happens: 'Last held on' };
  return h('ol', { class: 'timeline' }, allDates(g).sort((a, b) => (a.date || '9').localeCompare(b.date || '9')).map((r) => h('li', { class: 'tl-item' },
    h('div', { class: 'tl-when' }, h('b', { text: r.date ? fmtDate(r.date, true) : 'Not announced yet' }), h('span', { text: r.date ? inDays(r.date) : `${LAST[r.kind]} ${fmtDate(r.last)}` })),
    h('div', { class: 'tl-node' + (['closes', 'due'].includes(r.kind) ? ' tl-due' : ''), 'aria-hidden': 'true' }),
    h('article', { class: 'icard tl-card' },
      h('div', { class: 'icard-row tl-pills' }, pill(DATE_KIND[r.kind], ['closes', 'due'].includes(r.kind) ? 'mid' : 'status'), r.saved ? pill('Saved', 'status') : null, r.place ? h('span', { class: 'tl-place' }, icon('pin'), r.place) : null),
      h('h3', { class: 'icard-title', text: r.title }), r.summary ? h('p', { class: 'icard-text', text: r.summary }) : null, siteFoot(r.source, r.title)))));
}
const INTEL_EMPTY = { competitors: 'competitors', trends: 'market trends', regulation: 'regulation changes', news: 'news' };
function IntelPanel(tab) {
  const intel = S.me.intel || {};
  const panels = { competitors: CompetitorsPanel, trends: MarketPanel, regulation: RegulationPanel, news: NewsPanel };
  const def = INTEL_TABS.find(([id]) => id === tab);
  if (def && !def[2](intel)) {
    return h('div', { class: 'state intel-empty' }, h('div', { class: 'state-icon' }, icon('search')),
      h('h2', { class: 'h2', text: `No sourced ${INTEL_EMPTY[tab]} yet` }),
      h('p', { text: 'Prospect only shows what it can link to a source, so this stays empty rather than guessing. Refresh intelligence to look again; a fuller business profile helps.' }));
  }
  return panels[tab] ? panels[tab](intel) : null;
}
const OVERLAP = { high: ['High overlap', 'hi', 0], medium: ['Medium overlap', 'mid', 1], low: ['Low overlap', 'lo', 2] };
function Bullseye(comps, { rings: ringNames = ['High', 'Medium', 'Low'], label = 'Competitors placed by how closely they overlap with your business' } = {}) {
  const NS = SVGNS, mk = (tag, attrs, text) => { const e = doc.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v)); if (text) e.textContent = text; return e; };
  const svg = mk('svg', { viewBox: '0 0 520 340', class: 'bullseye', role: 'img', 'aria-label': label });
  const cx = 260, cy = 170, radii = [62, 112, 158];
  [2, 1, 0].forEach((i) => svg.append(mk('circle', { cx, cy, r: radii[i], class: `ring ring-${i}` })));
  ringNames.forEach((t, i) => svg.append(mk('text', { x: cx, y: cy - radii[i] + 15, class: 'ring-label', 'text-anchor': 'middle' }, t)));
  svg.append(mk('circle', { cx, cy, r: 30, class: 'you' }));
  svg.append(mk('text', { x: cx, y: cy + 5, class: 'you-label', 'text-anchor': 'middle' }, 'You'));
  const byRing = [[], [], []];
  for (const c of comps) byRing[(OVERLAP[c.overlap] || OVERLAP.low)[2]].push(c);
  byRing.forEach((list, ring) => list.forEach((c, k) => {
    const a = (-150 + ring * 37 + (360 / Math.max(list.length, 1)) * k) * Math.PI / 180;
    const r = ring === 0 ? 46 + 16 : radii[ring] - 22;
    const x = cx + Math.cos(a) * r, y = cy + Math.sin(a) * r * 0.92;
    svg.append(mk('circle', { cx: x, cy: y, r: 7, class: `dot dot-${ring}` }));
    const right = Math.cos(a) >= 0;
    svg.append(mk('text', { x: x + (right ? 13 : -13), y: y + 4, class: 'dot-label', 'text-anchor': right ? 'start' : 'end' }, c.name.length > 22 ? c.name.slice(0, 21) + '…' : c.name));
  }));
  return svg;
}
function CompetitorsPanel(intel) {
  const comps = intel.competitors;
  const tally = ['high', 'medium', 'low'].map((k) => [k, comps.filter((c) => (OVERLAP[c.overlap] ? c.overlap : 'low') === k).length]).filter(([, n]) => n);
  return h('div', { class: 'intel' },
    h('section', { class: 'sit' },
      h('div', { class: 'sit-text' },
        h('p', { class: 'eyebrow', text: 'Where you sit' }),
        h('h3', { class: 'h2', text: `${plural(comps.length, 'competitor', 'competitors')}, by how closely they overlap with you` }),
        h('p', { class: 'icard-text', text: 'The closer to the centre, the more they compete for the same customers with a similar offer.' }),
        h('ul', { class: 'sit-tally' }, tally.map(([k, n]) => h('li', null, h('i', { class: `key key-${OVERLAP[k][1]}` }), h('b', { text: String(n) }), ` ${OVERLAP[k][0].toLowerCase()}`)))),
      Bullseye(comps)),
    h('div', { class: 'igrid' }, comps.map((c) => {
      const ov = OVERLAP[c.overlap] || OVERLAP.low;
      return h('article', { class: 'icard' },
        h('div', { class: 'icard-row' }, h('h3', { class: 'icard-title', text: c.name }), pill(ov[0], ov[1])),
        safeHref(c.website) ? outLink(c.website, [hostOf(c.website), icon('out')], 'icard-link') : null,
        c.summary ? h('p', { class: 'icard-text', text: c.summary }) : null,
        c.difference ? h('div', { class: 'diff' }, h('p', { class: 'snap-k', text: 'How you differ' }), h('p', { text: c.difference })) : null,
        srcFoot(c.source));
    })));
}
const IMPACT = { tailwind: ['Tailwind', 'good', 'up'], headwind: ['Headwind', 'bad', 'down'], mixed: ['Mixed', 'mid', 'steer'] };
function MarketPanel(intel) {
  const trends = intel.trends;
  const n = (k) => trends.filter((t) => (IMPACT[t.impact] ? t.impact : 'mixed') === k).length;
  const parts = ['tailwind', 'headwind', 'mixed'].filter((k) => n(k));
  const bar = h('div', { class: 'balance', 'aria-hidden': 'true' }, parts.map((k) => { const s = h('i', { class: `bal-${IMPACT[k][1]}` }); s.style.setProperty('flex-grow', String(n(k))); return s; }));
  return h('div', { class: 'intel' },
    h('section', { class: 'balance-card' },
      h('p', { class: 'eyebrow', text: 'Market balance' }),
      h('p', { class: 'balance-text' }, parts.map((k, i) => [i ? ' · ' : '', h('b', { text: String(n(k)) }), ` ${IMPACT[k][0].toLowerCase()}${n(k) === 1 || k === 'mixed' ? '' : 's'}`])),
      bar),
    h('div', { class: 'igrid' }, trends.map((t) => {
      const im = IMPACT[t.impact] || IMPACT.mixed;
      return h('article', { class: `icard trend trend-${im[1]}` },
        h('div', { class: 'icard-row' }, h('span', { class: `impact impact-${im[1]}` }, icon(im[2]), im[0])),
        h('h3', { class: 'icard-title', text: t.title }),
        t.summary ? h('p', { class: 'icard-text', text: t.summary }) : null,
        srcFoot(t.source));
    })));
}
const STATUS = { proposed: 'Proposed', consultation: 'In consultation', passed: 'Passed', 'in force': 'In force' };
const REG_IMPACT = { risk: ['Risk', 'bad'], opportunity: ['Opportunity', 'good'], both: ['Risk and opportunity', 'mid'] };
function whenText(ymd) {
  if (!dayOf(ymd)) return '';
  const days = daysTo(ymd);
  return days > 0 ? `Takes effect in ${days} day${days === 1 ? '' : 's'}` : days === 0 ? 'Takes effect today' : 'Already in effect';
}
function RegulationPanel(intel) {
  const regs = intel.regulation.slice().sort((a, b) => (a.effective ? 0 : 1) - (b.effective ? 0 : 1) || String(a.effective).localeCompare(String(b.effective)));
  return h('ol', { class: 'timeline' }, regs.map((r) => {
    const im = REG_IMPACT[r.impact] || REG_IMPACT.both;
    return h('li', { class: 'tl-item' },
      h('div', { class: 'tl-when' }, h('b', { text: r.effective ? fmtDate(r.effective, true) : 'Date not set' }), h('span', { text: r.effective ? whenText(r.effective) : STATUS[r.status] || '' })),
      h('div', { class: `tl-node tl-${(r.status || '').replace(' ', '-')}`, 'aria-hidden': 'true' }),
      h('article', { class: 'icard tl-card' },
        h('div', { class: 'icard-row tl-pills' }, pill(STATUS[r.status] || r.status || 'Status unknown', 'status'), pill(im[0], im[1]), r.jurisdiction ? h('span', { class: 'tl-place' }, icon('pin'), r.jurisdiction) : null),
        h('h3', { class: 'icard-title', text: r.title }),
        r.summary ? h('p', { class: 'icard-text', text: r.summary }) : null,
        srcFoot(r.source)));
  }));
}
function NewsPanel(intel) {
  const news = intel.news.slice().sort((a, b) => String((b.source || {}).date || '').localeCompare(String((a.source || {}).date || '')));
  return h('ol', { class: 'timeline timeline-news' }, news.map((n) => {
    const d = (n.source || {}).date;
    const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(d || '');
    const dt = m ? new Date(+m[1], +m[2] - 1, +m[3]) : null;
    return h('li', { class: 'tl-item' },
      h('div', { class: 'tl-when' }, dt ? [h('b', { text: dt.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' }) }), h('span', { text: String(dt.getFullYear()) })] : h('b', { text: 'Undated' })),
      h('div', { class: 'tl-node', 'aria-hidden': 'true' }),
      h('article', { class: 'icard tl-card' },
        h('h3', { class: 'icard-title', text: n.title }),
        n.summary ? h('p', { class: 'icard-text', text: n.summary }) : null,
        srcFoot(n.source)));
  }));
}

/* ------------------------------------------------------------------ AI agent actions */
// Every opportunity offers what Prospect's AI agent would do with it ("Register me", "Apply for
// me"), worked out from its next step, then its title, then its focus area. The agent itself isn't
// part of this build: in the demo the button is a no-op that says it's restricted, and sends nothing.
const AGENT = {
  bid: ['Prepare my bid', (t) => `prepare and submit your bid for ${t}`],
  stand: ['Book my stand', (t) => `book your stand at ${t}`],
  enter: ['Enter me', (t) => `enter you for ${t}`],
  register: ['Register me', (t) => `register you for ${t}`],
  book: ['Book it for me', (t) => `make the booking for ${t}`],
  apply: ['Apply for me', (t) => `apply for ${t} on your behalf`],
  comment: ['Draft my comments', (t) => `draft and file your comments on ${t}`],
  reply: ['Reply for me', (t) => `draft and send your reply about ${t}`],
  send: ['Send it for me', (t) => `prepare and send what’s needed for ${t}`],
  contact: ['Reach out for me', (t, org) => `contact ${org || 'them'} for you about ${t}`],
  quotes: ['Get me quotes', (t) => `get you quotes for ${t}`],
  comply: ['Get me compliant', (t) => `prepare what you need to comply with ${t}`],
  draft: ['Draft it for me', (t) => `draft the work for ${t}`],
  cv: ['Tailor my CV', (t) => `tailor your CV and cover letter for ${t}`],
  application: ['Draft my application', (t) => `draft your application for ${t}, for you to check and send`],
  form: ['Fill in my form', (t) => `fill in the form for ${t}, for you to check and send`],
  list: ['List what I’ll need', (t) => `list what you’ll need for ${t}`],
  entry: ['Draft my entry', (t) => `draft your entry for ${t}, for you to check and send`],
  message: ['Draft my message', (t, org) => `draft your message to ${org || 'them'} about ${t}, for you to check and send`],
  booking: ['Help me book', (t) => `help you book ${t}`],
  joining: ['Help me register', (t) => `help you register for ${t}`],
  signup: ['Help me sign up', (t) => `help you sign up for ${t}`],
  handle: ['Handle it for me', (t) => `take care of ${t} for you`],
};
const AGENT_RULES = [
  [/tender|\bbids?\b|\brf[pqi]\b|request for (proposals|quotations)/i, 'bid'],
  [/exhibit|\bbooth\b|\bstand\b/i, 'stand'],
  [/nominat|\bentr(y|ies)\b|\benter\b/i, 'enter'],
  [/regist|sign[ -]?up|\brsvp\b|\battend|\benrol|\btickets?\b/i, 'register'],
  [/\bbook\b/i, 'book'],
  [/\bappl(y|ication)|call for (proposals|applications)|expression of interest|\beoi\b/i, 'apply'],
  [/\bcomment|consultation|submission/i, 'comment'],
  [/\b(reply|respond)\b/i, 'reply'],
  [/\bsend\b/i, 'send'],
  [/contact|\be-?mail|reach out|\bcall\b|introduc|\bmeet|\bpitch|get in touch/i, 'contact'],
  [/quot(e|ation)|supplier|vendor/i, 'quotes'],
];
const AGENT_BY_AREA = { sales: 'contact', partners: 'apply', funding: 'apply', regulation: 'comply', market: 'draft', visibility: 'register', talent: 'apply', operations: 'quotes' };
// For a person the agent prepares and they send. What to offer when the next step is an application, a form or a claim,
// and when it says none of these.
const AGENT_ME = { backing: ['application', 'application'], programmes: ['application', 'application'], tools: ['form', 'list'], customers: ['application', 'message'], work: ['cv', 'cv'],
  study: ['list', 'list'], claims: ['list', 'list'], home: ['list', 'list'], health: ['form', 'list'], community: ['form', 'list'], other: ['form', 'list'] };
const AGENT_RULES_ME = [
  [/\bcv\b|\br[eé]sum|cover(ing)? letter/i, 'cv'], [/tender|\bbids?\b|\brf[pq]\b/i, 'bid'], [/\benter\b|\bentr(y|ies)\b|nominat/i, 'entry'], [/\bbook\b/i, 'booking'],
  [/\bappl(y|ication)|\bforms?\b|\bclaim|refund|rebate/i, 'paper'], [/sign[ -]?up/i, 'signup'], [/regist|rsvp|\battend|\benrol|\btickets?\b/i, 'joining'], [/contact|e-?mail|\bphone\b|\bcall\b|\bwrite to\b|introduc/i, 'message']];
function agentAction(item) {
  if (isMe()) {
    const k = (AGENT_RULES_ME.find(([re]) => re.test(item.action || '')) || [])[1];
    const [paper, plain] = AGENT_ME[item.category] || AGENT_ME.other;
    return AGENT[k === 'paper' ? paper : k || plain];
  }
  const pick = (text) => (AGENT_RULES.find(([re]) => re.test(text || '')) || [])[1];
  return AGENT[pick(item.action) || pick(item.title) || AGENT_BY_AREA[item.category] || 'handle'];
}
function AgentButton(item) {
  const [label] = agentAction(item);
  const text = h('span', { class: 'agent-label', text: label });
  const btn = h('button', { type: 'button', class: 'agent-btn', 'data-action': 'agent', 'data-tip': T('Prospect’s AI agent does this for you', 'We’d prepare this for you to check and send') }, icon('spark'), text);
  let timer = 0;
  const say = (words) => { text.textContent = words; btn.setAttribute('aria-label', `${words}: ${item.title}`); };
  say(label);
  btn.addEventListener('click', () => {
    btn.classList.remove('is-denied');
    void btn.offsetWidth; // restart the shake on repeat clicks
    btn.classList.add('is-denied');
    btn.firstChild.replaceWith(icon('lock'));
    say('Restricted in demo');
    clearTimeout(timer);
    timer = setTimeout(() => { btn.classList.remove('is-denied'); btn.firstChild.replaceWith(icon('spark')); say(label); }, 2600);
  });
  return btn;
}

/* ------------------------------------------------------------------ AI model + connectors */

function modelLabel(ai) {
  ai = ai || (S.me && S.me.ai) || {};
  if (ai.provider === 'bedrock') return 'Claude on Bedrock';
  const m = (S.meta.ai_models || []).find((x) => x.provider === ai.provider && x.id === ai.model);
  return m ? m.label : 'DeepSeek Flash';
}
function openModelPanel() {
  const ai = S.me.ai || { provider: 'deepseek', model: 'deepseek-flash', bedrock: null };
  const b = ai.bedrock || {};
  const models = S.meta.ai_models || [];
  const name = uid('model');
  const slot = h('div');
  const result = h('div', { class: 'test-result', role: 'status' });
  const keyOf = (m) => `${m.provider}:${m.id}`;
  const current = ai.provider === 'bedrock' ? 'bedrock:' : `deepseek:${ai.model}`;
  const radios = models.map((m) => h('input', { type: 'radio', name, value: keyOf(m), checked: keyOf(m) === current }));
  const region = Field({ name: 'region', label: 'Region', value: b.region || 'us-east-1', maxlength: 30, placeholder: 'us-east-1' });
  const model = Field({ name: 'model', label: 'Model ID or inference profile ARN', value: b.model || '', maxlength: 300, placeholder: 'anthropic.claude-… or arn:aws:bedrock:…' });
  const authName = uid('auth');
  const authApi = h('input', { type: 'radio', name: authName, value: 'api_key', checked: b.auth !== 'access_keys' });
  const authKeys = h('input', { type: 'radio', name: authName, value: 'access_keys', checked: b.auth === 'access_keys' });
  const keep = b.key_hint ? `Saved: ${b.key_hint}. Leave blank to keep it.` : null;
  const apiKey = PasswordField({ name: 'api_key', label: 'Bedrock API key', autocomplete: 'off', hint: b.auth !== 'access_keys' ? keep : null });
  const akid = Field({ name: 'access_key_id', label: 'Access key ID', autocomplete: 'off', hint: b.auth === 'access_keys' ? keep : null });
  const secret = PasswordField({ name: 'secret_access_key', label: 'Secret access key', autocomplete: 'off' });
  const session = PasswordField({ name: 'session_token', label: 'Session token', optional: true, autocomplete: 'off' });
  const apiBox = h('div', { class: 'form' }, apiKey.el);
  const keysBox = h('div', { class: 'form' }, akid.el, secret.el, session.el);
  const bedrockBox = h('div', { class: 'set-form' }, region.el, model.el,
    h('fieldset', { class: 'field' }, h('legend', { class: 'label', text: 'Sign in with' }),
      h('div', { class: 'segment' }, h('label', { class: 'pick' }, authApi, h('span', { text: 'API key' })), h('label', { class: 'pick' }, authKeys, h('span', { text: 'Access keys' })))),
    apiBox, keysBox);
  const sync = () => {
    const pick = radios.find((r) => r.checked);
    bedrockBox.hidden = !pick || !pick.value.startsWith('bedrock');
    apiBox.hidden = !authApi.checked;
    keysBox.hidden = authApi.checked;
  };
  [...radios, authApi, authKeys].forEach((r) => r.addEventListener('change', () => { sync(); result.replaceChildren(); }));
  sync();
  const save = Btn('Save', { type: 'submit' });
  const test = Btn('Test connection', { kind: 'secondary' });
  const form = h('form', { class: 'form', novalidate: true },
    h('p', { class: 'hint', text: 'This model plans, judges and writes every run. Web search always uses DeepSeek’s Search API.' }),
    slot,
    h('div', { class: 'radios' }, models.map((m, i) => h('label', { class: 'radio radio-tall' }, radios[i],
      h('span', null, h('b', { text: m.label }), h('small', { text: m.note }))))),
    bedrockBox, result,
    h('div', { class: 'dialog-actions' }, test, save));
  async function persist() {
    const pick = radios.find((r) => r.checked);
    if (!pick) throw new ApiError(422, 'validation', 'Choose a model.', 'provider');
    let body;
    if (pick.value.startsWith('bedrock')) {
      const bed = { region: region.input.value.trim(), model: model.input.value.trim() };
      if (authApi.checked) { if (apiKey.input.value.trim()) bed.api_key = apiKey.input.value.trim(); }
      else {
        if (akid.input.value.trim()) bed.access_key_id = akid.input.value.trim();
        if (secret.input.value.trim()) bed.secret_access_key = secret.input.value.trim();
        if (session.input.value.trim()) bed.session_token = session.input.value.trim();
      }
      body = { provider: 'bedrock', bedrock: bed };
    } else body = { provider: 'deepseek', model: pick.value.split(':')[1] };
    const r = await api('PUT', '/api/settings/ai', body);
    S.me.ai = r;
    [apiKey, akid, secret, session].forEach((f) => { f.input.value = ''; });
    document.querySelectorAll('.model-chip-label').forEach((x) => { x.textContent = modelLabel(r); });
    return r;
  }
  const fail = (err) => { if (err.field) err.field = err.field.split('.').pop(); showError(form, err, slot); };
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    busy(save, async () => {
      try { await persist(); clearErrors(form); dlg.close(); toast(`Runs now use ${modelLabel()}.`); } catch (err) { fail(err); }
    });
  });
  test.addEventListener('click', () => busy(test, async () => {
    result.replaceChildren();
    try {
      await persist();
      clearErrors(form);
      const r = await api('POST', '/api/settings/ai/test', {});
      result.replaceChildren(h('p', { class: r.ok ? 'test-ok' : 'form-error' }, icon(r.ok ? 'verified' : 'alert'), h('span', { text: r.message || (r.ok ? 'Connected.' : 'That didn’t work.') })));
    } catch (err) { fail(err); }
  }));
  const dlg = openDialog({ cls: 'modal modal-sm', title: 'AI model', body: form });
}

const CONN_ICON = { slack: 'S', microsoft: 'M', confluence: 'C' };
const FROM = { slack: 'From your Slack', microsoft: 'From your Outlook', confluence: 'From your Confluence' };
function ConnectorsSection() {
  const list = h('div', { class: 'conns' }, h('div', { class: 'skeleton skeleton-sm' }));
  const log = h('div', { hidden: true });
  const logBtn = h('button', { type: 'button', class: 'set-link', 'aria-expanded': 'false' }, icon('clock'), h('span', { text: 'Access log' }));
  logBtn.addEventListener('click', async () => {
    const open = log.hidden;
    log.hidden = !open;
    logBtn.setAttribute('aria-expanded', String(open));
    if (!open) return;
    log.replaceChildren(h('p', { class: 'hint', text: 'Loading…' }));
    try {
      const r = await api('GET', '/api/connectors/audit?limit=100');
      const ev = r.events || [];
      log.replaceChildren(ev.length ? h('ol', { class: 'audit' }, ev.map((e) => h('li', { class: `audit-${e.action}` },
        h('div', { class: 'audit-top' }, h('b', { text: `${(e.method || '').toUpperCase()} ${e.action === 'blocked' ? 'blocked' : e.status || ''}`.trim() }), h('span', { text: relTime(e.at) })),
        h('p', { class: 'audit-target', text: e.target }),
        e.note ? h('p', { class: 'hint', text: e.note }) : null)))
        : h('p', { class: 'hint', text: 'Nothing has been read yet. Every request a connector makes will be listed here.' }));
    } catch (err) { log.replaceChildren(h('p', { class: 'form-error' }, icon('alert'), h('span', { text: err.message }))); }
  });
  async function load() {
    try {
      const r = await api('GET', '/api/connectors');
      const conns = new Map((r.connections || []).map((c) => [c.provider, c]));
      list.replaceChildren(...(r.available || []).map((a) => ConnectorCard(a, conns.get(a.provider), load)));
    } catch (err) { list.replaceChildren(h('p', { class: 'form-error' }, icon('alert'), h('span', { text: err.message }))); }
  }
  load();
  return h('section', { class: 'set-section' },
    h('h3', { class: 'set-title', text: 'Connected tools' }),
    h('p', { class: 'hint', text: 'Let prospecting read your own tools for internal opportunities. Access is read-only, and every request is logged.' }),
    list, h('div', { class: 'set-links' }, logBtn), log);
}
function ConnectorCard(a, conn, reload) {
  const head = h('div', { class: 'conn-head' }, h('span', { class: `conn-icon conn-${a.provider}`, 'aria-hidden': 'true', text: CONN_ICON[a.provider] || a.label[0] }),
    h('div', null, h('b', { text: a.label }), h('p', { class: 'hint', text: a.reads })));
  const body = h('div', { class: 'conn-body' });
  const card = h('article', { class: 'conn' + (conn ? ' is-on' : '') }, head, body);
  if (conn) {
    const acct = conn.account || {};
    const badge = conn.enforcement === 'app' ? 'Read-only · enforced by Prospect' : 'Read-only · scopes verified';
    const off = Btn('Disconnect', { kind: 'quiet', small: true });
    off.addEventListener('click', () => busy(off, async () => {
      try { await api('DELETE', `/api/connectors/${a.provider}`, {}); toast(`${a.label} disconnected. Its credentials are deleted.`); reload(); }
      catch (err) { toast(err.message, { error: true }); }
    }));
    add(body, [
      h('p', { class: 'conn-acct' }, icon('verified'), h('span', { text: [acct.name, acct.user].filter(Boolean).join(' · ') || 'Connected' })),
      h('p', { class: 'ro-badge' }, icon('eye'), badge),
      conn.status !== 'ok' ? h('p', { class: 'form-error' }, icon('alert'), h('span', { text: conn.error || (conn.status === 'needs_reconnect' ? 'This connection needs to be reconnected.' : 'This connection has a problem.') })) : null,
      h('div', { class: 'conn-actions' }, h('span', { class: 'hint', text: conn.last_used_at ? `Last read ${relTime(conn.last_used_at)}` : `Connected ${relTime(conn.connected_at)}` }), off)]);
    return card;
  }
  if (a.oauth) {
    const go2 = Btn(`Connect ${a.label}`, { kind: 'secondary', small: true });
    go2.addEventListener('click', () => busy(go2, async () => {
      try { const r = await api('POST', `/api/connectors/${a.provider}/start`, {}); if (r && safeHref(new URL(r.url, location.href).href)) location.href = r.url; }
      catch (err) { toast(err.message, { error: true }); }
    }));
    body.append(h('div', { class: 'conn-actions' }, h('span', { class: 'hint', text: 'You’ll sign in and approve read-only access.' }), go2));
  } else if (a.token) {
    const slot = h('div');
    const fields = a.provider === 'confluence'
      ? [Field({ name: 'site', label: 'Confluence site', placeholder: 'acme.atlassian.net' }), Field({ name: 'email', label: 'Atlassian account email', type: 'email' }), PasswordField({ name: 'token', label: 'API token', autocomplete: 'off' })]
      : [PasswordField({ name: 'token', label: `${a.label} token`, autocomplete: 'off', hint: a.provider === 'slack' ? 'A user token (xoxp-…) with search:read. Tokens that can write are refused.' : null })];
    const submit = Btn('Connect', { type: 'submit', small: true });
    const form = h('form', { class: 'set-form', hidden: true, novalidate: true }, slot, fields.map((f) => f.el), h('div', { class: 'actions' }, submit));
    const open = Btn('Connect with a token', { kind: 'secondary', small: true });
    open.addEventListener('click', () => { form.hidden = !form.hidden; if (!form.hidden) fields[0].input.focus(); });
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      busy(submit, async () => {
        const body2 = {};
        fields.forEach((f) => { body2[f.input.name] = f.input.value.trim(); });
        if (body2.site) body2.site = withScheme(body2.site);
        try { await api('POST', `/api/connectors/${a.provider}/token`, body2); toast(`${a.label} is connected, read-only.`); reload(); }
        catch (err) { showError(form, err, slot); }
      });
    });
    body.append(h('div', { class: 'conn-actions' }, h('span', { class: 'scopes', text: (a.scopes || []).join(' · ') }), open), form);
  } else {
    body.append(h('p', { class: 'hint conn-admin' }, 'Your administrator can enable this.'));
  }
  return card;
}

/* ------------------------------------------------------------------ dashboard */

const BUSY = 'We’re still busy with something else. Try again when that’s done.'; // one run at a time
function DashboardScreen() {
  const media = Media();
  const board = Board(12), feed = Feed(), meter = Meter();
  const avatar = h('button', { type: 'button', class: 'avatar', 'aria-label': 'Settings and account', 'aria-haspopup': 'dialog' });
  avatar.addEventListener('click', openSettings);
  const modelChip = h('button', { type: 'button', class: 'model-chip', 'aria-haspopup': 'dialog', title: 'AI model' },
    h('span', { class: 'model-dot', 'aria-hidden': 'true' }), h('span', { class: 'sr-only', text: 'AI model: ' }), h('span', { class: 'model-chip-label', text: modelLabel() }), icon('chevron'));
  modelChip.addEventListener('click', openModelPanel);
  const eyebrow = h('p', { class: 'eyebrow' });
  const title = h('h1', { class: 'display', tabindex: '-1' });
  const summary = h('p', { class: 'hero-summary' });
  const refreshBtn = Btn(T('Prospect again', 'Look again'), { kind: 'glass', icon: 'refresh', onClick: refreshNow });
  const heroInner = h('div', { class: 'hero-inner wrap' }, eyebrow, title, summary, h('div', { class: 'hero-actions' }, refreshBtn));
  const stageTitle = h('h1', { class: 'stage-title', tabindex: '-1' });
  const stage = h('div', { class: 'hero-stage' }, h('p', { class: 'eyebrow', text: T('Prospecting', 'Searching now') }), board.el, stageTitle, feed.el, meter.el,
    h('p', { class: 'stage-foot', text: T('This usually takes a minute or two. You can close this tab; we’ll keep going.', 'This usually takes a minute or two. You can close this tab: your page will be here when you sign in again.') }));
  const credit = h('a', { class: 'credit', target: '_blank', rel: 'noopener noreferrer', hidden: true });
  const hero = h('header', { class: 'hero on-dark' }, media.el, h('div', { class: 'appbar wrap' }, Wordmark(), h('div', { class: 'appbar-actions' }, SHOW_MODEL_PICKER ? modelChip : null, avatar)), heroInner, stage, credit);

  const viewAll = h('button', { type: 'button', 'aria-pressed': 'true', on: { click: () => setView('all') } }, 'For you', h('span', { class: 'count' }));
  const viewSaved = h('button', { type: 'button', 'aria-pressed': 'false', on: { click: () => setView('saved') } }, 'Saved', h('span', { class: 'count' }));
  const steerId = uid('steer');
  const steerBtn = Btn('Steer', { kind: 'quiet', icon: 'steer', small: true, attrs: { 'aria-expanded': 'false', 'aria-controls': steerId }, onClick: () => toggleSteer() });
  const toolbar = h('div', { class: 'toolbar' }, h('div', { class: 'views', role: 'group', 'aria-label': T('Which opportunities', 'Which finds') }, viewAll, viewSaved), h('div', { class: 'toolbar-actions' }, steerBtn));
  const chips = h('div', { class: 'chips', role: 'group', 'aria-label': 'Filter by kind' });
  const refreshSlot = h('div');
  const steerSlot = h('div', { id: steerId });
  const stateSlot = h('div');
  const list = h('div', { class: 'list' });
  const thinSlot = h('div'), leftSlot = h('div');
  const foot = h('footer', { class: 'foot wrap' },
    h('p', { text: isMe() ? 'Prospect points you to public sources; it doesn’t give financial, legal, tax, medical or immigration advice. “Page checked” means we read the page and it says it’s open, not that we know who runs it. We try to leave out anything that charges you to apply. If a page asks for money up front, close it.' : SHOW_CONNECTORS ? 'Prospect researches public sources and the tools you connect, read-only. Every finding links to its source; check the details there before you act.' : 'Prospect researches public sources. Every finding links to its source; check the details there before you act.' }),
    h('p', null, h('button', { type: 'button', text: 'Settings', on: { click: openSettings } }), ' · ', h('button', { type: 'button', text: 'Sign out', on: { click: signOut } })));
  const tabsEl = h('div', { class: 'tabs', role: 'tablist', 'aria-label': 'Sections' });
  const oppEl = h('div', { role: 'tabpanel', 'aria-labelledby': 'tab-opportunities' }, toolbar, chips, steerSlot, leftSlot, stateSlot, list, thinSlot);
  const intelEl = h('div', { role: 'tabpanel', hidden: true });
  const sheet = h('main', { class: 'sheet', id: 'main' }, h('div', { class: 'wrap' }, tabsEl, refreshSlot, oppEl, intelEl));
  tabsEl.addEventListener('keydown', (e) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
    const tabs = [...tabsEl.children];
    let i = tabs.indexOf(doc.activeElement);
    if (i < 0) return;
    i = e.key === 'Home' ? 0 : e.key === 'End' ? tabs.length - 1 : (i + (e.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length;
    e.preventDefault();
    tabs[i].focus();
    tabs[i].click();
  });
  const el = h('div', { class: 'dash' }, hero, sheet, foot);

  let phase = null, finishing = false, refreshBar = null, refreshMeter = null, refreshMsg = null, refreshLabel = null, steerOpen = false;

  const viewItems = () => (S.view === 'saved' ? S.saved : S.items);
  function computePhase() {
    if (S.items.length) return 'ready';
    const run = S.me.run;
    if (run && run.kind === 'discover') return 'loading';
    const last = S.me.last_run;
    if (last && last.kind === 'discover' && last.status === 'failed') return 'failed';
    // A guide run that ends after a failed first search would otherwise hide the failure.
    if (isMe() && !S.lastRefresh) return 'failed';
    return 'empty';
  }

  function renderHero() {
    const theme = S.me.theme || {};
    avatar.textContent = initials(S.me.user);
    media.set(photoUrl(theme));
    const href = safeHref(theme.source_url);
    credit.hidden = !theme.credit || !photoUrl(theme);
    credit.replaceChildren(h('span', { text: theme.credit || '' }));
    if (href) credit.setAttribute('href', href); else credit.removeAttribute('href');
    hero.classList.toggle('is-stage', phase === 'loading');
    el.classList.toggle('is-loading', phase === 'loading');
    if (phase === 'loading') {
      stageTitle.textContent = T(`Prospecting for ${bizName()}.`, `Looking for what’s open to you, ${firstName()}.`);
      const run = S.me.run;
      if (!finishing) { feed.update(run); meter.update(run && run.progress ? run.progress.percent : 0); }
      return;
    }
    eyebrow.textContent = isMe() ? theme.label || 'Your page' : (S.me.profile && S.me.profile.industry) || theme.label || 'Your business';
    title.textContent = T(bizName(), `Your finds, ${firstName()}`);
    summary.replaceChildren(...summaryParts());
    const running = S.me.run && S.me.run.kind === 'discover';
    setLabel(refreshBtn, running ? T('Prospecting…', 'Looking…') : phase === 'failed' ? 'Try again' : T('Prospect again', 'Look again'));
    refreshBtn.disabled = !!running;
  }
  function summaryParts() {
    const n = S.items.length;
    const out = [];
    const sep = () => out.push(' · ');
    if (n) {
      out.push(h('b', { text: isMe() ? plural(n, 'find', 'finds') : plural(n, 'opportunity', 'opportunities') }), T(' for your business', ' for you'));
      const fresh = S.items.filter((i) => i.is_new).length;
      if (fresh && fresh < n) { sep(); out.push(h('b', { text: `${fresh} new` })); }
    } else out.push(phase === 'failed' ? 'Your first search didn’t finish' : isMe() && fewerNow() ? 'No finds left' : 'Nothing to show just yet');
    if (S.lastRefresh && !(isMe() && phase === 'failed')) { sep(); out.push(`${T('refreshed', 'updated')} ${relTime(S.lastRefresh)}`); }
    if (S.nextRefresh) { sep(); out.push(T(`next refresh ${relTime(S.nextRefresh)}`, `we ${nextLook(S.nextRefresh)}`)); }
    else if (S.me.settings && S.me.settings.frequency === 'off') { sep(); out.push(T('refreshes when you ask', 'we look again when you ask')); }
    return out;
  }

  function renderTabs() {
    const intel = S.me.intel || {};
    const avail = isMe() ? [['opportunities', 'Finds', S.items.length], ...GUIDE_TABS.map(([id, label, n]) => [id, label, n(S.me.guide || {})])]
      : [['opportunities', 'Opportunities', S.items.length], ...INTEL_TABS.map(([id, label, n]) => [id, label, n(intel)])];
    if (!avail.some(([id]) => id === S.tab)) {
      // An old link to a tab that's gone (or empty) lands on the opportunities.
      if (S.tab !== 'opportunities' && new URLSearchParams(location.search).has('tab')) history.replaceState(null, '', '/');
      S.tab = 'opportunities';
    }
    tabsEl.replaceChildren(...avail.map(([id, label, n]) => {
      const sel = S.tab === id;
      return h('button', { type: 'button', role: 'tab', class: 'tab', id: 'tab-' + id, 'aria-selected': String(sel), tabindex: sel ? '0' : '-1', on: { click: () => setTab(id) } },
        label, id === 'opportunities' || n ? h('span', { class: 'count', text: String(n) }) : null);
    }));
    tabsEl.hidden = false;
    const cur = tabsEl.querySelector('[aria-selected="true"]');
    if (cur) requestAnimationFrame(() => { tabsEl.scrollLeft = Math.max(0, cur.offsetLeft - (tabsEl.clientWidth - cur.offsetWidth) / 2); });
  }
  function setTab(id) {
    if (S.tab === id) return;
    S.tab = id;
    if (id !== 'opportunities') S.view = 'all';
    history.pushState(null, '', id === 'opportunities' ? '/' : `/?tab=${encodeURIComponent(id)}`);
    renderSheet();
    const t = $('#tab-' + id, tabsEl);
    if (t) t.focus({ preventScroll: true });
  }
  const turning = (e, fn) => (e ? busy(e.currentTarget, fn) : fn());
  async function refreshIntelligence() {
    try {
      const r = await api('POST', '/api/intel/refresh', {});
      S.me.run = r.run;
      startPolling();
      render();
      toast('Researching your business again. The tabs update when it’s done.');
    } catch (err) { toast(err.message, { error: true }); }
  }
  const refreshGuide = (e) => turning(e, async () => {
    try {
      const r = await api('POST', '/api/guide/refresh', {});
      S.me.run = r.run;
      startPolling();
      render();
      if (S.me.guide) toast('Checking your guide again. It updates here when it’s done.');
    } catch (err) { toast(err.message, { error: true }); }
  });
  function renderIntel() {
    if (isMe()) {
      const g = S.me.guide || {};
      const btn = Btn(S.me.run && S.me.run.kind === 'guide' ? 'Refreshing…' : 'Refresh guide', { kind: 'secondary', small: true, icon: 'refresh', onClick: refreshGuide });
      btn.disabled = !!S.me.run;
      btn.hidden = !S.me.guide;
      const tab = GUIDE_TABS.find(([id]) => id === S.tab);
      const about = { people: isFounder() ? 'Funds, programmes, mentors and first customers who are there all year.' : 'Offices, groups and services you can go back to.', claims: 'Open all year, unless it says otherwise.', dates: 'What opens, closes or falls due, soonest first.' }[S.tab];
      intelEl.setAttribute('aria-labelledby', 'tab-' + S.tab);
      intelEl.replaceChildren(h('div', { class: 'intel-head' }, h('div', null, h('h2', { class: 'h2', text: tab[1] }), h('p', { class: 'hint' }, about, S.me.guide ? ` Checked ${relTime(g.updated_at)}.` : null,
        S.tab === 'people' && (g.people || []).length > 2 ? h('span', { class: 'on-phone', text: ' Start with the ones marked Now.' }) : null)), btn), GuidePanel(S.tab, refreshGuide));
      return;
    }
    const intel = S.me.intel || {};
    const busyRun = !!S.me.run;
    const btn = Btn(S.me.run && S.me.run.kind === 'research' ? 'Researching…' : 'Refresh intelligence', { kind: 'secondary', small: true, icon: 'refresh', onClick: refreshIntelligence });
    btn.disabled = busyRun;
    const tab = INTEL_TABS.find(([id]) => id === S.tab);
    const meta = [intel.updated_at ? `Researched ${relTime(intel.updated_at)}` : '', intel.confidence ? `${Math.round(intel.confidence * 100)}% confidence` : ''].filter(Boolean).join(' · ');
    intelEl.setAttribute('aria-labelledby', 'tab-' + S.tab);
    intelEl.replaceChildren(h('div', { class: 'intel-head' }, h('div', null, h('h2', { class: 'h2', text: tab ? tab[1] : '' }), meta ? h('p', { class: 'hint', text: meta }) : null), btn),
      IntelPanel(S.tab));
  }
  function renderSheet(animate) {
    renderTabs();
    retitle();
    const intelTab = S.tab !== 'opportunities';
    oppEl.hidden = intelTab;
    intelEl.hidden = !intelTab;
    if (intelTab) { renderIntel(); return; }
    const ready = phase === 'ready';
    toolbar.hidden = chips.hidden = !ready;
    viewAll.setAttribute('aria-pressed', String(S.view === 'all'));
    viewSaved.setAttribute('aria-pressed', String(S.view === 'saved'));
    viewAll.lastChild.textContent = String(S.items.length);
    viewSaved.lastChild.textContent = String(S.saved.length);
    if (!ready) {
      list.replaceChildren();
      steerSlot.replaceChildren();
      steerOpen = false;
      stateSlot.replaceChildren(phase === 'loading' ? '' : phase === 'failed' ? FailedState() : EmptyState());
      if (phase === 'empty') renderFootnotes(); else { thinSlot.replaceChildren(); leftSlot.replaceChildren(); }
      return;
    }
    renderChips();
    renderList(animate);
  }
  function renderChips() {
    const items = viewItems();
    const counts = new Map();
    for (const it of items) counts.set(it.category, (counts.get(it.category) || 0) + 1);
    if (S.category !== 'all' && !counts.has(S.category)) S.category = 'all';
    const types = allTypes().filter((t) => counts.has(t.id));
    const chip = (id, label, n, full) => h('button', { type: 'button', class: 'chip', title: full, 'aria-label': `${full || label}, ${n}`, 'aria-pressed': String(S.category === id), on: { click: () => setCategory(id) } },
      label, h('span', { class: 'count', 'aria-hidden': 'true', text: String(n) }));
    chips.replaceChildren(chip('all', 'All', items.length), ...types.map((t) => chip(t.id, t.short || t.label.split(/ & |, /)[0], counts.get(t.id), t.label)));
    chips.hidden = types.length < 2;
  }
  function renderList(animate) {
    const items = viewItems().filter((it) => S.category === 'all' || it.category === S.category);
    if (S.view === 'saved' && !items.length) {
      stateSlot.replaceChildren(h('div', { class: 'state' }, h('div', { class: 'state-icon' }, icon('bookmark')),
        h('h2', { class: 'h2', text: 'Nothing saved yet' }),
        h('p', { text: T('Tap the bookmark on anything you want to come back to. Saved opportunities stay here until you remove them.', 'Tap the bookmark on anything you want to come back to. It stays here until you remove it.') })));
    } else stateSlot.replaceChildren();
    const feature = S.view === 'all' && S.category === 'all' && items.length >= 3;
    const showNew = S.items.some((i) => i.is_new) && S.items.some((i) => !i.is_new);
    list.replaceChildren(...items.map((it, i) => {
      const c = Card(it, { feature: feature && i === 0, showNew });
      if (animate) { c.classList.add('is-entering'); c.style.setProperty('--d', `${Math.min(i, 9) * 60}ms`); }
      return c;
    }));
    renderFootnotes();
  }
  function renderFootnotes() {
    leftSlot.replaceChildren((S.view === 'all' && S.category === 'all' && LeftOut()) || '');
    thinSlot.replaceChildren(isMe() && S.view === 'all' && S.category === 'all' && S.items.length && S.items.length < 4 && !fewerNow()
      ? h('p', { class: 'thin' }, S.items.length === 1 ? 'This is the one open right now that fits you well. We’d rather show you that than pad the page. ' : 'These are the ones open right now that fit you well. We’d rather show you a few good ones than pad the page. ', h('button', { type: 'button', class: 'link', text: 'Widen what we look for', on: { click: () => openProfileEditor() } })) : '');
  }
  // Drawing again replaces cards, chips and tabs, and with them whatever had focus. The same control on the new page gets
  // it; without one, the card in its place, the open tab or the title.
  function keepFocus(draw) {
    const was = el.contains(doc.activeElement) ? doc.activeElement : null;
    if (!was) return draw();
    const card = was.closest('[data-id]'), at = [...list.children].indexOf(card), box = was.getBoundingClientRect();
    const key = (n) => n.id || [(n.closest('[data-id]') || n).dataset.id, n.dataset.action || n.className + n.getAttribute('href') + (n.getAttribute('aria-label') || n.textContent)].join('|');
    const sought = key(was), shows = (n) => n.isConnected && !n.disabled && n.getClientRects().length > 0;
    const keys = was.matches(':focus-visible'); // with a mouse or a finger the page never moves
    draw();
    if (el.contains(doc.activeElement) && shows(doc.activeElement)) return;
    const next = [...el.querySelectorAll('a, button, input')].find((n) => key(n) === sought && shows(n))
      || (phase === 'loading' ? stageTitle : hero.contains(was) ? title : (card && list.children.length && $('.card-title a', list.children[Math.min(at, list.children.length - 1)])) || $('[aria-selected="true"]', tabsEl));
    next.focus({ preventScroll: !keys || box.bottom < 0 || box.top > innerHeight }); // still in view if it was
  }
  function transition(fn) {
    if (!doc.startViewTransition || reduced.matches) return keepFocus(fn);
    doc.startViewTransition(() => keepFocus(fn));
  }

  function renderRefresh() {
    const run = S.me.run;
    const show = phase !== 'loading' && run;
    if (!show) { refreshSlot.replaceChildren(); refreshBar = null; return; }
    if (!refreshBar) {
      refreshMeter = Meter();
      refreshMsg = h('span', { class: 'refresh-msg' });
      refreshLabel = h('b');
      refreshBar = h('div', { class: 'refresh-bar' },
        h('div', { class: 'refresh-row' }, h('span', { class: 'spinner', 'aria-hidden': 'true' }), refreshLabel, refreshMsg), refreshMeter.bar);
      refreshSlot.replaceChildren(refreshBar);
    }
    refreshLabel.textContent = run.kind === 'theme' ? 'New photo' : run.kind === 'research' ? 'Researching' : run.kind === 'guide' ? 'Your guide' : T('Prospecting', 'Looking');
    refreshMsg.textContent = (run.progress && run.progress.message) || 'Getting started';
    refreshMeter.update(run.progress ? run.progress.percent : 0);
  }

  function render(animate) {
    const was = phase;
    phase = computePhase();
    if (phase === 'loading' && was !== 'loading') board.cycle(searchWords(), { every: 2400 });
    if (phase !== 'loading') board.pause();
    keepFocus(() => { renderHero(); renderSheet(animate || (was === 'loading' && phase === 'ready')); });
    renderRefresh();
  }

  async function finishLoading(run) {
    finishing = true;
    const n = S.items.length;
    board.pause();
    board.show(`${n} FOUND`);
    feed.update(run, T(`Found ${plural(n, 'opportunity', 'opportunities')} for you`, 'Your page is ready'));
    meter.update(100);
    announce(T(`Found ${plural(n, 'opportunity', 'opportunities')}.`, `${plural(n, 'find', 'finds')} for you. Your page is ready.`));
    await wait(reduced.matches ? 0 : 1700);
    finishing = false;
    if (!screen || screen.el !== el) return;
    render(true);
    title.focus({ preventScroll: true });
    if (!isMe() || !phone.matches) return;
    await wait(reduced.matches ? 0 : 1000); // the photo has drawn in by then
    const first = $('.card-title', list);
    if (first && !scrollY && S.tab === 'opportunities' && !doc.querySelector('dialog[open]')) first.scrollIntoView({ block: 'nearest', behavior: reduced.matches ? 'auto' : 'smooth' });
  }

  function update(reason, run) {
    if (finishing) return;
    if (reason === 'progress') {
      if (phase === 'loading') { feed.update(S.me.run); meter.update(S.me.run && S.me.run.progress ? S.me.run.progress.percent : 0); }
      if (computePhase() !== phase) render(); else { renderRefresh(); if (phase === 'ready') renderHero(); }
      return;
    }
    if (reason === 'theme') { renderHero(); return; }
    if (reason === 'route') { render(); return; }
    if (reason === 'run-ended' && run) {
      if (run.kind === 'research') {
        render();
        toast(run.status === 'failed' ? run.error || 'We couldn’t refresh your intelligence this time.' : 'Intelligence updated from the latest public sources.', { error: run.status === 'failed' });
        return;
      }
      if (run.kind === 'guide') {
        render();
        const failed = run.status === 'failed';
        if (S.me.guide) toast(failed ? 'We couldn’t refresh your guide this time. What you had is still here.' : 'Your guide is up to date.', { error: failed });
        else announce('We couldn’t build your guide this time.');
        return;
      }
      if (phase === 'loading' && S.items.length) { finishLoading(run); return; }
      const was = phase;
      render();
      if (isMe() && was === 'loading' && phase !== 'loading') announce(phase === 'failed' ? 'This search didn’t finish.' : 'Nothing worth your time this round.');
      if (was === 'ready' && run.kind === 'discover') {
        if (run.status === 'failed') toast(run.error || T('That refresh didn’t finish.', 'This search didn’t finish.'), { error: true, action: 'Try again', onAction: refreshNow });
        else if (run.summary) {
          const k = run.summary.new || 0;
          toast(k ? `${T(plural(k, 'new opportunity', 'new opportunities'), plural(k, 'new find', 'new finds'))} added to the top.` : 'You’re up to date. Nothing new since last time.');
        }
      } else if (run.kind === 'theme' && run.status === 'failed') toast(run.error || 'We couldn’t find a new photo this time.', { error: true });
      return;
    }
    render();
  }

  function setView(v) {
    if (S.view === v) return;
    history.pushState(null, '', v === 'saved' ? '/saved' : '/');
    S.tab = 'opportunities';
    S.view = v;
    S.category = 'all';
    transition(() => { renderSheet(); });
  }
  function setCategory(id) {
    S.category = id;
    const base = S.view === 'saved' ? '/saved' : '/';
    history.pushState(null, '', id === 'all' ? base : `${base}?category=${encodeURIComponent(id)}`);
    transition(() => { renderChips(); renderList(); });
  }

  function refreshNow(e) {
    return turning(e, async () => {
      try {
        const r = await api('POST', '/api/runs', { kind: 'discover' });
        S.me.run = r.run;
        startPolling();
        render();
        if (r.run.kind === 'discover') announce(T('Prospecting for new opportunities.', 'Looking for new finds.')); else toast(BUSY);
      } catch (err) { toast(err.message, { error: true }); }
    });
  }

  /* --- card actions: optimistic, rolled back on error --- */
  function patch(id, fields) {
    for (const arr of [S.items, S.saved]) { const it = arr.find((x) => x.id === id); if (it) Object.assign(it, fields); }
  }
  function syncSaved(item) {
    const i = S.saved.findIndex((x) => x.id === item.id);
    if (item.status === 'saved' && i < 0) S.saved.unshift({ ...item });
    if (item.status !== 'saved' && i >= 0) S.saved.splice(i, 1);
  }
  function redraw() {
    keepFocus(() => { renderChips(); renderList(); renderSheetCounts(); renderHero(); });
  }
  async function toggleSave(item) {
    const prev = item.status;
    const next = prev === 'saved' ? 'active' : 'saved';
    patch(item.id, { status: next });
    syncSaved({ ...item, status: next });
    redraw();
    try {
      const r = await api('POST', `/api/opportunities/${item.id}/save`, { saved: next === 'saved' });
      if (r && r.item) patch(item.id, { status: r.item.status });
    } catch (err) {
      patch(item.id, { status: prev });
      syncSaved({ ...item, status: prev });
      redraw();
      toast(err.message, { error: true });
    }
  }
  async function vote(item, v) {
    const prev = item.vote || 0;
    const next = prev === v ? 0 : v;
    patch(item.id, { vote: next });
    redraw();
    try { await api('POST', `/api/opportunities/${item.id}/vote`, { vote: next }); }
    catch (err) { patch(item.id, { vote: prev }); redraw(); toast(err.message, { error: true }); }
  }
  function dismiss(item, keys) {
    const at = [...list.children].findIndex((c) => c.dataset.id === String(item.id));
    const where = { items: S.items.findIndex((x) => x.id === item.id), saved: S.saved.findIndex((x) => x.id === item.id) };
    if (where.items >= 0) S.items.splice(where.items, 1);
    if (where.saved >= 0) S.saved.splice(where.saved, 1);
    S.gone.add(pageKey(item.url));
    const restoreLocal = (it) => {
      S.gone.delete(pageKey(item.url));
      if (where.items >= 0 && !S.items.some((x) => x.id === it.id)) S.items.splice(Math.min(where.items, S.items.length), 0, it);
      if (where.saved >= 0 && !S.saved.some((x) => x.id === it.id)) S.saved.splice(Math.min(where.saved, S.saved.length), 0, { ...it });
    };
    const req = api('POST', `/api/opportunities/${item.id}/dismiss`, {});
    const next = keys && (() => $('.card-title a', list.children[Math.min(at, list.children.length - 1)] || list) || $('[aria-selected="true"]', tabsEl));
    const undo = async (e) => {
      try {
        await req.catch(() => {});
        const r = await api('POST', `/api/opportunities/${item.id}/restore`, where.saved >= 0 ? { saved: true } : {});
        restoreLocal(r.item || item);
        transition(() => {
          render();
          const back = list.querySelector(`[data-id="${item.id}"] [data-action="save"]`);
          if (back) back.focus({ preventScroll: e.detail > 0 });
        });
      } catch (err) { toast(err.message, { error: true, ...(err.status !== 404 && { action: 'Undo', onAction: undo, next }) }); } // there is no other way back
    };
    const t = toast('Removed. We’ll show fewer like this.', { action: 'Undo', onAction: undo, next });
    transition(() => { if (computePhase() !== phase) render(); else redraw(); }); // Undo has the focus by now, if it gets it
    req.catch((err) => { t.close(); restoreLocal(item); render(); toast(err.message, { error: true }); });
  }
  function renderSheetCounts() {
    renderTabs();
    viewAll.lastChild.textContent = String(S.items.length);
    viewSaved.lastChild.textContent = String(S.saved.length);
  }

  function Card(item, { feature, showNew }) {
    const saved = item.status === 'saved';
    const tid = `op-${item.id}`;
    const dl = deadlineInfo(item.deadline);
    const titleKids = [item.title, icon('out')];
    const iconBtn = (action, ic, label, pressed, fn) => {
      const b = h('button', { type: 'button', class: 'icon-btn', 'data-action': action, 'aria-label': `${label}: ${item.title}`, 'data-tip': label, 'aria-pressed': pressed == null ? null : String(pressed) }, icon(ic));
      b.addEventListener('click', fn);
      return b;
    };
    const siteIcon = () => {
      const name = item.site_name || item.organization || hostOf(item.url) || '?';
      const mono = h('span', { class: 'mono', 'aria-hidden': 'true', text: name.trim()[0] ? name.trim()[0].toUpperCase() : '?' });
      let hue = 0;
      for (const ch of name) hue = (hue * 31 + ch.charCodeAt(0)) % 360;
      mono.style.setProperty('--h', String(hue));
      if (!/^https:\/\//i.test(item.site_icon || '')) return mono;
      const img = h('img', { class: 'site-icon', alt: '', width: '18', height: '18', loading: 'lazy', referrerpolicy: 'no-referrer' });
      img.addEventListener('error', () => img.replaceWith(mono), { once: true });
      img.src = item.site_icon;
      return img;
    };
    // For a person, a page we couldn't check gets a warning instead of praise.
    const unread = isMe() && !item.verified;
    const fit = unread ? 0 : item.score >= 85 ? 3 : item.score >= 70 ? 2 : 0;
    const by = item.organization || item.site_name;
    const closed = isMe() && dl && dl.closed;
    const el = h('article', { class: 'card' + (feature ? ' is-feature' : ''), 'aria-labelledby': tid, 'data-id': String(item.id) },
      h('div', { class: 'card-top' },
        h('span', { class: 'card-cat', text: typeLabel(item.category) }),
        FROM[item.source] ? h('span', { class: 'badge badge-src' }, h('i', { class: `src-dot src-${item.source}`, 'aria-hidden': 'true' }), FROM[item.source]) : null,
        feature && !closed && item.score >= 80 ? h('span', { class: 'badge badge-quiet', text: 'Top pick' }) : null,
        showNew && item.is_new ? h('span', { class: 'badge', text: 'New' }) : null,
        h('div', { class: 'card-actions' },
          iconBtn('save', 'bookmark', saved ? 'Saved' : 'Save', saved, () => toggleSave(item)),
          iconBtn('dismiss', 'x', 'Not for me', null, (e) => dismiss(item, !e.detail)))),
      h('div', { class: 'card-body' },
        h('div', { class: 'card-main' },
          h('h3', { class: 'card-title', id: tid }, outLink(item.url, titleKids)),
          by ? h('p', { class: 'card-org' }, siteIcon(), isMe() ? h('span', { class: 'card-by' }, h('span', { text: by }), h('small', { text: hostOf(item.url) })) : h('span', { text: by })) : null,
          item.summary ? h('p', { class: 'card-summary', text: item.summary }) : null),
        h('div', { class: 'card-aside' },
          item.why ? h('p', { class: 'card-why' }, h('span', { class: 'sr-only', text: 'Why it fits you: ' }), item.why) : null,
          item.action ? h('p', { class: 'card-next' }, h('span', { class: 'card-next-label', text: 'Next step' }), h('span', { text: item.action })) : null)),
      h('div', { class: 'facts' },
        h('span', { class: 'fact' + (dl && dl.level ? ' is-' + dl.level : ''), title: dl ? dl.date : null }, icon(dl ? 'clock' : 'calendar'),
          h('span', { text: dl ? dl.text : 'No deadline listed' })),
        item.value ? h('span', { class: 'fact' }, icon('value'), h('span', { text: item.value })) : null,
        item.location ? h('span', { class: 'fact' }, icon('pin'), h('span', { text: item.location })) : null),
      h('div', { class: 'card-foot' },
        isMe() && item.official ? h('span', { class: 'signal signal-verified' }, icon('verified'), 'Official site') : null,
        unread && !(item.official && closed) ? h('span', { class: 'signal signal-unread' }, icon('alert'), h('span', { text: item.official ? 'We couldn’t confirm it’s still open, so check first.' : 'We haven’t read this page. Check who runs it before you give any details.' })) : null,
        item.verified ? h('span', { class: 'signal signal-verified', title: 'We read the page and confirmed it’s open.' }, icon(T('verified', 'check')), T('Verified', 'Page checked')) : null,
        fit ? h('span', { class: 'signal' }, h('span', { class: 'fit', 'aria-hidden': 'true' }, [1, 2, 3].map((k) => h('i', { class: k <= fit ? 'on' : '' }))),
          fit === 3 ? 'Strong fit' : 'Good fit') : null,
        h('div', { class: 'votes', role: 'group', 'aria-label': T('Rate this suggestion', 'Rate this find') },
          iconBtn('up', 'up', 'More like this', item.vote === 1, () => vote(item, 1)),
          iconBtn('down', 'down', 'Less like this', item.vote === -1, () => vote(item, -1))),
        isMe() ? h('div', { class: 'card-do' }, OpenPage(item.url, item.title), closed ? null : AgentButton(item)) : AgentButton(item)));
    if (doc.startViewTransition) el.style.setProperty('view-transition-name', tid);
    return el;
  }

  // Fewer finds are here than the last search left: they removed some, or some have closed since. After another kind of run
  // only this visit can tell.
  const fewerNow = () => { const last = S.me.last_run || {}; return last.kind === 'discover' && last.summary ? last.summary.total > S.items.length : S.gone.size > 0; };
  // Of the two lists that don't depend on deadlines, the ones with something in them.
  const steady = () => (isMe() ? GUIDE_TABS.slice(0, 2).filter(([, , n]) => n(S.me.guide || {})).map(([id, label]) => [id, `“${label}”`]) : []);
  function EmptyState() {
    const tabs = steady().map(([, label]) => label), cleared = isMe() && fewerNow();
    const start = !tabs.length ? '' : tabs.length > 1 ? ` Your ${tabs.join(' and ')} tabs don’t depend on deadlines, so start there.` : ` Your ${tabs[0]} tab doesn’t depend on deadlines, so start there.`;
    return h('div', { class: 'state' }, h('div', { class: 'state-icon' }, icon('search')),
      h('h2', { class: 'h2', text: cleared ? (S.gone.size ? 'You’ve removed all your finds' : 'No finds left on your page') : T('Nothing worth acting on this round', 'Nothing worth your time this round') }),
      h('p', { text: cleared ? `${S.gone.size ? 'We’ll show fewer like them.' : 'You’ve removed the ones we found, or they’ve closed since.'} Look again now, or change what you’re looking for first.${start}`
        : T('We searched widely, but nothing open right now fits your business well enough to show. Broadening your focus areas usually helps.', `We searched widely, but nothing open right now fits you well enough to show. Widening what you’re looking for usually helps.${start}`) }),
      h('div', { class: 'state-actions' }, Btn('Edit your profile', { kind: 'secondary', icon: 'pencil', onClick: () => openProfileEditor() }), Btn(T('Search again', 'Look again'), { icon: 'refresh', onClick: refreshNow })));
  }
  function FailedState() {
    const last = S.me.last_run || {}, [tab] = steady();
    return h('div', { class: 'state is-error', role: T('alert', null) }, h('div', { class: 'state-icon' }, icon('alert')),
      h('h2', { class: 'h2', text: 'This search didn’t finish' }),
      h('p', { text: (last.kind === 'discover' && last.error) || T('Something went wrong on our side. Your business profile is saved, so trying again is quick.', 'Something went wrong on our side. Your profile is saved, so trying again is quick.') }),
      tab ? h('p', null, 'Your guide is ready, though. Start with ', h('button', { type: 'button', class: 'link', text: tab[1], on: { click: () => setTab(tab[0]) } }), '.') : null,
      h('div', { class: 'state-actions' }, Btn('Try again', { icon: 'refresh', onClick: refreshNow })));
  }

  /* --- steering --- */
  function toggleSteer(force) {
    steerOpen = force == null ? !steerOpen : force;
    steerBtn.setAttribute('aria-expanded', String(steerOpen));
    if (!steerOpen) { steerSlot.replaceChildren(); steerBtn.focus(); return; }
    steerSlot.replaceChildren(SteerPanel());
    const inp = steerSlot.querySelector('input[type="text"]');
    if (inp) inp.focus();
  }
  function SteerPanel() {
    const slot = h('div');
    const text = Field({ name: 'text', label: 'What should we look for, or skip?', placeholder: T('e.g. More remote roles, nothing academic', isFounder() ? 'e.g. More grants, fewer competitions' : 'e.g. More bursaries, close to home'), maxlength: 300 });
    text.el.querySelector('label').classList.add('sr-only');
    const refresh = h('input', { type: 'checkbox', name: 'refresh' });
    const addBtn = Btn('Add note', { type: 'submit', small: true });
    const notes = h('ul', { class: 'notes', 'aria-label': 'Your notes' });
    const renderNotes = () => notes.replaceChildren(...(S.notes || []).map((n) => h('li', { class: 'tag' }, h('span', { text: n.text }),
      h('button', { type: 'button', 'aria-label': `Remove note: ${n.text}`, on: { click: () => removeNote(n) } }, icon('x')))));
    async function removeNote(n) {
      const before = S.notes.slice();
      S.notes = S.notes.filter((x) => x.id !== n.id);
      renderNotes();
      (notes.querySelector('button') || addBtn).focus({ preventScroll: true });
      try { await api('DELETE', `/api/steering/${n.id}`, {}); }
      catch (err) { S.notes = before; renderNotes(); toast(err.message, { error: true }); }
    }
    const form = h('form', { class: 'steer', novalidate: true, 'aria-label': T('Steer your results', 'Steer your finds') },
      h('div', { class: 'steer-head' },
        h('div', null, h('h2', { class: 'h3', text: T('Steer your results', 'Steer your finds') }), h('p', { text: `Tell us what to look for or skip. ${T('We use it from the next refresh.', 'We use it the next time we look.')}` })),
        h('button', { type: 'button', class: 'icon-btn', 'aria-label': 'Close', on: { click: () => toggleSteer(false) } }, icon('x'))),
      slot,
      h('div', { class: 'steer-form' }, text.el, addBtn),
      h('label', { class: 'check' }, refresh, T('Refresh my results now', 'Look again now')),
      notes);
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      busy(addBtn, async () => {
        try {
          const r = await api('POST', '/api/steering', { text: text.input.value.trim(), refresh: refresh.checked });
          S.notes = [r.note, ...(S.notes || []).filter((n) => n.id !== r.note.id)];
          renderNotes();
          text.input.value = '';
          clearErrors(form);
          if (r.run) { S.me.run = r.run; startPolling(); render(); toast(T('Got it. Prospecting with your note now.', 'Got it. Looking with your note now.')); }
          else toast(T('Got it. We’ll use that from the next refresh.', 'Got it. We’ll use that the next time we look.'));
        } catch (err) { showError(form, err, slot); }
      });
    });
    if (S.notes) renderNotes();
    else api('GET', '/api/steering').then((r) => { S.notes = r.notes || []; renderNotes(); }).catch(() => {});
    return form;
  }

  render(true);
  if (S.me.run) startPolling();
  return {
    el, update, destroy: board.stop,
    focus: () => (phase === 'loading' ? stageTitle : title),
    title: () => (phase === 'loading' ? $('.eyebrow', stage).textContent : S.view === 'saved' ? 'Saved' : $('[aria-selected="true"]', tabsEl).firstChild.textContent),
  };
}

/* ------------------------------------------------------------------ settings + profile editing */

function openProfileEditor(at) {
  doc.querySelectorAll('dialog.drawer[open]').forEach((d) => d.close());
  let dlg = null;
  const form = (isMe() ? MeForm : ProfileForm)(S.me.profile || {}, {
    submitLabel: 'Save changes',
    note: 'Saving starts a fresh search if anything important changed.',
    groups: at === 'groups',
    onSaved: async (r) => {
      const started = r.run && (!S.me.run || S.me.run.id !== r.run.id);
      const off = isMe() && ((S.me.profile || {}).facts || []).length > 0 && !r.profile.facts;
      Object.assign(S.me, { profile: r.profile, user: r.user });
      if (r.run) { S.me.run = r.run; startPolling(); }
      dlg.close();
      toast(off ? 'Saved. Your ticks are deleted, and so is what they brought in. Anything you saved stays.' : r.search_later ? 'Saved. We’ve looked as often as we can today, so this counts from the next time.' : started ? T('Saved. We’re refreshing your opportunities to match.', 'Saved. We’re looking again with your changes.') : 'Saved.');
      // Ticks change what the page and the guide may show.
      if (isMe()) { try { await refreshMe(); await loadItems(); } catch { if (off) return location.reload(); } } // nothing a tick brought in may stay
      if (screen && screen.update) screen.update('profile');
    },
  });
  if (at === 'groups') setTimeout(() => { const f = form.querySelector('[name=facts_on]'); f.focus({ preventScroll: true }); f.closest('.pf-section').scrollIntoView({ block: 'start' }); }, 60);
  const was = filledIn(form);
  dlg = openDialog({ cls: 'modal', title: T('Business profile', 'Your profile'), body: form, changed: () => filledIn(form) !== was });
}

function openSettings() {
  const me = S.me, M = S.meta;
  const flag = () => h('span', { class: 'saved-flag', 'aria-live': 'polite' });
  const flash = (f) => { f.textContent = 'Saved'; f.classList.add('is-on'); setTimeout(() => f.classList.remove('is-on'), 1600); };
  const nextLine = h('p', { class: 'hint' });
  const setNext = () => {
    const s = S.me.settings || {};
    nextLine.textContent = s.frequency === 'off' ? T('We’ll only search when you press Refresh.', 'We’ll only look when you press Look again.') : s.next_run_at ? T(`Next refresh ${relTime(s.next_run_at)}.`, `We ${nextLook(s.next_run_at)}.`) : '';
  };
  setNext();
  async function save(patchBody, f, revert) {
    try {
      const r = await api('PUT', '/api/settings', patchBody);
      S.me.settings = r.settings;
      S.nextRefresh = r.settings.next_run_at || null;
      setNext();
      flash(f);
      if (screen && screen.update) screen.update('settings');
    } catch (err) { revert(); toast(err.message, { error: true }); }
  }
  const freqFlag = flag();
  const freqName = uid('freq'), freqId = uid('g');
  const radios = h('div', { class: 'radios', role: 'radiogroup', 'aria-labelledby': freqId }, M.frequencies.map((fq) => {
    const input = h('input', { type: 'radio', name: freqName, value: fq.id, checked: me.settings.frequency === fq.id });
    input.addEventListener('change', () => {
      const prev = S.me.settings.frequency;
      save({ frequency: fq.id }, freqFlag, () => { const r = radios.querySelector(`input[value="${CSS.escape(prev)}"]`); if (r) r.checked = true; });
    });
    return h('label', { class: 'radio' }, input, h('span', { text: fq.label }));
  }));
  const mailFlag = flag();
  // Email digests are restricted in the demo: the switch stays off and says so on the spot, like the
  // agent buttons, with no pop-up. With EMAIL_DIGESTS on, it works like any other switch.
  const DIGEST_HINT = T('A short digest when a refresh turns up something new.', 'A short note when something new turns up. The subject never says what.');
  const digest = h('input', { type: 'checkbox', role: 'switch', checked: !!(M.email_digests && me.settings.email_digest), id: uid('sw') });
  const digestHint = h('span', { class: 'hint', text: DIGEST_HINT });
  let digestTimer = 0;
  if (M.email_digests) digest.addEventListener('change', () => save({ email_digest: digest.checked }, mailFlag, () => { digest.checked = !digest.checked; }));
  else digest.addEventListener('click', (e) => {
    e.preventDefault();
    digestHint.replaceChildren(h('span', { class: 'restricted' }, icon('lock'), h('span', { text: 'Restricted in demo' })));
    digest.classList.remove('is-denied');
    void digest.offsetWidth; // restart the shake on repeat clicks
    digest.classList.add('is-denied');
    clearTimeout(digestTimer);
    digestTimer = setTimeout(() => { digestHint.textContent = DIGEST_HINT; digest.classList.remove('is-denied'); }, 2600);
  });

  // Account forms, each tucked behind a link until needed.
  function Reveal(label, ic, build, danger) {
    const box = h('div', { hidden: true });
    const btn = h('button', { type: 'button', class: 'set-link' + (danger ? ' is-danger' : ''), 'aria-expanded': 'false' }, icon(ic), h('span', { text: label }));
    btn.addEventListener('click', () => {
      const open = box.hidden;
      box.hidden = !open;
      btn.setAttribute('aria-expanded', String(open));
      if (open) { box.replaceChildren(build(() => { btn.click(); btn.focus(); })); const i = box.querySelector('input'); if (i) i.focus(); }
    });
    return [btn, box];
  }
  const passwordForm = (close) => {
    const slot = h('div');
    const cur = PasswordField({ name: 'current_password', label: 'Current password', autocomplete: 'current-password' });
    const nw = PasswordField({ name: 'new_password', label: 'New password', autocomplete: 'new-password', hint: 'At least 8 characters.' });
    const b = Btn('Change password', { type: 'submit', small: true });
    const form = h('form', { class: 'set-form', novalidate: true }, slot, cur.el, nw.el, h('div', { class: 'actions' }, b));
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      busy(b, async () => {
        try {
          await api('POST', '/api/account/password', { current_password: cur.input.value, new_password: nw.input.value });
          close();
          toast('Password changed. Any other devices have been signed out.');
        } catch (err) { showError(form, err, slot); }
      });
    });
    return form;
  };
  const gone = T('The business account and everything in it has been deleted.', 'Your account and everything in it has been deleted.');
  const deleteForm = () => DeleteForm({ label: 'Delete my account', after: () => { S.notice = gone; go('/', true); },
    text: T('This permanently deletes the business account, its profile, intelligence, connections and every opportunity we found. It can’t be undone.', 'This permanently deletes your account, your profile, your guide and everything we found for you. It can’t be undone.') });
  const whoAvatar = h('span', { class: 'avatar', 'aria-hidden': 'true', text: initials(me.user) });
  const whoName = h('b', { text: me.user.first_name || me.user.business_name || 'Your business' });
  const photoBtn = h('button', { type: 'button', class: 'set-link' }, icon('image'), h('span', { text: 'Find a new background photo' }));
  photoBtn.addEventListener('click', () => busy(photoBtn, async () => {
    try {
      const r = await api('POST', '/api/theme/refresh', {});
      S.me.run = r.run;
      startPolling();
      if (screen && screen.update) screen.update('progress');
      toast(r.run.kind === 'theme' ? 'Looking for a new photo. It’ll fade in when it’s ready.' : BUSY);
    } catch (err) { toast(err.message, { error: true }); }
  }));
  const editBtn = h('button', { type: 'button', class: 'set-link' }, icon('pencil'), h('span', { text: T('Edit business profile', 'Edit your profile') }));
  editBtn.addEventListener('click', () => openProfileEditor());
  const outBtn = h('button', { type: 'button', class: 'set-link' }, icon('logout'), h('span', { text: 'Sign out' }));
  outBtn.addEventListener('click', signOut);
  // Until a person has confirmed their profile there is nothing to schedule, email or edit yet.
  const ready = me.user.onboarding === 'ready';
  const body = h('div', { class: 'set' },
    !ready ? null : h('section', { class: 'set-section' },
      h('div', { class: 'label-row' }, h('h3', { class: 'set-title', text: T('Refresh schedule', 'How often we look') }), freqFlag),
      h('p', { class: 'hint', text: T('How often should we prospect for new opportunities?', 'How often should we look for new finds?') }), radios, nextLine),
    !ready ? null : h('section', { class: 'set-section' },
      h('div', { class: 'label-row' }, h('h3', { class: 'set-title', text: 'Email' }), mailFlag),
      h('label', { class: 'switch', for: digest.id },
        h('span', { class: 'switch-text' }, h('b', { text: 'Email me new finds' }), digestHint), digest),
      null),
    SHOW_MODEL_PICKER ? h('section', { class: 'set-section' },
      h('h3', { class: 'set-title', text: 'AI model' }),
      h('div', { class: 'set-model' }, h('div', null, h('b', { class: 'model-chip-label', text: modelLabel() }), h('p', { class: 'hint', text: 'Used for planning, judging and writing. Search always runs on DeepSeek.' })),
        Btn('Change', { kind: 'secondary', small: true, onClick: openModelPanel }))) : null,
    SHOW_CONNECTORS ? ConnectorsSection() : null,
    !ready ? null : h('section', { class: 'set-section' },
      h('h3', { class: 'set-title', text: 'Your page' }),
      h('div', { class: 'set-links' }, editBtn, photoBtn)),
    isMe() ? h('section', { class: 'set-section' },
      h('h3', { class: 'set-title', text: 'Your data' }),
      h('div', { class: 'set-links' },
        // Only of the account shown here. If this browser is signed in to another one by now, asking for it opens that.
        h('a', { class: 'set-link', href: `/api/account/export?account=${me.user.id}`, download: 'prospect-my-data.json', on: { click: () => api('GET', '/api/me').catch(() => {}) } }, icon('download'), h('span', { text: 'Download everything we hold' })),
        h('button', { type: 'button', class: 'set-link', on: { click: openPrivacy } }, icon('lock'), h('span', { text: 'What we do with it' })))) : null,
    h('section', { class: 'set-section' },
      h('h3', { class: 'set-title', text: 'Account' }),
      h('div', { class: 'who' }, whoAvatar, h('div', null, whoName, h('span', { text: me.user.email }))),
      h('div', { class: 'set-links' }, ...Reveal('Change password', 'eye', passwordForm), outBtn, ...Reveal(T('Delete business account', 'Delete my account'), 'x', deleteForm, true))));
  if (ready) radios.previousElementSibling.id = freqId; // the question above names the group
  openDialog({ cls: 'drawer', title: 'Settings', body });
}

/* ------------------------------------------------------------------ boot */

const CONN_LABEL = { slack: 'Slack', microsoft: 'Microsoft 365', confluence: 'Confluence' };
function connectorReturn() {
  const qs = new URLSearchParams(location.search);
  const ok = qs.get('connected'), bad = qs.get('connector_error');
  if (ok == null && bad == null) return;
  qs.delete('connected'); qs.delete('connector_error');
  history.replaceState(null, '', location.pathname + (qs.toString() ? `?${qs}` : ''));
  if (!SHOW_CONNECTORS) return;
  setTimeout(() => {
    if (bad != null) toast(`That connection didn’t go through: ${bad.slice(0, 240)}`, { error: true });
    else toast(`${CONN_LABEL[ok] || 'Your tool'} is connected. Access is read-only.`);
  }, 400);
}
const CantLoad = (err, again) => h('main', { class: 'state', id: 'main' }, h('div', { class: 'state-icon' }, icon('alert')),
  h('h1', { class: 'h2', text: 'We can’t load Prospect right now' }), h('p', { text: err.message }), h('div', { class: 'state-actions' }, Btn('Try again', { onClick: again })));
async function boot() {
  connectorReturn();
  try {
    const [meta, me] = await Promise.all([
      api('GET', '/api/meta'),
      api('GET', '/api/me').catch((e) => { if (e.status === 401) return null; throw e; }),
    ]);
    S.meta = meta;
    S.me = me;
    const other = history.state === 'other_account';
    if (other) history.replaceState(null, '', '/');
    route().then(() => {
      if (!other || !S.me) return;
      const say = () => toast('This browser is signed in to another account now, so we’ve opened that one.', { timeout: 10000 });
      if (doc.hidden) doc.addEventListener('visibilitychange', say, { once: true }); else say();
    });
  } catch (err) {
    $('#app').replaceChildren(CantLoad(err, () => { $('#app').replaceChildren(); boot(); }));
  }
}
boot();
