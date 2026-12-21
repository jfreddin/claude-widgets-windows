// Signups this week vs last week, compared like for like: this week so far against
// last week up to the same day and hour. The bar spans last week's full total; the
// fill is this week so far and the white tick is where last week stood by now.

// ---- DATA HOOK ----------------------------------------------------------------
// Must resolve to { metric, thisWeekSoFar, lastWeekByNow, lastWeekTotal }, plus
// optionally days: { thisWeek: [7], lastWeek: [7], today } (Monday first; future
// days null) for the day-by-day bars shown at 2x1 and 2x2.
// Today it derives those from sample daily counts in data.json. To go live, have the
// host run your query and return the numbers, e.g. a "signups" script in widget.json
// that prints JSON, then:
//   const r = await widget.run("signups"); return JSON.parse(r.stdout);
async function loadSignups() {
  const d = await (await fetch("data.json", { cache: "no-store" })).json();
  return fromDaily(d.metric, d.thisWeek, d.lastWeek, d.asOf ? sampleMoment(d.asOf) : new Date());
}
// --------------------------------------------------------------------------------

const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

// The sample is seen from a fixed mid-week moment ("Thursday 14:00") in this week.
function sampleMoment({ weekday, time }) {
  const d = new Date();
  const [h, m] = time.split(":").map(Number);
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7) + Math.max(0, WEEKDAYS.indexOf(weekday)));
  d.setHours(h, m, 0, 0);
  return d;
}

// Daily counts (Monday first) -> week-to-date numbers, prorating today by time of day.
function fromDaily(metric, thisWeek, lastWeek, now) {
  const day = (now.getDay() + 6) % 7;                       // Monday = 0
  const frac = (now.getHours() * 60 + now.getMinutes()) / 1440;
  const upTo = (arr) => arr.slice(0, day).reduce((a, b) => a + b, 0) + Math.round(arr[day] * frac);
  return {
    metric,
    days: {
      today: day,
      thisWeek: thisWeek.map((v, i) => (i < day ? v : i === day ? Math.round(v * frac) : null)),
      lastWeek,
    },
    thisWeekSoFar: upTo(thisWeek),
    lastWeekByNow: upTo(lastWeek),
    lastWeekTotal: lastWeek.reduce((a, b) => a + b, 0),
  };
}

const $ = (id) => document.getElementById(id);
const nf = new Intl.NumberFormat();
let shown = null;

function render(s) {
  $("name").textContent = s.metric || "Signups";

  const count = $("count");
  if (shown !== s.thisWeekSoFar) {
    count.textContent = nf.format(s.thisWeekSoFar);
    if (shown !== null) {
      count.classList.remove("changed");
      void count.offsetWidth;
      count.classList.add("changed");
    }
    shown = s.thisWeekSoFar;
  }

  // The bar spans last week's full total, or this week if it has already passed it.
  const span = Math.max(s.lastWeekTotal, s.thisWeekSoFar) || 1;
  $("fill").style.transform = `scaleX(${s.thisWeekSoFar / span})`;
  $("tick").style.transform = `translateX(${(s.lastWeekByNow / span) * 100}%)`;
  $("bar").title = `This week so far: ${nf.format(s.thisWeekSoFar)}\nLast week by this time: ${nf.format(s.lastWeekByNow)}\nLast week in total: ${nf.format(s.lastWeekTotal)}`;

  const delta = $("delta"), sub = $("sub");
  delta.classList.remove("behind", "even");
  if (!s.lastWeekByNow) {
    delta.textContent = "New this week";
    sub.textContent = "nothing to compare yet";
    return;
  }
  const pct = Math.round(((s.thisWeekSoFar - s.lastWeekByNow) / s.lastWeekByNow) * 100);
  if (pct === 0) {
    delta.classList.add("even");
    delta.textContent = "On pace →";
    sub.textContent = "with last week";
  } else {
    delta.classList.toggle("behind", pct < 0);
    delta.textContent = pct > 0 ? `${pct}% ahead ↗` : `${-pct}% behind ↘`;
    sub.textContent = "of last week";
  }
}

// ---- Day-by-day bars (2x1 and 2x2) -----------------------------------------------
const DAY = ["M", "T", "W", "T", "F", "S", "S"];
function renderDays(days) {
  const el = $("days");
  if (!days || widget.size === "1x1") return;
  const max = Math.max(1, ...days.lastWeek, ...days.thisWeek.filter((v) => v != null));
  if (el.children.length !== 7) {
    el.innerHTML = DAY.map((d) => `<div class="day"><div class="pair"><i class="lw"></i><i class="tw"></i></div><span>${d}</span></div>`).join("");
  }
  [...el.children].forEach((col, i) => {
    const tw = days.thisWeek[i];
    col.classList.toggle("today", i === days.today);
    col.classList.toggle("future", tw == null);
    col.querySelector(".lw").style.transform = `scaleY(${days.lastWeek[i] / max})`;
    col.querySelector(".tw").style.transform = `scaleY(${(tw || 0) / max})`;
    col.title = `${WEEKDAYS[i]}: ${tw == null ? "—" : nf.format(tw)} this week · ${nf.format(days.lastWeek[i])} last week`;
  });
}

let latest = null;
async function refresh() {
  try {
    latest = await loadSignups();
    render(latest);
    renderDays(latest.days);
  } catch { /* keep the last good numbers */ }
}
widget.on("size", () => latest && renderDays(latest.days));

widget.every(5 * 60 * 1000, refresh);   // now, then every 5 minutes; skipped while paused
widget.on("pause", (p) => { if (!p) refresh(); });
