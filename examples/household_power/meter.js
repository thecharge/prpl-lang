"use strict";

const get = id => document.getElementById(id);
const clock = i => [Math.floor(i / 60), i % 60].map(n => String(n).padStart(2, "0")).join(":");
const label = date => String(date).replace(/(\d{4})(\d{2})(\d{2})/, "$1-$2-$3");
const heat = get("heat");
const context = heat.getContext("2d");
const limit = (x, max) => Math.min(max, Math.max(x, 0));
let days = [];
let analysis;
let x = 0, y = 0;

function check(condition) {
  if (!condition) throw Error("Incomplete or inconsistent report. Rebuild it with the all option.");
}

function parseReading(state, line) {
  const [kind, ...parts] = line.split(" ");
  const [date, id, minute, ...power] = parts.map(Number);
  const missing = kind === "gap";
  check((missing || kind === "cell") && power.length === (missing ? 0 : 4));
  check(parts.every(n => /^\d{1,9}$/.test(n)) && id === ++state.rows && minute < 1440);
  if (date !== state.date) {
    check(date > state.date && state.days.length < 4096);
    state.days.push({ date, slots: new Int32Array(1440 * 5), valid: 0 });
    state.date = date;
    state.last = -1;
  }
  check(minute > state.last);
  state.last = minute;
  const day = state.days.at(-1);
  day.slots[5 * minute] = missing ? -id : id;
  if (missing) {
    state.gaps++;
    return;
  }
  day.valid++;
  for (let i = 0; i < 4; i++) {
    day.slots[5 * minute + i + 1] = power[i];
    state.totals[i] += power[i];
  }
}

function finish(state, footer) {
  const { rows, gaps, totals, days } = state;
  const full = days.filter(d => d.valid === 1440);
  check(rows && (full.length ? [4, 19, 20].includes(footer.length) : footer.length === 2));
  check(footer[0] === ["rows", rows, gaps, rows - gaps, full.length].join(" "));
  const [w, a, b, c] = totals;
  check(footer[1] === ["watt_minutes", ...totals, w - a - b - c].join(" "));
  if (full.length) {
    const sums = Array(1440).fill(0);
    for (const day of full) for (let i = 0; i < 1440; i++) sums[i] += day.slots[i * 5 + 1];
    const peak = Math.max(...sums), trough = Math.min(...sums);
    check(footer[2] === ["profile", full.length, sums.indexOf(trough), sums.indexOf(peak), peak].join(" "));
    check(footer[3] === "sums [" + sums.join(", ") + "]");
    if (footer.length > 4) state.signal = parseSignal(footer, sums.map(v => v / full.length));
  }
  return state;
}

async function parseFile(file) {
  const state = { days: [], date: 0, rows: 0, gaps: 0, totals: [0, 0, 0, 0] };
  const footer = [];
  let tail = "";
  for await (const chunk of file.stream().pipeThrough(new TextDecoderStream())) {
    const lines = (tail + chunk).split(/\r?\n/);
    tail = lines.pop();
    check(tail.length < 65536);
    for (const line of lines) {
      if (!footer.length && !line.startsWith("rows ")) parseReading(state, line);
      else {
        check(footer.length < 20);
        footer.push(line);
      }
    }
  }
  if (tail) footer.push(tail);
  return finish(state, footer);
}

function color(watts) {
  const low = [23, 46, 75], mid = [49, 200, 179], high = [255, 222, 116];
  const value = Math.min(1, Math.sqrt(watts / 5000));
  const [start, end, t] = value <= .5 ? [low, mid, value * 2] : [mid, high, value * 2 - 1];
  return start.map((n, i) => n + (end[i] - n) * t);
}

function draw() {
  heat.width = 1440;
  heat.height = days.length;
  const pixels = context.createImageData(1440, days.length);
  const colors = Array.from({ length: 5001 }, (_, i) => color(i));
  get("day").replaceChildren();
  days.forEach(({ date, slots }, index) => {
    get("day").add(new Option(label(date), index));
    for (let i = 0; i < 1440; i++) {
      const row = slots[i * 5];
      const rgb = row > 0 ? colors[Math.min(slots[i * 5 + 1], 5000)] : row < 0 ? [234, 123, 172] : [8, 16, 24];
      const offset = (index * 1440 + i) * 4;
      pixels.data.set(rgb, offset);
      pixels.data[offset + 3] = 255;
    }
  });
  context.putImageData(pixels, 0, 0);
  select(days[0].slots.findIndex((v, i) => i % 5 === 0 && v !== 0) / 5, 0);
}

