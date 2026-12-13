(async () => {
  const get = (name) => document.getElementById("ping-" + name);
  const number = (value) => value.toLocaleString("en-US");
  try {
    const response = await fetch("benchmarks/http_ping.json");
    if (!response.ok) throw new Error("Missing measurements");
    const {soak, summary, runs, metadata} = await response.json();
    const counts = soak.cumulative, times = soak.times_ns;
    const rates = counts.map((n, i) => Math.round(
      (n - (counts[i-1] || 0)) * 1e9 / (times[i] - (times[i-1] || 0))
    ));
    const scale = Math.ceil(Math.max(1000000, ...rates) / 500000) * 500000;
    get("avg").textContent = number(soak.rps);
    get("peak").textContent = number(soak.cgroup_bytes) + " B";
    get("rss").textContent = number(soak.rss_kib) + " KiB";
    get("floor").textContent = "Capped minimum · " + number(Math.min(...rates)) +
      " replies/s · " + rates.filter(rate => rate >= 1000000).length + " of " + rates.length + " intervals reached 1M/s";
    get("wire").textContent = soak.request + soak.response;
    get("hash").textContent = "PRPL server SHA-256 · " + metadata.binaries["prpl-ping"];
    get("target").parentElement.style.setProperty("--target", 100000000 / scale + "%");
    get("target").style.bottom = "var(--target)";
    const bars = rates.map((rate, i) => {
      const bar = document.createElement("i");
      bar.title = (i+1) + " s · " + number(rate) + " replies/s";
      bar.style.height = rate * 100 / scale + "%";
      bar.onclick = () => { slider.value = i + 1; pause(); };
      get("bars").append(bar);
      return bar;
    });
    const slider = get("seek"), play = get("play");
    let timer;
    function draw(sec) {
      slider.value = sec;
      bars.forEach((bar, i) => {
        bar.className = i >= sec ? "later" : i === sec-1 ? "current" : "";
      });
      const label = sec + " s · " + number(rates[sec-1]) + "/s · " + number(counts[sec-1]) + " verified";
      get("readout").textContent = label;
      slider.setAttribute("aria-valuetext", label);
      play.textContent = timer ? "Pause" : sec === rates.length ? "Replay" : "Play";
    }
    function pause() {
      clearInterval(timer);
      timer = null;
      draw(Number(slider.value));
    }
    slider.addEventListener("input", pause);
    play.onclick = () => {
      if (timer) return pause();
      let sec = Number(slider.value);
      timer = setInterval(() => {
        draw(++sec);
        if (sec === rates.length) pause();
      }, 1000);
      if (sec === rates.length) sec = 1;
      draw(sec);
    };
    draw(rates.length);
    const buttons = document.querySelectorAll("#http-ping [data-depth]");
    function compare(depth) {
      buttons.forEach(b => b.setAttribute("aria-pressed", String(Number(b.dataset.depth) === depth)));
      const native = summary["prpl-ping/" + depth], go = summary["reference/" + depth];
      const maximum = Math.max(native.median_rps, go.median_rps);
      get("results").replaceChildren();
      for (const [label, row] of [["PRPL fixed", native], ["Go net/http", go]]) {
        const line = document.createElement("div");
        const name = document.createElement("b"), bar = document.createElement("i");
        name.textContent = label;
        bar.style.width = row.median_rps * 100 / maximum + "%";
        line.append(name, bar, number(row.median_rps));
        get("results").append(line);
      }
      get("note").textContent = "Median replies/s · Peak bytes · PRPL " + number(native.peak_cgroup_bytes)
        + " · Go " + number(go.peak_cgroup_bytes);
      const selected = runs.filter(r => r.depth === depth);
      get("noise").textContent = "Median absolute deviation · PRPL " + native.mad_pct.toFixed(1) +
        "% · Go " + go.mad_pct.toFixed(1) + "% · " + metadata.cpu;
      get("trials").replaceChildren();
      for (let i=0; i<selected.length; i+=2) {
        const pair = selected.slice(i, i+2);
        const row = get("trials").insertRow();
        for (const text of [pair[0].pair, pair[0].engine === "reference" ? "Go" : "PRPL",
          ...["prpl-ping","reference"].map(engine => number(pair.find(r => r.engine === engine).rps))]) {
          row.insertCell().textContent = text;
        }
      }
    }
    buttons.forEach(b => b.onclick = () => compare(Number(b.dataset.depth)));
    compare(1);
    get("status").hidden = true;
    get("data").hidden = false;
  } catch (error) {
    get("status").textContent = "Replay unavailable. Check the HTTP benchmark report.";
    console.error(error);
  }
})();
