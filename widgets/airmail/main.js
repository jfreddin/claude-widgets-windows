// Airmail: unread letters with tap-to-draft. Draft opens a Gmail reply already
// addressed and titled "Re: ...", through the "compose" script in widget.json.
// < > pages through the letters when there are more than fit.

// Letters per page at each size.
const PER_PAGE = { "1x1": 1, "2x1": 2, "2x2": 5 };
const perPage = () => PER_PAGE[widget.size] ?? 2;
const DRAFTED_KEY = `${widget.id}:drafted`;
const drafted = new Set(JSON.parse(localStorage.getItem(DRAFTED_KEY) || "[]"));

// ---- DATA HOOK ----------------------------------------------------------------
// Returns { account, unread: [{ id, from, email, subject, snippet, received }] }.
// Today this reads sample letters from data.json. To go live, swap the body for a
// host event, e.g.:  return new Promise(r => widget.on("mail", r));
async function loadMail() {
  const res = await fetch("data.json", { cache: "no-store" });
  return res.json();
}
// --------------------------------------------------------------------------------

const ICON_REPLY = `<svg viewBox="0 0 16 16"><path d="M6.5 4L3 7.5 6.5 11"/><path d="M3 7.5h6a4 4 0 0 1 4 4v1"/></svg>`;
const ICON_BUSY = `<svg viewBox="0 0 16 16"><path d="M13 8a5 5 0 1 1-5-5"/></svg>`;
const ICON_DONE = `<svg viewBox="0 0 16 16"><path d="M3.5 8.5l3 3 6-7"/></svg>`;

const $ = (id) => document.getElementById(id);
let unread = [];
let page = 0;

function when(iso) {
  const d = new Date(iso), now = new Date();
  const days = Math.round((new Date(now.toDateString()) - new Date(d.toDateString())) / 86400000);
  if (days === 0) return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  if (days === 1) return "Yesterday";
  if (days < 7) return d.toLocaleDateString(undefined, { weekday: "short" });
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
}

function composeUrl(m) {
  const subject = /^re:/i.test(m.subject) ? m.subject : `Re: ${m.subject}`;
  const quoted = `\n\n\nOn ${new Date(m.received).toLocaleString()}, ${m.from} <${m.email}> wrote:\n> ${m.snippet}`;
  const q = new URLSearchParams({ view: "cm", fs: "1", to: m.email, su: subject, body: quoted });
  return `https://mail.google.com/mail/?${q.toString().replace(/\+/g, "%20")}`;
}

function setDraft(btn, icon, label, cls) {
  btn.className = "pill draft" + (cls ? " " + cls : "");
  btn.innerHTML = `${icon}<span class="lbl">${label}</span>`;
}

function letterItem(m, i) {
  const li = document.createElement("li");
  li.style.setProperty("--i", i);
  li.innerHTML = `
    <div class="letter">
      <span class="text">
        <span class="line1"><span class="from"></span><span class="time"></span></span>
        <span class="subject"></span>
      </span>
      <button></button>
    </div>`;
  li.querySelector(".from").textContent = m.from;
  li.querySelector(".time").textContent = when(m.received);
  li.querySelector(".subject").textContent = m.subject;
  li.querySelector(".text").title = `${m.from} <${m.email}>\n${m.subject}\n\n${m.snippet}`;

  const btn = li.querySelector("button");
  btn.title = "Draft a reply in Gmail";
  drafted.has(m.id) ? setDraft(btn, ICON_DONE, "Drafted", "drafted") : setDraft(btn, ICON_REPLY, "Draft");
  btn.addEventListener("click", async () => {
    if (btn.classList.contains("busy")) return;
    setDraft(btn, ICON_BUSY, "Opening", "busy");
    const r = await widget.run("compose", composeUrl(m));
    if (r.ok) {
      drafted.add(m.id);
      localStorage.setItem(DRAFTED_KEY, JSON.stringify([...drafted]));
      setDraft(btn, ICON_DONE, "Drafted", "drafted");
      btn.title = "Reply opened in Gmail";
    } else {
      setDraft(btn, ICON_REPLY, "Retry", "failed");
      btn.title = (r.stderr || "Could not open Gmail").split("\n")[0];
    }
  });
  return li;
}

function show(direction) {
  const n = perPage();
  const pages = Math.max(1, Math.ceil(unread.length / n));
  page = Math.min(page, pages - 1);
  $("count").textContent = unread.length;
  $("prev").disabled = page === 0;
  $("next").disabled = page >= pages - 1;
  $("prev").hidden = $("next").hidden = pages < 2;

  const list = $("letters");
  list.classList.remove("from-next", "from-prev");
  if (!unread.length) {
    list.innerHTML = `<li class="empty">All caught up.</li>`;
    return;
  }
  list.replaceChildren(...unread.slice(page * n, page * n + n).map(letterItem));
  if (direction) {
    void list.offsetWidth;
    list.classList.add(direction > 0 ? "from-next" : "from-prev");
  }
}

async function load() {
  let data;
  try { data = await loadMail(); } catch { return; }
  unread = [...(data.unread || [])].sort((a, b) => new Date(b.received) - new Date(a.received));
  // Letters already drafted drop out of the saved list once they leave the inbox.
  for (const id of drafted) if (!unread.some((m) => m.id === id)) drafted.delete(id);
  localStorage.setItem(DRAFTED_KEY, JSON.stringify([...drafted]));
  show();
}

$("prev").addEventListener("click", () => { if (page > 0) { page--; show(-1); } });
$("next").addEventListener("click", () => { page++; show(1); });
$("refresh").addEventListener("click", (e) => {
  const b = e.currentTarget;
  b.classList.remove("spin");
  void b.offsetWidth;
  b.classList.add("spin");
  load();
});

widget.on("size", () => { page = 0; show(); });
widget.every(5 * 60 * 1000, load);   // loads now, then every 5 minutes; skipped while paused
