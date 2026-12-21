<script lang="ts">
  // SVG line chart with dual axes, gradient area fill under primary smoothed
  // curves, and interactive hover crosshair. No external dependencies.

  export type Series = {
    label: string;
    data: [number, number][];
    color: string;
    axis?: "left" | "right";
    step?: boolean;
    width?: number;
    dashed?: boolean;
  };

  let {
    title,
    series,
    leftLabel = "",
    rightLabel = "",
    xLabel = "Tempo (s)",
    height = 240,
    zeroAligned = true,
  }: {
    title: string;
    series: Series[];
    leftLabel?: string;
    rightLabel?: string;
    xLabel?: string;
    height?: number;
    zeroAligned?: boolean;
  } = $props();

  const W = 640;
  const PAD = { l: 54, r: 54, t: 14, b: 34 };
  let H = $derived(height);
  let iw = $derived(W - PAD.l - PAD.r);
  let ih = $derived(H - PAD.t - PAD.b);
  let uid = $derived(title.toLowerCase().replace(/[^a-z0-9]+/g, "-"));

  let hoverX = $state<number | null>(null);

  function extent(values: number[]): [number, number] {
    let lo = Infinity, hi = -Infinity;
    for (const v of values) {
      if (v < lo) lo = v;
      if (v > hi) hi = v;
    }
    if (!isFinite(lo)) return [0, 1];
    if (lo === hi) return [lo - 1, hi + 1];
    const pad = (hi - lo) * 0.06;
    return [lo - pad, hi + pad];
  }

  let xs = $derived(extent(series.flatMap((s) => s.data.map((d) => d[0]))));
  let ys = $derived.by(() => {
    const side = (a: "left" | "right") =>
      extent(series.filter((s) => (s.axis ?? "left") === a).flatMap((s) => s.data.map((d) => d[1])));
    const l = side("left");
    const hasRight = series.some((s) => s.axis === "right");
    let r = hasRight ? side("right") : l;
    if (zeroAligned && hasRight) {
      const fracL = (0 - l[0]) / (l[1] - l[0]);
      const fracR = (0 - r[0]) / (r[1] - r[0]);
      const f = Math.min(Math.max(Math.max(fracL, fracR), 0.02), 0.98);
      const fit = (e: [number, number]): [number, number] => {
        const up = Math.max(e[1], 0), down = Math.min(e[0], 0);
        const span = Math.max(up / (1 - f), -down / f);
        return [-span * f, span * (1 - f)];
      };
      return { l: fit(l), r: fit(r), hasRight };
    }
    return { l, r, hasRight };
  });

  const sx = (x: number) => PAD.l + ((x - xs[0]) / (xs[1] - xs[0])) * iw;
  const sy = (y: number, e: [number, number]) => PAD.t + ih - ((y - e[0]) / (e[1] - e[0])) * ih;

  function linePath(s: Series): string {
    const e = (s.axis ?? "left") === "left" ? ys.l : ys.r;
    let d = "";
    let prevY: number | null = null;
    for (const [x, y] of s.data) {
      const X = sx(x).toFixed(1), Y = sy(y, e).toFixed(1);
      if (d === "") d = `M${X},${Y}`;
      else if (s.step && prevY !== null) d += `H${X}V${Y}`;
      else d += `L${X},${Y}`;
      prevY = y;
    }
    return d;
  }

  function areaPath(s: Series): string {
    if (s.data.length < 2) return "";
    const e = (s.axis ?? "left") === "left" ? ys.l : ys.r;
    const baseY = sy(Math.max(e[0], Math.min(e[1], 0)), e).toFixed(1);
    const firstX = sx(s.data[0][0]).toFixed(1);
    const lastX = sx(s.data[s.data.length - 1][0]).toFixed(1);
    return `${linePath(s)}L${lastX},${baseY}L${firstX},${baseY}Z`;
  }

  function ticks([a, b]: [number, number], n = 5): number[] {
    const raw = (b - a) / n;
    const mag = Math.pow(10, Math.floor(Math.log10(raw)));
    const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? raw;
    const out: number[] = [];
    for (let v = Math.ceil(a / step) * step; v <= b + 1e-9; v += step) out.push(+v.toFixed(10));
    return out;
  }
  const fmt = (v: number) => (Math.abs(v) >= 100 ? v.toFixed(0) : +v.toFixed(2) + "");

  function sampleAt(s: Series, targetX: number): number | null {
    if (s.data.length === 0) return null;
    let best = s.data[0];
    let bestD = Math.abs(best[0] - targetX);
    for (let i = 1; i < s.data.length; i++) {
      const d = Math.abs(s.data[i][0] - targetX);
      if (d < bestD) {
        best = s.data[i];
        bestD = d;
      } else if (s.data[i][0] > targetX) {
        break;
      }
    }
    return best[1];
  }

  function onPointerMove(e: PointerEvent) {
    const svg = e.currentTarget as SVGSVGElement;
    const rect = svg.getBoundingClientRect();
    const viewX = ((e.clientX - rect.left) / rect.width) * W;
    if (viewX < PAD.l || viewX > W - PAD.r) {
      hoverX = null;
      return;
    }
    const ratio = (viewX - PAD.l) / iw;
    hoverX = xs[0] + ratio * (xs[1] - xs[0]);
  }
