// Makes exchange.json with the original's code: node exchange.mjs > exchange.json
const { JSDOM } = await import(process.env.JSDOM ?? 'jsdom');
const { window } = new JSDOM('');
Object.assign(globalThis, { document: window.document, Node: window.Node, window });
const { htmlToMarkdown, markdownToHtml } = await import('../../../src/lib/markdown.js');

const tag = (id, done) => `<span class="nt-tag" data-tag="${id}"${done === undefined ? '' : ` data-done="${done}"`} contenteditable="false"></span>`;
const html = [
  '<h1>Uno</h1><p>a <b>b</b> <i>c</i> <s>d</s> <code>e*</code> <a href="https://x.y/a b">f</a></p>',
  '<p>a<br>b</p><p><br></p><p>* x_y [z]</p><p>- no</p><p>3. no</p><p># no</p><p>&gt; no</p>',
  `<p>${tag('todo', false)}hacer</p><p>${tag('todo', true)}hecho</p><p>${tag('idea')}idea</p>`,
  `<ul><li>a<ul><li>b</li></ul></li><li>${tag('todo', true)}c</li></ul><ol start="3"><li><p>x</p></li><li>y</li></ol><ul><li>m</li><ul><li>n</li></ul></ul>`,
  '<blockquote><p>a</p><p>b</p></blockquote><pre>x\n``` y\n</pre><hr>',
  '<table><tbody><tr><th>A</th><th>B|C</th></tr><tr><td><b>1</b></td></tr></tbody></table>',
  '<p><span style="font-weight: 700">a</span><span style="font-style: italic">b</span><span style="text-decoration: line-through">c</span></p>',
  '<p><img data-asset="a1.png" alt="Una [foto]"> <span class="nt-file" data-asset="a2.pdf" data-name="Plan.pdf"></span> <span class="nt-math" data-tex="x^2"></span></p>',
  '<div>a<ul><li>b</li></ul>c</div>texto <b>suelto</b>',
];
const md = [
  '# Uno\n\nDos **tres** *cuatro* ~~cinco~~ `se**is` \\*siete\\*\nocho  \nnueve',
  '- a\n  - b\n- c\n\n1. x\n2. y\n\n4. z',
  '- [ ] hacer\n- [x] hecho\n\n* a\n* [ ] b',
  '> a\n> - b\n\n```\nx < y\n```\n\n---\n***',
  '| A | B\\|C |\n|---|:---|\n| **1** | 2 |\n\nfin',
  '[a](https://x.y/M_(b)_c) ![f](<https://x.y/a b.png>) [b](javascript:x) __init__ _i_ a_b_c',
  '**a *b* c** 2 * 3 * 4 **x y',
  'a & b < c "d" &amp;',
  '# \n#no\n1) a\n- b\n\ttab',
];
console.log(JSON.stringify({ toMarkdown: html.map((h) => [h, htmlToMarkdown(h)]), toHtml: md.map((m) => [m, markdownToHtml(m)]) }, null, 1));
