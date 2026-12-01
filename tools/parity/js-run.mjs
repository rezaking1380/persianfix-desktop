// Run the ORIGINAL v2 JavaScript engine over cases.tsv.
//
//   node tools/parity/js-run.mjs           -> tools/parity/out-js.tsv
//
// This loads the real browser-extension source through node:vm, exactly the way
// v2's own regression suite does — no reimplementation, no copy. Whatever v2 did is
// the oracle the Rust port has to match.
import { readFileSync, writeFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');

// The v2 source is the reference. Override with PF_V2_SRC to point at another copy.
const SRC = process.env.PF_V2_SRC
  || path.join(root, 'browser-extension', 'lib', 'textfix.js');

const src = readFileSync(SRC, 'utf8');
const TX = runInNewContext(src + '\nglobalThis.PFText', {});

const unesc = (s) =>
  s.replace(/\\t/g, '\t').replace(/\\n/g, '\n').replace(/\\r/g, '\r').replace(/\\\\/g, '\\');

// The escaping above is not order-safe for a literal backslash, so decode properly.
function decode(field) {
  let out = '';
  for (let i = 0; i < field.length; i++) {
    if (field[i] !== '\\') { out += field[i]; continue; }
    const n = field[i + 1];
    if (n === 't') { out += '\t'; i++; }
    else if (n === 'n') { out += '\n'; i++; }
    else if (n === 'r') { out += '\r'; i++; }
    else if (n === '\\') { out += '\\'; i++; }
    else out += field[i];
  }
  return out;
}

const esc = (s) =>
  String(s).replace(/\\/g, '\\\\').replace(/\t/g, '\\t').replace(/\n/g, '\\n').replace(/\r/g, '\\r');

const lines = readFileSync(path.join(here, 'cases.tsv'), 'utf8').split('\n').filter((l) => l.trim());
const out = [];
let errors = 0;

for (const line of lines) {
  const parts = line.split('\t');
  const [op, a, b, field] = [parts[0], parts[1], parts[2], parts[3] ?? ''];
  const text = decode(field ?? '');
  let result;
  try {
    switch (op) {
      case 'fix':
        result = TX.fixPersian(text, { digits: a === 'fa' ? 'fa' : undefined });
        break;
      case 'convert':
        result = TX.convertLayout(text, a || 'auto', b || 'standard').text;
        break;
      case 'direction': {
        const r = TX.convertLayout(text, 'auto', b || 'standard');
        result = r.direction ?? 'null';
        break;
      }
      case 'dominant':
        result = TX.dominantScript(text) ?? 'null';
        break;
      case 'stats': {
        const s = TX.stats(text);
        result = `${s.chars},${s.words}`;
        break;
      }
      default:
        throw new Error('unknown op ' + op);
    }
  } catch (e) {
    errors++;
    result = 'THREW:' + e.message;
  }
  out.push([op, a, b, field, esc(result)].join('\t'));
}

writeFileSync(path.join(here, 'out-js.tsv'), out.join('\n') + '\n', 'utf8');
console.log(`out-js.tsv: ${out.length} records, ${errors} engine throws (source: ${path.relative(root, SRC)})`);