function select(minute, day) {
  x = limit(minute, 1439);
  y = limit(day, days.length - 1);
  const { date, slots } = days[y];
  get("day").value = y;
  get("minute").value = clock(x);
  get("pin").style.left = (x + .5) / 14.4 + "%";
  get("pin").style.top = (y + .5) * 100 / days.length + "%";
  const table = document.querySelector("tbody");
  table.replaceChildren();
  const end = Math.min(x + Number(get("span").value), 1440);
  let total = 0, count = 0;
  for (let i = x; i < end; i++) {
    const [row, w, a, b, c] = slots.subarray(5 * i, 5 * i + 5);
    const tr = table.insertRow();
    tr.insertCell().textContent = clock(i);
    tr.insertCell().textContent = row ? Math.abs(row) : "—";
    if (row <= 0) {
      const td = tr.insertCell();
      td.colSpan = 5;
      td.textContent = row ? "Missing reading" : "No row";
    } else {
      for (const value of [w, a, b, c, w - a - b - c]) tr.insertCell().textContent = value;
      total += w;
      count++;
    }
  }
  get("detail").textContent = [label(date), clock(x) + " – " + clock(end), count + " of " + (end - x) +
    " minutes measured", count ? (total / 60).toFixed(2) + " Wh measured" : "Energy unavailable"].join(" · ");
  if (analysis) plotSignal();
}

get("file").onchange = async event => {
  const input = event.target;
  const file = input.files[0];
  if (!file) return;
  document.querySelector("#report").hidden = true;
  input.disabled = true;
  get("status").textContent = "Reading and checking measurements…";
  try {
    const state = await parseFile(file);
    days = state.days;
    analysis = state.signal;
    showSignal();
    draw();
    get("status").textContent = [days.length + " days", state.rows.toLocaleString("en-US") + " readings",
      state.gaps.toLocaleString("en-US") + " incomplete", label(days[0].date) + " – " + label(days.at(-1).date)].join(" · ");
    document.querySelector("#report").hidden = false;
  } catch (error) {
    get("status").textContent = error.message;
    input.value = "";
  } finally {
    input.disabled = false;
  }
};

heat.onclick = event => {
  const box = heat.getBoundingClientRect();
  select(Math.floor(1440 * (event.clientX - box.left) / box.width),
         Math.floor(days.length * (event.clientY - box.top) / box.height));
};
heat.onkeydown = event => {
  const offsets = new Map([["ArrowRight", [1, 0]], ["ArrowLeft", [-1, 0]], ["ArrowUp", [0, -1]], ["ArrowDown", [0, 1]]]);
  if (!offsets.has(event.key)) return;
  event.preventDefault();
  const [dx, dy] = offsets.get(event.key);
  select(x + dx, y + dy);
};
get("day").onchange = event => select(x, Number(event.target.value));
get("span").onchange = () => select(x, y);
get("minute").onchange = event => {
  if (event.target.value) select(Math.floor(event.target.valueAsNumber / 60000), y);
};
document.querySelector("form").onsubmit = event => event.preventDefault();

function series(line, label, size) {
  check(line.startsWith(label + " ["));
  const values = JSON.parse(line.slice(label.length + 1));
  check(values.length === size && values.every(Number.isFinite));
  return values;
}

function close(a, b) {
  check(Number.isFinite(a) && Math.abs(a - b) <= 1e-8 + 1e-10 * Math.abs(b));
}

