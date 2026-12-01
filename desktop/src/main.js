import './style.css';
import { invoke } from '@tauri-apps/api/core';

const app = document.querySelector('#app');

const state = {
  tab: 'fix',
  digit: false,
  mode: 'auto',
  layout: 'standard',
  input: '',
  output: '',
  scale: 100,
  apps: [],
  foreground: null,
  selected: null,
  service: { running: false },
  busy: false,
  message: '',
};

const fa = (n) => Number(n).toLocaleString('fa-IR');

// The engine lives in Rust. These mirrors only cover the two tabs that existed before,
// and are used solely if `invoke` fails — a broken install must still let the user edit.
const fallbackFix = (s, digits = false) => {
  if (!/[\u0600-\u06ff]/.test(s)) return s;
  let t = s
    .replace(/[يى]/g, 'ی').replace(/ك/g, 'ک').replace(/\u0640+/g, '')
    .replace(/[٠-٩]/g, (d) => '۰۱۲۳۴۵۶۷۸۹'['٠١٢٣٤٥٦٧٨٩'.indexOf(d)])
    .replace(/\u200C{2,}/g, '\u200C').replace(/ {2,}/g, ' ')
    .replace(/([\u0621-\u064a]) *,(?!\d)/g, '$1،').replace(/([\u0621-\u064a]) *;/g, '$1؛')
    .replace(/([\u0621-\u064a]) *\?/g, '$1؟').replace(/ +([،؛؟!.:)\]»])/g, '$1')
    .replace(/([،؛?!])(?=[\u0621-\u064a])/g, '$1 ').replace(/\.{3,}/g, '…')
    .replace(/"([^"\n]*?)"/g, (m, i) => (/[\u0600-\u06ff]/.test(i) && !/[A-Za-z]/.test(i) ? `«${i}»` : m))
    .replace(/(^|[^\u0600-\u06ff\u200c])(ن?می) (?=[\u0621-\u064a]{2,})/g, '$1$2\u200C')
    .replace(/([\u0621-\u064a]{2,}) (ها|های|هایی|هایم|هایت|هایش|هایمان|هایتان|هایشان|تر|ترین|تری)(?=$|[^\u0600-\u06ff\u200c])/g, '$1\u200C$2');
  return digits ? t.replace(/[0-9]/g, (d) => '۰۱۲۳۴۵۶۷۸۹'[d]) : t;
};

const fallbackConvert = (s, to = 'auto') => {
  const map = { q: 'ض', w: 'ص', e: 'ث', r: 'ق', t: 'ف', y: 'غ', u: 'ع', i: 'ه', o: 'خ', p: 'ح', '[': 'ج', ']': 'چ', a: 'ش', s: 'س', d: 'ی', f: 'ب', g: 'ل', h: 'ا', j: 'ت', k: 'ن', l: 'م', ';': 'ک', "'": 'گ', z: 'ظ', x: 'ط', c: 'ز', v: 'ر', b: 'ذ', n: 'د', ',': 'و', H: 'آ', C: 'ژ', '?': '؟', m: 'پ', M: 'ء' };
  const rev = {};
  for (const [k, v] of Object.entries(map)) if (!(v in rev) || k === k.toLowerCase()) rev[v] = k;
  const faCount = (s.match(/[\u0600-\u06ff]/g) || []).length;
  const enCount = (s.match(/[A-Za-z]/g) || []).length;
  const dir = to === 'auto' ? (faCount >= enCount ? 'en' : 'fa') : to;
  return [...s].map((c) => (dir === 'fa' ? (map[c] || map[c.toLowerCase()] || c) : (rev[c] || (c === '\u200C' ? ' ' : c)))).join('');
};

const TABS = [
  ['fix', '✦', 'اصلاح متن'],
  ['convert', '⇄', 'تبدیل چیدمان'],
  ['apps', '▦', 'برنامه‌ها'],
  ['settings', '⚙', 'تنظیمات'],
];

