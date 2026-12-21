<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ask, open, save } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import Bench from "$lib/Bench.svelte";
  import Select from "$lib/Select.svelte";
  import { ACCENT_PRESETS, theme } from "$lib/theme.svelte";

  type Wheel = { devnode: string; id: string; name: string; model: string; max_range: number; simulated?: boolean };
  type SysfsCaps = {
    mode: boolean; range: boolean; combine_pedals: boolean; gain: boolean; autocenter: boolean;
    spring_level: boolean; damper_level: boolean; friction_level: boolean; ffb_leds: boolean;
    peak_ffb_level: boolean;
  };
  type Caps = { gain: boolean; autocenter: boolean; sysfs: SysfsCaps };
  type Settings = {
    mode: string | null; range: number | null; combine_pedals: number | null;
    spring_level: number | null; damper_level: number | null; friction_level: number | null;
    ffb_leds: number | null; ffb_overlay: boolean | null; range_overlay: string | null;
    use_buttons: boolean | null;
  };
  type Mode = { id: string; name: string; selected: boolean };
  type Status = {
    selected: Wheel | null;
    caps: Caps | null;
    gain: number;
    autocenter: number;
    center_wheel: boolean;
    profiles: string[];
    profile: string | null;
    dirty: boolean;
    unsupported: string[];
    error: string | null;
    settings: Settings;
    modes: Mode[];
    permission_problems: string[];
    buttons: { toggle: number[]; actions: (number | null)[] };
    button_setup: number | null;
    grabbed: boolean;
  };
  type Input = {
    steering: number;
    throttle: number;
    brake: number;
    clutch: number;
    hat_x: number;
    hat_y: number;
    buttons: number;
  };

  const RELEASED: Input = {
    steering: 32768, throttle: 255, brake: 255, clutch: 255, hat_x: 0, hat_y: 0, buttons: 0,
  };
  const TAURI = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

  const SETTING_NAMES: Record<string, string> = {
    mode: "modo de compatibilidade",
    range: "ângulo de giro",
    combine_pedals: "combinar pedais",
    spring_level: "nível de mola",
    damper_level: "nível de amortecimento",
    friction_level: "nível de atrito",
    ffb_leds: "LEDs de FFB",
    center_wheel: "centralizar volante",
    autocenter: "autocentragem",
    ff_gain: "ganho",
  };

  const SETUP_PROMPTS = [
    "Segure no volante o botão (ou os botões juntos) que liga o modo de botões, e solte",
    "Aperte o botão para 270°",
    "Aperte o botão para 360°",
    "Aperte o botão para 540°",
    "Aperte o botão para 900°",
    "Aperte o botão para +10°",
    "Aperte o botão para −10°",
    "Aperte o botão para +90°",
    "Aperte o botão para −90°",
  ];
  const PEDAL_OPTIONS = [
    { value: 0, label: "Separados" },
    { value: 1, label: "Acelerador + freio" },
    { value: 2, label: "Acelerador + embreagem" },
  ];
  const RANGE_OVERLAY_OPTIONS = [
    { value: "never", label: "Nunca" },
    { value: "always", label: "Sempre" },
    { value: "auto", label: "Só no modo de botões" },
  ];
  const buttonName = (b: number) => (b >= 100 ? ["D-pad ←", "D-pad →", "D-pad ↑", "D-pad ↓"][b - 100] : `B${b}`);

  let wheels = $state<Wheel[]>([]);
  let status = $state<Status | null>(null);
  let tab = $state<"wheel" | "bench">("wheel");
  let input = $state<Input>({ ...RELEASED });
  let error = $state("");
  let seenButtons = $state(12);
  let menuOpen = $state(false);
  let optionsOpen = $state(false);
  let naming = $state<null | "new" | "rename">(null);
  let nameDraft = $state("");

  // Brake peak hold
  let brakePeak = $state(0);
  let brakePeakTs = 0;

  let selected = $derived(status?.selected ?? null);
  let maxRange = $derived(selected?.max_range ?? 900);
  let range = $derived(status?.settings?.range ?? maxRange);
  let steerNorm = $derived(Math.max(-1, Math.min(1, (input.steering - 32768) / 32768)));
  let angle = $derived(steerNorm * (range / 2));
  let pedal = (v: number) => Math.round(((255 - v) / 255) * 100);
  let pressed = (i: number) => (input.buttons & (1 << i)) !== 0;

  let brakePct = $derived(pedal(input.brake));
  let mappedButtons = $derived.by(() => {
    const s = new Set<number>();
    if (!status?.buttons) return s;
    for (const b of status.buttons.toggle) if (b < 100) s.add(b);
    for (const b of status.buttons.actions) if (b !== null && b < 100) s.add(b);
    return s;
  });

  // Arc math for the steering dial (0° = top / 12 o'clock, ±135° = full physical range).
  function arcPath(r: number, startDeg: number, endDeg: number): string {
    const toRad = (d: number) => ((d - 90) * Math.PI) / 180;
    const x1 = r * Math.cos(toRad(startDeg));
    const y1 = r * Math.sin(toRad(startDeg));
    const x2 = r * Math.cos(toRad(endDeg));
    const y2 = r * Math.sin(toRad(endDeg));
    const large = Math.abs(endDeg - startDeg) > 180 ? 1 : 0;
    const sweep = endDeg >= startDeg ? 1 : 0;
    return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${large} ${sweep} ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  }

  let activeSpan = $derived(Math.max(20, (Math.min(range, maxRange) / Math.max(1, maxRange)) * 135));
  let trailEnd = $derived(steerNorm * activeSpan);
  let outerArc = $derived(arcPath(106, -135, 135));
  let rangeArc = $derived(arcPath(106, -activeSpan, activeSpan));
  let trailArc = $derived(Math.abs(trailEnd) < 0.8 ? "" : arcPath(106, Math.min(0, trailEnd), Math.max(0, trailEnd)));

  let wheelOptions = $derived(
    wheels.map((w) => ({ value: w.devnode, label: w.name, sub: w.id })),
  );
  let modeOptions = $derived(
    (status?.modes ?? []).map((m) => ({ value: m.id, label: m.name })),
  );

  $effect(() => {
    const highest = 31 - Math.clz32(input.buttons);
    if (highest + 1 > seenButtons) seenButtons = Math.ceil((highest + 1) / 4) * 4;
  });

  $effect(() => {
    const now = performance.now();
    if (brakePct >= brakePeak) {
      brakePeak = brakePct;
      brakePeakTs = now;
    }
  });

  // Outside Tauri (plain `pnpm dev` in a browser) show a simulated wheel,
  // so the UI can be worked on without hardware.
  function demo() {
    const w: Wheel = {
      devnode: "/dev/input/event14", id: "046d:c24f",
      name: "Logitech G29 Driving Force",
      model: "Logitech G29 Driving Force Racing Wheel", max_range: 900,
    };
    wheels = [w];
    const all = {
      mode: true, range: true, combine_pedals: true, gain: true, autocenter: true, spring_level: true,
      damper_level: true, friction_level: true, ffb_leds: true, peak_ffb_level: true,
    };
    status = {
      selected: w, caps: { gain: true, autocenter: true, sysfs: all }, gain: 92, autocenter: 0,
      center_wheel: false, profiles: ["Assetto Corsa", "DiRT Rally 2.0", "WRC 8"],
      profile: "DiRT Rally 2.0", dirty: false, unsupported: [], error: null,
      settings: {
        mode: "G29", range: 540, combine_pedals: 0, spring_level: 20, damper_level: 35, friction_level: 25,
        ffb_leds: 1, ffb_overlay: false, range_overlay: "auto", use_buttons: true,
      },
      modes: [
        { id: "DF-EX", name: "Driving Force / Formula EX", selected: false },
        { id: "DFP", name: "Driving Force Pro", selected: false },
        { id: "G25", name: "G25 Racing Wheel", selected: false },
        { id: "DFGT", name: "Driving Force GT", selected: false },
        { id: "G27", name: "G27 Racing Wheel", selected: false },
        { id: "G29", name: "G29 Racing Wheel", selected: true },
      ],
      permission_problems: [],
      buttons: { toggle: [4, 5], actions: [0, 1, 2, 3, 100, 101, 102, 103] },
      button_setup: null, grabbed: false,
    };
    const t0 = performance.now();
    const id = setInterval(() => {
      const t = (performance.now() - t0) / 1000;
      const wave = (f: number, p = 0) => (Math.sin(t * f + p) + 1) / 2;
      input = {
        steering: Math.round(32768 + Math.sin(t * 0.9) * 26000),
        throttle: Math.round(255 - wave(1.3) * 255),
        brake: Math.round(255 - Math.pow(Math.max(0, Math.sin(t * 0.8 + 1.8)), 1.4) * 225),
        clutch: Math.round(255 - Math.pow(Math.max(0, Math.sin(t * 0.45 - 1)), 6) * 210),
        hat_x: [0, 1, 0, -1, 0][Math.floor(t * 1.4) % 5],
        hat_y: [0, 0, -1, 0, 1][Math.floor(t * 1.4) % 5],
        buttons:
          (Math.floor(t * 2) % 8 === 0 ? 1 : 0) |
          (Math.floor(t) % 5 === 0 ? 1 << 3 : 0) |
          (Math.floor(t * 1.3) % 6 === 0 ? 1 << 5 : 0),
      };
    }, 33);
    return () => clearInterval(id);
  }

  onMount(() => {
    // Smooth brake peak hold decay timer.
    const decay = setInterval(() => {
      if (brakePeak > brakePct && performance.now() - brakePeakTs > 1200) {
        brakePeak = Math.max(brakePct, brakePeak - 1.5);
      }
    }, 40);

    if (!TAURI) {
      const stopDemo = demo();
      return () => {
        clearInterval(decay);
        stopDemo();
      };
    }

    const offs = [
      listen<Wheel[]>("wheels", (e) => (wheels = e.payload)),
      listen<Status>("status", (e) => {
        status = e.payload;
        if (!e.payload.selected) {
          input = { ...RELEASED };
          brakePeak = 0;
        }
      }),
      listen<Input>("input", (e) => (input = e.payload)),
    ];
    invoke<Wheel[]>("get_wheels").then((w) => (wheels = w));
    invoke<Status>("get_status").then((s) => (status = s));
    return () => {
      clearInterval(decay);
      offs.forEach((p) => p.then((off) => off()));
    };
  });

  async function run(cmd: string, args: Record<string, unknown> = {}): Promise<boolean> {
    if (!TAURI) return true;
    try {
      status = await invoke<Status>(cmd, args);
      error = "";
      return true;
    } catch (e) {
      error = String(e);
      return false;
    }
  }

  function choose(devnode: string) {
    run("select_wheel", { devnode });
  }

  function setLevel(cmd: "set_ff_gain" | "set_autocenter", value: number) {
    if (!status) return;
    if (cmd === "set_ff_gain") status.gain = value;
    else status.autocenter = value;
    run(cmd, { value });
  }

  function set(key: keyof Settings, value: number | string | boolean) {
    if (!status) return;
    status.settings = { ...status.settings, [key]: typeof value === "boolean" && key === "ffb_leds" ? +value : value };
    run("set_setting", { key, value });
  }

  function setCenterWheel(value: boolean) {
    if (status) status.center_wheel = value;
    run("set_center_wheel", { value });
  }

  async function pickProfile(name: string) {
    if (!status) return;
    if (name === (status.profile ?? "")) return;
    if (status.dirty && status.profile) {
      const discard = await ask(`As alterações em "${status.profile}" não foram salvas. Trocar mesmo assim?`, {
        title: "Cascavel", kind: "warning", okLabel: "Trocar", cancelLabel: "Cancelar",
      });
      if (!discard) return;
    }
    if (name === "") run("clear_profile");
    else run("load_profile", { name });
  }

  function startNaming(kind: "new" | "rename") {
    menuOpen = false;
    naming = kind;
    nameDraft = kind === "rename" ? (status?.profile ?? "") : "";
  }

  async function confirmName() {
    const name = nameDraft.trim();
    if (!name || !status) return;
    if (naming === "rename" && status.profile) {
      if (name !== status.profile && (await run("rename_profile", { from: status.profile, to: name }))) naming = null;
      else if (name === status.profile) naming = null;
      return;
    }
    let overwrite = false;
    if (status.profiles.includes(name)) {
      overwrite = await ask(`Já existe um perfil "${name}". Substituir?`, {
        title: "Cascavel", kind: "warning", okLabel: "Substituir", cancelLabel: "Cancelar",
      });
      if (!overwrite) return;
    }
    if (await run("save_profile", { name, overwrite })) naming = null;
  }

  async function deleteProfile() {
    menuOpen = false;
    const name = status?.profile;
    if (!name) return;
    const yes = await ask(`Apagar o perfil "${name}"? Isso não pode ser desfeito.`, {
      title: "Cascavel", kind: "warning", okLabel: "Apagar", cancelLabel: "Cancelar",
    });
    if (yes) run("delete_profile", { name });
  }

  async function importProfile() {
    menuOpen = false;
    const path = await open({ filters: [{ name: "Perfil (Cascavel ou Oversteer)", extensions: ["ini"] }] });
    if (typeof path === "string") run("import_profile", { path });
  }

  async function exportProfile() {
    menuOpen = false;
    const name = status?.profile;
    if (!name) return;
    const path = await save({
      defaultPath: `${name}.ini`,
      filters: [{ name: "Perfil (Cascavel ou Oversteer)", extensions: ["ini"] }],
    });
    if (!path) return;
    try {
      await invoke("export_profile", { name, path });
      error = "";
    } catch (e) {
      error = String(e);
    }
  }

  function closePopoversOnEsc(e: KeyboardEvent) {
    if (e.key === "Escape") {
      menuOpen = false;
      optionsOpen = false;
    }
  }
