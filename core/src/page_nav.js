// Voice navigation inside a web page (page_nav.rs runs it over the Chrome
// link): the parts of the page that have a name, words on it, and its ends.
// It only scrolls and marks a match; it never clicks, types or changes text.
(() => {
  if (window.__oxNav && window.__oxNav.v === 3) return;
  const N = { v: 3, els: [], find: null };
  window.__oxNav = N;
  const H = () => document.documentElement.clientHeight || innerHeight;
  const W = () => document.documentElement.clientWidth || innerWidth;

  const shown = (el) => {
    if (!el || !el.isConnected) return false;
    if (el.checkVisibility && !el.checkVisibility({ checkOpacity: false, checkVisibilityCSS: true })) return false;
    const r = el.getBoundingClientRect();
    return r.width > 1 && r.height > 1;
  };
  // The document and every open shadow root in it.
  const roots = () => {
    const out = [document];
    for (let i = 0; i < out.length && out.length < 400; i++) {
      for (const el of out[i].querySelectorAll('*')) if (el.shadowRoot) out.push(el.shadowRoot);
    }
    return out;
  };
  const up = (el) => el.parentElement || (el.getRootNode() instanceof ShadowRoot ? el.getRootNode().host : null);
  const canScroll = (el) => {
    if (!el || el.scrollHeight - el.clientHeight < 24) return false;
    if (el === document.scrollingElement) return true;
    const o = getComputedStyle(el).overflowY;
    return o === 'auto' || o === 'scroll' || o === 'overlay';
  };
  // What a reader scrolls: the document, or in an app-like page the
  // largest scrolling box in view.
  N.scroller = () => {
    const d = document.scrollingElement || document.documentElement;
    let best = null, area = 0;
    for (const root of roots()) for (const el of root.querySelectorAll('*')) {
      if (el === d || el === document.body || el.clientHeight < 120 || !canScroll(el) || !shown(el)) continue;
      const r = el.getBoundingClientRect();
      const a = Math.max(0, Math.min(r.right, W()) - Math.max(r.left, 0)) * Math.max(0, Math.min(r.bottom, H()) - Math.max(r.top, 0));
      if (a > area) { area = a; best = el; }
    }
    if (canScroll(d) && getComputedStyle(d).overflowY !== 'hidden') {
      // A page that scrolls a little around a big inner box: the box.
      const own = d.scrollHeight - d.clientHeight;
      if (!best || own > 200 || area < 0.4 * W() * H()) return d;
    }
    return best || d;
  };
  const box = (s) => {
    if (s === document.scrollingElement || s === document.documentElement) return { top: 0, bottom: H(), left: 0, right: W() };
    const r = s.getBoundingClientRect();
    return { top: Math.max(0, r.top), bottom: Math.min(H(), r.bottom), left: r.left, right: r.right };
  };
  // The box around an element that scrolls. `seen` remembers it for every
  // element on the way, for a whole list of them.
  const over = (el, seen = new Map()) => {
    const way = [];
    let p = up(el), s = null;
    for (; p && !s; p = up(p)) {
      if (seen.has(p)) s = seen.get(p);
      else { way.push(p); if (canScroll(p)) s = p; }
    }
    s = s || document.scrollingElement || document.documentElement;
    for (const w of way) seen.set(w, s);
    return s;
  };
  // How far something fixed or sticky reaches down over the box's top.
  const covered = (s, el, r) => {
    const b = box(s);
    let low = b.top;
    const xs = [r.left + Math.min(20, r.width / 2), r.left + r.width / 2, (b.left + b.right) / 2];
    for (const x of xs) for (let y = b.top + 2; y < b.top + (b.bottom - b.top) * 0.5; y += 12) {
      if (y < low - 1 || x < 0 || x >= W()) continue;
      let e = document.elementFromPoint(x, y);
      while (e && e.shadowRoot) { const i = e.shadowRoot.elementFromPoint(x, y); if (!i || i === e) break; e = i; }
      for (; e; e = up(e)) {
        if (el && (e === el || e.contains(el))) break;
        const p = getComputedStyle(e).position;
        if (p === 'fixed' || p === 'sticky') {
          const q = e.getBoundingClientRect();
          // A bar over the top, not a side menu or a full-page layer.
          if (q.bottom < b.top + (b.bottom - b.top) * 0.5 && q.top <= y) low = Math.max(low, q.bottom);
          break;
        }
      }
    }
    return low;
  };
  const move = (s, dy) => s.scrollBy({ top: dy, behavior: 'instant' });
  const settle = () => new Promise((r) => { let done = false; const f = () => { if (!done) { done = true; r(); } }; requestAnimationFrame(() => requestAnimationFrame(f)); setTimeout(f, 80); });

  // Put rect() of el at `at` of the way down the box (0 = just under what
  // covers its top), and say where it ended.
  const bring = async (el, rect, at) => {
    el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
    const s = over(el);
    let r = rect();
    // Lazy content above can move the target while it settles.
    for (let i = 0; i < 4; i++) {
      const b = box(s);
      const low = covered(s, el, r);
      const want = at === 0 ? low + 12 : low + (b.bottom - low) * at;
      const d = r.top - want;
      if (Math.abs(d) >= 2) move(s, d);
      await settle();
      const n = rect();
      if (Math.abs(n.top - r.top) < 1 && i > 0) { r = n; break; }
      r = n;
      if (Math.abs(r.top - want) < 2 && i > 0) break;
    }
    const b = box(s);
    const low = covered(s, el, r);
    return { ok: r.height > 0 && r.top >= low - 2 && r.top < b.bottom - 4 && r.bottom > 0, top: Math.round(r.top), under: Math.round(low), height: H(), y: Math.round(s.scrollTop) };
  };

  // Every part of the page with a name, in page order, with where it is
  // against the top of the view.
  N.parts = () => {
    N.els = [];
    const out = [], seen = new Map(), tops = new Map();
    const clip = (t) => (t || '').replace(/\s+/g, ' ').trim().slice(0, 160);
    const add = (el, text, kind) => {
      const t = clip(text);
      if (!t || !shown(el) || out.length >= 3000) return;
      const s = over(el, seen);
      if (!tops.has(s)) tops.set(s, box(s).top);
      N.els.push(el);
      out.push({ text: t, kind, y: Math.round(el.getBoundingClientRect().top - tops.get(s)) });
    };
    const label = (el) => {
      const by = el.getAttribute('aria-labelledby');
      if (by) { const t = by.split(/\s+/).map((i) => document.getElementById(i)?.textContent || '').join(' '); if (t.trim()) return t; }
      return el.getAttribute('aria-label') || '';
    };
    for (const root of roots()) {
      for (const el of root.querySelectorAll('h1,h2,h3,h4,h5,h6,[role=heading],summary,legend,caption,figcaption,dt,section,article,main,aside,footer,header,form,[role=region],[role=contentinfo],[role=complementary],[id]')) {
        const tag = el.tagName.toLowerCase();
        if (/^h[1-6]$/.test(tag) || el.getAttribute('role') === 'heading') {
          // A permalink mark (¶, #) is not part of the title.
          add(el, (el.innerText || el.textContent).replace(/[¶#🔗]\s*$/u, ''), 'heading');
        } else if (/^(summary|legend|caption|figcaption|dt)$/.test(tag)) {
          add(el, el.innerText, 'label');
        } else {
          if (el.closest && el.closest('nav,[role=navigation],[role=menu]')) continue;
          const l = label(el);
          if (l && !/^(a|button|input|select|textarea|svg|img|path|g)$/.test(tag)) add(el, l, 'landmark');
          if (tag === 'footer' && up(el) === document.body) add(el, 'footer', 'landmark');
          const id = el.id;
          if (id && id.length <= 60 && /[a-z]{3}/i.test(id) && !/^(a|button|input|select|textarea|svg|path|g|symbol|lineargradient|clippath)$/.test(tag)) add(el, id.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[-_.:]+/g, ' '), 'id');
        }
      }
    }
    return out;
  };
  N.go = async (i) => {
    const el = N.els[i];
    if (!el || !shown(el)) return { ok: false };
    return bring(el, () => el.getBoundingClientRect(), 0);
  };

  N.edge = async (where) => {
    const s = N.scroller();
    const from = s.scrollTop;
    // Twice: a page can grow when its end comes into view.
    for (let i = 0; i < 2; i++) {
      const max = s.scrollHeight - s.clientHeight;
      s.scrollTo({ top: where === 'top' ? 0 : where === 'bottom' ? max : max / 2, behavior: 'instant' });
      await settle();
    }
    const max = s.scrollHeight - s.clientHeight;
    return { ok: max > 0 || where === 'top', from: Math.round(from), y: Math.round(s.scrollTop), max: Math.round(max) };
  };

  // One smooth scroll by a share of what is visible under a sticky header.
  N.page = async (share) => {
    const s = N.scroller();
    const b = box(s);
    const mid = { left: (b.left + b.right) / 2, width: 0 };
    const view = b.bottom - covered(s, null, mid);
    const max = s.scrollHeight - s.clientHeight;
    const from = s.scrollTop;
    const to = Math.max(0, Math.min(max, from + share * view));
    const ms = matchMedia('(prefers-reduced-motion: reduce)').matches || document.hidden ? 0 : 380;
    const t0 = performance.now();
    if (Math.abs(to - from) >= 1) {
      await new Promise((done) => {
        let user = false;
        const stop = () => { user = true; };
        addEventListener('wheel', stop, { once: true, passive: true });
        const step = () => {
          const k = ms ? Math.min(1, (performance.now() - t0) / ms) : 1;
          const e = k < 0.5 ? 2 * k * k : 1 - 2 * (1 - k) * (1 - k);
          if (!user) s.scrollTo({ top: from + (to - from) * e, behavior: 'instant' });
          if (k < 1 && !user) requestAnimationFrame(step);
          else { removeEventListener('wheel', stop); done(); }
        };
        step();
      });
    }
    return { ok: max > 0, from: Math.round(from), y: Math.round(s.scrollTop), max: Math.round(max), view: Math.round(view), ms: Math.round(performance.now() - t0) };
  };

  // --- words on the page
  const foldMap = new Map();
  const foldChar = (c) => {
    let f = foldMap.get(c);
    if (f === undefined) {
      f = c.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/đ/g, 'd');
      if (/\s/.test(f) || c === '\u00a0') f = ' ';
      foldMap.set(c, f);
    }
    return f;
  };
  const collect = () => {
    const nodes = [], exact = [], folded = [], at = [];
    let last = ' ', total = 0, block = null;
    const push = (e, f, n, o) => { exact.push(e); folded.push(f); at.push(n, o); last = f; };
    for (const root of roots()) {
      const w = document.createTreeWalker(root === document ? document.body : root, NodeFilter.SHOW_TEXT, {
        acceptNode: (n) => {
          const p = n.parentElement || (n.parentNode instanceof ShadowRoot ? n.parentNode.host : null);
          if (!p || !n.data.trim() || /^(script|style|noscript|textarea|template|option|title)$/i.test(p.tagName)) return NodeFilter.FILTER_REJECT;
          return NodeFilter.FILTER_ACCEPT;
        },
      });
      const seen = new Map();
      for (let n = w.nextNode(); n && total < 3e6; n = w.nextNode()) {
        const p = n.parentElement || n.parentNode.host;
        let ok = seen.get(p);
        if (ok === undefined) { ok = shown(p) || (p.checkVisibility ? p.checkVisibility({ checkVisibilityCSS: true }) : true); seen.set(p, ok); }
        if (!ok) continue;
        // Words in two blocks are not one phrase.
        let b = p;
        while (b && getComputedStyle(b).display.startsWith('inline')) b = up(b);
        if (b !== block && last !== '\n') push('\n', '\n', -1, 0);
        block = b;
        const i = nodes.push(n) - 1;
        const t = n.data.normalize('NFC') === n.data ? n.data : null;
        const src = t || n.data;
        total += src.length;
        for (let o = 0; o < src.length; o++) {
          const c = src[o], f = foldChar(c);
          if (!f) continue;
          if (f === ' ') { if (last !== ' ' && last !== '\n') push(' ', ' ', i, o); continue; }
          for (const g of f) push(c.toLowerCase(), g, i, o);
        }
      }
      push('\n', '\n', -1, 0);
    }
    return { nodes, exact, folded: folded.join(''), at };
  };
  const word = (c) => c !== undefined && /[\p{L}\p{N}]/u.test(c);
  const search = (q) => {
    const t = collect();
    const lower = [...q.normalize('NFC').toLowerCase().replace(/\s+/g, ' ').trim()];
    const f = lower.map(foldChar).join('');
    if (!f || t.folded.length !== t.exact.length) return [];
    const hits = [];
    for (let i = t.folded.indexOf(f); i >= 0 && hits.length < 5000; i = t.folded.indexOf(f, i + 1)) {
      const end = i + f.length - 1;
      let same = lower.length === f.length;
      for (let k = 0; same && k < f.length; k++) if (t.exact[i + k] !== lower[k]) same = false;
      const start = !word(t.folded[i - 1]), whole = start && !word(t.folded[end + 1]);
      const r = document.createRange();
      r.setStart(t.nodes[t.at[2 * i]], t.at[2 * i + 1]);
      r.setEnd(t.nodes[t.at[2 * end]], t.at[2 * end + 1] + 1);
      hits.push({ r, same, start, whole });
    }
    // The words as said come before look-alikes: "giá" before "già", whole
    // words before parts of longer ones.
    let best = hits;
    const marked = lower.join('') !== f;
    if (marked && best.some((h) => h.same)) best = best.filter((h) => h.same);
    if (best.some((h) => h.whole)) best = best.filter((h) => h.whole);
    else best = best.filter((h) => h.start);
    return best.map((h) => h.r).filter((r) => { const b = r.getBoundingClientRect(); return b.width > 0 && b.height > 0; });
  };
  const mark = (r) => {
    if (!window.Highlight || !CSS.highlights) { const s = getSelection(); s.removeAllRanges(); s.addRange(r); return; }
    CSS.highlights.set('oxidive-find', new Highlight(r));
    const root = r.startContainer.getRootNode();
    const host = root instanceof ShadowRoot ? root : document;
    if (!host.__oxSheet) {
      const c = new CSSStyleSheet();
      c.replaceSync('::highlight(oxidive-find){background-color:#ffd54a;color:#111}');
      host.adoptedStyleSheets = [...host.adoptedStyleSheets, c];
      host.__oxSheet = c;
    }
    clearTimeout(N.unmark);
    N.unmark = setTimeout(() => CSS.highlights.delete('oxidive-find'), 30000);
  };
  // step 0: a new search from what is in view on; 1 and -1: the next and
  // the previous match, around the ends.
  N.look = async (q, step) => {
    const last = N.find;
    const ranges = search(q);
    if (!ranges.length) { N.find = null; return { ok: false, count: 0 }; }
    let i;
    if (step && last && last.q === q) {
      // By place, not by number: the page may have changed since.
      const same = ranges.findIndex((r) => r.startContainer === last.r.startContainer && r.startOffset === last.r.startOffset);
      i = same >= 0 ? (same + step + ranges.length) % ranges.length : Math.min(last.i, ranges.length - 1);
    } else {
      const el = ranges[0].startContainer.parentElement || ranges[0].startContainer.parentNode.host;
      const top = box(over(el)).top;
      i = ranges.findIndex((r) => r.getBoundingClientRect().top >= top - 1);
      if (i < 0) i = 0;
    }
    const r = ranges[i];
    N.find = { q, i, r };
    const el = r.startContainer.parentElement || r.startContainer.parentNode.host;
    const where = await bring(el, () => r.getBoundingClientRect(), 0.35);
    // A match right at the top cannot sit a third of the way down.
    mark(r);
    return { ...where, count: ranges.length, index: i + 1, text: r.toString().slice(0, 120) };
  };

  // Google Slides in this tab: presenting, editing, or neither.
  N.slides = () => {
    if (!/^docs\.google\.com$/.test(location.hostname) || !/^\/presentation\//.test(location.pathname)) return null;
    const live = /\/(present|embed|pub)\b/.test(location.pathname) || !!document.querySelector('.punch-present-iframe, .punch-full-screen-element, .punch-viewer-container');
    return { presenting: live, full: !!document.fullscreenElement };
  };
})()