function render() {
  app.innerHTML = `<main class="shell">
    <aside>
      <div class="brand"><div class="mark">پ</div><div><b>PersianFix</b><small>نسخه دسکتاپ · ۴.۰</small></div></div>
      <nav>${TABS.map(([id, icon, label]) =>
        `<button class="nav ${state.tab === id ? 'active' : ''}" data-tab="${id}">${icon} <span>${label}</span></button>`).join('')}</nav>
      <div class="side-note"><span class="dot"></span>پردازش محلی و خصوصی<br/><small>متن شما از دستگاه خارج نمی‌شود</small></div>
    </aside>
    <section class="content">
      <header>
        <div>
          <p class="eyebrow">PERSIAN TYPOGRAPHY TOOLKIT</p>
          <h1>${{ fix: 'متنت رو تمیز کن', convert: 'تبدیل چیدمان کیبورد', apps: 'هر برنامه‌ای که انتخاب می‌کنی', settings: 'تنظیمات' }[state.tab]}</h1>
          <p class="sub">${{
            fix: 'فارسی استاندارد، خوانا و درست در چند ثانیه',
            convert: 'متن تایید شده با چیدمان اشتباه را برگردان',
            apps: 'دسترسی به متن و فونت برنامه‌های در حال اجرا، بدون تزریق کد',
            settings: 'کنترل ظاهر و رفتار برنامه',
          }[state.tab]}</p>
        </div>
        <div class="status">${state.busy ? '… در حال پردازش' : state.message ? esc(state.message) : '● آماده'}</div>
      </header>
      ${state.tab === 'apps' ? appsPanel() : state.tab === 'settings' ? settings() : editor()}
    </section>
  </main>`;
  bind();
}

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

function editor() {
  const convert = state.tab === 'convert';
  return `<div class="workspace"><div class="toolbar"><span>${convert ? 'تبدیل چیدمان کیبورد' : 'ویرایشگر فارسی'}</span>
    <div class="tool-actions"><button id="paste">چسباندن</button><button id="clear">پاک کردن</button></div></div>
    <div class="panes">
      <div class="pane"><label>متن ورودی</label><textarea id="input" placeholder="متن خود را اینجا وارد کنید...">${esc(state.input)}</textarea>
        <div class="meta"><span id="count">${fa(state.input.length)} کاراکتر</span><span>پردازش آفلاین</span></div></div>
      <div class="swap">→</div>
      <div class="pane result"><label>نتیجه</label><textarea id="output" readonly placeholder="نتیجه اینجا نمایش داده می‌شود...">${esc(state.output)}</textarea>
        <div class="meta"><span>${convert ? 'تبدیل هوشمند' : 'اصلاح نگارشی'}</span><button id="copy">کپی نتیجه</button></div></div>
    </div>
    <div class="controls">
      <div class="control"><span>حالت ارقام</span><select id="digit">
        <option value="auto" ${!state.digit ? 'selected' : ''}>هوشمند</option>
        <option value="persian" ${state.digit ? 'selected' : ''}>فارسی</option></select></div>
      ${convert ? `<div class="control"><span>حالت تبدیل</span><select id="mode">
        <option value="auto">خودکار</option><option value="fa">انگلیسی به فارسی</option><option value="en">فارسی به انگلیسی</option></select></div>
      <div class="control"><span>چیدمان کیبورد</span><select id="layout">
        <option value="standard" ${state.layout === 'standard' ? 'selected' : ''}>فارسی استاندارد</option>
        <option value="legacy" ${state.layout === 'legacy' ? 'selected' : ''}>فارسی قدیمی</option></select></div>` : ''}
      <button class="primary" id="run">${convert ? 'تبدیل کن' : 'اصلاح کن'} <b>↗</b></button>
    </div>
    <div class="tip"><b>نکته:</b> پردازش کاملاً روی دستگاه انجام می‌شود و هیچ داده‌ای آپلود نمی‌شود.</div></div>`;
}

const ACCESS_LABEL = {
  com: 'Office', 'native-host': 'مرورگر', uia: 'UI Automation', win32: 'Win32', 'own-settings': 'تنظیمات برنامه', none: 'بدون دسترسی',
};

function appsPanel() {
  const sel = state.apps.find((a) => a.exe === state.selected) || state.foreground;
  return `<div class="apps-grid">
    <section class="workspace apps-list">
      <div class="toolbar"><span>برنامه‌های در حال اجرا</span>
        <div class="tool-actions"><button id="refresh">بازخوانی</button><button id="startsvc">${state.service.running ? 'سرویس فعال است' : 'راه‌اندازی سرویس'}</button></div></div>
      <div class="applist">
        ${state.apps.length === 0 ? `<p class="empty">فهرستی یافت نشد. سرویس را راه‌اندازی کنید یا برنامه‌ای را باز کنید.</p>` :
      state.apps.map((a) => `<button class="approw ${sel && sel.exe === a.exe ? 'on' : ''}" data-exe="${esc(a.exe)}">
            <span class="appname">${esc(a.title || a.exe)}</span>
            <span class="appexe">${esc(a.exe)}</span>
            <span class="chips">
              <span class="chip ${a.canFixText ? 'yes' : 'no'}">متن</span>
              <span class="chip ${a.canSetFont ? 'yes' : 'no'}">فونت</span>
              <span class="chip kind">${ACCESS_LABEL[a.access] || a.access}</span>
            </span>
          </button>`).join('')}
      </div>
    </section>
    ${sel ? detail(sel) : `<section class="workspace apps-detail"><div class="toolbar"><span>یک برنامه انتخاب کنید</span></div>
      <p class="empty">روی نام هر برنامه در فهرست کلیک کنید تا ببینید PersianFix چه کاری می‌تواند با آن انجام دهد.</p></section>`}
  </div>`;
}