</script>

<svelte:window onkeydown={closePopoversOnEsc} />

<div class="app">
  <header>
    <div class="brand">
      <svg viewBox="0 0 24 24" class="logo" aria-hidden="true">
        <circle cx="12" cy="12" r="9.2" fill="none" stroke="currentColor" stroke-width="2" />
        <path d="M4.2 10.6h5M14.8 10.6h5M12 14.5V21" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
        <polygon points="12,5 14.3,9 9.7,9" fill="currentColor" />
      </svg>
      <span class="brand-name">CASCAVEL</span>
    </div>

    <nav class="tabs" aria-label="Seções">
      <button type="button" class:on={tab === "wheel"} onclick={() => (tab = "wheel")}>Volante</button>
      <button type="button" class:on={tab === "bench"} onclick={() => (tab = "bench")}>Testes de FFB</button>
    </nav>

    <div class="header-right">
      {#if wheels.length > 0}
        <div class="device-pill">
          <span class="dot ok" aria-hidden="true"></span>
          {#if wheels.length > 1}
            <div class="device-select">
              <Select
                compact
                value={selected?.devnode ?? ""}
                options={wheelOptions}
                ariaLabel="Selecionar volante"
                onchange={(v) => choose(String(v))}
              />
            </div>
          {:else}
            <span class="device-name" title={selected?.model}>{selected?.name}</span>
            <span class="device-id mono">{selected?.id}</span>
          {/if}
        </div>
      {:else}
        <div class="device-pill offline">
          <span class="dot" aria-hidden="true"></span>
          <span class="muted">Nenhum volante conectado</span>
        </div>
      {/if}

      <div class="options-wrap">
        <button
          type="button"
          class="ghost icon-btn"
          class:active={optionsOpen}
          aria-label="Opções"
          aria-expanded={optionsOpen}
          title="Opções"
          onclick={() => (optionsOpen = !optionsOpen)}
        >
          <svg viewBox="0 0 24 24" class="gear" aria-hidden="true">
            <path
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
              d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z"
            />
            <path
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
              d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.09a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.09a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z"
            />
          </svg>
        </button>

        {#if optionsOpen}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="menu-backdrop" onclick={() => (optionsOpen = false)}></div>
          <div class="popover options-menu" role="dialog" aria-label="Opções">
            <div class="pop-head">OPÇÕES</div>
            <div class="pop-section">
              <div class="pop-label">Cor de destaque</div>
              <div class="accent-list">
                {#each ACCENT_PRESETS as preset (preset.id)}
                  <button
                    type="button"
                    class="accent-item"
                    class:active={theme.accent === preset.id}
                    onclick={() => theme.setAccent(preset.id)}
                  >
                    <span class="swatch" style="background: {preset.color}; box-shadow: 0 0 10px {preset.glow}"></span>
                    <span class="accent-label">
                      {preset.label}
                      {#if preset.isDefault}<small class="def-tag">padrão</small>{/if}
                    </span>
                    {#if theme.accent === preset.id}
                      <span class="check" aria-hidden="true">✓</span>
                    {/if}
                  </button>
                {/each}
              </div>
            </div>
          </div>
        {/if}
      </div>
    </div>
  </header>

  {#if error || status?.error}
    <div class="banner">{error || status?.error}</div>
  {/if}

  {#if tab === "bench"}
    <Bench
      wheelName={selected?.name ?? null}
      canRun={!!selected && !!status?.caps?.autocenter}
      tauri={TAURI}
    />
  {:else}
    {#if selected && status}
      {#if status.unsupported.length > 0}
        <div class="note">
          Este perfil tem ajustes que este volante não suporta e foram ignorados:
          {status.unsupported.map((k) => SETTING_NAMES[k] ?? k).join(", ")}.
        </div>
      {/if}
      {#if status.permission_problems.length > 0}
        <div class="note">
          Sem permissão para mudar os ajustes do driver ({status.permission_problems.join(", ")}). Instale as regras
          udev que vêm com o Cascavel e reconecte o volante:
          <code>sudo cp data/udev/*.rules /etc/udev/rules.d/ &amp;&amp; sudo udevadm control --reload &amp;&amp; sudo udevadm trigger</code>
        </div>
      {/if}
    {/if}

    {#if !selected}
      <section class="empty">
        <div class="empty-ring">
          <svg viewBox="0 0 120 120" class="empty-wheel" aria-hidden="true">
            <circle cx="60" cy="60" r="46" />
            <circle cx="60" cy="60" r="12" />
            <path d="M16 54h32M72 54h32M60 72v34" />
            <rect x="57" y="9" width="6" height="12" rx="3" class="empty-marker" />
          </svg>
        </div>
        <h2>Conecte um volante</h2>
        <p class="muted">Ele aparece aqui automaticamente assim que for detectado via USB.</p>
      </section>
    {:else if status}
      <main>
        <!-- ==================== COL 1: SIDEBAR (PERFIS & HARDWARE) ==================== -->
        <aside class="col sidebar">
          <section class="card profiles-card">
            <div class="card-head tight">
              <h2>PERFIS</h2>
              <div class="head-actions">
                <button type="button" class="link-btn" onclick={() => startNaming("new")}>+ Novo</button>
                <div class="menu-wrap">
                  <button
                    type="button"
                    class="ghost icon-sm"
                    aria-label="Mais ações de perfil"
                    onclick={() => (menuOpen = !menuOpen)}
                  >⋯</button>
                  {#if menuOpen}
                    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                    <div class="menu-backdrop" onclick={() => (menuOpen = false)}></div>
                    <div class="popover menu" role="menu">
                      <button type="button" role="menuitem" onclick={() => startNaming("new")}>Novo perfil…</button>
                      <button type="button" role="menuitem" disabled={!status.profile} onclick={() => startNaming("rename")}>Renomear…</button>
                      <button type="button" role="menuitem" onclick={importProfile}>Importar…</button>
                      <button type="button" role="menuitem" disabled={!status.profile} onclick={exportProfile}>Exportar…</button>
                      <hr />
                      <button type="button" role="menuitem" class="danger" disabled={!status.profile} onclick={deleteProfile}>Apagar</button>
                    </div>
                  {/if}
                </div>
              </div>
            </div>

            {#if naming}
              <form class="naming" onsubmit={(e) => { e.preventDefault(); confirmName(); }}>
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  class="name-input"
                  bind:value={nameDraft}
                  placeholder={naming === "new" ? "Nome do novo perfil" : "Novo nome"}
                  autofocus
                  onkeydown={(e) => e.key === "Escape" && (naming = null)}
                />
                <div class="naming-btns">
                  <button type="submit" class="primary" disabled={!nameDraft.trim()}>
                    {naming === "new" ? "Criar" : "Renomear"}
                  </button>
                  <button type="button" class="ghost" onclick={() => (naming = null)}>Cancelar</button>
                </div>
              </form>
            {/if}

            <div class="profile-list" role="listbox" aria-label="Perfis salvos">
              <button
                type="button"
                class="profile-item"
                class:active={!status.profile}
                onclick={() => pickProfile("")}
              >
                <span class="p-dot"></span>
                <span class="p-name">Sem perfil</span>
              </button>
              {#each status.profiles as p (p)}
                {@const active = status.profile === p}
                <button
                  type="button"
                  class="profile-item"
                  class:active
                  onclick={() => pickProfile(p)}
                >
                  <span class="p-dot"></span>
                  <span class="p-name">{p}</span>
                  {#if active && status.dirty}
                    <span class="dirty-tag">editado</span>
                  {/if}
                </button>
              {/each}
            </div>

            <div class="profile-footer">
              {#if status.profile}
                <button
                  type="button"
                  class="primary full"
                  disabled={!status.dirty}
                  onclick={() => run("save_profile", { name: null, overwrite: false })}
                >
                  {status.dirty ? "Salvar alterações" : "Salvo"}
                </button>
              {:else}
                <button type="button" class="primary full" onclick={() => startNaming("new")}>
                  Salvar como perfil
                </button>
              {/if}
            </div>
          </section>

          <section class="card hw-card">
            <div class="card-head tight">
              <h2>HARDWARE</h2>
              {#if selected.simulated}
                <span class="tag sim" title="Ajustes gravados em arquivos falsos; o volante não muda">simulado</span>
              {/if}
            </div>
            <div class="hw-rows">
              <div class="hw-row">
                <span class="muted">Modelo</span>
                <span class="hw-val" title={selected.model}>{selected.model}</span>
              </div>
              <div class="hw-row">
                <span class="muted">ID USB</span>
                <span class="mono">{selected.id}</span>
              </div>
              <div class="hw-row">
                <span class="muted">Giro físico</span>
                <span class="mono">{maxRange}°</span>
              </div>
              <div class="hw-row">
                <span class="muted">Porta</span>
                <span class="mono hw-val" title={selected.devnode}>{selected.devnode}</span>
              </div>
            </div>
          </section>
        </aside>

        <!-- ==================== COL 2: TELEMETRIA AO VIVO & DRIVER ==================== -->
        <div class="col">
          <section class="card live">
            <div class="card-head">
              <h2>TELEMETRIA AO VIVO</h2>
              <span class="tag mono">{range}° / {maxRange}°</span>
            </div>

            <div class="live-grid">
              <div class="wheel-box">
                <svg viewBox="-130 -130 260 260" class="wheel" aria-label="Posição do volante">
                  <defs>
                    <radialGradient id="wheelGlow" cx="50%" cy="50%" r="50%">
                      <stop offset="0%" stop-color="var(--accent)" stop-opacity="0.20" />
                      <stop offset="68%" stop-color="var(--accent)" stop-opacity="0.03" />
                      <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
                    </radialGradient>
                    <linearGradient id="rimGrad" x1="0" y1="-82" x2="0" y2="82" gradientUnits="userSpaceOnUse">
                      <stop offset="0%" stop-color="#3a4358" />
                      <stop offset="48%" stop-color="#1e2432" />
                      <stop offset="100%" stop-color="#10131b" />
                    </linearGradient>
                  </defs>
                  <circle r="118" fill="url(#wheelGlow)" />
                  <path class="arc-outer" d={outerArc} />
                  <path class="arc-range" d={rangeArc} />
                  {#if trailArc}
                    <path class="arc-trail" d={trailArc} />
                  {/if}
                  <line class="soft-lock" x1="0" y1="-114" x2="0" y2="-98" style="transform: rotate({-activeSpan}deg)" />
                  <line class="soft-lock" x1="0" y1="-114" x2="0" y2="-98" style="transform: rotate({activeSpan}deg)" />
                  <text class="arc-lbl" x="-82" y="96" text-anchor="middle">−{Math.round(maxRange / 2)}°</text>
                  <text class="arc-lbl" x="82" y="96" text-anchor="middle">+{Math.round(maxRange / 2)}°</text>

                  <g class="wheel-rot" style="transform: rotate({angle}deg)">
                    <circle r="74" class="rim" />
                    <circle r="83" class="rim-edge" />
                    <path class="grip" d="M -71 -24 A 74 74 0 0 0 -71 24" />
                    <path class="grip" d="M 71 -24 A 74 74 0 0 1 71 24" />
                    <path class="spoke" d="M -66 -8 L -20 -12 L -20 12 L -66 12 Z" />
                    <path class="spoke" d="M 66 -8 L 20 -12 L 20 12 L 66 12 Z" />
                    <path class="spoke" d="M -14 18 L 14 18 L 11 66 L -11 66 Z" />
                    <circle r="24" class="hub" />
                    <circle r="15" class="hub-ring" />
                    <polygon points="0,-9 6,-3 0,9 -6,-3" class="hub-mark" />
                    <rect x="-4" y="-84" width="8" height="17" rx="3" class="marker" />
                  </g>
                </svg>
                <div class="readout">
                  <span class="big mono">{angle >= 0 ? "+" : ""}{angle.toFixed(0)}°</span>
                  <span class="raw mono">RAW {input.steering}</span>
                </div>
              </div>

              <div class="pedals">
                {#each [
                  ["EMB", "Embreagem", input.clutch, "clutch"],
                  ["FRE", "Freio", input.brake, "brake"],
                  ["ACE", "Acelerador", input.throttle, "throttle"],
                ] as [short, full, v, kind] (kind)}
                  {@const p = pedal(v as number)}
                  <div class="pedal" title={full as string}>
                    <span class="pct mono">{p}%</span>
                    <div class="bar">
                      <div class="tick t25"></div>
                      <div class="tick t50"></div>
                      <div class="tick t75"></div>
                      <div class="fill {kind}" style="height: {p}%"></div>
                      {#if kind === "brake"}
                        <div class="peak-hold" style="bottom: calc({Math.min(98, brakePeak)}% - 1px)"></div>
                      {/if}
                    </div>
                    <span class="label">{short}</span>
                  </div>
                {/each}
              </div>
            </div>

            <div class="controls-row">
              <div class="hat" aria-label="Direcional">
                <span class="hat-arm h"></span>
                <span class="hat-arm v"></span>
                <div class="hat-dot" style="transform: translate({input.hat_x * 14}px, {input.hat_y * 14}px)"></div>
              </div>
              <div class="buttons">
                {#each Array(seenButtons) as _, i (i)}
                  <span
                    class="btn mono"
                    class:on={pressed(i)}
                    class:mapped={mappedButtons.has(i)}
                    title={mappedButtons.has(i) ? `B${i} (mapeado)` : `Botão ${i}`}
                  >B{i}</span>
                {/each}
              </div>
            </div>
          </section>

          {#if status.caps && (status.caps.sysfs.range || status.modes.length > 0 || status.caps.sysfs.combine_pedals)}
            {@const sc = status.caps.sysfs}
            {@const st = status.settings}
            <section class="card driver">
              <div class="card-head">
                <h2>VOLANTE &amp; DRIVER</h2>
                {#if sc.range && st.range !== null}
                  <span class="value mono">{st.range}°</span>
                {/if}
              </div>

              {#if sc.range && st.range !== null}
                <label class="slider">
                  <div class="slider-head">
                    <span>Ângulo de giro (soft-lock)</span>
                    <span class="muted mono">{st.range}° / {maxRange}°</span>
                  </div>
                  <input
                    type="range" min="40" max={maxRange} step="10" value={st.range}
                    style="--p: {((st.range - 40) / Math.max(1, maxRange - 40)) * 100}%"
                    oninput={(e) => set("range", +(e.currentTarget as HTMLInputElement).value)}
                  />
                  <div class="presets">
                    {#each [180, 270, 360, 540, 900, 1080].filter((r) => r <= maxRange) as r (r)}
                      <button
                        type="button"
                        class="mono"
                        class:on={st.range === r}
                        onclick={(e) => { e.preventDefault(); set("range", r); }}
                      >{r}°</button>
                    {/each}
                  </div>
                </label>
              {/if}

              {#if status.modes.length > 0 || (sc.combine_pedals && st.combine_pedals !== null)}
                <div class="fields-grid">
                  {#if status.modes.length > 0}
                    <div class="field">
                      <span class="field-lbl">Modo de compatibilidade</span>
                      <Select
                        value={st.mode ?? ""}
                        options={modeOptions}
                        ariaLabel="Modo de compatibilidade"
                        onchange={(v) => set("mode", String(v))}
                      />
                      <p class="hint">Trocar o modo reconecta o volante (leva alguns segundos).</p>
                    </div>
                  {/if}
                  {#if sc.combine_pedals && st.combine_pedals !== null}
                    <div class="field">
                      <span class="field-lbl">Pedais</span>
                      <Select
                        value={st.combine_pedals}
                        options={PEDAL_OPTIONS}
                        ariaLabel="Combinar pedais"
                        onchange={(v) => set("combine_pedals", Number(v))}
                      />
                    </div>
                  {/if}
                </div>
              {/if}
            </section>
          {/if}
        </div>

        <!-- ==================== COL 3: FORCE FEEDBACK & EXTRAS ==================== -->
        <div class="col">
          <section class="card ff">
            <div class="card-head">
              <h2>FORCE FEEDBACK</h2>
            </div>

            {#if status.caps && (status.caps.gain || status.caps.autocenter)}
              <label class="slider" class:disabled={!status.caps.gain}>
                <div class="slider-head">
                  <span>Ganho global</span>
                  <span class="value mono">{status.gain}%</span>
                </div>
                <input
                  type="range" min="0" max="100" step="1"
                  value={status.gain}
                  disabled={!status.caps.gain}
                  style="--p: {status.gain}%"
                  oninput={(e) => setLevel("set_ff_gain", +(e.currentTarget as HTMLInputElement).value)}
                />
                <p class="hint">Intensidade de todos os efeitos que os jogos enviam.</p>
              </label>

              <label class="slider" class:disabled={!status.caps.autocenter}>
                <div class="slider-head">
                  <span>Autocentragem</span>
                  <span class="value mono">{status.autocenter}%</span>
                </div>
                <input
                  type="range" min="0" max="100" step="1"
                  value={status.autocenter}
                  disabled={!status.caps.autocenter}
                  style="--p: {status.autocenter}%"
                  oninput={(e) => setLevel("set_autocenter", +(e.currentTarget as HTMLInputElement).value)}
                />
                <p class="hint">Mola que puxa o volante para o centro. Muitos jogos preferem 0%.</p>
              </label>

              <label class="toggle" class:disabled={!status.caps.autocenter}>
                <div>
                  <span>Centralizar ao aplicar</span>
                  <p class="hint">Puxa para o centro ao conectar ou carregar o perfil.</p>
                </div>
                <input
                  type="checkbox"
                  checked={status.center_wheel}
                  disabled={!status.caps.autocenter}
                  onchange={(e) => setCenterWheel((e.currentTarget as HTMLInputElement).checked)}
                />
              </label>
            {:else}
              <p class="muted empty-ff">Este volante não oferece ajustes de force feedback.</p>
            {/if}

            {#if status.caps}
              {@const effs = (
                [
                  ["spring_level", "Mola", "Efeito de mola que os jogos pedem."],
                  ["damper_level", "Amort.", "Efeito de amortecimento que os jogos pedem."],
                  ["friction_level", "Atrito", "Efeito de atrito que os jogos pedem."],
                ] as const
              ).filter(([k]) => status!.caps!.sysfs[k] && status!.settings[k] !== null)}
              {#if effs.length > 0}
                <div class="effects-grid" style="--eff-cols: {effs.length}">
                  {#each effs as [key, label, hint] (key)}
                    {@const v = status.settings[key] ?? 0}
                    <label class="eff-box" title={hint}>
                      <span class="eff-label">{label}</span>
                      <span class="eff-val mono">{v}%</span>
                      <input
                        type="range" min="0" max="100" step="1" value={v} style="--p: {v}%"
                        oninput={(e) => set(key, +(e.currentTarget as HTMLInputElement).value)}
                      />
                    </label>
                  {/each}
                </div>
              {/if}

              {#if status.caps.sysfs.ffb_leds && status.settings.ffb_leds !== null}
                <label class="toggle last">
                  <div>
                    <span>LEDs mostram o FFB</span>
                    <p class="hint">Os LEDs de giro acendem com a força, como um medidor.</p>
                  </div>
                  <input
                    type="checkbox" checked={!!status.settings.ffb_leds}
                    onchange={(e) => set("ffb_leds", (e.currentTarget as HTMLInputElement).checked)}
                  />
                </label>
              {/if}
            {/if}
          </section>

          {#if status.caps?.sysfs.range || status.caps?.sysfs.peak_ffb_level}
            {@const st = status.settings}
            <section class="card extras">
              <div class="card-head">
                <h2>NA TELA &amp; BOTÕES</h2>
              </div>

              {#if status.caps.sysfs.range}
                <div class="field inline">
                  <span class="field-lbl">Mostrar ângulo na tela</span>
                  <div class="inline-sel">
                    <Select
                      compact
                      value={st.range_overlay ?? "never"}
                      options={RANGE_OVERLAY_OPTIONS}
                      ariaLabel="Mostrar ângulo na tela"
                      onchange={(v) => set("range_overlay", String(v))}
                    />
                  </div>
                </div>
              {/if}

              {#if status.caps.sysfs.peak_ffb_level}
                <label class="toggle">
                  <div>
                    <span>Medidor de FFB na tela</span>
                    <p class="hint">Barra de RPM sobre o jogo; indica saturação (clipping).</p>
                  </div>
                  <input
                    type="checkbox" checked={!!st.ffb_overlay}
                    onchange={(e) => set("ffb_overlay", (e.currentTarget as HTMLInputElement).checked)}
                  />
                </label>
              {/if}

              {#if status.caps.sysfs.range}
                <label class="toggle">
                  <div>
                    <span>Mudar ângulo pelos botões</span>
                    <p class="hint">
                      A combinação liga o modo de botões para ajustar o ângulo sem sair do jogo.
                    </p>
                  </div>
                  <input
                    type="checkbox" checked={!!st.use_buttons}
                    onchange={(e) => set("use_buttons", (e.currentTarget as HTMLInputElement).checked)}
                  />
                </label>

                {#if status.button_setup !== null}
                  <div class="setup">
                    <span class="step mono">{status.button_setup + 1}/9</span>
                    <span>{SETUP_PROMPTS[status.button_setup]}</span>
                    <button type="button" class="ghost" onclick={() => run("button_setup", { start: false })}>Cancelar</button>
                  </div>
                {:else}
                  <div class="button-map">
                    {#if status.buttons.toggle.length > 0}
                      <span class="muted map-text">
                        Alternar: <strong class="map-combo">{status.buttons.toggle.map(buttonName).join(" + ")}</strong>
                        {#if status.grabbed}<span class="grab">· ativo</span>{/if}
                      </span>
                    {:else}
                      <span class="muted">Nenhum botão configurado.</span>
                    {/if}
                    <button type="button" onclick={() => run("button_setup", { start: true })}>Configurar…</button>
                  </div>
                {/if}
              {/if}
            </section>
          {/if}
        </div>
      </main>
    {/if}
  {/if}
</div>

<style>
  .app {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    background:
      radial-gradient(760px 340px at 50% 0%, var(--accent-soft), transparent 72%),
      var(--bg);
  }
  .mono {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    font-variant-numeric: tabular-nums;
  }
  .muted {
    color: var(--muted);
  }

  /* ==================== HEADER ==================== */
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 12px 20px;
    border-bottom: 1px solid #1e2637;
    background: rgba(11, 14, 21, 0.85);
    flex-wrap: wrap;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .logo {
    width: 24px;
    height: 24px;
    color: var(--accent);
    filter: drop-shadow(0 0 8px var(--accent-glow));
  }
  .brand-name {
    font-size: 14px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: var(--text);
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 3px;
    border-radius: 11px;
    background: var(--well);
    border: 1px solid #222a3c;
  }
  .tabs button {
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--muted);
    background: none;
    border: 0;
    padding: 6px 14px;
    border-radius: 8px;
    cursor: pointer;
    transition: color 120ms ease, background 120ms ease;
  }
  .tabs button:hover:not(.on) {
    color: var(--text);
  }
  .tabs button.on {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
    box-shadow: 0 0 14px var(--accent-glow);
  }
  .header-right {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .device-pill {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 5px 12px;
    border-radius: 11px;
    background: #111520;
    border: 1px solid var(--line);
    font-size: 12.5px;
    max-width: 310px;
  }
  .device-pill.offline {
    background: #0d1017;
    border-color: #1f2636;
  }
  .device-select {
    min-width: 170px;
    max-width: 260px;
  }
  .device-name {
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .device-id {
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: #485266;
    flex-shrink: 0;
  }
  .dot.ok {
    background: var(--throttle);
    box-shadow: 0 0 9px var(--throttle);
  }

  /* ==================== OPTIONS MENU ==================== */
  .options-wrap,
  .menu-wrap {
    position: relative;
  }
  .icon-btn {
    width: 34px;
    height: 34px;
    padding: 0;
    display: grid;
    place-items: center;
    border-radius: 10px;
  }
  .icon-btn.active {
    border-color: var(--accent-border);
    color: var(--accent);
    background: var(--accent-soft);
  }
  .gear {
    width: 17px;
    height: 17px;
  }
  .menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 30;
  }
  .popover {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    z-index: 31;
    border-radius: 12px;
    background: #121722;
    border: 1px solid #2b354c;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.07), 0 16px 38px rgba(0, 0, 0, 0.6);
  }
  .options-menu {
    width: 230px;
    padding: 10px;
  }
  .pop-head {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: var(--muted);
    padding: 2px 6px 8px;
    border-bottom: 1px solid #1f2738;
  }
  .pop-section {
    padding-top: 8px;
  }
  .pop-label {
    font-size: 11.5px;
    color: #b4bdd0;
    padding: 0 6px 6px;
  }
  .accent-list {
    display: grid;
    gap: 3px;
  }
  .accent-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 8px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: #cfd6e6;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }
  .accent-item:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .accent-item.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text);
    font-weight: 600;
  }
  .swatch {
    width: 12px;
    height: 12px;
    border-radius: 999px;
    flex-shrink: 0;
  }
  .accent-label {
    flex: 1;
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .def-tag {
    font-size: 10px;
    color: var(--muted);
    font-weight: 400;
  }
  .check {
    color: var(--accent);
    font-weight: 700;
    font-size: 12px;
  }

  /* ==================== BANNERS & EMPTY ==================== */
  .banner {
    margin: 12px 20px 0;
    padding: 10px 14px;
    border-radius: 10px;
    background: rgba(127, 29, 29, 0.35);
    border: 1px solid rgba(248, 113, 113, 0.38);
    color: #fecaca;
    font-size: 12.5px;
  }
  .note {
    margin: 12px 20px 0;
    padding: 9px 14px;
    border-radius: 10px;
    font-size: 12px;
    background: rgba(120, 53, 15, 0.25);
    border: 1px solid rgba(245, 158, 11, 0.35);
    color: #fde68a;
  }
  .note code {
    display: block;
    margin-top: 6px;
    padding: 6px 8px;
    border-radius: 6px;
    background: rgba(0, 0, 0, 0.35);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11px;
    user-select: text;
    white-space: pre-wrap;
  }
  .empty {
    flex: 1;
    display: grid;
    place-content: center;
    text-align: center;
    gap: 8px;
    padding: 48px 24px;
  }
  .empty-ring {
    width: 148px;
    height: 148px;
    margin: 0 auto 8px;
    border-radius: 999px;
    display: grid;
    place-items: center;
    background: radial-gradient(circle, var(--accent-soft) 0%, transparent 68%);
    border: 1px solid #1f2738;
  }
  .empty-wheel {
    width: 116px;
    fill: none;
    stroke: #344059;
    stroke-width: 6;
    stroke-linecap: round;
  }
  .empty-marker {
    fill: var(--accent);
    stroke: none;
  }
  .empty h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 650;
    color: var(--text);
  }
  .empty p {
    margin: 0;
    font-size: 13px;
  }

  /* ==================== MAIN GRID ==================== */
  main {
    flex: 1;
    display: grid;
    gap: 16px;
    padding: 16px 20px 20px;
    align-items: start;
    grid-template-columns: 238px minmax(0, 1.38fr) minmax(290px, 1fr);
  }
  @media (max-width: 1020px) {
    main {
      grid-template-columns: minmax(0, 1.25fr) minmax(280px, 1fr);
    }
    .sidebar {
      grid-column: 1 / -1;
      grid-template-columns: 1fr 1fr;
    }
  }
  @media (max-width: 720px) {
    main {
      grid-template-columns: 1fr;
    }
    .sidebar {
      grid-template-columns: 1fr;
    }
  }

  .col {
    display: grid;
    gap: 16px;
    align-content: start;
    min-width: 0;
  }
  .card {
    background: linear-gradient(180deg, var(--card-top) 0%, var(--card-bot) 100%);
    border: 1px solid var(--line);
    border-radius: 14px;
    padding: 16px 18px;
    box-shadow: inset 0 1px 0 var(--line-hi), 0 10px 28px rgba(0, 0, 0, 0.42);
    min-width: 0;
  }
  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 14px;
  }
  .card-head.tight {
    margin-bottom: 10px;
  }
  h2 {
    margin: 0;
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: #9aa5bc;
  }
  .tag {
    font-size: 11.5px;
    color: #d2d8e6;
    background: #0d111a;
    border: 1px solid #2a3349;
    padding: 2px 9px;
    border-radius: 999px;
  }
  .tag.sim {
    color: #fde68a;
    border-color: rgba(245, 158, 11, 0.4);
    background: rgba(120, 53, 15, 0.28);
  }

  /* ==================== SIDEBAR: PROFILES & HW ==================== */
  .head-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .link-btn {
    border: 0;
    background: transparent;
    color: var(--accent);
    font-size: 12px;
    font-weight: 600;
    padding: 3px 6px;
    border-radius: 6px;
  }
  .link-btn:hover {
    background: var(--accent-soft);
  }
  .icon-sm {
    padding: 2px 7px;
    font-size: 15px;
    line-height: 1;
    border-color: transparent;
  }
  .icon-sm:hover {
    border-color: var(--line);
  }
  .menu {
    min-width: 170px;
    padding: 5px;
    display: grid;
    gap: 2px;
  }
  .menu button {
    text-align: left;
    border: 0;
    background: transparent;
    padding: 7px 10px;
    font-size: 12.5px;
    border-radius: 7px;
    color: #cfd6e6;
  }
  .menu button:not(:disabled):hover {
    background: rgba(255, 255, 255, 0.06);
    color: var(--text);
  }
  .menu .danger {
    color: #fca5a5;
  }
  .menu hr {
    border: 0;
    border-top: 1px solid #232b3d;
    margin: 4px 2px;
  }

  .naming {
    display: grid;
    gap: 8px;
    margin-bottom: 10px;
    padding: 10px;
    border-radius: 10px;
    background: var(--well);
    border: 1px solid var(--line);
  }
  .name-input {
    width: 100%;
    background: #121722;
    color: var(--text);
    border: 1px solid var(--accent-border);
    border-radius: 8px;
    padding: 7px 10px;
    font: inherit;
    font-size: 12.5px;
    outline: none;
  }
  .naming-btns {
    display: flex;
    gap: 6px;
  }
  .naming-btns button {
    flex: 1;
    padding: 6px 8px;
    font-size: 12px;
  }

  .profile-list {
    display: grid;
    gap: 4px;
    max-height: 290px;
    overflow-y: auto;
  }
  .profile-item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 8px 10px;
    border-radius: 9px;
    border: 1px solid transparent;
    background: transparent;
    color: #9ba5ba;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    transition: background 110ms ease, color 110ms ease, border-color 110ms ease;
  }
  .profile-item:hover {
    background: rgba(255, 255, 255, 0.04);
    color: var(--text);
  }
  .profile-item.active {
    background: rgba(255, 255, 255, 0.06);
    border-color: var(--accent-border);
    color: var(--text);
    font-weight: 600;
  }
  .p-dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: #3a4459;
    flex-shrink: 0;
  }
  .profile-item.active .p-dot {
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent);
  }
  .p-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dirty-tag {
    font-size: 10px;
    font-weight: 600;
    color: #fbbf24;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
    padding: 1px 6px;
    border-radius: 999px;
  }
  .profile-footer {
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid #1f2738;
  }

  .hw-rows {
    display: grid;
    gap: 8px;
    font-size: 12px;
  }
  .hw-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
  }
  .hw-val {
    text-align: right;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 140px;
    color: #d6dce9;
  }

  /* ==================== LIVE TELEMETRY ==================== */
  .live-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 20px;
    align-items: center;
  }
  @media (max-width: 520px) {
    .live-grid {
      grid-template-columns: 1fr;
    }
  }
  .wheel-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }
  .wheel {
    width: min(100%, 270px);
    overflow: visible;
  }
  .wheel-rot {
    transition: transform 40ms linear;
  }
  .arc-outer {
    fill: none;
    stroke: #222a3c;
    stroke-width: 5;
    stroke-linecap: round;
  }
  .arc-range {
    fill: none;
    stroke: #3c4866;
    stroke-width: 5;
    stroke-linecap: round;
  }
  .arc-trail {
    fill: none;
    stroke: var(--accent);
    stroke-width: 6;
    stroke-linecap: round;
    filter: drop-shadow(0 0 6px var(--accent-glow));
  }
  .soft-lock {
    stroke: var(--accent);
    stroke-width: 2;
    opacity: 0.7;
  }
  .arc-lbl {
    fill: #6f7b95;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11px;
  }
  .rim {
    fill: none;
    stroke: url(#rimGrad);
    stroke-width: 18;
  }
  .rim-edge {
    fill: none;
    stroke: #49546e;
    stroke-width: 1.2;
    opacity: 0.65;
  }
  .grip {
    fill: none;
    stroke: #0c0f16;
    stroke-width: 20;
    stroke-linecap: round;
    opacity: 0.68;
  }
  .spoke {
    fill: #222938;
    stroke: #3c465d;
    stroke-width: 1.2;
  }
  .hub {
    fill: #131722;
    stroke: #4b556e;
    stroke-width: 2;
  }
  .hub-ring {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.5;
    opacity: 0.85;
  }
  .hub-mark {
    fill: var(--accent);
  }
  .marker {
    fill: var(--accent);
    filter: drop-shadow(0 0 5px var(--accent-glow));
  }
  .readout {
    display: flex;
    align-items: baseline;
    gap: 12px;
  }
  .big {
    font-size: 32px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
  }
  .raw {
    font-size: 11.5px;
    color: #6f7b95;
  }

  .pedals {
    display: flex;
    justify-content: center;
    gap: 12px;
  }
  .pedal {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }
  .bar {
    position: relative;
    width: 36px;
    height: 176px;
    background: var(--well);
    border: 1px solid var(--line);
    border-radius: 9px;
    overflow: hidden;
  }
  .tick {
    position: absolute;
    left: 0;
    right: 0;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    z-index: 1;
    pointer-events: none;
  }
  .t25 { top: 25%; }
  .t50 { top: 50%; }
  .t75 { top: 75%; }
  .fill {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    border-radius: 5px 5px 0 0;
    transition: height 40ms linear;
  }
  .fill.throttle {
    background: linear-gradient(to top, #047857, var(--throttle));
  }
  .fill.brake {
    background: linear-gradient(to top, #991b1b, var(--brake));
  }
  .fill.clutch {
    background: linear-gradient(to top, #b45309, var(--clutch));
  }
  .peak-hold {
    position: absolute;
    left: 0;
    right: 0;
    height: 2px;
    background: #ffffff;
    box-shadow: 0 0 6px rgba(255, 255, 255, 0.85);
    z-index: 2;
  }
  .pct {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text);
  }
  .label {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    color: var(--muted);
  }

  .controls-row {
    display: flex;
    gap: 16px;
    align-items: center;
    margin-top: 16px;
    padding-top: 14px;
    border-top: 1px solid #1f2738;
  }
  .hat {
    position: relative;
    width: 50px;
    height: 50px;
    flex: none;
    border-radius: 999px;
    background: var(--well);
    border: 1px solid #2a3349;
    display: grid;
    place-items: center;
  }
  .hat-arm {
    position: absolute;
    background: #1b2232;
    border-radius: 3px;
  }
  .hat-arm.h {
    width: 34px;
    height: 11px;
  }
  .hat-arm.v {
    width: 11px;
    height: 34px;
  }
  .hat-dot {
    position: relative;
    z-index: 1;
    width: 12px;
    height: 12px;
    border-radius: 999px;
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent-glow);
    transition: transform 60ms ease;
  }
  .buttons {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(38px, 1fr));
    gap: 6px;
  }
  .btn {
    text-align: center;
    padding: 5px 0;
    border-radius: 7px;
    font-size: 11px;
    color: #828ca3;
    background: #10141f;
    border: 1px solid #252e42;
    transition: background 60ms ease, color 60ms ease, border-color 60ms ease;
  }
  .btn.mapped {
    border-style: dashed;
    border-color: #3d4b69;
  }
  .btn.on {
    color: var(--accent-ink);
    background: var(--accent);
    border-color: var(--accent);
    border-style: solid;
    font-weight: 700;
    box-shadow: 0 0 10px var(--accent-glow);
  }

  /* ==================== SLIDERS, FIELDS & TOGGLES ==================== */
  .slider {
    display: block;
    margin-bottom: 18px;
  }
  .slider:last-child {
    margin-bottom: 0;
  }
  .slider.disabled {
    opacity: 0.45;
  }
  .slider-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    font-size: 12.5px;
    margin-bottom: 8px;
  }
  .value {
    color: var(--accent);
    font-weight: 700;
    font-size: 13px;
  }
  .hint {
    margin: 5px 0 0;
    font-size: 11.5px;
    color: var(--muted);
    line-height: 1.4;
  }
  input[type="range"] {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 6px;
    border-radius: 999px;
    outline: none;
    background: linear-gradient(to right, var(--accent) var(--p), #21293a var(--p));
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 15px;
    height: 15px;
    border-radius: 4px;
    transform: rotate(45deg);
    background: #f8fafc;
    border: 2px solid var(--accent);
    box-shadow: 0 0 10px var(--accent-glow);
    cursor: pointer;
  }
  input[type="range"]::-moz-range-thumb {
    width: 15px;
    height: 15px;
    border-radius: 4px;
    transform: rotate(45deg);
    background: #f8fafc;
    border: 2px solid var(--accent);
    box-shadow: 0 0 10px var(--accent-glow);
    cursor: pointer;
  }
  input[type="range"]:disabled {
    cursor: default;
  }

  .presets {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 10px;
  }
  .presets button {
    flex: 1;
    min-width: 52px;
    padding: 5px 6px;
    font-size: 11.5px;
    background: #10141f;
    border: 1px solid var(--line);
    color: #b4bdd0;
  }
  .presets button:hover:not(.on) {
    color: var(--text);
    border-color: #36435e;
  }
  .presets button.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
    box-shadow: 0 0 12px var(--accent-glow);
  }

  .fields-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: 14px;
    margin-top: 16px;
    padding-top: 14px;
    border-top: 1px solid #1f2738;
  }
  .field {
    display: grid;
    gap: 6px;
    font-size: 12.5px;
  }
  .field.inline {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    margin-bottom: 14px;
  }
  .inline-sel {
    width: 170px;
    flex-shrink: 0;
  }
  .field-lbl {
    font-size: 12.5px;
    color: #d6dce9;
  }

  .effects-grid {
    display: grid;
    grid-template-columns: repeat(var(--eff-cols, 3), minmax(0, 1fr));
    gap: 8px;
    margin: 4px 0 16px;
    padding-top: 14px;
    border-top: 1px solid #1f2738;
  }
  .eff-box {
    display: grid;
    gap: 6px;
    text-align: center;
    padding: 10px 8px 12px;
    border-radius: 10px;
    background: var(--well);
    border: 1px solid #222a3c;
  }
  .eff-label {
    font-size: 11px;
    color: var(--muted);
  }
  .eff-val {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text);
  }

  .toggle {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 14px;
    margin-bottom: 14px;
    font-size: 12.5px;
    cursor: pointer;
  }
  .toggle.last {
    margin-bottom: 0;
  }
  .toggle.disabled {
    opacity: 0.45;
    cursor: default;
  }
  .toggle input {
    appearance: none;
    -webkit-appearance: none;
    flex: none;
    width: 38px;
    height: 22px;
    border-radius: 999px;
    background: #232b3d;
    border: 1px solid #303a52;
    position: relative;
    cursor: pointer;
    transition: background 140ms ease, border-color 140ms ease;
  }
  .toggle input::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 999px;
    background: #f8fafc;
    transition: transform 140ms ease;
  }
  .toggle input:checked {
    background: var(--accent);
    border-color: var(--accent);
  }
  .toggle input:checked::after {
    transform: translateX(16px);
    background: var(--accent-ink);
  }

  .setup {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    font-size: 12.5px;
  }
  .setup .step {
    color: var(--accent);
    font-weight: 700;
  }
  .setup span:nth-child(2) {
    flex: 1;
  }
  .button-map {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    padding-top: 10px;
    border-top: 1px solid #1f2738;
  }
  .map-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .map-combo {
    color: var(--text);
    font-weight: 600;
  }
  .grab {
    color: var(--accent);
    font-weight: 700;
    margin-left: 4px;
  }

  .empty-ff {
    font-size: 12.5px;
    margin: 0 0 12px;
  }

  /* ==================== BUTTONS ==================== */
  button {
    font: inherit;
    font-size: 12.5px;
    border-radius: 9px;
    padding: 7px 12px;
    cursor: pointer;
    border: 1px solid var(--line);
    background: #141926;
    color: var(--text);
    transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
  }
  button:hover:not(:disabled) {
    border-color: #36435e;
  }
  button:disabled {
    opacity: 0.45;
    cursor: default;
  }
  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }
  button.primary:disabled {
    background: #161c28;
    border-color: #252e42;
    color: var(--muted);
    opacity: 1;
  }
  button.ghost {
    background: transparent;
  }
  button.full {
    width: 100%;
  }
</style>
