// Diff the Rust engine output against the v2 JavaScript oracle.
//
//   node tools/parity/diff.mjs             -> exit 0 when the port is faithful
//
// Prints every mismatch with visible escapes, because a ZWNJ difference is the whole
// point of this harness and it is invisible in normal console output.
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));

for (const f of ['out-js.tsv', 'out-rs.tsv']) {
  if (!existsSync(path.join(here, f))) {
    console.error(`missing ${f} — run gen.mjs, then js-run.mjs, then:
  persianfix parity tools/parity/cases.tsv tools/parity/out-rs.tsv`);
    process.exit(2);
  }
}

const show = (s) =>
  String(s)
    .replace(/\\/g, '\\\\')
    .replace(/\u200C/g, '<ZWNJ>')
    .replace(/\u0640/g, '<KASHIDA>')
    .replace(/\t/g, ' | ')
    .replace(/\n/g, '<NL>')
    .replace(/\r/g, '<CR>');

const read = (f) =>
  readFileSync(path.join(here, f), 'utf8')
    .replace(/^\uFEFF/, '')
    .split('\n')
    .filter((l) => l.trim())
    .map((l) => {
      const p = l.split('\t');
      return { op: p[0], a: p[1], b: p[2], text: p[3] ?? '', result: p[4] ?? '' };
    });

const js = read('out-js.tsv');
const rs = read('out-rs.tsv');

if (js.length !== rs.length) {
  console.error(`record count differs: js=${js.length} rs=${rs.length}`);
  process.exit(2);
}

// Align on the full key, not on line order, so a missing case cannot hide as a diff.
const key = (r) => `${r.op}\u0000${r.a}\u0000${r.b}\u0000${r.text}`;
const rsByKey = new Map();
for (const r of rs) rsByKey.set(key(r), r);

let mismatches = 0;
let missing = 0;
const byOp = new Map();

for (const j of js) {
  const r = rsByKey.get(key(j));
  if (!r) {
    missing++;
    console.error(`MISSING in rust: ${show(j.op)} ${show(j.text)}`);
    continue;
  }
  const stat = byOp.get(j.op) || { total: 0, same: 0 };
  stat.total++;
  if (j.result === r.result) {
    stat.same++;
  } else {
    mismatches++;
    if (mismatches <= 40) {
      console.log(
        `DIFF ${j.op} a=${show(j.a)} b=${show(j.b)}\n  in : ${show(j.text)}\n  js : ${show(j.result)}\n  rust: ${show(r.result)}`
      );
    }
  }
  byOp.set(j.op, stat);
}

console.log('');
for (const [op, s] of [...byOp.entries()].sort()) {
  console.log(`  ${op.padEnd(10)} ${s.same}/${s.total} identical`);
}
console.log(`\ntotal: ${js.length} cases, ${mismatches} mismatches, ${missing} missing`);
process.exit(mismatches || missing ? 1 : 0);
