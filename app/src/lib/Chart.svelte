<script lang="ts">
  // Small SVG line chart: shared time axis, a left and an optional right
  // value axis, step or line series, legend. No dependencies.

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
  const PAD = { l: 52, r: 52, t: 12, b: 34 };
  let H = $derived(height);
  let iw = $derived(W - PAD.l - PAD.r);
  let ih = $derived(H - PAD.t - PAD.b);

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
      // Put 0 at the same height on both axes, like align_yaxis() did.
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

  function path(s: Series): string {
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

  function ticks([a, b]: [number, number], n = 5): number[] {
    const raw = (b - a) / n;
    const mag = Math.pow(10, Math.floor(Math.log10(raw)));
    const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? raw;
    const out: number[] = [];
    for (let v = Math.ceil(a / step) * step; v <= b + 1e-9; v += step) out.push(+v.toFixed(10));
    return out;
  }
  const fmt = (v: number) => (Math.abs(v) >= 100 ? v.toFixed(0) : +v.toFixed(2) + "");
</script>

<figure class="chart">
  <figcaption>{title}</figcaption>
  <svg viewBox="0 0 {W} {H}" role="img" aria-label={title}>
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
    {#each series as s (s.label)}
      <path
        d={path(s)}
        fill="none"
        stroke={s.color}
        stroke-width={s.width ?? 1.4}
        stroke-dasharray={s.dashed ? "4 3" : undefined}
        vector-effect="non-scaling-stroke"
      />
    {/each}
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
      <span><i style="background: {s.color}"></i>{s.label}</span>
    {/each}
  </div>
</figure>

<style>
  .chart { margin: 0; background: var(--card); border: 1px solid var(--line); border-radius: 14px; padding: 14px 14px 10px; }
  figcaption { font-size: 13px; font-weight: 600; color: #c4cad8; margin-bottom: 8px; }
  svg { width: 100%; height: auto; display: block; overflow: visible; }
  .grid { stroke: #222733; stroke-width: 1; }
  .axis { stroke: #3a4150; stroke-width: 1; }
  .tick { fill: #7d8598; font-size: 10px; font-variant-numeric: tabular-nums; }
  .label { fill: #8a92a6; font-size: 11px; }
  .legend { display: flex; flex-wrap: wrap; gap: 6px 14px; margin-top: 6px; font-size: 11px; color: var(--muted); }
  .legend i { display: inline-block; width: 12px; height: 3px; border-radius: 2px; margin-right: 6px; vertical-align: middle; }
</style>
