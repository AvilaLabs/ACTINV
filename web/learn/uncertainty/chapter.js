import { boot, terminal, quiz, predict, $, sound, complete, isDone, store, key, esc } from "../kit.js";
import { onProgress } from "../learn.js";
import { rate } from "../maintenance/plan-model.js";

const STEPS = { sure: ["c6-guess", "c6-rank"], from: ["c6-fund", "c6-partial"], budget: ["c6-fill", "c6-under"], ask: ["c6-t-run", "c6-t-jq", "c6-t-voi"] };
const [data, ch4, problem] = await Promise.all([
  fetch("data/uncertainty-data.json").then((r) => r.json()),
  fetch("../maintenance/data/maintenance-data.json").then((r) => r.json()),
  fetch("files/bracket-band.json").then((r) => r.json()),
]);

boot({
  steps: STEPS, version: data.actinv_version, terms: {
    xs: ["Cross section", "How likely a neutron is to cause one particular reaction in a nucleus, measured in barns. Each reaction has its own, and it changes with the neutron's energy."],
    cov: ["Covariance", "The table that comes with an evaluation's cross sections: how uncertain each one is, energy by energy, and how much the errors of different energies and reactions move together."],
    band: ["Band", "An answer's standard uncertainty: one standard deviation either side of the value. About 95% of the time the true value lies within 1.96 of them."],
    gamma: ["Gamma power", "The energy a part gives off as gamma rays each second (ACTINV's gamma heat). The dose rate near the part comes from these gamma rays."],
    variance: ["Variance", "The square of a standard deviation. Independent uncertainties add in variance, not in percent: 3% and 4% together make 5%, not 7%."],
    resonance: ["Resonance range", "Energies, from about an electronvolt to tens of kiloelectronvolts, where a nucleus captures neutrons at sharp peaks. Evaluations give its uncertainty as uncertainties of the peaks' parameters rather than of the cross section."],
    budget: ["Error budget", "A table of every source of uncertainty in an answer, each with its size, combined into one total."],
  },
});

const DAY = 86400, crew = data.steps[data.steps.length - 1], G = crew.gamma;
const mW = (perG) => perG * data.mass_g * 1000;
const pct = (x, d = 2) => `${(100 * x).toFixed(x >= 0.1 ? 1 : d)}%`;
const k95 = data.normal_multiplier;
const NAMES = { Co60: "Cobalt-60", Mn54: "Manganese-54", Co58: "Cobalt-58", Fe55: "Iron-55" };
const status = (t) => { $("#status").textContent = t; $("#status").classList.add("fresh"); };

/* ---------- How sure is the answer? ---------- */
function bandPlot(guess) {
  const w = 640, h = 150, x0 = 30, x1 = w - 20, base = 110;
  const nom = mW(G.nominal), sd = nom * G.relative;
  const half = Math.max(4 * sd, guess ? 1.15 * guess * nom : 0);
  const X = (v) => x0 + (v - (nom - half)) / (2 * half) * (x1 - x0);
  const bell = (v) => Math.exp(-0.5 * ((v - nom) / sd) ** 2);
  const peak = 80;
  let curve = "", fill = "";
  for (let i = 0; i <= 400; i++) {
    const v = nom - 4 * sd + 8 * sd * i / 400, y = base - peak * bell(v);
    curve += `${i ? "L" : "M"}${X(v).toFixed(1)},${y.toFixed(1)}`;
    if (Math.abs(v - nom) <= k95 * sd) fill += `${fill ? "L" : "M"}${X(v).toFixed(1)},${y.toFixed(1)}`;
  }
  const lo = nom - k95 * sd, hi = nom + k95 * sd;
  fill += `L${X(hi).toFixed(1)},${base}L${X(lo).toFixed(1)},${base}Z`;
  const ticks = [-1, -0.5, 0, 0.5, 1].map((f) => nom + f * half);
  const g = guess ? `<path class="guess" d="M${X(nom * (1 - guess))},${base + 14}v-8H${X(nom * (1 + guess))}v8"/><text class="guess-label" x="${X(nom)}" y="${base + 30}" text-anchor="middle">your guess: ±${100 * guess}%</text>` : "";
  return `<svg viewBox="0 0 ${w} ${h + 10}" role="img" aria-label="ACTINV's band: ${nom.toFixed(3)} mW plus or minus ${pct(G.relative)}">
    <line class="axis" x1="${x0}" x2="${x1}" y1="${base}" y2="${base}"/>
    ${ticks.map((t) => `<g class="tick"><line class="axis" x1="${X(t)}" x2="${X(t)}" y1="${base}" y2="${base + 4}"/><text x="${X(t)}" y="${base - 88}" text-anchor="middle">${t.toFixed(t > 10 ? 1 : 3)}</text></g>`).join("")}
    <path class="in95" d="${fill}"/><path class="bell" d="${curve}Z"/>
    <line class="nom" x1="${X(nom)}" x2="${X(nom)}" y1="${base}" y2="${base - peak - 4}"/>
    <text class="lbl" x="${x1}" y="${base - 88 + 14}" text-anchor="end">mW</text>${g}</svg>`;
}

