(() => {
  const enc = new TextEncoder();
  const el = (tag, cls, text) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text !== undefined) n.textContent = text;
    return n;
  };
  const isWide = (cp) =>
    cp >= 0x1100 &&
    (cp <= 0x115f ||
      cp === 0x2329 ||
      cp === 0x232a ||
      (cp >= 0x2e80 && cp <= 0xa4cf && cp !== 0x303f) ||
      (cp >= 0xac00 && cp <= 0xd7a3) ||
      (cp >= 0xf900 && cp <= 0xfaff) ||
      (cp >= 0xfe10 && cp <= 0xfe19) ||
      (cp >= 0xfe30 && cp <= 0xfe6f) ||
      (cp >= 0xff00 && cp <= 0xff60) ||
      (cp >= 0xffe0 && cp <= 0xffe6) ||
      (cp >= 0x1f300 && cp <= 0x1f64f) ||
      (cp >= 0x1f900 && cp <= 0x1f9ff) ||
      (cp >= 0x20000 && cp <= 0x3fffd));

  class Grid {
    constructor(rows, cols) {
      this.rows = rows;
      this.cols = cols;
      this.cells = Array.from({ length: rows }, () => new Array(cols).fill(" "));
      this.row = 0;
      this.col = 0;
      this.wrap = false;
      this.saved = [0, 0];
      this.pending = "";
    }
    blank() {
      return new Array(this.cols).fill(" ");
    }
    resize(rows, cols) {
      const next = Array.from({ length: rows }, (_, r) => {
        const line = new Array(cols).fill(" ");
        if (r < this.rows) {
          for (let c = 0; c < Math.min(cols, this.cols); c++) line[c] = this.cells[r][c];
        }
        return line;
      });
      this.rows = rows;
      this.cols = cols;
      this.cells = next;
      this.row = Math.min(this.row, rows - 1);
      this.col = Math.min(this.col, cols - 1);
      this.wrap = false;
    }
    text() {
      return this.cells.map((r) => r.join("").replace(/\s+$/, "")).join("\n");
    }
    line() {
      this.row++;
      if (this.row >= this.rows) {
        this.cells.shift();
        this.cells.push(this.blank());
        this.row = this.rows - 1;
      }
    }
    put(ch) {
      if (this.wrap) {
        this.wrap = false;
        this.col = 0;
        this.line();
      }
      const w = isWide(ch.codePointAt(0)) ? 2 : 1;
      if (this.col + w > this.cols) {
        this.col = 0;
        this.line();
      }
      this.cells[this.row][this.col] = ch;
      if (w === 2) this.cells[this.row][this.col + 1] = "";
      this.col += w;
      if (this.col >= this.cols) {
        this.col = this.cols - 1;
        this.wrap = true;
      }
    }
    feed(text) {
      this.pending += text;
      const s = this.pending;
      let i = 0;
      while (i < s.length) {
        const c = s[i];
        if (c === "\x1b") {
          const rest = s.slice(i);
          if (rest.length < 2) break;
          if (rest[1] === "[") {
            let j = 2;
            while (j < rest.length && !(rest.charCodeAt(j) >= 0x40 && rest.charCodeAt(j) <= 0x7e)) j++;
            if (j >= rest.length) break;
            this.csi(rest.slice(2, j), rest[j]);
            i += j + 1;
            continue;
          }
          if (rest[1] === "]") {
            let j = 2;
            while (j < rest.length && rest[j] !== "\x07" && !(rest[j] === "\x1b" && rest[j + 1] === "\\")) j++;
            if (j >= rest.length) break;
            i += rest[j] === "\x07" ? j + 1 : j + 2;
            continue;
          }
          i += 2;
          continue;
        }
        if (c === "\r") {
          this.col = 0;
          this.wrap = false;
        } else if (c === "\n") {
          this.line();
          this.wrap = false;
        } else if (c === "\b") {
          if (this.col > 0) this.col--;
          this.wrap = false;
        } else if (c === "\t") {
          this.col = Math.min(this.cols - 1, (Math.floor(this.col / 8) + 1) * 8);
        } else if (c === "\x07") {
        } else if (c >= " ") {
          const cp = s.codePointAt(i);
          const ch = String.fromCodePoint(cp);
          this.put(ch);
          i += ch.length;
          continue;
        }
        i++;
      }
      this.pending = s.slice(i);
    }
    csi(p, f) {
      if (/^[?>!]/.test(p)) return;
      const nums = p.split(";").map((x) => (x === "" ? 0 : parseInt(x, 10) || 0));
      const n = (i, d) => nums[i] || d;
      const cl = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
      switch (f) {
        case "H":
        case "f":
          this.row = cl(n(0, 1) - 1, 0, this.rows - 1);
          this.col = cl(n(1, 1) - 1, 0, this.cols - 1);
          this.wrap = false;
          break;
        case "A":
          this.row = cl(this.row - n(0, 1), 0, this.rows - 1);
          break;
        case "B":
          this.row = cl(this.row + n(0, 1), 0, this.rows - 1);
          break;
        case "C":
          this.col = cl(this.col + n(0, 1), 0, this.cols - 1);
          break;
        case "D":
          this.col = cl(this.col - n(0, 1), 0, this.cols - 1);
          break;
        case "E":
          this.row = cl(this.row + n(0, 1), 0, this.rows - 1);
          this.col = 0;
          break;
        case "F":
          this.row = cl(this.row - n(0, 1), 0, this.rows - 1);
          this.col = 0;
          break;
        case "G":
          this.col = cl(n(0, 1) - 1, 0, this.cols - 1);
          break;
        case "d":
          this.row = cl(n(0, 1) - 1, 0, this.rows - 1);
          break;
        case "J":
          this.eraseDisplay(n(0, 0));
          break;
        case "K":
          this.eraseLine(n(0, 0));
          break;
        case "L":
          this.insertLines(n(0, 1));
          break;
        case "M":
          this.deleteLines(n(0, 1));
          break;
        case "P":
          this.deleteChars(n(0, 1));
          break;
        case "@":
          this.insertChars(n(0, 1));
          break;
        case "X":
          this.eraseChars(n(0, 1));
          break;
        case "S":
          this.scrollUp(n(0, 1));
          break;
        case "T":
          this.scrollDown(n(0, 1));
          break;
        case "s":
          this.saved = [this.row, this.col];
          break;
        case "u":
          this.row = cl(this.saved[0], 0, this.rows - 1);
          this.col = cl(this.saved[1], 0, this.cols - 1);
          break;
        default:
          break;
      }
    }
    eraseDisplay(m) {
      if (m === 0) {
        this.eraseLine(0);
        for (let r = this.row + 1; r < this.rows; r++) this.cells[r].fill(" ");
      } else if (m === 1) {
        for (let r = 0; r < this.row; r++) this.cells[r].fill(" ");
        this.eraseLine(1);
      } else {
        this.cells.forEach((r) => r.fill(" "));
      }
    }
    eraseLine(m) {
      const row = this.cells[this.row];
      if (m === 0) {
        for (let c = this.col; c < this.cols; c++) row[c] = " ";
      } else if (m === 1) {
        for (let c = 0; c <= this.col && c < this.cols; c++) row[c] = " ";
      } else {
        row.fill(" ");
      }
    }
    insertLines(n) {
      n = Math.min(n, this.rows - this.row);
      for (let i = 0; i < n; i++) {
        this.cells.splice(this.row, 0, this.blank());
        this.cells.pop();
      }
    }
    deleteLines(n) {
      n = Math.min(n, this.rows - this.row);
      for (let i = 0; i < n; i++) {
        this.cells.splice(this.row, 1);
        this.cells.push(this.blank());
      }
    }
    insertChars(n) {
      const row = this.cells[this.row];
      n = Math.min(n, this.cols - this.col);
      row.splice(this.col, 0, ...new Array(n).fill(" "));
      row.length = this.cols;
    }
    deleteChars(n) {
      const row = this.cells[this.row];
      n = Math.min(n, this.cols - this.col);
      row.splice(this.col, n);
      while (row.length < this.cols) row.push(" ");
    }
    eraseChars(n) {
      const row = this.cells[this.row];
      const end = Math.min(this.cols, this.col + n);
      for (let c = this.col; c < end; c++) row[c] = " ";
    }
    scrollUp(n) {
      for (let i = 0; i < n; i++) {
        this.cells.shift();
        this.cells.push(this.blank());
      }
    }
    scrollDown(n) {
      for (let i = 0; i < n; i++) {
        this.cells.pop();
        this.cells.unshift(this.blank());
      }
    }
  }

  let ov = null;
  let bar = null;
  let body = null;
  let ws = null;
  let grid = null;
  let pre = null;
  let statusEl = null;
  let keys = null;
  let dec = new TextDecoder();
  let sessionName = "";
  let retry = 0;
  let retryTimer = 0;
  let observer = null;
  let onResize = null;
  let raf = 0;

  const styleOnce = () => {
    if (document.getElementById("term-css")) return;
    const s = document.createElement("style");
    s.id = "term-css";
    s.textContent = [
      ".term-ov{position:fixed;inset:0;z-index:10;display:flex;flex-direction:column;box-sizing:border-box;background:var(--t-bg);color:var(--t-fg);font:14px/1.4 system-ui,sans-serif}",
      ".term-bar{flex:none;display:flex;flex-wrap:wrap;align-items:center;gap:6px;padding:6px 8px;border-bottom:1px solid var(--t-dim);min-height:48px;box-sizing:border-box}",
      ".term-title{flex:1;min-width:80px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--t-fg);font-weight:600}",
      ".term-btn{min-height:40px;padding:0 12px;box-sizing:border-box;border:1px solid var(--t-dim);border-radius:8px;background:transparent;color:var(--t-dim);font:13px/1.3 system-ui,sans-serif;cursor:pointer;touch-action:manipulation}",
      ".term-btn:hover,.term-btn:focus-visible{color:var(--t-fg);border-color:var(--t-fg);outline:none}",
      ".term-btn.warn{color:var(--t-err);border-color:var(--t-err)}",
      ".term-body{flex:1;min-height:0;display:flex;flex-direction:column}",
      ".term-list{flex:1;overflow:auto;padding:8px}",
      ".term-row{display:flex;align-items:center;gap:10px;min-height:48px;padding:0 12px;margin:3px 0;border:1px solid var(--t-dim);border-radius:var(--t-rad);cursor:pointer;box-sizing:border-box;background:transparent;color:var(--t-fg)}",
      ".term-row:hover,.term-row:focus-visible{border-color:var(--t-fg);outline:none}",
      ".term-dot{flex:none;width:8px;height:8px;border-radius:50%;background:var(--t-dim)}",
      ".term-dot.attached{background:var(--t-fg)}",
      ".term-name{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}",
      ".term-meta{flex:none;font-size:11px;color:var(--t-dim)}",
      ".term-del{flex:none;width:40px;height:40px;display:flex;align-items:center;justify-content:center;border:1px solid var(--t-dim);border-radius:8px;background:transparent;color:var(--t-dim);font:16px/1 monospace;cursor:pointer}",
      ".term-del:hover{color:var(--t-err);border-color:var(--t-err)}",
      ".term-new{display:flex;gap:8px;padding:8px 0}",
      ".term-new input{flex:1;min-width:0;height:40px;box-sizing:border-box;padding:0 10px;border:1px solid var(--t-dim);border-radius:8px;background:transparent;color:var(--t-fg);font:13px/1.4 system-ui,sans-serif;outline:none}",
      ".term-new input:focus{border-color:var(--t-fg)}",
      ".term-msg{padding:8px 4px;font-size:12px;color:var(--t-dim);white-space:pre-wrap;overflow-wrap:anywhere}",
      ".term-msg.err{color:var(--t-err)}",
      ".term-screen{position:relative;flex:1;min-height:0;overflow:hidden;padding:6px 8px;box-sizing:border-box;outline:none;cursor:text;background:var(--t-bg)}",
      ".term-pre{margin:0;font:13px/1.2 ui-monospace,\"SFMono-Regular\",Menlo,Consolas,monospace;white-space:pre;overflow:hidden;color:var(--t-fg);user-select:text;-webkit-user-select:text}",
      ".term-status{flex:none;display:flex;align-items:center;gap:8px;padding:4px 10px;border-top:1px solid var(--t-dim);font-size:11px;color:var(--t-dim);min-height:28px;box-sizing:border-box;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}",
      ".term-keys{position:absolute;left:0;top:0;width:1px;height:1px;opacity:0;border:0;padding:0;margin:0;resize:none;overflow:hidden}",
    ].join("");
    document.head.appendChild(s);
  };

  const teardown = () => {
    if (retryTimer) {
      clearTimeout(retryTimer);
      retryTimer = 0;
    }
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
    if (observer) {
      observer.disconnect();
      observer = null;
    }
    if (onResize) {
      removeEventListener("resize", onResize);
      onResize = null;
    }
    if (ws) {
      const w = ws;
      ws = null;
      w.onopen = w.onmessage = w.onerror = w.onclose = null;
      try {
        w.close();
      } catch (x) {
      }
    }
    grid = null;
    pre = null;
    keys = null;
    statusEl = null;
    dec = new TextDecoder();
    retry = 0;
  };

  const status = (t, bad) => {
    if (!statusEl) return;
    statusEl.textContent = t;
    statusEl.style.color = bad ? "var(--t-err)" : "var(--t-dim)";
  };

  const schedule = () => {
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      if (pre && grid) pre.textContent = grid.text();
    });
  };

  const feed = (text) => {
    if (!grid) return;
    grid.feed(text);
    schedule();
  };

  const metrics = () => {
    const d = el("span", "", "M".repeat(100));
    d.style.cssText = "position:absolute;visibility:hidden;white-space:pre;font:13px/1.2 ui-monospace,monospace";
    document.body.appendChild(d);
    const w = d.getBoundingClientRect().width / 100 || 7.8;
    d.remove();
    return { w: w, h: 13 * 1.2 };
  };

  const dims = (node) => {
    const r = node.getBoundingClientRect();
    const m = metrics();
    return {
      cols: Math.max(20, Math.floor((r.width - 16) / m.w)),
      rows: Math.max(5, Math.floor((r.height - 12) / m.h)),
    };
  };

  const sendInput = (text) => {
    if (ws && ws.readyState === 1) ws.send(enc.encode(text));
  };

  const sendResize = (rows, cols) => {
    if (ws && ws.readyState === 1 && rows > 0 && cols > 0) {
      ws.send(JSON.stringify({ type: "resize", rows: rows, cols: cols }));
    }
  };

  const onKey = (v) => {
    if (v.isComposing) return;
    const k = v.key;
    if (v.ctrlKey && (k === "v" || k === "c" || k === "V" || k === "C")) return;
    let s = null;
    if (k === "Enter") s = "\r";
    else if (k === "Backspace") s = "\x7f";
    else if (k === "Tab") s = v.shiftKey ? "\x1b[Z" : "\t";
    else if (k === "Escape") s = "\x1b";
    else if (k === "ArrowUp") s = "\x1b[A";
    else if (k === "ArrowDown") s = "\x1b[B";
    else if (k === "ArrowRight") s = "\x1b[C";
    else if (k === "ArrowLeft") s = "\x1b[D";
    else if (k === "Home") s = "\x1b[H";
    else if (k === "End") s = "\x1b[F";
    else if (k === "PageUp") s = "\x1b[5~";
    else if (k === "PageDown") s = "\x1b[6~";
    else if (k === "Insert") s = "\x1b[2~";
    else if (k === "Delete") s = "\x1b[3~";
    else if (k.length === 1) {
      if (v.ctrlKey && !v.altKey) {
        const code = k.toUpperCase().charCodeAt(0);
        s = code >= 64 && code <= 95 ? String.fromCharCode(code - 64) : k;
      } else {
        s = k;
      }
    }
    if (s === null) return;
    v.preventDefault();
    sendInput(s);
  };

  const control = (j) => {
    if (j.type === "exit" || j.type === "closed") status("session ended", true);
    else if (j.type === "error") status(String(j.message || j.error || "error"), true);
  };

  const connect = (name) => {
    if (ws) {
      const w = ws;
      ws = null;
      w.onopen = w.onmessage = w.onerror = w.onclose = null;
      try {
        w.close();
      } catch (x) {
      }
    }
    if (retryTimer) {
      clearTimeout(retryTimer);
      retryTimer = 0;
    }
    status("connecting\u2026", false);
    let w;
    try {
      w = new WebSocket(
        (location.protocol === "https:" ? "wss:" : "ws:") +
          "//" +
          location.host +
          "/api/terminal/sessions/" +
          encodeURIComponent(name) +
          "/ws"
      );
    } catch (x) {
      status("cannot open: " + x, true);
      return;
    }
    w.binaryType = "arraybuffer";
    ws = w;
    w.onopen = () => {
      if (ws !== w) return;
      retry = 0;
      status("connected", false);
      if (grid) sendResize(grid.rows, grid.cols);
    };
    w.onmessage = (m) => {
      if (ws !== w) return;
      if (typeof m.data === "string") {
        let j = null;
        try {
          j = JSON.parse(m.data);
        } catch (x) {
          j = null;
        }
        if (j && typeof j === "object" && j.type) {
          control(j);
          return;
        }
        feed(m.data);
        return;
      }
      feed(dec.decode(new Uint8Array(m.data), { stream: true }));
    };
    w.onerror = () => {
      if (ws === w) status("connection error", true);
    };
    w.onclose = () => {
      if (ws !== w) return;
      ws = null;
      const wait = Math.min(10000, 500 * Math.pow(2, retry));
      retry++;
      if (retry > 6) {
        status("disconnected \u2014 press retry", true);
        return;
      }
      status("disconnected \u2014 retrying in " + Math.round(wait / 1000) + "s", true);
      retryTimer = setTimeout(() => {
        retryTimer = 0;
        if (!ws && sessionName === name && grid) connect(name);
      }, wait);
    };
  };

  const when = (v) => {
    if (v === undefined || v === null || v === "") return "";
    let t = typeof v === "number" ? (v < 1e12 ? v * 1000 : v) : Date.parse(v);
    if (!isFinite(t)) return String(v);
    const d = new Date(t);
    const hm = d.toTimeString().slice(0, 5);
    if (Math.abs(Date.now() - t) < 86400000) return hm;
    return d.toLocaleDateString() + " " + hm;
  };

  const setBar = (title, buttons) => {
    bar.textContent = "";
    bar.appendChild(el("div", "term-title", title));
    buttons.forEach((b) => {
      const n = el("button", "term-btn" + (b.cls ? " " + b.cls : ""), b.label);
      n.onclick = b.on;
      bar.appendChild(n);
    });
  };

  const endSession = async () => {
    const name = sessionName;
    teardown();
    try {
      await fetch("api/terminal/sessions/" + encodeURIComponent(name), { method: "DELETE" });
    } catch (x) {
    }
    showList();
  };

  const closeTerminal = () => {
    teardown();
    if (ov) ov.remove();
    ov = null;
    bar = null;
    body = null;
    sessionName = "";
  };

  const openSession = (name) => {
    teardown();
    sessionName = name;
    setBar(name, [
      { label: "list", on: showList },
      { label: "retry", on: () => connect(name) },
      { label: "end", cls: "warn", on: endSession },
      { label: "close", on: closeTerminal },
    ]);
    body.textContent = "";
    const screen = el("div", "term-screen");
    screen.tabIndex = 0;
    pre = el("pre", "term-pre");
    screen.appendChild(pre);
    keys = el("textarea", "term-keys");
    keys.setAttribute("autocapitalize", "off");
    keys.setAttribute("autocomplete", "off");
    keys.setAttribute("autocorrect", "off");
    keys.setAttribute("spellcheck", "false");
    keys.setAttribute("aria-label", "terminal input");
    screen.appendChild(keys);
    body.appendChild(screen);
    statusEl = el("div", "term-status");
    body.appendChild(statusEl);
    const d = dims(screen);
    grid = new Grid(d.rows, d.cols);
    screen.onclick = () => keys.focus();
    keys.onkeydown = onKey;
    keys.oninput = () => {
      const t = keys.value;
      keys.value = "";
      if (t) sendInput(t);
    };
    keys.onpaste = (v) => {
      const t = (v.clipboardData || window.clipboardData).getData("text");
      if (!t) return;
      v.preventDefault();
      sendInput(t);
    };
    onResize = () => {
      if (!grid) return;
      const n = dims(screen);
      if (n.rows === grid.rows && n.cols === grid.cols) return;
      grid.resize(n.rows, n.cols);
      if (pre) pre.textContent = grid.text();
      sendResize(n.rows, n.cols);
    };
    observer = new ResizeObserver(onResize);
    observer.observe(screen);
    addEventListener("resize", onResize);
    connect(name);
    setTimeout(() => keys && keys.focus(), 0);
  };

  const sessionRow = (s) => {
    const attached = s.attached === true || s.attached === "true";
    const running = s.running === true || s.running === "true";
    const row = el("div", "term-row");
    row.tabIndex = 0;
    row.setAttribute("role", "button");
    row.appendChild(el("span", "term-dot" + (attached ? " attached" : running ? " running" : "")));
    row.appendChild(el("div", "term-name", s.name || "(unnamed)"));
    row.appendChild(el("div", "term-meta", when(s.created) + (attached ? "  attached" : running ? "  running" : "  exited")));
    const del = el("button", "term-del", "\u00d7");
    del.title = "end session";
    del.setAttribute("aria-label", "end session " + (s.name || ""));
    del.onclick = async (v) => {
      v.stopPropagation();
      del.disabled = true;
      try {
        await fetch("api/terminal/sessions/" + encodeURIComponent(s.name), { method: "DELETE" });
      } catch (x) {
      }
      showList();
    };
    row.appendChild(del);
    row.onclick = () => openSession(s.name);
    row.onkeydown = (v) => {
      if (v.key === "Enter" || v.key === " ") {
        v.preventDefault();
        openSession(s.name);
      }
    };
    return row;
  };

  const showList = async () => {
    teardown();
    sessionName = "";
    setBar("terminal", [
      { label: "refresh", on: showList },
      {
        label: "zellij web",
        on: () =>
          window.open(
            location.protocol + "//" + location.hostname + ":8082/",
            "_blank"
          ),
      },
      {
        label: "opencode web",
        on: async () => {
          let url = "";
          try {
            const r = await fetch("api/opencode/pair");
            const j = await r.json();
            if (j && j.url) url = j.url;
          } catch (e) {}
          if (!url) {
            let port = 4096;
            try {
              const r = await fetch("api/opencode");
              const j = await r.json();
              if (j && j.port) port = j.port;
            } catch (e) {}
            url = location.protocol + "//" + location.hostname + ":" + port + "/";
          }
          window.open(url, "_blank");
        },
      },
      { label: "close", on: closeTerminal },
    ]);
    body.textContent = "";
    const box = el("div", "term-list");
    body.appendChild(box);
    const form = el("div", "term-new");
    const inp = el("input");
    inp.placeholder = "new session name";
    inp.setAttribute("aria-label", "new session name");
    const add = el("button", "term-btn", "new");
    const msg = el("div", "term-msg");
    const rows = el("div");
    const setMsg = (t, bad) => {
      msg.textContent = t || "";
      msg.className = "term-msg" + (bad ? " err" : "");
    };
    const create = async () => {
      const name = inp.value.trim();
      if (!name || add.disabled) return;
      add.disabled = true;
      try {
        const r = await fetch("api/terminal/sessions", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ name: name }),
        });
        if (!r.ok) throw new Error((await r.text()) || "HTTP " + r.status);
        inp.value = "";
        await load();
      } catch (x) {
        setMsg(String((x && x.message) || x), true);
      }
      add.disabled = false;
    };
    add.onclick = create;
    inp.onkeydown = (v) => {
      if (v.key === "Enter") create();
    };
    form.appendChild(inp);
    form.appendChild(add);
    box.appendChild(form);
    box.appendChild(msg);
    box.appendChild(rows);
    const load = async () => {
      rows.textContent = "";
      setMsg("loading\u2026", false);
      let list;
      try {
        const r = await fetch("api/terminal/sessions", { cache: "no-store" });
        if (!r.ok) throw new Error("HTTP " + r.status);
        list = await r.json();
      } catch (x) {
        setMsg("terminal API unavailable: " + ((x && x.message) || x), true);
        return;
      }
      setMsg("", false);
      if (!Array.isArray(list)) list = [];
      if (!list.length) {
        rows.appendChild(el("div", "term-msg", "no sessions"));
        return;
      }
      // Running sessions first: the active one is what the reader wants.
      list.sort((a, b) => (b.running === true || b.running === "true" ? 1 : 0) - (a.running === true || a.running === "true" ? 1 : 0));
      list.forEach((s) => rows.appendChild(sessionRow(s)));
    };
    await load();
  };

  window.openTerminal = (o) => {
    if (ov) return;
    const t = Object.assign({ fg: "#dddddd", dim: "#777777", err: "#e06060", bg: "#111111", rad: "12px" }, o || {});
    styleOnce();
    ov = el("div", "term-ov");
    ov.style.cssText +=
      "--t-bg:" + t.bg + ";--t-fg:" + t.fg + ";--t-dim:" + t.dim + ";--t-err:" + t.err + ";--t-rad:" + t.rad;
    bar = el("div", "term-bar");
    ov.appendChild(bar);
    body = el("div", "term-body");
    ov.appendChild(body);
    document.body.appendChild(ov);
    showList();
  };
})();
