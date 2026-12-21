// Editorial quick-actions card. Each pill reports its own state: running, then the answer in place.

const CHECK = `<svg viewBox="0 0 16 16"><path d="M3.5 8.5l3 3 6-7"/></svg>`;
const CROSS = `<svg viewBox="0 0 16 16"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/></svg>`;
const RESET_AFTER = 8000;

function greeting() {
  const h = new Date().getHours();
  document.getElementById("greet").textContent =
    h < 5 ? "Still up?" : h < 12 ? "Good morning." : h < 18 ? "Good afternoon." : "Good evening.";
  const today = document.getElementById("today");
  today.textContent = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" }).format(new Date());
  const tail = document.createElement("span");
  tail.className = "tail";
  tail.textContent = " · four shortcuts";
  today.append(tail);
}
greeting();
widget.every(60000, greeting);

document.querySelectorAll(".pill[data-run]").forEach((pill) => {
  const ico = pill.querySelector(".ico");
  const lbl = pill.querySelector(".lbl");
  const original = { icon: ico.innerHTML, label: lbl.textContent };
  let resetTimer;

  function reset() {
    pill.classList.remove("done", "fail");
    ico.innerHTML = original.icon;
    lbl.textContent = original.label;
    pill.removeAttribute("title");
  }

  pill.addEventListener("click", async () => {
    if (pill.classList.contains("busy")) return;
    clearTimeout(resetTimer);
    reset();
    pill.classList.add("busy");

    const r = await widget.run(pill.dataset.run);
    pill.classList.remove("busy");

    const full = r.ok ? (r.stdout || pill.dataset.done || "Done") : (r.stderr || "Failed").split("\n")[0];
    // data-short="sep": the pill shows the answer up to sep; hovering shows all of it.
    // The tall 2x2 pills have room for the whole answer.
    const sep = widget.size === "2x2" ? null : pill.dataset.short;
    const text = r.ok && sep ? full.split(sep)[0].trim() : full;

    pill.classList.add(r.ok ? "done" : "fail");
    ico.innerHTML = r.ok ? CHECK : CROSS;
    lbl.textContent = text;
    pill.title = full;
    resetTimer = setTimeout(reset, RESET_AFTER);
  });
});