const parts = [["cross sections", G.cross_sections], ["half-lives", G.half_lives], [`flux (a tally error of ${100 * data.tally}% per group)`, G.flux_per_percent * 100 * data.tally]];
predict($("#guess"), "guess", (a, quiet) => {
  const guess = +a / 100;
  $("#guess-body").hidden = false;
  $("#bandplot").innerHTML = bandPlot(guess);
  const [lo, hi] = G.interval.map(mW);
  $("#band-readout").innerHTML = `<div><b>${mW(G.nominal).toFixed(3)} mW</b><span>gamma power, 20 kg bracket</span></div>
    <div><b>±${pct(G.relative)}</b><span>ACTINV's band, one standard deviation</span></div>
    <div><b>${lo.toFixed(2)}–${hi.toFixed(2)}</b><span>mW, the 95% interval (±${k95.toFixed(2)} standard deviations)</span></div>`;
  const near = a === "1";
  $("#guess-why").innerHTML = `${near ? "Right." : `ACTINV says ±${pct(G.relative)}, ${+a > 1 ? "much less than you guessed" : "more than you guessed"}.`} The band is made of ${parts.map(([n, v]) => `${n} ±${pct(v)}`).join(", ")}: they add in squares to ±${pct(G.relative)}. The darker part of the curve is the 95% interval.${+a >= 10 ? " The data behind this answer are some of the best measured there are." : ""}`;
  if (!quiet) { complete("c6-guess"); near ? sound.done() : sound.tick(); status(`ACTINV's band: ±${pct(G.relative)}.`); }
  budget();
});

