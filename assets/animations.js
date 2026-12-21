/* Interactive strict-CSP browser animations for PRPL Memory Backends & Execution Topology. */
(function () {
  "use strict";

  const MEM_MODES = {
    tree: {
      title: "tree — Scoped Arena (64 KiB Pages)",
      when: "Best for HTTP requests, ETL pipelines, and batch jobs.",
      limitLabel: "Budget: 14 MB (O(1) bulk reset on scope exit)",
      slots: 8,
      unit: "64 KiB page",
      spill: "Cold pages spill to temp disk or trap F005.",
    },
    slab: {
      title: "slab — Segregated Size Classes + CLOCK Eviction",
      when: "Best for long-lived services with mixed object sizes.",
      limitLabel: "Budget: 64 MB (size classes 32B..64KiB)",
      slots: 8,
      unit: "slab class",
      spill: "CLOCK hand evicts cold slabs cleanly under pressure.",
    },
    fixed_slab: {
      title: "fixed_slab — Static Embedded Buffer (no_std)",
      when: "Best for bare-metal MCUs with zero OS heap.",
      limitLabel: "Budget: Static 32 KiB RAM (compile-time fixed)",
      slots: 6,
      unit: "fixed slot",
      spill: "Zero heap, zero spill; deterministic O(1) alloc/free.",
    },
    heap: {
      title: "heap — Accounted OS Allocator",
      when: "Best for C FFI interop and standard allocator parity.",
      limitLabel: "Budget: Tracked via mem.limit byte accounting",
      slots: 8,
      unit: "heap block",
      spill: "Traps F005 immediately when mem.limit is exceeded.",
    },
    ring: {
      title: "Ring<T> — Fixed Circular Buffer",
      when: "Best for rolling metrics, logs, and sliding windows.",
      limitLabel: "Capacity: N items (overwrites oldest, never grows)",
      slots: 6,
      unit: "ring slot",
      spill: "Constant memory forever; oldest item evicted on push.",
    },
    board: {
      title: "Board<T> — Lock-Free MVCC Shared State",
      when: "Best for sharing config, counters, or caches across cap workers.",
      limitLabel: "Snapshots: Readers never block writers",
      slots: 6,
      unit: "MVCC rev",
      spill: "Atomic snapshot swaps with bounded history retention.",
    },
  };

  const TOPO_MODES = {
    cap: {
      title: "cap N — Structured Local Concurrency",
      desc: "Runs up to N worker threads and merges results in exact input order.",
      nodes: ["Worker 1", "Worker 2", "Worker 3", "Worker 4"],
      note: "Zero data races: pure body or MVCC Board<T>.",
    },
    stage: {
      title: "@stage — Distributed Cluster + Checkpoint Resume",
      desc: "Streams 256 KiB frames with W3C traceparent over TCP across nodes.",
      nodes: ["Coordinator", "Peer Node A", "Peer Node B", "Checkpoint Log"],
      note: "On node failure, coordinator replays from the last verified checkpoint.",
    },
    gpu: {
      title: "@gpu — Pure Numeric Kernel (SPIR-V / PTX)",
      desc: "Static checker verifies zero heap allocs; compiles directly to GPU lanes.",
      nodes: ["Warp Lane 0", "Warp Lane 1", "Warp Lane 2", "Warp Lane 3"],
      note: "Exact same .prpl kernel runs on CPU fallback or Vulkan/CUDA.",
    },
    embedded: {
      title: "Embedded — Bare-Metal MCU + Board TOML",
      desc: "Selects MCU pins from board.toml and links with fixed_slab (no_std).",
      nodes: ["GPIO Pin", "ADC Sensor", "fixed_slab", "UART TX"],
      note: "Static RAM budget verified before flashing.",
    },
  };

  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function mountMemoryLab(root) {
    let mode = "tree";
    let used = 3;
    let spilled = false;
    let timer = null;

    const tabs = el("div", "anim-tabs");
    const info = el("div", "anim-info");
    const grid = el("div", "anim-grid");
    const barWrap = el("div", "anim-bar-wrap");
    const barFill = el("div", "anim-bar-fill");
    barWrap.appendChild(barFill);
    const status = el("div", "anim-status");
    const controls = el("div", "anim-controls");

    function render() {
      const cfg = MEM_MODES[mode];
      tabs.querySelectorAll("button").forEach((b) => {
        b.classList.toggle("active", b.dataset.mode === mode);
      });
      info.innerHTML = "";
      info.appendChild(el("strong", "", cfg.title));
      info.appendChild(el("p", "anim-sub", cfg.when + " " + cfg.limitLabel));

      grid.innerHTML = "";
      for (let i = 0; i < cfg.slots; i++) {
        const active = i < used;
        const isSpill = spilled && i >= cfg.slots - 2;
        const cls = "anim-cell" + (isSpill ? " spill" : active ? " live" : "");
        const label = isSpill ? "disk spill" : active ? cfg.unit + " #" + (i + 1) : "free";
        grid.appendChild(el("div", cls, label));
      }
      const pct = Math.min(100, Math.round((used / cfg.slots) * 100));
      barFill.style.width = pct + "%";
      barFill.classList.toggle("warn", spilled || pct >= 90);
      status.textContent = spilled
        ? "Limit reached: " + cfg.spill
        : "Allocated " + used + " / " + cfg.slots + " slots (" + pct + "%). " + cfg.spill;
    }

    Object.keys(MEM_MODES).forEach((key) => {
      const btn = el("button", "anim-tab", key);
      btn.type = "button";
      btn.dataset.mode = key;
      btn.addEventListener("click", () => {
        mode = key;
        used = Math.min(used, MEM_MODES[key].slots - 1);
        spilled = false;
        render();
      });
      tabs.appendChild(btn);
    });

    const btnAlloc = el("button", "anim-btn", "Allocate");
    btnAlloc.type = "button";
    btnAlloc.addEventListener("click", () => {
      const max = MEM_MODES[mode].slots;
      if (used < max) {
        used += 1;
        spilled = false;
      } else {
        spilled = true;
      }
      render();
    });

    const btnReset = el("button", "anim-btn", "Exit Scope (O(1) Reset)");
    btnReset.type = "button";
    btnReset.addEventListener("click", () => {
      used = 0;
      spilled = false;
      render();
    });

    const btnPlay = el("button", "anim-btn", "Auto-Play");
    btnPlay.type = "button";
    btnPlay.addEventListener("click", () => {
      if (timer) {
        clearInterval(timer);
        timer = null;
        btnPlay.textContent = "Auto-Play";
        return;
      }
      btnPlay.textContent = "Pause";
      timer = setInterval(() => {
        const max = MEM_MODES[mode].slots;
        if (spilled) {
          used = 1;
          spilled = false;
        } else if (used < max) {
          used += 1;
        } else {
          spilled = true;
        }
        render();
      }, 900);
    });

    controls.appendChild(btnAlloc);
    controls.appendChild(btnReset);
    controls.appendChild(btnPlay);

    root.appendChild(tabs);
    root.appendChild(info);
    root.appendChild(grid);
    root.appendChild(barWrap);
    root.appendChild(status);
    root.appendChild(controls);
    render();
  }

  function mountTopologyLab(root) {
    let mode = "cap";
    let step = 0;
    let fault = false;
    let timer = null;

    const tabs = el("div", "anim-tabs");
    const info = el("div", "anim-info");
    const grid = el("div", "anim-grid topo");
    const status = el("div", "anim-status");
    const controls = el("div", "anim-controls");

    function render() {
      const cfg = TOPO_MODES[mode];
      tabs.querySelectorAll("button").forEach((b) => {
        b.classList.toggle("active", b.dataset.mode === mode);
      });
      info.innerHTML = "";
      info.appendChild(el("strong", "", cfg.title));
      info.appendChild(el("p", "anim-sub", cfg.desc));

      grid.innerHTML = "";
      cfg.nodes.forEach((name, idx) => {
        const isFault = fault && idx === 2;
        const active = idx <= (step % cfg.nodes.length);
        const cls = "anim-cell" + (isFault ? " spill" : active ? " live" : "");
        const state = isFault ? "recovering" : active ? "active #" + (step + 1) : "ready";
        grid.appendChild(el("div", cls, name + " · " + state));
      });
      status.textContent = fault
        ? "Fault injected on node 3 -> replaying from verified checkpoint."
        : "Batch #" + (step + 1) + " ordered output ready. " + cfg.note;
    }

    Object.keys(TOPO_MODES).forEach((key) => {
      const btn = el("button", "anim-tab", key);
      btn.type = "button";
      btn.dataset.mode = key;
      btn.addEventListener("click", () => {
        mode = key;
        fault = false;
        render();
      });
      tabs.appendChild(btn);
    });

    const btnStep = el("button", "anim-btn", "Dispatch Batch");
    btnStep.type = "button";
    btnStep.addEventListener("click", () => {
      fault = false;
      step += 1;
      render();
    });

    const btnFault = el("button", "anim-btn", "Simulate Failure & Resume");
    btnFault.type = "button";
    btnFault.addEventListener("click", () => {
      fault = !fault;
      render();
    });

    const btnPlay = el("button", "anim-btn", "Auto-Play");
    btnPlay.type = "button";
    btnPlay.addEventListener("click", () => {
      if (timer) {
        clearInterval(timer);
        timer = null;
        btnPlay.textContent = "Auto-Play";
        return;
      }
      btnPlay.textContent = "Pause";
      timer = setInterval(() => {
        fault = false;
        step += 1;
        render();
      }, 950);
    });

    controls.appendChild(btnStep);
    controls.appendChild(btnFault);
    controls.appendChild(btnPlay);

    root.appendChild(tabs);
    root.appendChild(info);
    root.appendChild(grid);
    root.appendChild(status);
    root.appendChild(controls);
    render();
  }

  document.addEventListener("DOMContentLoaded", () => {
    document.querySelectorAll(".prpl-anim-lab[data-anim]").forEach((node) => {
      if (node.dataset.anim === "memory-backends") {
        mountMemoryLab(node);
      } else if (node.dataset.anim === "execution-topology") {
        mountTopologyLab(node);
      }
    });
  });
})();
