// Generate the shared case file that drives both engines.
//
//   node tools/parity/gen.mjs            -> tools/parity/cases.tsv
//
// Records are `op<TAB>a<TAB>b<TAB>text`, with \t \n \r and backslash escaped so a
// single case can contain newlines and tabs without breaking the line format.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));

const esc = (s) => String(s).replace(/\\/g, '\\\\').replace(/\t/g, '\\t').replace(/\n/g, '\\n').replace(/\r/g, '\\r');

const cases = [];
const fix = (text, digits = 'keep') => cases.push(['fix', digits, '', text]);
const conv = (text, dir = 'auto', layout = 'standard') => cases.push(['convert', dir, layout, text]);
const dir_ = (text, layout = 'standard') => cases.push(['direction', 'auto', layout, text]);

// ---- proofreading: kashida --------------------------------------------------
fix('خوبـه');
fix('خوبــه');
fix('اینـ یک کاشیده‌ی تکی است');
fix('خوبـه خوبــه', 'fa');

// ---- proofreading: Arabic letters and digits --------------------------------
fix('ي ك ١');
fix('عليّ');
fix('مدرسە');
fix('۱۲۳۴۵');
fix('٤٥٦');
fix('سلام 123 world');
fix('version 3.0.0', 'fa');
fix('۱۲ ٣۴', 'fa');
fix('۱۰,۰۰۰ تومان');

// ---- proofreading: نیم‌فاصله prefixes ---------------------------------------
fix('نمی توانم');
fix('می روم');
fix('نمی‌توانم');
fix('می هم');
fix('نمی هم');
fix('گرم می شود');
fix('او می دود');
fix('نمی خواهم');
fix('بی‌سواد تر');
fix('حتماً');
fix('لطفأ');
fix('علی‌اکبر');
fix('نصف‌العاده');
fix('کلمه‌ای زیبا');
fix('می‌توانم');

// ---- proofreading: suffix list (order matters) ------------------------------
for (const s of ['ها', 'های', 'هایی', 'هایم', 'هایت', 'هایش', 'هایمان', 'هایتان', 'هایشان', 'تر', 'ترین', 'تری']) {
  fix(`خانه ${s}`);
  fix(`خانه ${s} است`);
  fix(`خانه ${s}ی`);
}
fix('بهترین ها');
fix('زیبا تر از');
fix('بزرگ ترین');
fix('خانه های من');
fix('س تر');
fix('تر');
fix('انسان هایی');
fix('کتاب هایش');

// ---- proofreading: punctuation ---------------------------------------------
fix('سلام،خوبی');
fix('سلام ,خوبی');
fix('سلام ، خوبی');
fix('سلام؛خوبی');
fix('سلام ; خوبی');
fix('چرا?چون');
fix('چرا ? چون');
fix('پایان ,');
fix('پایان .');
fix('چرا ,');
fix('عدد 1,234 است');
fix('عدد ۱۲۳,۴۵۶ است');
fix(' ( سلام )');
fix('« سلام »');
fix('[ لینک ]');
fix('سلام.\nخوبی.');
fix('!!??..');
fix('صبر کن...');
fix('صبر کن....');
fix('دو نقطه..');

// ---- proofreading: quotes ---------------------------------------------------
fix('کلمه "مثال" دیگر');
fix('say "hello" now');
fix('mix "سلام world" x');
fix('دو "جمله" و "دیگر"');
fix('"چندخطی\nمتن"');
fix('«قبلی» و "بعدی"');
fix('او گفت: "سلام"');
fix('بدون بست "مثال');
fix('"باز" بدون بسته');

// ---- proofreading: spaces and ZWNJ hygiene ---------------------------------
fix('خانه  بزرگ');
fix('تب\tدار');
fix('سلام‌‌دنیا');
fix('سلام ‌دنیا');
fix('a‌b');
fix('  ');
fix('');

// ---- proofreading: mixed / realistic ---------------------------------------
fix(' Persian فارسی text متن ');
fix('لورم ایپسوم متن ساختگی با تولید سادگی نامفهوم از صنعت چاپ، و با استفاده از طراحان گرافیک است. چاپگرها و متون بلکه روزنامه و مجله در ستون و سطرآنچنان که لازم است.');
fix('این یک پیام تستی است که در آن کلمات به هم چسبیده اند و می توانیم نیم فاصله ها را بررسی کنیم...');
fix('۱) اول ۲) دوم');
fix('r=۵ و h=۱۰');
fix('سلام!خوبی؟');
fix('آیا می دانی که ۸۰ درصد موارد، نیاز به نیم فاصله دارند؟');

// ---- layout conversion ------------------------------------------------------
const convTexts = [
  'sghl', 'سلام', 'salam', 'H', 'C', 'M', '?', 'm', 'S', 'ABC', '۱۲۳', '٤٥٦',
  'می‌توانم', 'lkdhl o,fd', 'a]b', "x'z", 'K;', 'Hello World', '123 !!!', 'آب و خاک',
  'slam', 'zghl', 'WERTY', 'ژ', 'آ', '؟', 'پ', 'ئ', '\\', 'a;b,c[d]e',
];
for (const t of convTexts) {
  for (const d of ['auto', 'toFa', 'toEn']) {
    for (const l of ['standard', 'legacy']) conv(t, d, l);
  }
}
for (const t of ['sghl', 'سلام', 'abc', '123 !!!', '', 'a', '۱۲۳', 'سلام lkdhl world', 'hello']) {
  dir_(t);
  dir_(t, 'legacy');
}

// ---- dominant script --------------------------------------------------------
for (const t of ['سلام علیکم', 'hello world', '123 !!!', 'abc', '', 'a', '۱۲۳', 'می‌توانم']) {
  cases.push(['dominant', '', '', t]);
}

// ---- stats ------------------------------------------------------------------
for (const t of ['می‌توانم', 'سلام دنیا', '', '  a b  c', '‌سلام', 'a‌b‌c', 'خط اول\nخط دوم']) {
  cases.push(['stats', '', '', t]);
}

const seen = new Set();
const rows = [];
for (const [op, a, b, text] of cases) {
  const key = `${op}\u0000${a}\u0000${b}\u0000${text}`;
  if (seen.has(key)) continue;
  seen.add(key);
  rows.push([op, a, b, esc(text)].join('\t'));
}

writeFileSync(path.join(here, 'cases.tsv'), rows.join('\n') + '\n', 'utf8');
console.log(`cases.tsv: ${rows.length} records`);