</script>

<figure class="chart">
  <figcaption class="chart-head">
    <span>{title}</span>
    {#if hoverX !== null}
      <span class="hover-t mono">t = {fmt(hoverX)} s</span>
    {/if}
  </figcaption>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <svg
    viewBox="0 0 {W} {H}"
    role="img"
    aria-label={title}
    onpointermove={onPointerMove}
    onpointerleave={() => (hoverX = null)}
  >
    <defs>
      {#each series as s, idx (s.label)}
        {#if !s.step && (s.width ?? 1.4) >= 2}
          <linearGradient id="grad-{uid}-{idx}" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color={s.color} stop-opacity="0.18" />
            <stop offset="100%" stop-color={s.color} stop-opacity="0" />
          </linearGradient>
        {/if}
      {/each}
    </defs>

    {#each ticks(ys.l) as t (t)}
      <line class="grid" x1={PAD.l} x2={W - PAD.r} y1={sy(t, ys.l)} y2={sy(t, ys.l)} />
      <text class="tick" x={PAD.l - 6} y={sy(t, ys.l) + 4} text-anchor="end">{fmt(t)}</text>
    {/each}
    {#if ys.hasRight}
      {#each ticks(ys.r) as t (t)}
        <text class="tick right" x={W - PAD.r + 6} y={sy(t, ys.r) + 4}>{fmt(t)}</text>
      {/each}
    {/if}
    {#each ticks(xs, 8) as t (t)}
      <text class="tick" x={sx(t)} y={H - PAD.b + 16} text-anchor="middle">{fmt(t)}</text>
    {/each}
    <line class="axis" x1={PAD.l} x2={W - PAD.r} y1={sy(0, ys.l)} y2={sy(0, ys.l)} />

    {#each series as s, idx (s.label)}
      {#if !s.step && (s.width ?? 1.4) >= 2}
        <path d={areaPath(s)} fill="url(#grad-{uid}-{idx})" stroke="none" />
      {/if}
      <path
        d={linePath(s)}
        fill="none"
        stroke={s.color}
        stroke-width={s.width ?? 1.4}
        stroke-dasharray={s.dashed ? "4 3" : undefined}
        vector-effect="non-scaling-stroke"
      />
    {/each}

    {#if hoverX !== null}
      {@const cx = sx(hoverX)}
      <line class="crosshair" x1={cx} x2={cx} y1={PAD.t} y2={H - PAD.b} />
    {/if}

    <text class="label" x={W / 2} y={H - 4} text-anchor="middle">{xLabel}</text>
    {#if leftLabel}
      <text class="label" transform="translate(12 {PAD.t + ih / 2}) rotate(-90)" text-anchor="middle">{leftLabel}</text>
    {/if}
    {#if rightLabel && ys.hasRight}
      <text class="label" transform="translate({W - 10} {PAD.t + ih / 2}) rotate(90)" text-anchor="middle">{rightLabel}</text>
    {/if}
  </svg>

  <div class="legend">
    {#each series as s (s.label)}
      {@const val = hoverX !== null ? sampleAt(s, hoverX) : null}
      <span class="leg-item">
        <i style="background: {s.color}"></i>
        <span>{s.label}</span>
        {#if val !== null}
          <b class="leg-val mono">{fmt(val)}</b>
        {/if}
      </span>
    {/each}
  </div>
</figure>

<style>
  .chart {
    margin: 0;
    background: linear-gradient(180deg, var(--card-top) 0%, var(--card-bot) 100%);
    border: 1px solid var(--line);
    border-radius: 14px;
    padding: 14px 16px 12px;
    box-shadow: inset 0 1px 0 var(--line-hi), 0 10px 26px rgba(0, 0, 0, 0.38);
  }
  .chart-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 8px;
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.04em;
    color: #c8d0e0;
  }
  .hover-t {
    font-size: 11px;
    color: var(--accent);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    padding: 1px 7px;
    border-radius: 999px;
  }
  .mono {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-variant-numeric: tabular-nums;
  }
  svg {
    width: 100%;
    height: auto;
    display: block;
    overflow: visible;
    cursor: crosshair;
  }
  .grid {
    stroke: #1e2638;
    stroke-width: 1;
  }
  .axis {
    stroke: #38445c;
    stroke-width: 1;
  }
  .crosshair {
    stroke: var(--accent);
    stroke-width: 1;
    stroke-dasharray: 3 3;
    opacity: 0.85;
  }
  .tick {
    fill: #7d88a1;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 10px;
    font-variant-numeric: tabular-nums;
  }
  .label {
    fill: #8b95ab;
    font-size: 11px;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
    margin-top: 8px;
    font-size: 11px;
    color: var(--muted);
  }
  .leg-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .legend i {
    display: inline-block;
    width: 12px;
    height: 3px;
    border-radius: 2px;
  }
  .leg-val {
    color: var(--text);
    font-weight: 600;
  }
</style>