function parseSignal(lines, mean) {
  const width = Number(lines[4].split(" ")[1]);
  check(Number.isInteger(width) && width % 2 === 1 && width < 1440);
  const live = series(lines[4], "live " + width, 1440);
  const center = series(lines[5], "retrospective", 1440);
  const radius = (width - 1) / 2;
  const prefix = [0];
  for (const w of mean) prefix.push(prefix.at(-1) + w);
  const average = (a, b) => (prefix[b] - prefix[a]) / (b - a);
  for (let i = 0; i < mean.length; i++) {
    close(live[i], average(Math.max(i - width + 1, 0), i + 1));
    close(center[i], average(Math.max(i - radius, 0), Math.min(i + radius + 1, 1440)));
  }
  const [name, dc, time, energy] = lines[6].split(" ");
  check(name === "spectrum");
  close(Number(dc), average(0, 1440));
  close(Number(time), mean.reduce((s, w) => s + w * w, 0));
  close(Number(energy), Number(time));
  const order = series(lines[7], "rank", 720);
  check(new Set(order).size === 720 && order.every(k => Number.isInteger(k) && k > 0 && k <= 720));
  const models = new Map();
  const levels = [0, 1, 2, 5, 10, 25, 50, 100, 250, 500, 720];
  for (const [j, count] of levels.entries()) {
    const line = lines[j + 8];
    const [, , sum, max] = line.split(" ", 4);
    const values = series(line, ["model", count, sum, max].join(" "), 1440);
    const errors = values.map((value, i) => Math.abs(mean[i] - value));
    close(Number(max), Math.max(...errors));
    close(Number(sum), errors.reduce((s, e) => s + e * e, 0));
    check(Number(max) >= 0 && Number(sum) >= 0 && (count !== 720 || Number(max) < 1e-6));
    models.set(count, { values, residual: Number(sum), worst: Number(max) });
  }
  let trial;
  if (lines[19]) {
    const alarms = Number(lines[19].split(" ")[1]);
    const delay = series(lines[19], "detector " + alarms, 4);
    check(Number.isInteger(alarms) && alarms >= 0 && delay.every(v => Number.isInteger(v) && v >= -1 && v < 15));
    trial = { alarms, delay };
  }
  return { mean, live, center, width, order, models, trial, dc: Number(dc) };
}

function showSignal() {
  get("signals").hidden = !analysis;
  if (!analysis) return;
  const { models, width, order, dc, trial } = analysis;
  get("keep").replaceChildren(...Array.from(models.keys(), count => new Option(String(count), count)));
  get("keep").value = "5";
  get("peaks").textContent = "The five strongest frequencies are " + order.slice(0, 5).join(", ") +
    " cycles per day. Each reconstruction keeps the steady " + dc.toFixed(2) + " W component.";
  get("windows").textContent = "Both averages use up to " + width + " minutes. The live filter uses only current and past readings. " +
    "The retrospective filter centers the window and can see later readings. Both shorten at the edges.";
  get("detection").textContent = trial ? "Synthetic steps on the held-out morning of 26 November 2010 at 03:00. " +
    trial.delay.map((v, i) => (300 * 2 ** i) + " W " + (v === -1 ? "missed" : "detected after " + v + " min")).join(" · ") +
    ". False alarms on the original six hours — " + trial.alarms + "." : "";
}

function plotSignal() {
  const { mean, live, center, models } = analysis;
  const { values, residual, worst } = models.get(Number(get("keep").value));
  get("loss").textContent = "Residual energy " + residual.toPrecision(10) + " W²·min · Largest error " + worst.toPrecision(6) + " W";
  const canvas = get("curve");
  canvas.width = 1440;
  canvas.height = 400;
  const ctx = canvas.getContext("2d");
  const high = Math.max(1, ...mean, ...values);
  const low = Math.min(0, ...values);
  const row = value => 385 - 370 * (value - low) / (high - low);
  ctx.strokeStyle = "#486379";
  ctx.beginPath();
  ctx.moveTo(x, 0);
  ctx.lineTo(x, 400);
  ctx.stroke();
  const curves = [mean, values, live, center];
  for (const [index, points] of curves.entries()) {
    ctx.beginPath();
    ctx.strokeStyle = ["#e5f1ff", "#ffde74", "#83f3db", "#f18dbc"][index];
    ctx.lineWidth = index === 1 ? 4 : 2;
    ctx.setLineDash([[], [], [11, 6], [3, 5]][index]);
    points.forEach((v, i) => ctx.lineTo(i, row(v)));
    ctx.stroke();
  }
  const names = ["Mean", "Restored", "Live", "Retrospective"];
  get("probe").textContent = clock(x) + " · " + curves.map((v, i) => names[i] + " " + v[x].toFixed(2) + " W").join(" · ");
}
get("keep").onchange = plotSignal;
