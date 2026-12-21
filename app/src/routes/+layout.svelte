<script lang="ts">
  import { onMount } from "svelte";
  import { theme } from "$lib/theme.svelte";

  let { children } = $props();

  onMount(() => {
    return theme.init();
  });
</script>

{@render children()}

<style>
  :global(:root) {
    --bg: #080a0f;
    --card-top: #161b26;
    --card-bot: #0f121a;
    --card: #121620;
    --well: #0b0e15;
    --line: #242d40;
    --line-hi: rgba(255, 255, 255, 0.08);
    --text: #eef1f7;
    --muted: #8b95ab;
    --accent: #a3e635;
    --accent-ink: #090c10;
    --accent-glow: rgba(163, 230, 53, 0.22);
    --accent-soft: rgba(163, 230, 53, 0.12);
    --accent-border: rgba(163, 230, 53, 0.45);
    --throttle: #34d399;
    --brake: #f87171;
    --clutch: #fbbf24;
    color-scheme: dark;
  }

  :global(*),
  :global(*::before),
  :global(*::after) {
    box-sizing: border-box;
  }

  :global(body) {
    margin: 0;
    font-family: Inter, "Segoe UI", system-ui, -apple-system, sans-serif;
    color: var(--text);
    -webkit-font-smoothing: antialiased;
    user-select: none;
  }

  :global(::-webkit-scrollbar) {
    width: 8px;
    height: 8px;
  }
  :global(::-webkit-scrollbar-track) {
    background: transparent;
  }
  :global(::-webkit-scrollbar-thumb) {
    background: #232b3d;
    border-radius: 999px;
  }
  :global(::-webkit-scrollbar-thumb:hover) {
    background: #33405a;
  }
</style>