const nuclides = Object.entries(crew.nuclides);
const worst = nuclides.reduce((a, b) => (b[1].cross_sections > a[1].cross_sections ? b : a))[0];
predict($("#rank"), "rank", (a, quiet) => {
  $("#rank-body").hidden = false;
  const top = Math.max(...nuclides.map(([, v]) => v.cross_sections));
  $("#nuclide-bars").innerHTML = nuclides.map(([n, v]) => `<span>${NAMES[n]}</span><div class="track"><i class="fill" style="width:${(100 * v.cross_sections / top).toFixed(1)}%"></i></div><span class="n">±${pct(v.cross_sections)}</span>
    <span class="why">mostly ${esc(v.voi[0].reaction)}${v.voi[1] && v.voi[1].share > 0.05 ? ` and ${esc(v.voi[1].reaction)}` : ""}</span>`).join("");
  const fe = crew.nuclides.Fe55, co = crew.nuclides.Co60;
  $("#rank-why").innerHTML = `${a === worst ? "Right: iron-55" : `It's iron-55, not ${NAMES[a].toLowerCase()}`}, at ±${pct(fe.cross_sections)}, against ±${pct(co.cross_sections)} for cobalt-60. Almost all of iron-55's variance is one reaction, ${esc(fe.voi[0].reaction)}, which only fast neutrons drive. Cobalt-60 comes from cobalt-59 capture, one of the standard reactions used to measure neutron fields, so it has been measured again and again. How sure a number is depends on which reactions make it.`;
  if (!quiet) { complete("c6-rank"); a === worst ? sound.done() : sound.tick(); }
});

/* ---------- Where the band comes from ---------- */
const topShare = Math.max(...data.voi.map((v) => v.share));
$("#voi-bars").innerHTML = data.voi.slice(0, 6).map((v) => `<span>${esc(v.reaction)}</span><div class="track"><i class="fill" style="width:${(100 * v.share / topShare).toFixed(1)}%"></i></div><span class="n">${pct(v.share, 1)}</span>`).join("");

let funded = store.get(key("funded"), null);
const best = data.design[0];
const fundHost = $("#fund");
data.design.slice(0, 4).forEach((d) => {
  const b = document.createElement("button");
  b.type = "button"; b.dataset.target = d.target;
  b.innerHTML = `<b>Measure ${esc(d.target)}</b><span>its ${d.reactions} reactions</span>`;
  b.addEventListener("click", () => fund(d.target, false));
  fundHost.append(b);
});
const removedBy = (t) => data.design.find((d) => d.target === t)?.removed ?? 0;
const csAfter = () => G.cross_sections * Math.sqrt(1 - (funded ? removedBy(funded) : 0));
function fund(target, quiet) {
  funded = target; store.set(key("funded"), target);
  fundHost.querySelectorAll("button").forEach((b) => b.classList.toggle("on", b.dataset.target === target));
  const r = removedBy(target), before = G.relative;
  const after = Math.sqrt(csAfter() ** 2 + G.half_lives ** 2 + (G.flux_per_percent * 100 * data.tally) ** 2);
  $("#fund-out").innerHTML = `<p>A perfect measurement of ${esc(target)} removes <strong>${pct(r, 1)}</strong> of the cross-section variance: that part of the band goes from ±${pct(G.cross_sections)} to ±${pct(csAfter())}, and the whole band from ±${pct(before)} to ±${pct(after)}.</p>`
    + (target === best.target ? `<p>That's the best of the four: cobalt-59 makes most of the gamma power on day 136, through cobalt-60. Even so, a perfect experiment buys back less than a third of a percent. Keep that in mind for the next part.</p>`
      : `<p>One of the others removes more. Look at which reactions carry the largest shares above.</p>`);
  if (!quiet) { sound.tick(); if (target === best.target) { complete("c6-fund"); sound.done(); } status(`Funded: ${target}.`); }
  budget();
}
if (funded) fund(funded, true);

const outRows = [["Gamma power", G.made_outside, data.outside.largest[0]?.reaction], ...nuclides.map(([n, v]) => [NAMES[n], v.made_outside, v.largest_outside[0]?.reaction])];
const outTop = Math.max(0.01, ...outRows.map((r) => r[1])); // bars are scaled to at least 1%, the share at which a parameter's gap is flagged
$("#out-bars").innerHTML = outRows.map(([n, v, r]) => `<span>${n}</span><div class="track"><i class="fill out" style="width:${(100 * v / outTop).toFixed(1)}%"></i></div><span class="n">${v < 1e-5 ? "<0.001%" : pct(v, v < 0.001 ? 3 : 2)}</span>${v >= 0.001 ? `<span class="why">mostly ${esc(r)}</span>` : ""}`).join("");
const outWorst = outRows.reduce((a, b) => (b[1] > a[1] ? b : a));
const outShare = (v) => (v < 1e-5 ? "under 0.001%" : pct(v, v < 0.001 ? 3 : 2));
quiz($("#partial"), [{
  q: `Every band here says coverage partial, yet no answer has more than ${outShare(outWorst[1])} of it made where the covariance does not reach. What should you take from it?`,
  a: [["Some data have gaps, but here they barely touch the answers: the bands are as good as complete.", true],
    ["The bands are wrong, so ignore them.", false],
    ["Partial means the true uncertainty could be far larger than the band.", false]],
  why: `Partial is a flag; the share is the measure. Read both. Here the largest share is ${outShare(outWorst[1])} (${esc(outWorst[0])}), so the gaps don't matter. With data catalog 1.3.0, which had no capture uncertainty in the resonance range, a quarter of the iron-55 was made in that gap, from iron-54 capture, and its band was only a lower bound.`,
}], "c6-partial");