function detail(a) {
  return `<section class="workspace apps-detail">
    <div class="toolbar"><span>${esc(a.title || a.exe)}</span><div class="tool-actions"><span class="chip kind">${ACCESS_LABEL[a.access] || a.access}</span></div></div>
    <div class="detail-body">
      <p class="how">${esc(a.how || '')}</p>
      <div class="control"><span>اصلاح متن</span><select id="textmode">
        <option value="off" ${a.text === 'off' ? 'selected' : ''}>خاموش</option>
        <option value="clipboard" ${a.text === 'clipboard' ? 'selected' : ''}>هنگام کپی</option>
        <option value="selection" ${a.text === 'selection' ? 'selected' : ''}>کپی + کلید میانبر</option></select></div>
      <div class="control"><span>چیدمان کیبورد</span><select id="kb">
        <option value="standard" ${a.kbLayout === 'standard' ? 'selected' : ''}>استاندارد</option>
        <option value="legacy" ${a.kbLayout === 'legacy' ? 'selected' : ''}>قدیمی</option></select></div>
      <div class="control"><span>فونت</span><input id="family" type="text" placeholder="${a.canSetFont ? 'Vazirmatn' : 'این برنامه درگاه فونت ندارد'}" value="${esc(a.family || '')}" ${a.canSetFont ? '' : 'disabled'} /></div>
      <div class="control"><span>اندازه</span><input id="size" type="number" min="6" max="72" step="0.5" value="${a.size || ''}" ${a.canSetFont ? '' : 'disabled'} /></div>
      <div class="detail-actions">
        <button class="primary" id="saveapp">ذخیره برای این برنامه</button>
        <button id="applyfont" ${a.canSetFont ? '' : 'disabled'}>اعمال فونت الآن</button>
        <button id="fixnow" ${a.canFixText ? '' : 'disabled'}>اصلاح فیلد فعال</button>
      </div>
      ${a.canSetFont ? '' : `<p class="warn">PersianFix فونت این برنامه را تغییر نمی‌دهد: ${esc(a.how || 'درگاه امنی وجود ندارد')}. تغییر فونت چنین برنامه‌هایی تنها با تزریق کد ممکن است و این پروژه آن را انجام نمی‌دهد.</p>`}
    </div>
  </section>`;
}

function settings() {
  return `<div class="settings">
    <section class="setting-card"><div><h3>فونت فارسی پیش‌فرض</h3><p>وقتی برای برنامه‌ای فونت مشخص نکرده باشید</p></div>
      <input id="deffamily" type="text" value="${esc(state.policy?.defaultFamily || 'Vazirmatn')}" /></section>
    <section class="setting-card"><div><h3>ارقام فارسی</h3><p>تبدیل ارقام لاتین به فارسی در همه‌ی برنامه‌ها</p></div>
      <select id="deffd"><option value="no" ${!state.policy?.persianDigits ? 'selected' : ''}>خاموش</option><option value="yes" ${state.policy?.persianDigits ? 'selected' : ''}>روشن</option></select></section>
    <section class="setting-card"><div><h3>کلید میانبر سراسری</h3><p>برنامه‌ی سرویس باید در حال اجرا باشد</p></div>
      <span class="badge">${esc(state.service.hotkey?.combo || 'Ctrl+Alt+F')}</span></section>
    <section class="setting-card"><div><h3>حریم خصوصی</h3><p>هیچ متنی به اینترنت ارسال نمی‌شود؛ تنظیمات در پوشه‌ی کاربر ذخیره می‌شود</p></div>
      <span class="badge">محلی و امن</span></section>
    <div class="about"><div class="mark small">پ</div><div><b>PersianFix for Desktop</b><p>نسخه ۴.۰.۰ · هسته‌ی مشترک با افزونه، CLI و سرویس</p></div></div>
  </div>`;
}

async function reloadApps() {
  state.busy = true;
  try {
    const r = await invoke('list_apps');
    state.apps = r.apps || [];
    state.foreground = r.foreground || null;
    if (!state.selected && state.foreground) state.selected = state.foreground.exe;
  } catch (e) {
    state.message = 'خطا در خواندن فهرست برنامه‌ها';
  }
  try {
    state.service = await invoke('service_status');
  } catch { /* the service may simply not be running */ }
  try {
    const p = await invoke('get_policy');
    state.policy = p.policy;
  } catch { state.policy = null; }
  state.busy = false;
  render();
}

