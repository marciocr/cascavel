<script lang="ts">
  export type Option = {
    value: string | number;
    label: string;
    sub?: string;
  };

  let {
    value,
    options,
    onchange,
    disabled = false,
    compact = false,
    ariaLabel = "Selecionar opção",
    align = "right",
  }: {
    value: string | number;
    options: Option[];
    onchange: (value: string | number) => void;
    disabled?: boolean;
    compact?: boolean;
    ariaLabel?: string;
    align?: "left" | "right";
  } = $props();

  let open = $state(false);
  let selected = $derived(options.find((o) => o.value === value) ?? options[0] ?? null);

  function pick(v: string | number) {
    open = false;
    if (v !== value) onchange(v);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && open) {
      e.preventDefault();
      open = false;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="sel-wrap" class:compact>
  <button
    type="button"
    class="sel-trigger"
    class:open
    aria-label={ariaLabel}
    aria-haspopup="listbox"
    aria-expanded={open}
    {disabled}
    onclick={() => (open = !open)}
  >
    <span class="sel-text">
      <span class="sel-label">{selected?.label ?? "—"}</span>
      {#if selected?.sub}
        <span class="sel-sub">{selected.sub}</span>
      {/if}
    </span>
    <svg viewBox="0 0 16 16" class="chev" aria-hidden="true">
      <path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
  </button>

  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="sel-backdrop" onclick={() => (open = false)}></div>
    <div class="sel-menu" class:left={align === "left"} role="listbox" aria-label={ariaLabel}>
      {#each options as opt (opt.value)}
        <button
          type="button"
          class="sel-opt"
          class:active={opt.value === value}
          role="option"
          aria-selected={opt.value === value}
          onclick={() => pick(opt.value)}
        >
          <span class="opt-main">
            <span class="opt-label">{opt.label}</span>
            {#if opt.sub}<span class="opt-sub">{opt.sub}</span>{/if}
          </span>
          {#if opt.value === value}
            <span class="opt-dot" aria-hidden="true"></span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .sel-wrap {
    position: relative;
    min-width: 0;
  }
  .sel-trigger {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 9px;
    border: 1px solid var(--line);
    background: #0e121b;
    color: var(--text);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
    text-align: left;
    transition: border-color 120ms ease, background 120ms ease;
  }
  .compact .sel-trigger {
    padding: 5px 10px;
    font-size: 12px;
    border-radius: 10px;
  }
  .sel-trigger:hover:not(:disabled),
  .sel-trigger.open {
    border-color: var(--accent-border);
    background: #131826;
  }
  .sel-trigger:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .sel-text {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .sel-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sel-sub {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .chev {
    width: 14px;
    height: 14px;
    color: var(--muted);
    flex-shrink: 0;
    transition: transform 140ms ease;
  }
  .sel-trigger.open .chev {
    transform: rotate(180deg);
    color: var(--accent);
  }
  .sel-backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
  }
  .sel-menu {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    min-width: 100%;
    max-width: 340px;
    width: max-content;
    z-index: 41;
    padding: 5px;
    border-radius: 11px;
    background: #121722;
    border: 1px solid #2b354c;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06), 0 16px 36px rgba(0, 0, 0, 0.55);
    display: grid;
    gap: 2px;
    max-height: 260px;
    overflow-y: auto;
  }
  .sel-menu.left {
    left: 0;
    right: auto;
  }
  .sel-opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
    padding: 7px 10px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: #c8d0e0;
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    transition: background 100ms ease, color 100ms ease;
  }
  .sel-opt:hover {
    background: rgba(255, 255, 255, 0.05);
    color: var(--text);
  }
  .sel-opt.active {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }
  .opt-main {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .opt-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .opt-sub {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }
  .opt-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent);
    flex-shrink: 0;
  }
</style>
