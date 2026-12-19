// Writes "dist/THIRD-PARTY-LICENCES.txt": the notices of everything open source inside the program.
// build.ps1 runs it.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
const m = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc'], { maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] }));
const by = new Map(m.packages.map(p => [p.id, p])), nodes = new Map(m.resolve.nodes.map(n => [n.id, n])), seen = new Set();
const go = id => { if (seen.has(id)) return; seen.add(id); for (const d of nodes.get(id).deps) if (d.dep_kinds.some(k => k.kind === null)) go(d.pkg); };
go(m.resolve.root); seen.delete(m.resolve.root);
const texts = new Map(), list = [], none = [];
for (const id of seen) {
  const p = by.get(id), dir = path.dirname(p.manifest_path), name = `${p.name} ${p.version}`;
  list.push(`${name}  (${p.license})  ${p.repository || ''}`);
  const files = fs.readdirSync(dir).filter(f => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && fs.statSync(path.join(dir, f)).isFile()).map(f => path.join(dir, f));
  if (fs.existsSync(path.join(dir, 'fonts'))) files.push(...fs.readdirSync(path.join(dir, 'fonts')).filter(f => f.endsWith('.txt')).map(f => path.join(dir, 'fonts', f)));
  if (!files.length) none.push(name);
  for (const f of files) { const t = fs.readFileSync(f, 'utf8').replace(/\r/g, '').trim(); (texts.get(t) || texts.set(t, []).get(t)).push(`${name} (${path.basename(f)})`); }
}
const line = '='.repeat(100);
fs.mkdirSync('dist', { recursive: true });
fs.writeFileSync('dist/THIRD-PARTY-LICENCES.txt', `Final Fantasy IX Jump Rope Assist is built with these open-source Rust libraries and fonts. Their licences follow.\n\n${list.sort().join('\n')}\n\nNo licence file of their own in the package (the licence named above applies):\n${none.sort().join(', ')}\n\n${[...texts].map(([t, who]) => `${line}\n${who.join(', ')}\n${line}\n${t}`).join('\n\n')}\n`);
console.log(seen.size, 'libraries,', texts.size, 'different notices,', none.length, 'without a file of their own');
