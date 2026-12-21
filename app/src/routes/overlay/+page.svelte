<script lang="ts">
  // Overlay HUD window: Cockpit Motorsport style with chamfered frame,
  // rotation range and 10-segment RPM/FFB meter derived from the 5-bit mask.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  type Overlay = { range: number | null; show_range: boolean; leds: number | null; meter: boolean; grabbed: boolean };

  const TAURI = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  let o = $state<Overlay>({ range: 540, show_range: true, leds: null, meter: true, grabbed: false });
  let leds = $state(0);

  onMount(() => {
    if (!TAURI) {
      let i = 0;
      const t = setInterval(() => (leds = [0, 1, 3, 7, 15, 31, 30, 28][i++ % 8]), 380);
      return () => clearInterval(t);
    }
    invoke<Overlay>("get_overlay").then((v) => (o = v));
    const off = listen<Overlay>("overlay", ({ payload }) => {
      o = payload;
      if (payload.leds !== null) leds = payload.leds;
    });
    return () => off.then((f) => f());
  });

  // 10 visual segments mapped to the 5 driver bits (green, green, amber, amber, red).
  const SEG_COLORS = [
    "#34d399", "#34d399",
    "#34d399", "#34d399",
    "#f59e0b", "#f59e0b",
    "#f59e0b", "#f59e0b",
    "#ef4444", "#ef4444",
  ];
  let clipping = $derived(leds > 0 && (leds & 1) === 0);
</script>

<svelte:head>
  <style>
    html, body { background: transparent !important; margin: 0; overflow: hidden; }
  </style>
</svelte:head>

<div class="overlay" class:grabbed={o.grabbed} class:clipping data-tauri-drag-region>
  {#if o.show_range && o.range !== null}
    <div class="range-row" data-tauri-drag-region>
      <div class="range" data-tauri-drag-region>
        {o.range}<span>°</span>
      </div>
      {#if o.grabbed}
        <span class="badge set" data-tauri-drag-region>SET</span>
      {:else if clipping && o.meter}
        <span class="badge clip" data-tauri-drag-region>CLIP</span>
      {/if}
    </div>
  {:else if clipping && o.meter}
    <span class="badge clip" data-tauri-drag-region>CLIP</span>
  {/if}

  {#if o.meter}
    <div class="leds" data-tauri-drag-region aria-label="Medidor de FFB">
      {#each SEG_COLORS as c, i (i)}
        <i style="--c: {c}" class:on={(leds >> Math.floor(i / 2)) & 1} data-tauri-drag-region></i>
      {/each}
    </div>
  {/if}
</div>

<style>
  .overlay {
    box-sizing: border-box;
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 9px;
    padding: 8px 16px;
    background: rgba(8, 10, 15, 0.88);
    border: 1px solid #2b354d;
    clip-path: polygon(0 0, calc(100% - 12px) 0, 100% 12px, 100% 100%, 12px 100%, 0 calc(100% - 12px));
    color: #eef1f7;
    cursor: move;
    font-family: Inter, "Segoe UI", system-ui, sans-serif;
    user-select: none;
  }
  .overlay.grabbed {
    border-color: var(--accent);
  }
  .overlay.clipping {
    border-color: #ef4444;
  }
  .range-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .range {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }
  .range span {
    font-size: 16px;
    color: #8b95ab;
    margin-left: 1px;
  }
  .overlay.grabbed .range {
    color: var(--accent);
  }
  .badge {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.08em;
    padding: 2px 6px;
    border-radius: 4px;
  }
  .badge.set {
    background: var(--accent);
    color: var(--accent-ink);
  }
  .badge.clip {
    background: #ef4444;
    color: #ffffff;
    box-shadow: 0 0 10px rgba(239, 68, 68, 0.7);
  }
  .leds {
    display: flex;
    gap: 5px;
    width: 100%;
    max-width: 210px;
  }
  .leds i {
    flex: 1;
    height: 12px;
    border-radius: 2px;
    background: #1e2536;
    transition: background 75ms ease, box-shadow 75ms ease;
  }
  .leds i.on {
    background: var(--c);
    box-shadow: 0 0 9px var(--c);
  }
</style>
