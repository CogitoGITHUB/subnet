window.showError=(x)=>{let d=document.getElementById("err-box");if(!d){d=document.createElement("div");d.id="err-box";d.style.cssText="position:fixed;left:8px;top:8px;z-index:99;color:#ff5555;background:#000;font:13px monospace;white-space:pre-wrap;max-width:90vw";document.body.appendChild(d);}d.textContent+="ERROR: "+x+" | ";};addEventListener("error",(v)=>showError(v.message||v.error));addEventListener("unhandledrejection",(v)=>showError((v.reason&&v.reason.message)||v.reason));
(async () => {
  const cv = document.getElementById("c"), g = cv.getContext("2d");
  const dec = new TextDecoder(), enc = new TextEncoder();
  let e, ox = 0, oy = 0, z = 1, pts = [];
  let T = {}, tsig = "", pend = null;
  let ver = 0, lsig = "", wl = null;
  let foc = '', lastS = null, lt = 0;
  let ov = null, st = null, mv = false;
  let userView = false;
  const mk = (tag, css, txt) => {
    const e = document.createElement(tag);
    if (css) e.style.cssText = css;
    if (txt !== undefined) e.textContent = txt;
    return e;
  };
  const block = (b, top, path) => {
    const dim = ink("dim"), fg = ink("text"), err = ink("error");
    const bg = T.bg && T.bg !== "none" ? T.bg : "Canvas";
    const rad = T.corner === "square" ? "0" : "12px";
    if (b.n === "contract") return mk("div");
    if (b.n === "answer" && !b.x) return mk("div");
    if (b.n === "title" && top) {
      const h = mk("div", "text-align:center;padding:30px 14px 32px;border:1px solid " + dim + ";border-radius:" + rad);
      h.appendChild(mk("div", "font-size:26px;font-weight:700;letter-spacing:.2em;line-height:1.35;text-transform:uppercase;color:" + fg, b.x));
      b.d.forEach((p) => {
        if (p[0] !== "name") h.appendChild(mk("div", "margin-top:12px;font-size:13px;color:" + dim, p[0] + ": " + p[1]));
      });
      if (doc) {
        h.dataset.b = path;
        doc.blocks.set(path, { el: h, lab: b.n, b: b });
        doc.order.push(path);
        h.appendChild(linkAt(path));
      }
      return h;
    }
    const sec = b.n === "chapter" || b.n === "appendix" || b.n === "part";
    let kids = b.c, head = "", off = 0;
    if (sec && kids.length && kids[0].n === "title") { head = kids[0].x; kids = kids.slice(1); off = 1; }
    const hot = b.n === "todo" && b.d.some((p) => p[1] === "open");
    const e = mk("div", "position:relative;border:1px " + (b.n === "answer" ? "dashed " : "solid ") + (hot ? err : dim) + ";border-radius:" + rad + ";padding:20px 16px 14px;margin-top:" + (sec ? "28px" : "20px"));
    const lab = (b.l ? b.l + " \u00b7 " : "") + (sec ? (head || b.n) : b.n);
    const labEl = mk("span", "position:absolute;top:-10px;left:16px;max-width:calc(100% - 76px);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding:0 8px;font-size:12px;background:" + bg + ";color:" + (hot ? err : dim), lab);
    e.appendChild(labEl);
    if (b.x) {
      const code = b.n === "code", mute = b.n === "comment";
      e.appendChild(mk("div", code ? "font:13px monospace;white-space:pre;overflow-x:auto;color:" + fg : "white-space:pre-wrap;color:" + (mute ? dim + ";font-style:italic" : fg), b.x));
    }
    b.d.forEach((p) => {
      if (p[0] === "name" || p[0] === "for" || p[0] === "asked") return;
      e.appendChild(mk("div", "margin-top:8px;font-size:12px;color:" + (p[1] === "open" ? err : dim), p[0] + ": " + p[1]));
    });
    if (kids.length) {
      if (!document.getElementById("fold-css")) {
        const s = document.createElement("style");
        s.id = "fold-css";
        s.textContent = ".fold{cursor:pointer;user-select:none;-webkit-user-select:none;-webkit-tap-highlight-color:transparent}" +
          ".fold::after{content:\"\";position:absolute;left:-16px;right:-16px;top:-12px;bottom:-14px}";
        document.head.appendChild(s);
      }
      const wrap = mk("div");
      wrap.dataset.kids = "1";
      kids.forEach((k, i) => wrap.appendChild(block(k, false, path + "." + (i + off))));
      e.appendChild(wrap);
      let open = true;
      const mark = () => {
        labEl.textContent = (open ? "\u25be " : "\u25b8 ") + lab;
        wrap.style.display = open ? "" : "none";
        labEl.setAttribute("aria-expanded", open ? "true" : "false");
      };
      labEl.className = "fold";
      labEl.setAttribute("role", "button");
      labEl.tabIndex = 0;
      labEl.title = "collapse / expand";
      e.__toggle = () => { open = !open; mark(); };
      e.__isOpen = () => open;
      labEl.onclick = () => e.__toggle();
      labEl.onkeydown = (v) => {
        if (v.key !== "Enter" && v.key !== " ") return;
        v.preventDefault();
        v.stopPropagation();
        e.__toggle();
      };
      mark();
    } else kids.forEach((k, i) => e.appendChild(block(k, false, path + "." + (i + off))));
    if (doc) {
      e.dataset.b = path;
      doc.blocks.set(path, { el: e, lab: lab, b: b });
      doc.order.push(path);
      e.appendChild(linkAt(path));
    }
    return e;
  };
  const draw = (t) => {
    const root = mk("div", "max-width:760px;margin:0 auto;padding-bottom:40px");
    let j = null;
    try { j = JSON.parse(t); } catch (x) { j = null; }
    if (!Array.isArray(j)) {
      root.appendChild(mk("div", "color:" + ink("error"), t));
      return root;
    }
    j.forEach((b, i) => root.appendChild(block(b, i === 0, String(i))));
    return root;
  };
  let doc = null, openTok = 0;
  const wide = () => innerWidth > 560;
  const saveScroll = () => {
    if (!ov || !doc) return;
    try { localStorage.setItem("runfile-scroll:" + doc.k, String(ov.scrollTop)); } catch (x) {}
  };
  const closeFile = () => { if (ov) { saveScroll(); ov.remove(); ov = null; doc = null; if (menuBtn) menuBtn.style.display = ""; } };
  const hashOf = (k, path) => "#k=" + encodeURIComponent(k) + (path ? "&b=" + encodeURIComponent(path) : "");
  const linkAt = (path) => {
    const bg = T.bg && T.bg !== "none" ? T.bg : "Canvas";
    const a = mk("span", "position:absolute;top:-20px;right:8px;width:40px;height:40px;display:flex;align-items:center;justify-content:center;font-size:14px;background:" + bg + ";color:" + ink("dim") + ";cursor:pointer;border-radius:8px;z-index:2", "#");
    a.title = "copy a link to this block";
    a.onclick = async (v) => {
      v.stopPropagation();
      const u = location.origin + location.pathname + hashOf(doc.k, path);
      history.replaceState(null, "", hashOf(doc.k, path));
      let ok = false;
      try { await navigator.clipboard.writeText(u); ok = true; } catch (x) { ok = false; }
      if (!ok) {
        try {
          const ta = mk("textarea", "position:fixed;top:-100px;opacity:0");
          ta.value = u;
          document.body.appendChild(ta);
          ta.select();
          ok = document.execCommand("copy");
          ta.remove();
        } catch (x) { ok = false; }
      }
      a.textContent = ok ? "\u2713" : "#";
      setTimeout(() => { a.textContent = "#"; }, 1200);
    };
    return a;
  };
  const topIn = (el) => {
    if (!ov) return el.offsetTop;
    return el.getBoundingClientRect().top - ov.getBoundingClientRect().top + ov.scrollTop;
  };
  const updateCurrent = () => {
    if (!doc || !ov) return;
    const y = ov.scrollTop + 90;
    let cur = null;
    doc.order.forEach((p) => {
      const r = doc.blocks.get(p);
      if (r && r.el.offsetParent !== null && topIn(r.el) <= y) cur = p;
    });
    if (cur === doc.current) return;
    doc.current = cur;
    doc.rows.forEach((row, p) => {
      const on = p === cur;
      row.style.color = on ? ink("text") : ink("dim");
      row.style.fontWeight = on ? "600" : "";
      row.style.borderLeftColor = on ? ink("text") : "transparent";
    });
  };
  const focusBlock = (path) => {
    if (!doc) return;
    if (doc.focused && doc.blocks.has(doc.focused)) doc.blocks.get(doc.focused).el.style.outline = "";
    doc.focused = path;
    const r = path !== null ? doc.blocks.get(path) : null;
    if (!r) return;
    r.el.style.outline = "2px solid " + ink("text");
    r.el.style.outlineOffset = "2px";
    const row = doc.rows.get(path);
    if (row) row.scrollIntoView({ block: "nearest" });
  };
  const reveal = (path) => {
    const parts = path.split(".");
    for (let i = 1; i < parts.length; i++) {
      const r = doc && doc.blocks.get(parts.slice(0, i).join("."));
      if (r && r.el.__isOpen && !r.el.__isOpen()) r.el.__toggle();
    }
  };
  const goto = (path, smooth) => {
    if (!doc) return;
    reveal(path);
    const r = doc.blocks.get(path);
    if (!r) return;
    ov.scrollTo({ top: Math.max(0, topIn(r.el) - 64), behavior: smooth ? "smooth" : "auto" });
    focusBlock(path);
    updateCurrent();
  };
  const filter = (q) => {
    if (!doc) return;
    const s = q.trim().toLowerCase();
    doc.matches = [];
    doc.blocks.forEach((r, p) => {
      const hit = !!s && (((r.lab || "") + " " + (r.b.x || "")).toLowerCase().includes(s));
      r.el.style.boxShadow = hit ? "0 0 0 2px " + ink("text") : "";
      if (hit) doc.matches.push(p);
    });
    doc.outline.forEach((o) => {
      const row = doc.rows.get(o.path);
      if (!row) return;
      const r = doc.blocks.get(o.path);
      const body = r ? (r.b.x || "") : "";
      row.style.display = !s || o.label.toLowerCase().includes(s) || body.toLowerCase().includes(s) ? "" : "none";
    });
  };
  const jumpFirst = () => {
    if (!doc) return;
    const row = doc.outline.find((o) => { const r = doc.rows.get(o.path); return r && r.style.display !== "none"; });
    if (row) goto(row.path, true);
  };
  const move = (dir) => {
    if (!doc) return;
    const vis = doc.order.filter((p) => { const r = doc.blocks.get(p); return r && r.el.offsetParent !== null; });
    if (!vis.length) return;
    let i = doc.focused ? vis.indexOf(doc.focused) : -1;
    i = Math.min(vis.length - 1, Math.max(0, i + dir));
    focusBlock(vis[i]);
    ov.scrollTo({ top: Math.max(0, topIn(doc.blocks.get(vis[i]).el) - 72), behavior: "auto" });
    updateCurrent();
  };
  const toggleFold = (p) => { const r = doc && doc.blocks.get(p); if (r && r.el.__toggle) r.el.__toggle(); };
  const setOutline = (on) => {
    if (!doc || !doc.panel) return;
    doc.outlineOpen = on;
    doc.panel.style.display = on ? "flex" : "none";
    ov.style.paddingLeft = on && wide() ? "316px" : "16px";
    if (doc.btn) doc.btn.textContent = on ? "hide outline" : "outline";
  };
  const toggleOutline = () => setOutline(!(doc && doc.outlineOpen));
  const focusSearch = () => {
    if (!doc) return;
    setOutline(true);
    doc.search.focus();
    doc.search.select();
  };
  const blockLabel = (b) => {
    const sec = b.n === "chapter" || b.n === "appendix" || b.n === "part";
    if (sec) {
      const t = (b.c || []).find((x) => x.n === "title");
      return (b.l ? b.l + " \u00b7 " : "") + (t && t.x ? t.x : b.n);
    }
    if (b.n === "section") { const t = (b.c || []).find((x) => x.n === "title"); return t && t.x ? t.x : b.n; }
    if (b.n === "title") return (b.x || b.n).trim();
    const first = (b.x || "").split("\n").map((l) => l.trim()).find((l) => l) || "";
    if (!first && !b.l) return "";
    return (b.l ? b.l + " \u00b7 " : "") + (first || b.n);
  };
  const buildOutline = (t) => {
    let j = null;
    try { j = JSON.parse(t); } catch (x) { j = null; }
    if (!Array.isArray(j)) return;
    const dm = readable(ink("dim"), T.bg && T.bg !== "none" ? T.bg : "Canvas");
    const walk = (b, path, depth) => {
      const h = blockLabel(b);
      if (h) {
        doc.outline.push({ path: path, label: h, depth: depth });
        const row = mk("div", "height:40px;box-sizing:border-box;display:flex;align-items:center;gap:6px;padding:0 12px 0 " + (12 + Math.min(depth, 7) * 12) + "px;cursor:pointer;color:" + dm + ";border-left:3px solid transparent;white-space:nowrap;overflow:hidden");
        row.appendChild(mk("span", "flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis", h));
        row.title = h;
        row.dataset.b = path;
        row.onclick = () => { goto(path, true); if (!wide()) setOutline(false); };
        doc.list.appendChild(row);
        doc.rows.set(path, row);
      }
      const skip0 = (b.n === "chapter" || b.n === "appendix" || b.n === "part") && b.c && b.c[0] && b.c[0].n === "title";
      (b.c || []).forEach((kid, i) => { if (skip0 && i === 0) return; walk(kid, path + "." + i, depth + (h ? 1 : 0)); });
    };
    j.forEach((b, i) => walk(b, String(i), 0));
  };
  const openFile = async (k, anchor) => {
    const tok = ++openTok;
    let t;
    try {
      t = await (await fetch("file?k=" + encodeURIComponent(k), { cache: "no-store" })).text();
    } catch (x) { t = "error " + x; }
    if (tok !== openTok) return;
    closeFile();
    closeMenu();
    if (menuBtn) menuBtn.style.display = "none";
    const bg = T.bg && T.bg !== "none" ? T.bg : "Canvas";
    doc = { k: k, blocks: new Map(), order: [], outline: [], rows: new Map(), matches: [], focused: null, current: null, outlineOpen: wide(), panel: null, bar: null, btn: null, search: null, list: null };
    ov = document.createElement("div");
    ov.id = "file-overlay";
    ov.style.cssText = "position:fixed;inset:0;overflow:auto;box-sizing:border-box;padding:56px 16px 24px;font:15px/1.5 system-ui,sans-serif;touch-action:pan-y;background:" + bg + ";color:" + ink("text") + ";z-index:9";
    const root = draw(t);
    root.id = "file-content";
    ov.appendChild(root);
    const bar = mk("div", "position:fixed;top:0;left:0;right:0;height:48px;box-sizing:border-box;display:flex;align-items:center;gap:8px;padding:4px 8px;z-index:6;background:" + bg);
    const cl = mk("div", "flex:1;min-height:40px;display:flex;align-items:center;padding:0 8px;cursor:pointer;color:" + ink("dim") + ";white-space:nowrap;overflow:hidden;text-overflow:ellipsis", "close  " + k);
    cl.onclick = closeFile;
    const btn = mk("div", "flex:none;min-height:40px;min-width:40px;display:flex;align-items:center;justify-content:center;padding:0 10px;box-sizing:border-box;cursor:pointer;color:" + ink("dim") + ";border:1px solid " + ink("dim") + ";border-radius:8px", "\u2630 outline");
    btn.id = "outline-toggle";
    btn.onclick = () => toggleOutline();
    bar.appendChild(cl);
    bar.appendChild(btn);
    ov.appendChild(bar);
    doc.bar = bar;
    doc.btn = btn;
    const panel = mk("div", "position:fixed;left:0;top:48px;bottom:0;width:min(78vw,300px);box-sizing:border-box;display:flex;flex-direction:column;background:" + bg + ";border-right:1px solid " + ink("dim") + ";z-index:5;font:13px/1.4 system-ui,sans-serif");
    panel.id = "outline";
    const q = mk("input", "flex:none;height:40px;margin:8px;padding:0 10px;box-sizing:border-box;border:1px solid " + ink("dim") + ";border-radius:8px;background:transparent;color:" + ink("text") + ";font:inherit;outline:none");
    q.id = "outline-search";
    q.placeholder = "find in outline  (/)";
    q.oninput = () => filter(q.value);
    const list = mk("div", "flex:1;overflow:auto;padding-bottom:24px");
    panel.appendChild(q);
    panel.appendChild(list);
    ov.appendChild(panel);
    doc.panel = panel;
    doc.search = q;
    doc.list = list;
    buildOutline(t);
    setOutline(doc.outlineOpen);
    document.body.appendChild(ov);
    let sraf = 0;
    ov.onscroll = () => {
      if (sraf) return;
      sraf = requestAnimationFrame(() => { sraf = 0; saveScroll(); updateCurrent(); });
    };
    requestAnimationFrame(() => {
      if (anchor) goto(anchor, false);
      else {
        let v = 0;
        try { v = parseInt(localStorage.getItem("runfile-scroll:" + k) || "0", 10) || 0; } catch (x) {}
        if (v) ov.scrollTop = v;
      }
      updateCurrent();
    });
  };
  let ff = null;
  const isFar = () => { if (ff !== null) return ff; const c = e.style ? e.style(5) : 0; return z < (c > 0 ? c : 0.5); };
  const tap = (x, y) => {
    if (e.set_far) e.set_far(0);
    const ok = isFar() ? 0 : e.pick(Math.round(innerWidth), ox + x / z, oy + y / z);
    if (ok > 0) {
      const k = str(e.pick_ptr(), e.pick_len());
      if (foc === k) openFile(k); else { foc = k; paint(); }
    } else if (foc) { foc = ''; paint(); }
  };
  addEventListener("keydown", (v) => {
    if (!ov) { if (v.key === "Escape" && menuOpen) closeMenu(); return; }
    const tgt = v.target, inField = tgt && tgt.tagName === "INPUT";
    if (v.key === "Escape") {
      if (inField && tgt.value) { tgt.value = ""; filter(""); tgt.blur(); return; }
      closeFile();
      return;
    }
    if (inField) {
      if (v.key === "Enter") { v.preventDefault(); jumpFirst(); }
      return;
    }
    if (v.key === "/") { v.preventDefault(); focusSearch(); return; }
    if (v.key === "j" || v.key === "ArrowDown") { v.preventDefault(); move(1); return; }
    if (v.key === "k" || v.key === "ArrowUp") { v.preventDefault(); move(-1); return; }
    if (v.key === "o") { v.preventDefault(); toggleOutline(); return; }
    if (v.key === "Enter" && doc && doc.focused) { v.preventDefault(); toggleFold(doc.focused); }
  });
  const frame = (q, lx, lw) => {
    const r = T.corner === "square" ? 0 : 8;
    const x = q.x, y = q.y, x2 = x + q.a, y2 = y + q.b;
    g.strokeStyle = ink("dim"); g.beginPath();
    g.moveTo(x + r, y);
    g.lineTo(x2 - r, y); g.arcTo(x2, y, x2, y + r, r);
    g.lineTo(x2, y2 - r); g.arcTo(x2, y2, x2 - r, y2, r);
    g.lineTo(x + r, y2); g.arcTo(x, y2, x, y2 - r, r);
    g.lineTo(x, y + r); g.arcTo(x, y, x + r, y, r);
    g.lineTo(x + r, y);
    if (T.fill && T.fill !== "none") { g.fillStyle = T.fill; g.fill(); }
    g.stroke();
  };
  const ink = (r) => (T[r] && T[r] !== "none" ? T[r] : "CanvasText");
  const rgbOf = (() => {
    const cache = new Map();
    return (c) => {
      if (cache.has(c)) return cache.get(c);
      const d = document.createElement("div");
      d.style.color = c;
      document.body.appendChild(d);
      const v = getComputedStyle(d).color;
      d.remove();
      const m = (v.match(/[\d.]+/g) || [0, 0, 0]).slice(0, 3).map(Number);
      cache.set(c, m);
      return m;
    };
  })();
  const lumOf = (c) => {
    const [r, g, b] = rgbOf(c).map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const readable = (c, on) => {
    const a = lumOf(c), b = lumOf(on);
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) >= 3 ? c : (b > 0.4 ? "#111111" : "#ffffff");
  };
  const readTheme = async () => {
    try {
      const t = await (await fetch("theme", { cache: "no-store" })).text();
      if (t === tsig) return false;
      tsig = t;
      const n = {};
      for (const l of t.split("\n")) {
        const i = l.indexOf("=");
        if (i > 0) n[l.slice(0, i)] = l.slice(i + 1);
      }
      T = n;
      document.body.style.background = n.bg === "none" ? "transparent" : n.bg;
      return true;
    } catch (x) { return false; }
  };
  const ws = new WebSocket("ws://" + location.host + "/ws");
  const mem = (p, n) => new Uint8Array(e.memory.buffer, p, n);
  const put = (b) => { const p = e.alloc(b.length); mem(p, b.length).set(b); return p; };
  const str = (p, n) => dec.decode(mem(p, n));
  const w = await (async () => {
    const imports = { env: {
      send: (p, n) => ws.send(str(p, n)),
      rect: (x, y, a, b) => {
        if (T.bg && T.bg !== "none") { g.fillStyle = T.bg; g.fillRect(x, y, a, b); }
        frame({ x: x, y: y, a: a, b: b }, 0, 0);
      },
      line: (x, y, a, b) => {
        g.strokeStyle = ink("dim"); g.beginPath(); g.moveTo(x, y); g.lineTo(a, b);
        if (T.arrow === "none" || T.arrow === "plain") { g.stroke(); return; }
        const t = Math.atan2(b - y, a - x), h = 10;
        g.moveTo(a, b); g.lineTo(a - h * Math.cos(t - 0.4), b - h * Math.sin(t - 0.4));
        g.moveTo(a, b); g.lineTo(a - h * Math.cos(t + 0.4), b - h * Math.sin(t + 0.4));
        g.stroke();
      },
      text: (p, n, x, y) => { g.fillStyle = ink("text"); g.fillText(str(p, n), x, y); },
    } };
    let bad = null;
    for (const u of ["bridge.wasm", "target/wasm32-unknown-unknown/release/bridge.wasm"]) {
      try {
        const r = await fetch(u, { cache: "no-store" });
        if (!r.ok) { bad = new Error(u + ": HTTP " + r.status); continue; }
        return await WebAssembly.instantiate(await r.arrayBuffer(), imports);
      } catch (x) { bad = x; }
    }
    throw bad || new Error("bridge.wasm did not load");
  })();
  e = w.instance.exports;
  let cl = null, curPanel = "", searchText = "";
  const panelNames = ["steps", "rules", "facts", "cards", "routines", "practice", "coverage"];
  let menu = null, menuBtn = null, menuOpen = false, searchInput = null, panelBtns = [], panelToggle = null, panelHidden = false;
  let mfg = "#111111", mdm = "#6e6e6e";
  const closeMenu = () => {
    if (!menu) return;
    menuOpen = false;
    menu.style.display = "none";
    menuBtn.setAttribute("aria-expanded", "false");
  };
  const openMenu = () => {
    if (!menu) return;
    menuOpen = true;
    menu.style.display = "block";
    menuBtn.setAttribute("aria-expanded", "true");
  };
  const syncPanels = () => {
    panelBtns.forEach(([nm, b]) => {
      const on = nm === (curPanel || "steps");
      b.style.borderColor = on ? mfg : mdm;
      b.style.color = on ? mfg : mdm;
      b.style.fontWeight = on ? "700" : "";
    });
    if (searchInput) {
      searchInput.style.borderColor = curPanel === "search" ? mfg : mdm;
      if (curPanel === "search" && document.activeElement !== searchInput) searchInput.value = searchText;
    }
    if (panelToggle) panelToggle.textContent = panelHidden ? "show panel" : "hide panel";
  };
  const buildMenu = () => {
    const bg = T.bg && T.bg !== "none" ? T.bg : "Canvas";
    mfg = readable(ink("text"), bg);
    mdm = readable(ink("dim"), bg);
    const rad = T.corner === "square" ? "0" : "12px";
    const btnCss = "min-height:40px;padding:6px 10px;box-sizing:border-box;border:1px solid " + mdm + ";border-radius:8px;background:transparent;color:" + mdm + ";font:13px/1.3 system-ui,sans-serif;cursor:pointer;touch-action:manipulation";
    menuBtn = mk("button", "position:fixed;top:8px;left:8px;width:40px;height:40px;padding:0;box-sizing:border-box;display:flex;align-items:center;justify-content:center;border:1px solid " + mdm + ";border-radius:8px;background:" + bg + ";color:" + mfg + ";cursor:pointer;z-index:7;touch-action:manipulation");
    menuBtn.id = "menu-btn";
    menuBtn.setAttribute("aria-label", "menu");
    menuBtn.setAttribute("aria-haspopup", "true");
    menuBtn.setAttribute("aria-expanded", "false");
    menuBtn.onclick = (v) => { v.stopPropagation(); if (menuOpen) closeMenu(); else openMenu(); };
    const icon = mk("span", "display:block;position:relative;width:18px;height:12px");
    [0, 5, 10].forEach((t) => icon.appendChild(mk("span", "position:absolute;left:0;right:0;top:" + t + "px;height:2px;border-radius:1px;background:currentColor")));
    menuBtn.appendChild(icon);
    document.body.appendChild(menuBtn);
    menu = mk("div", "position:fixed;top:56px;left:8px;width:min(320px,calc(100vw - 16px));max-height:calc(100vh - 72px);overflow:auto;box-sizing:border-box;padding:12px;border:1px solid " + mdm + ";border-radius:" + rad + ";background:" + bg + ";color:" + mfg + ";font:13px/1.4 system-ui,sans-serif;z-index:7;display:none;-webkit-overflow-scrolling:touch");
    menu.id = "menu";
    menu.setAttribute("role", "menu");
    document.body.appendChild(menu);
    // Where the menu button and its panel sit: a corner of the screen, kept
    // in localStorage so the choice survives a reload. Bottom right by
    // default, so it is under the thumb.
    const corners = ["br", "tr", "bl", "tl"];
    const cornerNames = { br: "bottom right", tr: "top right", bl: "bottom left", tl: "top left" };
    let corner = "br";
    try { corner = localStorage.getItem("runfile-menu-corner") || "br"; } catch (x) {}
    // Zoom in and out without pinching: two buttons beside the menu.
    const zoomKey = (label, factor) => {
      const b = mk("button", "width:36px;height:36px;padding:0;box-sizing:border-box;border:1px solid " + mdm + ";border-radius:8px;background:" + bg + ";color:" + mfg + ";font:20px/1 system-ui,sans-serif;cursor:pointer;touch-action:manipulation", label);
      b.onclick = (v) => {
        v.stopPropagation();
        const nz = Math.min(4, Math.max(0.05, z * factor));
        zoomAt(innerWidth / 2, innerHeight / 2, nz, innerWidth / 2, innerHeight / 2);
        userView = true;
      };
      return b;
    };
    const zoomPill = mk("div", "position:fixed;display:flex;flex-direction:column;gap:6px;z-index:7");
    zoomPill.appendChild(zoomKey("+", 1.4));
    zoomPill.appendChild(zoomKey("\u2212", 1 / 1.4));
    document.body.appendChild(zoomPill);
    const placeMenu = () => {
      [menuBtn, menu, zoomPill].forEach((el) => ["top", "left", "right", "bottom"].forEach((k) => (el.style[k] = "")));
      if (corner === "br") { menuBtn.style.right = "16px"; menuBtn.style.bottom = "16px"; zoomPill.style.right = "64px"; zoomPill.style.bottom = "16px"; menu.style.right = "8px"; menu.style.bottom = "60px"; }
      else if (corner === "tr") { menuBtn.style.right = "16px"; menuBtn.style.top = "16px"; zoomPill.style.right = "64px"; zoomPill.style.top = "16px"; menu.style.right = "8px"; menu.style.top = "64px"; }
      else if (corner === "bl") { menuBtn.style.left = "16px"; menuBtn.style.bottom = "16px"; zoomPill.style.left = "64px"; zoomPill.style.bottom = "16px"; menu.style.left = "8px"; menu.style.bottom = "60px"; }
      else { menuBtn.style.left = "16px"; menuBtn.style.top = "16px"; zoomPill.style.left = "64px"; zoomPill.style.top = "16px"; menu.style.left = "8px"; menu.style.top = "64px"; }
    };
    placeMenu();
    const group = (t) => menu.appendChild(mk("div", "margin:10px 2px 6px;font-size:10px;letter-spacing:.14em;text-transform:uppercase;color:" + mdm, t));
    group("view");
    const grid = mk("div", "display:grid;grid-template-columns:repeat(auto-fill,minmax(86px,1fr));gap:6px");
    menu.appendChild(grid);
    group("menu");
    const moveBtn = mk("button", btnCss + ";width:100%", "menu position: " + cornerNames[corner]);
    moveBtn.onclick = () => {
      corner = corners[(corners.indexOf(corner) + 1) % corners.length];
      try { localStorage.setItem("runfile-menu-corner", corner); } catch (x) {}
      moveBtn.textContent = "menu position: " + cornerNames[corner];
      placeMenu();
    };
    menu.appendChild(moveBtn);
    panelNames.forEach((nm) => {
      const b = mk("button", btnCss + ";text-align:center", nm);
      b.onclick = () => {
        curPanel = nm === "steps" ? "" : nm;
        syncPanels();
        showChecklist();
        closeMenu();
      };
      grid.appendChild(b);
      panelBtns.push([nm, b]);
    });
    const fit = mk("button", btnCss + ";width:100%;margin-top:6px;text-align:center", "fit map");
    fit.onclick = () => { userView = false; fitView(); paint(); closeMenu(); };
    menu.appendChild(fit);
    if (typeof openTerminal === "function") {
      const term = mk("button", btnCss + ";width:100%;margin-top:6px;text-align:center", "terminal");
      term.onclick = () => {
        closeMenu();
        openTerminal({ fg: mfg, dim: mdm, err: readable(ink("error"), bg), bg: bg, rad: rad });
      };
      menu.appendChild(term);
    }
    group("find");
    searchInput = mk("input", "width:100%;height:40px;box-sizing:border-box;padding:0 10px;border:1px solid " + mdm + ";border-radius:8px;background:" + bg + ";color:" + mfg + ";font:13px/1.4 system-ui,sans-serif;outline:none");
    searchInput.placeholder = "mark:fact  name:x  tag:y";
    searchInput.setAttribute("aria-label", "find");
    searchInput.onkeydown = (v) => {
      if (v.key !== "Enter") return;
      searchText = searchInput.value;
      curPanel = "search";
      syncPanels();
      showChecklist();
      closeMenu();
    };
    menu.appendChild(searchInput);
    group("panel");
    panelToggle = mk("button", btnCss + ";text-align:center", "hide panel");
    panelToggle.onclick = () => {
      panelHidden = !panelHidden;
      if (cl) cl.style.display = panelHidden ? "none" : "";
      syncPanels();
      closeMenu();
    };
    menu.appendChild(panelToggle);
  };
  const showChecklist = () => {
    if (!e || !e.checklist) return;
    let text = "", rows = null;
    if (curPanel === "search" && e.search) {
      const b = enc.encode(searchText);
      const p = e.alloc(b.length);
      new Uint8Array(e.memory.buffer).set(b, p);
      const n = e.search(p, b.length);
      text = n > 0 ? str(e.search_ptr(), n) : "[]";
      try { rows = JSON.parse(text); } catch (x) { rows = null; }
    } else if (curPanel && e.panel) {
      const b = enc.encode(curPanel);
      const p = e.alloc(b.length);
      new Uint8Array(e.memory.buffer).set(b, p);
      const n = e.panel(p, b.length);
      text = n > 0 ? str(e.panel_ptr(), n) : "";
    } else {
      const n = e.checklist();
      text = n > 0 ? str(e.checklist_ptr(), n) : "";
    }
    const bg = T.bg && T.bg !== "none" ? T.bg : "Canvas";
    mfg = readable(ink("text"), bg);
    mdm = readable(ink("dim"), bg);
    if (!cl) {
      cl = mk("div", "position:fixed;top:0;right:0;max-width:46vw;max-height:60vh;overflow-y:auto;overflow-x:hidden;padding:10px 14px;font:12px/1.5 ui-monospace,monospace;white-space:pre;pointer-events:none;box-sizing:border-box");
      cl.id = "checklist";
      document.body.appendChild(cl);
    }
    if (!menu) buildMenu();
    menu.style.background = bg;
    menu.style.color = mfg;
    menu.style.borderColor = mdm;
    menuBtn.style.background = bg;
    menuBtn.style.color = mfg;
    menuBtn.style.borderColor = mdm;
    cl.style.display = panelHidden ? "none" : "";
    cl.style.background = bg;
    cl.style.color = mfg;
    syncPanels();
    if (rows) {
      cl.textContent = "";
      const w = mk("div");
      if (!rows.length) w.appendChild(mk("div", "", "nothing found"));
      rows.forEach(([t, bad]) => w.appendChild(mk("div", bad ? "color:" + ink("error") : "", t)));
      cl.appendChild(w);
    } else if (curPanel) {
      cl.textContent = text;
    } else {
      cl.textContent = "";
      cl.appendChild(stepsView(text));
    }
  };
  const stepsView = (text) => {
    const wrap = mk("div");
    let track = "";
    const live = ws.readyState === 1;
    text.split("\n").forEach((ln) => {
      if (!ln) return;
      const m = ln.match(/^\[( |x)\] (\S+)  \((.*)\)$/);
      if (!m) {
        if (!/^no tracks/.test(ln)) track = ln;
        wrap.appendChild(mk("div", track ? "margin-top:6px;font-weight:700" : "", ln));
        return;
      }
      const rowTrack = track;
      const row = mk("div", "display:flex;flex-wrap:wrap;align-items:center;gap:4px");
      row.appendChild(mk("span", "flex:1;min-width:0;white-space:pre-wrap;overflow-wrap:anywhere", `[${m[1]}] ${m[2]}  (${m[3]})`));
      ["done", "skip", "back"].forEach((ev) => {
        const b = mk("button", "pointer-events:auto;padding:0 4px;border:1px solid currentColor;border-radius:3px;background:transparent;color:inherit;font:inherit;cursor:pointer;opacity:" + (live ? "1" : "0.4"), ev);
        b.disabled = !live;
        b.onclick = () => { if (ws.readyState === 1) ws.send(ev + " " + rowTrack + " " + m[2]); };
        row.appendChild(b);
      });
      wrap.appendChild(row);
    });
    if (!live && !/^no tracks/.test(text)) wrap.appendChild(mk("div", "margin-top:4px;font-size:11px;color:" + ink("error"), "read-only: not connected to the server"));
    return wrap;
  };
  let hud = null;
  const showHud = (fi) => {
    if (!hud) {
      hud = mk("div", "position:fixed;bottom:0;left:0;right:0;padding:10px 16px;font:13px/1.4 system-ui,sans-serif;pointer-events:none");
      document.body.appendChild(hud);
    }
    hud.style.color = ink("dim");
    if (fi < 0 || !lastS) { hud.textContent = ""; return; }
    const c = lastS.c[fi];
    const out = lastS.l.filter((l) => l[4] === fi).length;
    const inn = lastS.l.filter((l) => l[5] === fi).length;
    hud.textContent = (c.t || c.k) + "   out: " + out + "   in: " + inn;
  };
  const applyFocus = () => {
    if (!lastS || !wl) return;
    const ks = wl.children, base = lastS.f.length + 1;
    const fi = lastS.c.findIndex((c) => c.k === foc);
    const lit = new Set();
    if (fi >= 0) {
      lit.add(fi);
      lastS.l.forEach((l) => {
        if (l[4] === fi) lit.add(l[5]);
        if (l[5] === fi) lit.add(l[4]);
      });
    }
    showHud(fi);
    lastS.c.forEach((c, i) => {
      const n = ks[base + i];
      if (n) n.style.opacity = (fi < 0 || lit.has(i)) ? '1' : '0.25';
    });
    const ps = wl.querySelectorAll('svg > path');
    lastS.l.forEach((l, i) => {
      if (ps[i]) ps[i].style.opacity = (fi < 0 || l[4] === fi || l[5] === fi) ? '1' : '0.12';
    });
  };
  const render1 = () => {
    if (!e || !e.scene) return;
    const w = Math.round(innerWidth);
    if (!wl) {
      wl = mk("div", "position:fixed;left:0;top:0;transform-origin:0 0;pointer-events:none;font:15px/1.4 system-ui,sans-serif");
      document.body.appendChild(wl);
    }
    const farNow = isFar();
    const zs = farNow ? Math.pow(1.15, Math.round(Math.log(z) / Math.log(1.15))) : 0;
    const sig = ver + "|" + w + "|" + tsig + "|" + zs;
    if (sig !== lsig) {
      lsig = sig;
      wl.textContent = "";
      let s = null;
      let raw = "";
      try {
        if (e.set_far) e.set_far(zs);
        const n = e.scene(w);
        raw = str(e.scene_ptr(), n);
        if (n > 0) s = JSON.parse(raw);
      } catch (x) { s = null; showError(x + " | width " + w + " far " + zs + " len " + raw.length + " | tail " + JSON.stringify(raw.slice(-60))); }
      if (s) {
        const zoomBox = (x0, y0, x1, y1) => {
          const bw = Math.max(1, x1 - x0), bh = Math.max(1, y1 - y0);
          const fit = Math.min(1, (innerWidth - 32) / bw, (innerHeight - 32) / bh);
          // A press means "show me what is here": never zoom out below 1.
          tz = Math.min(4, Math.max(0.05, Math.max(fit, 1)));
          anc = { wx: (x0 + x1) / 2, wy: (y0 + y1) / 2, nx: innerWidth / 2, ny: innerHeight / 2 };
          userView = true;
          if (!raf) raf = requestAnimationFrame(tick);
        };
        const dim = ink("dim"), fg = ink("text");
        const bg = T.bg && T.bg !== "none" ? T.bg : "Canvas";
        const fill = T.fill && T.fill !== "none" ? T.fill : bg;
        const rad = T.corner === "square" ? 0 : 12;
        const sp = (k, d) => { const v = e.style ? e.style(k) : 0; return v > 0 ? v : d; };
        s.f.forEach((f) => {
          const d = mk("div", `position:absolute;box-sizing:border-box;left:${f.x}px;top:${f.y}px;width:${f.w}px;height:${f.h}px;border:1px solid ${dim};border-radius:${rad}px`);
          d.appendChild(mk("span", `position:absolute;top:-10px;left:14px;padding:0 8px;font-size:${sp(4, 13)}px;font-weight:600;background:${bg};color:${fg}`, f.t));
          d.style.pointerEvents = "auto";
          d.onclick = (ev) => { ev.stopPropagation(); if (mv) return; zoomBox(f.x, f.y, f.x + f.w, f.y + f.h); };
          if (f.d) d.appendChild(mk("div", `position:absolute;left:16px;right:16px;top:14px;font-size:${sp(3, 12)}px;line-height:1.35;color:${dim};display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden`, f.d));
          wl.appendChild(d);
        });
        const sv = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        sv.setAttribute("style", "position:absolute;left:0;top:0;width:1px;height:1px;overflow:visible");
        const head = T.arrow !== "none" && T.arrow !== "plain";
        const me = head ? " marker-end=\"url(#ah)\"" : "";
        let h = "";
        if (head) h += `<defs><marker id="ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="9" markerHeight="9" orient="auto"><path d="M0 0L10 5L0 10z" fill="${dim}"/></marker></defs>`;
        s.l.forEach((l) => {
          const x1 = l[0], y1 = l[1], x2 = l[2], y2 = l[3];
          const kk = e.curve ? e.curve() : 0.5;
          const mx = x1 + (x2 - x1) * kk, my = y1 + (y2 - y1) * kk;
          const d = Math.abs(x2 - x1) >= Math.abs(y2 - y1)
            ? `M${x1} ${y1}C${mx} ${y1} ${mx} ${y2} ${x2} ${y2}`
            : `M${x1} ${y1}C${x1} ${my} ${x2} ${my} ${x2} ${y2}`;
          const bad = l[6] === 1;
          const stroke = bad ? ink("error") : dim;
          h += `<path d="${d}" fill="none" stroke="${stroke}" stroke-width="1.5"${bad ? ' stroke-dasharray="4 4"' : me}/>`;
          if (bad && l[7]) h += `<text x="${x2 + 4}" y="${y2 + 4}" fill="${stroke}" font-size="11">${String(l[7]).replace(/[&<>]/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[ch]))}</text>`;
        });
        sv.innerHTML = h;
        wl.appendChild(sv);
        lastS = s;
        s.c.forEach((c) => {
          const d = mk("div", `position:absolute;box-sizing:border-box;left:${c.x}px;top:${c.y}px;width:${s.bw}px;height:${c.h || s.bh}px;padding:${sp(0, 10)}px ${sp(1, 12)}px;overflow:visible;overflow-wrap:anywhere;background:${fill};border:1px solid ${dim};border-radius:${rad}px`);
          d.appendChild(mk("div", `font-size:${sp(2, 15)}px;font-weight:600;overflow-wrap:anywhere;color:${fg}`, c.t));
          d.style.pointerEvents = "auto";
          d.onclick = (ev) => { ev.stopPropagation(); if (mv) return; zoomBox(c.x, c.y, c.x + s.bw, c.y + (c.h || s.bh)); };
          if (c.d) d.appendChild(mk("div", `margin-top:3px;font-size:${sp(3, 12)}px;line-height:1.35;color:${dim};overflow-wrap:anywhere`, c.d));
          if (c.e && c.e.length) {
            const emb = mk("div", `margin-top:4px;border-top:1px dashed ${dim};padding-top:3px`);
            d.appendChild(emb);
            c.e.forEach(async (x) => {
              const [target, file, a, b] = x;
              let raw = "";
              try { raw = await (await fetch("raw?k=" + encodeURIComponent(file), { cache: "no-store" })).text(); }
              catch (err) { raw = "error " + err; }
              const lines = raw.split("\n").slice(a - 1, b);
              const box = mk("div", "margin-top:2px");
              box.appendChild(mk("div", `font-size:10px;color:${dim};overflow-wrap:anywhere`, `embed ${target}  ${file}:${a}-${b}`));
              box.appendChild(mk("pre", `margin:0;max-height:${Math.min(lines.length, 8) * 15}px;overflow:auto;font:11px/15px ui-monospace,monospace;color:${fg};white-space:pre-wrap`, lines.join("\n")));
              emb.appendChild(box);
            });
          }
          wl.appendChild(d);
        });
        showChecklist();
      }
    }
    applyFocus();
    if (lastS) {
      const far = isFar(), ks = wl.children;
      for (let i = lastS.f.length; i < ks.length; i++) ks[i].style.display = far ? "none" : "";
      const hd = e.style ? e.style(6) : 20;
      const F = lastS.f;
      F.forEach((f, i) => {
        const n = ks[i], t = n.children[0], dd = n.children[1];
        t.style.whiteSpace = "nowrap"; t.style.transformOrigin = "0 0"; t.style.transform = "";
        t.style.display = "";
        if (dd) { dd.style.transformOrigin = "0 0"; dd.style.transform = ""; dd.style.right = ""; dd.style.width = ""; dd.style.top = ""; dd.style.display = ""; }
        if (!far) return;
        const lw = t.offsetWidth || 1, th = t.offsetHeight || 14;
        const s = Math.min(1 / z, (f.w - 28) / lw);
        if (s * z * th < 8) { t.style.display = "none"; if (dd) dd.style.display = "none"; return; }
        t.style.transform = "scale(" + s + ")";
        if (!dd) return;
        const leaf = !F.some((o, j) => j !== i && o.x >= f.x && o.y >= f.y && o.x + o.w <= f.x + f.w && o.y + o.h <= f.y + f.h);
        if (!leaf) { dd.style.display = "none"; return; }
        dd.style.top = (th * s - 6) + "px"; dd.style.right = "auto";
        dd.style.width = ((f.w - 32) / s) + "px";
        dd.style.transform = "scale(" + s + ")";
        if (th * s - 6 + dd.offsetHeight * s > f.h - 4) dd.style.display = "none";
      });
    }
    wl.style.transform = "scale(" + z + ") translate(" + (-ox) + "px," + (-oy) + "px)";
    if (lastS) document.title = "f " + lastS.f.length + " c " + lastS.c.length + " kids " + wl.children.length + " z " + z.toFixed(2) + " " + Math.round(ox) + "," + Math.round(oy);
  };
  const slots = [
    { wl: null, ls: "", s: null, zk: null },
    { wl: null, ls: "", s: null, zk: null },
  ];
  const layer = (sl, far) => {
    const a = wl, b = lsig, c = lastS;
    wl = sl.wl; lsig = sl.ls; lastS = sl.s; ff = far;
    try { render1(); } finally {
      sl.wl = wl; sl.ls = lsig; sl.s = lastS;
      wl = a; lsig = b; lastS = c; ff = null;
    }
  };
  const ghost = (el) => {
    const k = el.cloneNode(true);
    k.style.transition = "opacity 0.3s";
    k.style.pointerEvents = "none";
    document.body.appendChild(k);
    requestAnimationFrame(() => { k.style.opacity = "0"; });
    setTimeout(() => k.remove(), 350);
  };
  const render = () => {
    if (!e || !e.scene) return;
    const c0 = e.style ? e.style(5) : 0, c = c0 > 0 ? c0 : 0.5;
    const bd = e.style && e.style(7) > 0 ? e.style(7) : 0.3; const lo = c * (1 - bd), hi = c * (1 + bd);
    const t = Math.min(1, Math.max(0, (z - lo) / (hi - lo)));
    const N = slots[0], F = slots[1];
    if (t > 0) {
      layer(N, false);
      if (N.wl) {
        N.wl.style.transition = "opacity 0.25s";
        N.wl.style.display = "";
        N.wl.style.opacity = String(t);
      }
    } else if (N.wl) N.wl.style.display = "none";
    if (t < 1) {
      const zk = Math.round(Math.log(z) / Math.log(1.15));
      let re = false;
      if (F.wl && F.zk !== null && F.zk !== zk && F.wl.style.display !== "none") {
        ghost(F.wl); re = true;
      }
      layer(F, true);
      F.zk = zk;
      if (F.wl) {
        if (re) {
          F.wl.style.transition = "none";
          F.wl.style.opacity = "0";
          void F.wl.offsetWidth;
        }
        F.wl.style.transition = "opacity 0.3s";
        F.wl.style.display = "";
        F.wl.style.opacity = String(1 - t);
      }
    } else if (F.wl) F.wl.style.display = "none";
  };
  const paint = () => {
    const dpr = Math.max(1, devicePixelRatio || 1);
    const W = Math.round(innerWidth * dpr), H = Math.round(innerHeight * dpr);
    if (cv.width !== W) cv.width = W;
    if (cv.height !== H) cv.height = H;
    cv.style.width = innerWidth + "px";
    cv.style.height = innerHeight + "px";
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, innerWidth, innerHeight);
    if (T.bg && T.bg !== "none") { g.fillStyle = T.bg; g.fillRect(0, 0, innerWidth, innerHeight); }
    const s = 48 * z;
    const fx = ((((-ox * z) % s) + s) % s) - s, fy = ((((-oy * z) % s) + s) % s) - s;
    g.globalAlpha = T.grid === "off" ? 0 : 0.25; g.strokeStyle = ink("dim"); g.lineWidth = 1; g.beginPath();
    for (let x = fx; x < innerWidth; x += s) { g.moveTo(x, 0); g.lineTo(x, innerHeight); }
    for (let y = fy; y < innerHeight; y += s) { g.moveTo(0, y); g.lineTo(innerWidth, y); }
    g.stroke();
    g.globalAlpha = 1;
    g.setTransform(z * dpr, 0, 0, z * dpr, -ox * z * dpr, -oy * z * dpr);
    g.lineWidth = 1.5 / z; g.font = "600 14px system-ui,sans-serif"; g.textBaseline = "top";
    render();
  };
  const sceneBounds = (s) => {
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    const add = (x, y, w, h) => { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x + w); y1 = Math.max(y1, y + h); };
    (s.f || []).forEach((f) => add(f.x, f.y, f.w, f.h));
    (s.c || []).forEach((c) => add(c.x, c.y, s.bw || 0, c.h || s.bh || 0));
    if (!isFinite(x0) || !isFinite(x1)) return null;
    return { x0: x0, y0: y0, x1: x1, y1: y1 };
  };
  const fitView = () => {
    const s = (slots[0] && slots[0].s) || lastS;
    if (!s) return;
    // Fit the frames when there are any: one far-away card would otherwise
    // drag the whole map off the screen.
    let b = null;
    if (s.f && s.f.length) {
      let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
      s.f.forEach((f) => {
        x0 = Math.min(x0, f.x); y0 = Math.min(y0, f.y);
        x1 = Math.max(x1, f.x + f.w); y1 = Math.max(y1, f.y + f.h);
      });
      b = { x0: x0, y0: y0, x1: x1, y1: y1 };
    } else b = sceneBounds(s);
    if (!b) return;
    const pad = 16;
    const w = Math.max(1, b.x1 - b.x0), h = Math.max(1, b.y1 - b.y0);
    const nz = Math.min(1, (innerWidth - pad * 2) / w, (innerHeight - pad * 2) / h);
    z = tz = Math.max(0.05, nz);
    anc = null;
    ox = (b.x0 + b.x1) / 2 - innerWidth / (2 * z);
    oy = (b.y0 + b.y1) / 2 - innerHeight / (2 * z);
  };
  let tz = 0, anc = null, raf = 0;
  const tick = () => {
    raf = 0;
    const d = tz - z;
    if (Math.abs(d) < z * 0.002) z = tz; else z += d * (e.style && e.style(8) > 0 ? e.style(8) : 0.16);
    if (anc) { ox = anc.wx - anc.nx / z; oy = anc.wy - anc.ny / z; }
    paint();
    if (z !== tz) raf = requestAnimationFrame(tick);
  };
  const zoomAt = (mx, my, nz, nx, ny) => {
    tz = Math.min(4, Math.max(0.2, nz));
    anc = { wx: ox + mx / z, wy: oy + my / z, nx: nx, ny: ny };
    if (!raf) raf = requestAnimationFrame(tick);
  };
  const load = async () => {
    try {
      const d = new Uint8Array(await (await fetch("index.db")).arrayBuffer()), p = put(d);
      const n = e.load_index(p, d.length); e.free_buf(p, d.length); ver++;
      if (n < 0) document.title = "ERROR: index did not load (" + n + ")"; else document.title = "index " + n + " blocks";
      paint();
    } catch (x) { showError(x); }
  };
  ws.onmessage = (m) => {
    const b = enc.encode(m.data), p = put(b);
    e.on_message(p, b.length); e.free_buf(p, b.length);
    if (m.data === "changed") load();
  };
  const grab = (t) => Array.from(t).map((q) => [q.clientX, q.clientY]);
  const uiTarget = (t) => !!(t && t.closest && t.closest("button,input,#menu,#menu-btn,#checklist"));
  addEventListener("touchstart", (v) => {
    pts = grab(v.touches);
    if (ov || uiTarget(v.target)) return;
    if (v.touches.length === 1) { st = [v.touches[0].clientX, v.touches[0].clientY]; mv = false; } else mv = true;
  }, { passive: false });
  addEventListener("touchmove", (v) => {
    if (ov || uiTarget(v.target)) return;
    if (st && (v.touches.length > 1 || Math.hypot(v.touches[0].clientX - st[0], v.touches[0].clientY - st[1]) > 10)) mv = true;
    v.preventDefault();
    const n = grab(v.touches);
    if (n.length === 1 && pts.length === 1) {
      ox -= (n[0][0] - pts[0][0]) / z; oy -= (n[0][1] - pts[0][1]) / z; userView = true;
    } else if (n.length >= 2 && pts.length >= 2) {
      const d0 = Math.hypot(pts[0][0] - pts[1][0], pts[0][1] - pts[1][1]);
      const d1 = Math.hypot(n[0][0] - n[1][0], n[0][1] - n[1][1]);
      const m0x = (pts[0][0] + pts[1][0]) / 2, m0y = (pts[0][1] + pts[1][1]) / 2;
      const m1x = (n[0][0] + n[1][0]) / 2, m1y = (n[0][1] + n[1][1]) / 2;
      if (d0 > 0) { zoomAt(m0x, m0y, (tz || z) * Math.pow(d1 / d0, 0.7), m1x, m1y); userView = true; }
    }
    pts = n; paint();
  }, { passive: false });
  addEventListener("touchend", (v) => {
    const t = v.changedTouches[0], s = st;
    pts = grab(v.touches);
    if (!ov && s && !mv && v.touches.length === 0 && t) { lt = Date.now(); tap(t.clientX, t.clientY); }
    if (v.touches.length === 0) st = null;
  });
  addEventListener("wheel", (v) => {
    if (ov || uiTarget(v.target)) return;
    v.preventDefault();
    userView = true;
    zoomAt(v.clientX, v.clientY, (tz || z) * Math.exp(-v.deltaY * (e.style && e.style(9) > 0 ? e.style(9) : 0.0006)), v.clientX, v.clientY);
    paint();
  }, { passive: false });
  let md = null;
  addEventListener("mousedown", (v) => {
    if (ov || uiTarget(v.target)) return;
    md = [v.clientX, v.clientY]; st = [v.clientX, v.clientY]; mv = false;
  });
  addEventListener("mouseup", (v) => {
    if (!ov && st && !mv && Date.now() - lt > 800) tap(v.clientX, v.clientY);
    st = null; md = null;
  });
  addEventListener("mousemove", (v) => {
    if (!md || ov) return;
    if (st && Math.hypot(v.clientX - st[0], v.clientY - st[1]) > 5) mv = true;
    ox -= (v.clientX - md[0]) / z; oy -= (v.clientY - md[1]) / z;
    md = [v.clientX, v.clientY]; userView = true; paint();
  });
  addEventListener("pointerdown", (v) => { if (menuOpen && !v.target.closest("#menu,#menu-btn")) closeMenu(); });
  addEventListener("resize", () => {
    if (doc) setOutline(doc.outlineOpen);
    paint();
    if (!userView && !ov) { fitView(); paint(); }
  });
  await readTheme();
  await load();
  fitView();
  paint();
  const fromHash = async () => {
    const h = location.hash.replace(/^#/, "");
    if (!h) return;
    const q = new URLSearchParams(h);
    const k = q.get("k");
    if (!k) return;
    const pb = q.get("b") || "";
    if (ov && doc && doc.k === k) { if (pb) goto(pb, false); return; }
    await openFile(k, pb);
  };
  addEventListener("hashchange", fromHash);
  fromHash();
  setInterval(async () => { if (await readTheme()) paint(); }, 1000);
})().catch((x) => {
  const msg = String((x && x.message) || x);
  const d = document.createElement("div");
  d.style.cssText = "position:fixed;inset:0;display:flex;align-items:center;justify-content:center;padding:24px;box-sizing:border-box;text-align:center;font:14px/1.5 system-ui,sans-serif";
  d.textContent = "console cannot start: " + msg;
  document.body.appendChild(d);
});