/* ---------- The whole error budget ---------- */
const CO = data.cobalt, perCobalt = CO.relative_change / ((CO.to_wt_percent - CO.from_wt_percent) / CO.from_wt_percent);
const choice = {
  tally: store.get(key("tally"), 100 * data.tally),
  norm: store.get(key("norm"), null),
  cobalt: store.get(key("cobalt"), null),
};
const OPTIONS = {
  tally: [[0.1, "0.1%"], [1, "1%"], [5, "5%"], [10, "10%"]],
  norm: [[null, "not counted"], [2, "±2%"], [5, "±5%"], [10, "±10%"], [20, "±20%"]],
  cobalt: [[null, "not counted"], [0.005, "0.100 ± 0.005"], [0.01, "0.10 ± 0.01"], [0.02, "0.10 ± 0.02"], [0.05, "0.10 ± 0.05"]],
};
const COLOURS = ["var(--accent)", "rgb(120 120 120)", "rgb(0 150 160)", "var(--warn)", "var(--err)"];
function lines() {
  return [
    { name: "Cross sections", who: funded ? `ACTINV, after measuring ${funded}` : "ACTINV", v: csAfter() },
    { name: "Half-lives", who: "ACTINV", v: G.half_lives },
    { name: "Flux, transport tally statistics", who: "ACTINV, from your tally error per group", v: G.flux_per_percent * choice.tally, pick: "tally" },
    { name: "Flux, neutron source strength", who: "you: how well the source and transport model are known", v: choice.norm === null ? 0 : G.flux_correlated_per_percent * choice.norm, pick: "norm" },
    { name: "Cobalt content", who: "you: the mill certificate, wt%", v: choice.cobalt === null ? 0 : perCobalt * choice.cobalt / CO.from_wt_percent, pick: "cobalt" },
  ];
}
const total = () => Math.sqrt(lines().reduce((s, l) => s + l.v * l.v, 0));
const curve = ch4.curves.bracket, limit = ch4.plan.access_limit_Sv_h;
function firstDay(factor) { for (let d = 100; d < 2000; d += 0.1) if (rate(curve, d * DAY) * factor <= limit) return d; return null; }
const day0 = firstDay(1);

