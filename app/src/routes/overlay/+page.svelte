<script lang="ts">
  // The overlay window: rotation range and FFB meter on top of the game.
  // Drag it anywhere; it only shows when a setting asks for it.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  type Overlay = { range: number | null; show_range: boolean; leds: number | null; meter: boolean; grabbed: boolean };

  const TAURI = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  let o = $state<Overlay>({ range: 900, show_range: true, leds: null, meter: true, grabbed: false });
  let leds = $state(0);

  onMount(() => {
    if (!TAURI) {
      // Demo: a meter that pulses into clipping.
      let i = 0;
      const t = setInterval(() => (leds = [0, 1, 3, 7, 15, 31, 30, 28][i++ % 8]), 400);
      return () => clearInterval(t);
    }
    invoke<Overlay>("get_overlay").then((v) => (o = v));
    const off = listen<Overlay>("overlay", ({ payload }) => {
      o = payload;
      if (payload.leds !== null) leds = payload.leds;
    });
    return () => off.then((f) => f());
  });

  // Same colors as the Logitech rev LEDs: green, green, amber, amber, red.
  const COLORS = ["#3ecf8e", "#3ecf8e", "#f5b544", "#f5b544", "#ff5d5d"];
</script>

<svelte:head>
  <style>
    html, body { background: transparent !important; margin: 0; overflow: hidden; }
  </style>
</svelte:head>

<div class="overlay" data-tauri-drag-region>
  {#if o.show_range && o.range !== null}
    <div class="range" class:grabbed={o.grabbed} data-tauri-drag-region>
      {o.range}<span>°</span>
    </div>
  {/if}
  {#if o.meter}
    <div class="leds" data-tauri-drag-region aria-label="Medidor de FFB">
      {#each COLORS as c, i (i)}
        <i style="--c: {c}" class:on={(leds >> i) & 1}></i>
      {/each}
    </div>
  {/if}
</div>

<style>
  .overlay {
    box-sizing: border-box; height: 100vh; display: flex; flex-direction: column;
    align-items: center; justify-content: center; gap: 8px; padding: 8px 12px;
    background: rgba(13, 15, 19, 0.78); border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 14px; color: #e8eaf0; cursor: move;
    font-family: Inter, "Segoe UI", system-ui, sans-serif; user-select: none;
  }
  .range { font-size: 30px; font-weight: 700; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; line-height: 1; }
  .range span { font-size: 18px; color: #8a92a6; margin-left: 1px; }
  .range.grabbed { color: #4f8cff; }
  .leds { display: flex; gap: 8px; }
  .leds i {
    width: 22px; height: 12px; border-radius: 4px; background: #232834; transition: background 80ms;
  }
  .leds i.on { background: var(--c); box-shadow: 0 0 10px var(--c); }
</style>
