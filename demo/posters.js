// Draws the App Store style pictures: solid colour, one line, a whole window and a toy.
// node demo/posters.js   (needs playwright-core with a Chromium, demo shots in target/, toys in art/out)
const { chromium } = require('playwright-core'), fs = require('fs'), path = require('path');
const root = path.resolve(__dirname, '..'), url = p => 'file://' + encodeURI(path.join(root, p));
const D = 'target/shots/', L = 'target/shotsl/', T = n => `art/out/t-${n}.png`, INK = '#2b1404';
// name, colour, ink, headline, small line, window, toy, where the toy sits, Mojo's button
const wide = [
  ['result', '#ffc233', INK, 'A lighter Mac<br>in one click.', 'Junk, safety, speed, apps and copies, checked together.', D + 'result.png', T('cleanup'), 'r', 'Clean'],
  ['scanning', '#ffe3bd', INK, 'Watch it<br>work.', 'Every card shows the file it is reading right now.', D + 'during.png', 'art/out/mojo-search.png', 'r', 'Stop'],
  ['cleanup', '#a6ebc6', '#06301d', 'You see it all.<br>You decide.', 'Sort and filter by age, size and safety.', D + 'cleanup.png', T('cleanup'), 'r'],
  ['space', '#2472d8', '#fff', 'Your whole disk,<br>as bubbles.', 'The bigger the bubble, the more it holds.', D + 'space.png', 'art/out/mojo-party.png', 'r'],
  ['builds', '#083d45', '#fff', 'Old builds out.<br>Your code stays.', 'One row per project, by language and age.', L + 'builds.png', T('dev'), 'r'],
];
const tall = [
  ['applications', '#e3a50c', INK, 'Apps go.<br>Leftovers too.', 'The true size of every app.', D + 'applications.png', T('apps')],
  ['clutter', '#d2437b', '#fff', 'One copy<br>is enough.', 'Finds copies. The oldest always stays.', D + 'clutter.png', T('clutter')],
  ['protection', '#6d655b', '#fff', 'Know who starts<br>with your Mac.', 'Guards, startup programs and makers.', D + 'protection.png', T('protect')],
  ['speed', '#dd4727', '#fff', 'What is slowing<br>you down?', 'Every helper counted with its app.', D + 'speed.png', T('performance')],
  ['dev', '#a8e6e8', '#04292d', 'Push it before<br>you lose it.', 'Git work that lives only on this Mac.', D + 'dev.png', T('dev')],
  ['online', '#174f86', '#fff', 'Problems, found<br>early.', 'Your packages, checked after you say yes.', D + 'online.png', T('protect')],
];
const css = `@font-face{font-family:F;src:url(${url('ui/fonts/figtree.woff2')});font-weight:300 900}
*{margin:0;box-sizing:border-box}body{font-family:F;background:transparent}
.p{position:relative;overflow:hidden;border-radius:44px;background:var(--c);color:var(--i)}
h2{font-weight:800;letter-spacing:-.045em;line-height:.98}p{font-weight:600;letter-spacing:-.01em;line-height:1.3;opacity:.86}
.w{position:absolute;border-radius:1.8% / 2.8%;overflow:hidden;box-shadow:0 30px 60px -12px #0007,0 0 0 1px #0002}.w img{display:block;width:100%}
.w i{position:absolute;top:1.6%;width:1%;aspect-ratio:1;border-radius:50%}.toy,.pop{position:absolute;filter:drop-shadow(0 18px 18px #0004)}
.wide{width:1240px;height:1006px}.wide h2{position:absolute;left:64px;top:56px;font-size:84px}.wide p{position:absolute;left:68px;top:238px;font-size:25px}
.wide .w{left:120px;width:1000px;top:312px;height:auto}.wide .toy{right:44px;top:8px;height:350px}.wide.pops{height:1040px}
.tall{width:800px;height:900px}.tall h2{position:absolute;left:48px;top:50px;font-size:69px}.tall p{position:absolute;left:51px;font-size:25px;width:400px}
.tall .w{left:40px;width:720px;bottom:44px}.tall .toy{right:4px;height:330px;top:104px}
.menu{width:1240px;height:700px}.menu h2{position:absolute;left:0;right:0;text-align:center;top:52px;font-size:78px}.menu p{position:absolute;left:0;right:0;text-align:center;top:142px;font-size:25px}
.menu .row{position:absolute;left:34px;right:34px;top:216px;display:flex;gap:16px;align-items:flex-start}.menu .row img{width:221.6px;border-radius:14px;box-shadow:0 18px 34px -10px #0008}`;
const lights = '<i style="left:1.2%;background:#ff5f57"></i><i style="left:2.8%;background:#febc2e"></i><i style="left:4.4%;background:#28c840"></i>';
const page = (kind, [name, c, ink, title, line, shot, toy, , pop]) => {
  const rows = title.split('<br>').length;
  return `<div class="p ${kind} ${pop ? 'pops' : ''}" id="${name}" style="--c:${c};--i:${ink}"><h2>${title}</h2><p ${kind === 'tall' ? `style="top:${rows > 1 ? 206 : 136}px"` : ''}>${line}</p>
  <div class="w"><img src="${url(shot)}">${lights}</div><img class="toy" src="${url(toy)}">${pop ? `<img class="pop" style="width:174px;left:${120 + 1000 * .5975 - 76}px;bottom:-10px" src="${url(`target/panel/pop-${pop}.png`)}">` : ''}</div>`;
};
const menu = (id, c, ink, dir) => `<div class="p menu" id="${id}" style="--c:${c};--i:${ink}"><h2>Your Mac at a glance.</h2><p>Always in the menu bar. Asleep until you click.</p><div class="row">${['main', 'disk', 'memory', 'processor', 'network'].map(n => `<img src="${url(`target/panel/${dir}p-${n}.png`)}">`).join('')}</div></div>`;
(async () => {
  const all = [...wide.map(p => page('wide', p)), ...tall.map(p => page('tall', p)), menu('menu', '#ffd9a0', INK, ''), menu('menu-light', '#3a2414', '#fff4e6', 'light/')];
  const file = path.join(root, 'target/posters/index.html');
  fs.writeFileSync(file, `<!doctype html><meta charset="utf-8"><style>${css}</style>${all.join('')}`);
  const cache = process.env.HOME + '/Library/Caches/ms-playwright/', shell = fs.readdirSync(cache).filter(d => d.startsWith('chromium_headless_shell')).pop();
  const dir = cache + shell + '/' + fs.readdirSync(cache + shell).find(d => d.startsWith('chrome')), bin = fs.readdirSync(dir).find(f => f === 'chrome-headless-shell' || f === 'headless_shell');
  const b = await chromium.launch({ executablePath: dir + '/' + bin }), p = await b.newPage({ viewport: { width: 1300, height: 1000 }, deviceScaleFactor: 1.6 });
  await p.goto('file://' + encodeURI(file)); await p.evaluate(() => document.fonts.ready);
  for (const e of await p.$$('.p')) await e.screenshot({ path: path.join(root, 'target/posters', await e.getAttribute('id') + '.png'), omitBackground: true });
  await b.close();
})();