function bind() {
  document.querySelectorAll('[data-tab]').forEach((b) => (b.onclick = () => {
    state.tab = b.dataset.tab;
    render();
    if (state.tab === 'apps' && state.apps.length === 0) reloadApps();
  }));

  const input = document.querySelector('#input');
  if (input) {
    input.oninput = () => {
      state.input = input.value;
      document.querySelector('#count').textContent = `${fa(input.value.length)} کاراکتر`;
    };
    document.querySelector('#clear').onclick = () => { state.input = ''; state.output = ''; render(); };
    document.querySelector('#run').onclick = async () => {
      const digits = document.querySelector('#digit')?.value === 'persian';
      state.digit = !!digits;
      const mode = document.querySelector('#mode')?.value || 'auto';
      state.mode = mode;
      state.layout = document.querySelector('#layout')?.value || 'standard';
      try {
        if (state.tab === 'convert') {
          const r = await invoke('convert_layout', {
            text: state.input,
            direction: mode === 'fa' ? 'toFa' : mode === 'en' ? 'toEn' : 'auto',
            layout: state.layout,
          });
          state.output = r.text;
        } else {
          state.output = await invoke('fix_persian', { text: state.input, persianDigits: digits });
        }
      } catch {
        state.output = state.tab === 'convert'
          ? fallbackConvert(state.input, mode)
          : fallbackFix(state.input, digits);
      }
      render();
    };
    document.querySelector('#copy').onclick = async () => navigator.clipboard?.writeText(state.output);
    document.querySelector('#paste').onclick = async () => { state.input = await navigator.clipboard.readText(); render(); };
  }

  const scale = document.querySelector('#scale');
  if (scale) scale.oninput = () => { state.scale = +scale.value; scale.nextElementSibling.textContent = `${state.scale}%`; };

  const defFamily = document.querySelector('#deffamily');
  if (defFamily) defFamily.onchange = async () => {
    await invoke('save_policy', { patch: { defaultFamily: defFamily.value } }).catch(() => { });
    state.message = 'ذخیره شد';
    render();
  };
  const defFd = document.querySelector('#deffd');
  if (defFd) defFd.onchange = async () => {
    await invoke('save_policy', { patch: { persianDigits: defFd.value === 'yes' } }).catch(() => { });
    state.message = 'ذخیره شد';
    render();
  };

  document.querySelectorAll('[data-exe]').forEach((b) => (b.onclick = () => { state.selected = b.dataset.exe; render(); }));
  const refresh = document.querySelector('#refresh');
  if (refresh) refresh.onclick = reloadApps;

  const startsvc = document.querySelector('#startsvc');
  if (startsvc) startsvc.onclick = async () => {
    try {
      const r = await invoke('start_service');
      state.message = r.ok ? 'سرویس راه‌اندازی شد' : `خطا: ${r.error}`;
    } catch (e) { state.message = 'سرویس راه‌اندازی نشد'; }
    await reloadApps();
  };

  const saveapp = document.querySelector('#saveapp');
  if (saveapp) saveapp.onclick = async () => {
    const a = state.apps.find((x) => x.exe === state.selected) || state.foreground;
    if (!a) return;
    const patch = {
      apps: {
        [a.exe]: {
          text: document.querySelector('#textmode').value,
          kbLayout: document.querySelector('#kb').value,
          family: document.querySelector('#family').value || null,
          size: document.querySelector('#size').value ? +document.querySelector('#size').value : null,
        },
      },
    };
    try {
      await invoke('save_policy', { patch });
      state.message = 'تنظیمات ذخیره شد';
    } catch (e) { state.message = 'ذخیره ناموفق بود'; }
    await reloadApps();
  };

  const applyfont = document.querySelector('#applyfont');
  if (applyfont) applyfont.onclick = async () => {
    const a = state.apps.find((x) => x.exe === state.selected) || state.foreground;
    if (!a) return;
    state.busy = true; render();
    try {
      const r = await invoke('apply_font', { exe: a.exe });
      state.message = r.report;
    } catch (e) { state.message = 'اعمال فونت ناموفق بود'; }
    state.busy = false;
    render();
  };

  const fixnow = document.querySelector('#fixnow');
  if (fixnow) fixnow.onclick = async () => {
    try {
      const r = await invoke('fix_focused');
      state.message = r.clipboard ? `${r.report} / ${r.clipboard}` : r.report;
    } catch (e) { state.message = 'اصلاح ناموفق بود'; }
    render();
  };
}

render();
