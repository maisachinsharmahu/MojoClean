// The whole page's motion: about 200 lines, no library.
// Every scene gets a number from 0 to 1 while you scroll through it and draws itself from that alone,
// so it runs backwards just as well. Nothing runs while the page stands still.
(() => {
  const $ = (q, el = document) => el.querySelector(q), $$ = (q, el = document) => [...el.querySelectorAll(q)];
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches, small = matchMedia('(max-width:860px)');
  const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x)), mix = (a, b, t) => a + (b - a) * t;
  const part = (p, a, b) => clamp((p - a) / (b - a));
  const back = t => 1 + 2.7 * (t - 1) ** 3 + 1.7 * (t - 1) ** 2, soft = t => t * t * (3 - 2 * t);
  const put = (el, x, y, r = 0, sx = 1, sy = sx) => { el.style.transform = `translate(${x.toFixed(1)}px,${y.toFixed(1)}px) rotate(${r.toFixed(2)}deg) scale(${sx.toFixed(3)},${sy.toFixed(3)})`; };
  const make = (tag, cls, parent) => { const e = document.createElement(tag); e.className = cls; if (tag === 'img') { e.alt = ''; } parent.append(e); return e; };
  let W = innerWidth, H = innerHeight;

  // Words come up one after the other.
  $$('.says h2').forEach(h => { h.innerHTML = h.textContent.split(' ').map((w, i) => `<span style="--i:${i}">${w}</span>`).join(' '); });
  const say = (box, n) => { if (box.now === n) return; box.now = n; $$('h2', box).forEach((h, i) => h.classList.toggle('on', i === n)); };

  // How a thing falls: faster and faster, a squash, two small hops, still.
  function fall(t, from) {
    if (t <= 0) return [-from, 0];
    if (t < .62) return [-from * (1 - (t / .62) ** 2), 0];
    const k = (t - .62) / .38, hop = k < .6 ? k / .6 : (k - .6) / .4;
    return [-(k < .6 ? 34 : 9) * 4 * hop * (1 - hop), Math.exp(-7 * k) * Math.cos(k * 11)];
  }

  // name, centre x, bottom y (parts of the world), size, turn, when it lands, on phones: x, y, size
  const things = [
    ['box', .2, .05, .21, -5, 1, .15, .1, .32], ['film', .8, .05, .2, 7, 2, .84, .11, .3], ['roll', .9, .16, .17, 10, 3, .88, .24, .27],
    ['weight', .5, .015, .23, -3, 4, .5, .03, .35], ['photo', .35, .02, .16, -14, 4.2, .31, .05, .25], ['pad', .655, .025, .17, 9, 4.35, .69, .045, .27],
    ['folder', .1, .17, .19, -11, 4.5, .12, .24, .28], ['disk', .27, .22, .15, 13, 4.65, .3, .2, .24], ['note', .72, .22, .14, -9, 4.8, .7, .19, .23],
    ['bulb', .41, .19, .13, -16, 4.95, .47, .22, .21], ['mug', .57, .2, .14, 6, 5.1, .6, .25, .22],
  ];
  let free = 214;
  const meter = $('#blocks'); for (let i = 0; i < 14; i++) make('i', '', meter);
  const showFree = gb => { gb = Math.round(gb); if (gb === free && meter.done) return; free = gb; meter.done = 1; $('#free').textContent = gb + ' GB'; $$('i', meter).forEach((b, i) => b.classList.toggle('on', i < Math.max(1, gb / 214 * 14))); meter.classList.toggle('low', gb < 40); };

  const scenes = {
    hero(el) {
      const imgs = $$('.hero-art img', el); let mx = 0, my = 0;
      if (matchMedia('(hover:hover)').matches) el.addEventListener('pointermove', e => { mx = e.clientX / W - .5; my = e.clientY / H - .5; el.at = -1; wake(); });
      return p => imgs.forEach((im, i) => { const d = +im.dataset.deep; put(im, -mx * d, -my * d - p * d * 9, (i % 2 ? 1 : -1) * p * d * .9 - mx * d * .1); });
    },
    pile(el) {
      const world = $('.world', el), says = $('.says', el), full = $('.full', el), eater = $('#eater'), happy = $('#happy'), laptop = $('.laptop', el);
      const items = things.map(t => { const im = make('img', 'thing', world); im.src = `art/${t[0]}.webp`; return im; });
      world.append(eater, happy);
      return p => {
        const w = world.clientWidth, h = world.clientHeight, s = p * 9.4, phone = small.matches;
        say(says, s < .55 ? 0 : s < 1.6 ? 1 : s < 2.6 ? 2 : s < 3.5 ? 3 : s < 4.7 ? 4 : s < 6 ? 5 : s < 8.25 ? 6 : 7);
        const come = part(s, 5.9, 6.5), mw = w * (phone ? .62 : .42), mouthX = w * .5, mouthY = h * (phone ? .92 : .97) - mw * .53;
        let eaten = 0, landed = 0, shake = 0;
        items.forEach((im, i) => {
          const [, x, y, z, turn, at, px, py, pz] = things[i], size = w * (phone ? pz : z), X = w * (phone ? px : x), Y = h * (1 - (phone ? py : y)) - size / 2;
          im.style.width = size + 'px'; im.style.left = -size / 2 + 'px'; im.style.top = -size / 2 + 'px';
          const t = part(s, at - .62, at + .32), [fy, sq] = fall(t, h * 1.15), air = clamp(1 - t / .62), side = i % 2 ? 1 : -1;
          let nx = X + Math.sin(air * 5) * 60 * air * side, ny = Y + fy, r = turn + air * 120 * side, sx = 1 + sq * .1, sy = 1 - sq * .13;
          if (t >= .62) landed++; if (i === 3) shake = sq;
          const e = part(s, 6.5 + i * .13, 7 + i * .13);
          if (e > 0) { const g = e * e; nx = mix(nx, mouthX, soft(e)); ny = mix(ny, mouthY, g) - Math.sin(e * Math.PI) * h * .2; r += side * e * 260; sx = sy = mix(1, .1, g); if (e === 1) eaten++; }
          im.style.opacity = e === 1 || t === 0 ? 0 : 1; im.style.zIndex = e > 0 ? 6 : i < 3 ? 2 : 3; put(im, nx, ny, r, sx, sy);
        });
        put(laptop, 0, shake * 9, shake * .7);
        full.style.opacity = clamp(part(s, 4.95, 5.2) - part(s, 8, 8.2));
        const chew = Math.sin(clamp(s - 6.9, 0, 1.6) * 20) * (eaten > 0 && eaten < items.length ? .035 : 0), fat = 1 + eaten * .013, yay = part(s, 8.2, 8.7);
        eater.style.opacity = come > 0 && yay < .15 ? 1 : 0; happy.style.opacity = yay >= .15 ? 1 : 0; eater.style.zIndex = 4;
        put(eater, 0, (1 - back(come)) * h * .75, Math.sin(come * 9) * 7 * (1 - come), fat + chew, fat - chew);
        put(happy, 0, -Math.abs(Math.sin(yay * Math.PI * 2)) * h * .08 * (1 - yay * .5), Math.sin(yay * 12) * 5 * (1 - yay), fat);
        showFree(eaten ? mix(18, 203, eaten / items.length) : 214 - landed * (196 / items.length));
      };
    },
    scan(el) {
      const cards = $$('.cards article', el), grid = $('.cards', el), press = $('.press', el);
      const nums = cards.map(c => $('[data-count]', c));
      return p => {
        cards.forEach((c, i) => {
          const t = part(p, .04 + i * .085, .3 + i * .085), k = back(t), cx = grid.clientWidth / 2 - c.offsetLeft - c.offsetWidth / 2, cy = grid.clientHeight / 2 - c.offsetTop - c.offsetHeight / 2;
          put(c, cx * (1 - k), cy * (1 - k) + (1 - part(p, 0, .06)) * H * .5, (i - 2) * 5 * (1 - k), mix(.86, 1, k)); c.style.zIndex = t < 1 ? 9 - i : 1;
          turn($('.spin', c), p * 1.7 + i * .16);
          const n = nums[i]; if (n) { const v = +n.dataset.count, u = n.dataset.unit || ''; n.textContent = (v * soft(t)).toFixed(u ? 1 : 0) + u; }
        });
        const t = part(p, .7, .84), push = part(p, .88, .92) - part(p, .92, .97);
        put(press, 0, (1 - back(t)) * 260, 0, 1 + push * .08, 1 - push * .14);
      };
    },
    map(el) {
      const space = $('.space', el), says = $('.says', el);
      const list = [['Movies', '61.4 GB', .5, .52, .36, '#ef7d1a'], ['Pictures', '48.2 GB', .82, .6, .28, '#b98200'], ['Library', '37.9 GB', .185, .45, .25, '#d2453a'], ['Code', '29.6 GB', .27, .76, .23, '#13835a'], ['Music', '18.3 GB', .74, .25, .19, '#0f4a94'], ['Documents', '12.7 GB', .36, .2, .17, '#6d4fd1'], ['Downloads', '9.8 GB', .655, .87, .15, '#8a5a34'], ['.gradle', '3.4 GB', .545, .12, .11, '#c0407a'], ['.rustup', '2.9 GB', .47, .9, .1, '#a9431a']];
      const inside = [['Old screen<br>recording', '22.6 GB', .39, .52, .235], ['Holiday,<br>uncut', '18.1 GB', .635, .5, .205], ['Holiday,<br>uncut copy', '18.1 GB', .53, .7, .205]];
      const bub = ([name, size, x, y, d, c], cls = '') => { const b = make('div', 'bub ' + cls, space); b.innerHTML = name + `<span>${size}</span>`; b.x = x; b.y = y; b.d = d; if (c) b.style.setProperty('--b', c); b.style.left = x * 100 + '%'; b.style.top = y * 100 + '%'; b.style.width = b.style.height = d * 100 + '%'; return b; };
      const out = list.map(b => bub(b)), inn = inside.map(b => bub(b, 'in'));
      const room = make('div', 'room', space); room.innerHTML = 'Movies<span>61.4 GB</span>';
      return p => {
        const w = space.clientWidth, go = soft(part(p, .44, .68)), zoom = 1 + go * 1.65;
        say(says, p < .4 ? 0 : p < .72 ? 1 : 2); room.style.opacity = part(p, .56, .64);
        out.forEach((b, i) => {
          b.style.setProperty('--d', b.d * w + 'px');
          const t = part(p, i * .028, .17 + i * .028), a = Math.sin(p * 16 + i * 2) * 5 * (1 - go), dx = b.x - .5, dy = b.y - .52;
          const away = i ? go * w * 1.1 : 0, l = Math.hypot(dx, dy) || 1;
          put(b, dx / l * away + a, dy / l * away + (1 - t) * 90 + a, 0, Math.max(0, back(t)) * (i ? 1 : zoom)); b.style.opacity = i ? 1 - clamp(go * 3.5) : t > 0 ? 1 : 0;
          if (!i) b.style.color = `rgba(255,255,255,${1 - clamp(go * 3)})`;
        });
        inn.forEach((b, i) => { b.style.setProperty('--d', b.d * w + 'px'); const t = part(p, .6 + i * .05, .74 + i * .05); put(b, (b.x - .5) * w * .2, (b.y - .5) * w * .2, 0, Math.max(0, back(t)) * 1.25); b.style.opacity = t > 0 ? 1 : 0; b.style.zIndex = 3; });
      };
    },
    copies(el) {
      const world = $('.world', el), says = $('.says', el), n = 5, bin = make('i', 'spin', world); bin.style.setProperty('--s', 'url(art/spin-cleanup.webp)'); bin.style.position = 'absolute';
      const pics = Array.from({ length: n }, () => { const i = make('img', 'thing', world); i.src = 'art/photo.webp'; return i; });
      const tag = make('span', 'tag', world); tag.textContent = 'The oldest stays';
      return p => {
        const w = world.clientWidth, h = world.clientHeight, z = Math.min(w * .3, h * .46), open = back(part(p, .02, .3)); say(says, p < .5 ? 0 : 1);
        const bz = z * .78, bx = w * (small.matches ? .74 : .84), by = h * (small.matches ? .8 : .72), come = back(part(p, .36, .5)), leave = part(p, .88, 1);
        bin.style.setProperty('--w', bz + 'px'); bin.style.left = bx - bz / 2 + 'px'; bin.style.top = by - bz / 2 + 'px';
        let hit = 0;
        pics.forEach((im, i) => {
          im.style.width = z + 'px'; im.style.left = w / 2 - z / 2 + 'px'; im.style.top = h * .59 - z / 2 + 'px';
          const spread = (i - 2) * open; let x = spread * w * (small.matches ? .1 : .155), y = Math.abs(spread) ** 1.7 * h * .02, r = spread * 9, s = .9;
          if (i === 2) { const t = back(part(p, .74, .88)); s = mix(.9, 1.15, t); r = mix(r, -4, t); im.style.zIndex = 2; }
          else { const o = [3, 2, 0, 1, 0][i], t = part(p, .5 + o * .06, .62 + o * .06), g = soft(t); x = mix(x, bx - w / 2, g); y = mix(y, by - h * .59 - bz * .3, t * t) - Math.sin(t * Math.PI) * h * .24; r += t * 220; s = mix(.9, .12, t * t); im.style.opacity = t === 1 ? 0 : 1; im.style.zIndex = t > 0 ? 5 : i; if (t > .9) hit = Math.max(hit, 1 - part(p, .62 + o * .06, .65 + o * .06)); }
          put(im, x, y, r, s);
        });
        put(bin, 0, (1 - come) * h * .6, Math.sin(hit * 6) * 6, 1 + hit * .07, 1 - hit * .09); turn(bin, p * 1.4);
        const t = back(part(p, .82, .93)); tag.style.left = '50%'; tag.style.top = h * .59 + z * .6 + 'px'; tag.style.transform = `translate(-50%,0) scale(${Math.max(0, t)})`; tag.style.zIndex = 6;
      };
    },
    dev(el) {
      const rows = $$('.rows li', el), weight = $('.weight', el), says = $('.says', el), stage = $('.stage', el), list = $('.rows', el);
      return p => {
        say(says, p < .26 ? 0 : p < .52 ? 1 : 2);
        const t = part(p, .08, .4), [fy, sq] = fall(t, stage.clientHeight * 1.1), done = rows.map((_, i) => part(p, .52 + i * .07, .58 + i * .07)), light = part(p, .8, 1);
        const top = stage.clientHeight - list.offsetTop - 12, press = t >= .62 ? 1 - part(p, .79, .84) : 0;
        put(weight, Math.sin(light * 7) * 34 + light ** .55 * W * .42, fy - top - light * light * stage.clientHeight * 1.2, Math.sin(light * 6) * 9 - 3, 1 + sq * .07, 1 - sq * .1); weight.style.opacity = t ? 1 : 0;
        rows.forEach((r, i) => { const a = 1 - i * .22; put(r, 0, press * (12 - i * 3) + sq * 22 * a, sq * (i % 2 ? .7 : -.7) * a, 1 + press * .012 * a); r.classList.toggle('tick', done[i] > .5); });
      };
    },
    menu(el) {
      const row = $('.panels', el), imgs = $$('img', row);
      return p => {
        const over = Math.max(0, row.scrollWidth - (W - 2 * parseFloat(getComputedStyle(row.parentNode).paddingLeft)));
        row.style.transform = `translateX(${-over * soft(part(p, .4, .92))}px)`;
        imgs.forEach((im, i) => { const d = over ? .04 : .11, t = part(p, i * d, .24 + i * d), sw = Math.sin(t * 13) * (1 - t) * 11; put(im, 0, -(1 - soft(Math.min(1, t * 1.7))) * H * 1.1, t ? sw : 0); });
      };
    },
    safe(el) {
      const lines = $$('.lines li', el), toy = $('.spin', el);
      return p => { turn(toy, p * 2); put(toy, 0, Math.sin(p * 9) * 14, Math.sin(p * 7) * 4); lines.forEach(l => l.classList.toggle('lit', l.getBoundingClientRect().top < H * .72)); };
    },
    night(el) {
      const sky = $('.stars', el), moon = $('.moon', el);
      for (let i = 0; i < 46; i++) { const s = make('i', '', sky); s.style.cssText = `left:${(i * 61.8) % 100}%;top:${(i * 37.7) % 78}%;--z:${2 + i % 3 * 1.5}px;--t:${1.6 + i % 5 * .7}s`; }
      return p => { const t = part(p, .1, .55); put(moon, (1 - t) * 90, (1 - back(t)) * -H * .6, (1 - t) * -50 + Math.sin(p * 6) * 5); };
    },
  };
  const turn = (el, t) => { el.style.backgroundPosition = `${((Math.floor(t * 14) % 14 + 14) % 14) / 13 * 100}% 0`; };

  // The clock and the scroll.
  const list = $$('[data-scene]').map(el => { el.draw = scenes[el.dataset.scene](el); el.pin = /--long/.test(el.getAttribute('style') || ''); el.cur = null; return el; });
  const times = $$('[data-time]').map(el => { const [h, m] = el.dataset.time.split(':'); return { el, min: +h * 60 + +m }; }), clock = $('#clock');
  const goal = el => { const r = el.getBoundingClientRect(); return el.pin ? clamp(-r.top / (r.height - H)) : el.dataset.scene === 'hero' ? clamp(-r.top / r.height) : clamp((H - r.top) / (H + r.height * .5)); };
  let running = false;
  function tell() {
    const y = H * .5; let a = times[0], b = null;
    for (const t of times) { t.top = t.el.getBoundingClientRect().top; if (t.top <= y) a = t; else { b = t; break; } }
    let m = a.min; if (b) m = mix(a.min, b.min, clamp((y - a.top) / (b.top - a.top)));
    m = Math.floor(m / 5) * 5; const h = Math.floor(m / 60); clock.textContent = `${h % 12 || 12}:${String(m % 60).padStart(2, '0')} ${h < 12 ? 'AM' : 'PM'}`;
  }
  function frame() {
    let busy = false;
    for (const el of list) {
      const r = el.getBoundingClientRect(), g = goal(el), near = r.top < H * 1.2 && r.bottom > -H * .2;
      if (el.cur === null || still) el.cur = g; else if (near) el.cur += (g - el.cur) * .16; else el.cur = g;
      if (Math.abs(g - el.cur) < .0004) el.cur = g; else busy = true;
      if (el.cur !== el.at || el.w !== W) { el.at = el.cur; el.w = W; el.draw(still && el.pin ? ({ pile: el.cur < .5 ? .6 : 1 }[el.dataset.scene] ?? .86) : el.cur); }
    }
    tell(); running = busy; if (busy) requestAnimationFrame(frame);
  }
  const wake = () => { if (!running) { running = true; requestAnimationFrame(frame); } };
  addEventListener('scroll', wake, { passive: true });
  addEventListener('resize', () => { W = innerWidth; H = innerHeight; list.forEach(e => e.at = -1); wake(); });
  showFree(214); wake(); addEventListener('load', () => { list.forEach(e => e.at = -1); wake(); });

  // Seen once.
  const eye = new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { e.target.classList.add('seen'); eye.unobserve(e.target); } }), { threshold: .35 });
  $$('[data-in]').forEach(e => eye.observe(e));

  // The race takes exactly as long as it took.
  const race = $('#race'); let loop;
  const start = () => {
    cancelAnimationFrame(loop); const lanes = $$('.lane', race), t0 = performance.now(); race.classList.remove('go'); lanes.forEach(l => l.classList.remove('done')); void race.offsetWidth; race.classList.add('go');
    if (still) return;
    const tick = now => { let on = false; lanes.forEach(l => { const b = $('b', l), end = +b.dataset.secs, s = Math.min(end, (now - t0) / 1000); b.textContent = Math.max(0, s).toFixed(1) + ' s'; if (s < end) on = true; else l.classList.add('done'); }); if (on) loop = requestAnimationFrame(tick); }; loop = requestAnimationFrame(tick);
  };
  new IntersectionObserver((es, o) => { if (es[0].isIntersecting) { o.disconnect(); start(); } }, { threshold: .6 }).observe(race); $('#again').onclick = start;
})();