function budget() {
  const ls = lines(), t = total();
  $("#sheet").innerHTML = `<thead><tr><th>Source</th><th>Who sets it</th><th></th><th style="text-align:right">±</th></tr></thead><tbody>`
    + ls.map((l, i) => `<tr><td><span class="sw" style="background:${COLOURS[i]}"></span>${l.name}</td><td class="who">${l.who}</td><td>${l.pick ? `<select data-pick="${l.pick}" aria-label="${l.name}">${OPTIONS[l.pick].map(([v, txt]) => `<option value="${v}" ${v === choice[l.pick] ? "selected" : ""}>${txt}</option>`).join("")}</select>` : ""}</td><td class="n">${l.v ? pct(l.v) : "—"}</td></tr>`).join("")
    + `<tr class="total"><td>Total</td><td class="who">added in squares</td><td></td><td class="n">±${pct(t)}</td></tr></tbody>`;
  $("#sheet").querySelectorAll("select").forEach((s) => s.addEventListener("change", () => {
    choice[s.dataset.pick] = s.value === "null" ? null : +s.value;
    store.set(key(s.dataset.pick), choice[s.dataset.pick]); sound.tick(); budget();
    if (choice.norm !== null && choice.cobalt !== null) complete("c6-fill");
    if (choice.norm !== null && choice.cobalt !== null && total() < 0.05) { complete("c6-under"); sound.done(); }
  }));
  const vs = ls.map((l) => l.v * l.v), sum = vs.reduce((a, b) => a + b, 0);
  $("#stack").innerHTML = vs.map((v, i) => `<i style="flex-basis:${(100 * v / sum).toFixed(2)}%;background:${COLOURS[i]}" title="${ls[i].name}: ${(100 * v / sum).toFixed(0)}% of the variance"></i>`).join("");
  const d95 = firstDay(1 + k95 * t), extra = d95 - day0;
  $("#days").textContent = `To be 95% sure the bracket is under the 3 mSv/h limit, the crew waits until day ${Math.ceil(d95)}: ${extra < 1 ? "less than a day" : `${Math.round(extra)} days`} after the day the plain answer gives.`;
  $("#days-note").textContent = `This takes the dose rate's uncertainty as the gamma power's, which holds closely while the same few nuclides give off the gamma rays, and reads the days from chapter 4's dose curve.`;
  $("#po").innerHTML = `<div><span>Band</span><b>±${pct(t)}</b></div><div><span>Largest line</span><b>${ls[vs.indexOf(Math.max(...vs))].name.split(",")[0]}</b></div><div><span>Crew waits</span><b>${extra < 1 ? "+0 d" : `+${Math.round(extra)} d`}</b></div><div><span>Funded</span><b>${funded ?? "—"}</b></div>`;
}
budget();

/* ---------- Ask ACTINV ---------- */
$("#unc-section").textContent = JSON.stringify({ uncertainty: problem.uncertainty }, null, 2).replace(/\[\n\s+([^\]]+?)\n\s+\]/g, (m, inner) => `[${inner.replace(/\s+/g, " ").trim()}]`);
const R = data.recorded;
terminal({
  screen: $("#screen"), cue: $("#cue"), folder: "band-lesson", version: data.actinv_version,
  files: ["bracket-band.json", "actinv-data/"],
  script: [
    { cmd: "actinv run bracket-band.json bracket-band-result.json", task: "c6-t-run", needs: ["bracket-band.json"], makes: ["bracket-band-result.json"], ms: 2500, working: "solving 3 steps with bands…",
      out: R.run, hint: "Bands take longer than a plain run: about a minute here. Now read the gamma power's band from step 3, day 136." },
    { cmd: `jq -r '${R.jq_band.cmd}' bracket-band-result.json`, task: "c6-t-jq", needs: ["bracket-band-result.json"], out: R.jq_band.out,
      hint: "The value, its band and its coverage. Next, the four parameters with the largest shares of the band." },
    { cmd: `jq -r '${R.jq_voi.cmd}' bracket-band-result.json`, task: "c6-t-voi", needs: ["bracket-band-result.json"], out: R.jq_voi.out,
      hint: "MT102 is capture (n,γ), MT103 (n,p), MT28 (n,np). 27060 is cobalt-60; state 1 is its short-lived isomer, which decays to it." },
  ],
});

const ALL = Object.values(STEPS).flat();
const was = ALL.every(isDone);
onProgress((set) => {
  if (ALL.every((t) => set.has(t))) {
    $("#finish-title").innerHTML = '<svg class="done-mark" viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 8.5l3.5 3.5L13.5 4"/></svg>Chapter 6 complete';
    $("#finish-text").textContent = "You put a band on an answer, found the measurement that would shrink it, and saw that the nuclear data is one line of an error budget, often not the largest.";
    if (!was) sound.fanfare();
  }
});
