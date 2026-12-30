// Packs editor.js and the libraries it uses into src/editor.bundle.js: npm install, then npm run build.
import { build } from 'esbuild-wasm';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
const out = await build({ entryPoints: ['editor.js'], bundle: true, minify: true, format: 'iife', target: 'safari16', charset: 'ascii', legalComments: 'none', metafile: true, write: false });
// It is placed inside a script tag.
writeFileSync('../src/editor.bundle.js', out.outputFiles[0].text.replaceAll('</script', '<\\/script'));
// The licenses ask to travel with the code.
const used = [...new Set(Object.keys(out.metafile.inputs).map(p => p.match(/node_modules\/((?:@[^/]+\/)?[^/]+)/)?.[1]).filter(Boolean))].sort();
const text = used.map(n => {
  const file = readdirSync(`node_modules/${n}`).find(f => /^licen[sc]e/i.test(f));
  if (!file) throw new Error(`no license file in ${n}`);
  return `== ${n}\n\n${readFileSync(`node_modules/${n}/${file}`, 'utf8').trim()}\n`;
}).join('\n');
writeFileSync('LICENSES.txt', text);
console.log(`${Math.round(out.outputFiles[0].text.length / 1024)} KB from ${used.length} libraries`);
