<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ask, open, save } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import Bench from "$lib/Bench.svelte";

  type Wheel = { devnode: string; id: string; name: string; model: string; max_range: number };
  type Caps = { gain: boolean; autocenter: boolean };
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

  // Names of profile settings, for the "not supported" note.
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

  let wheels = $state<Wheel[]>([]);
  let status = $state<Status | null>(null);
  let tab = $state<"wheel" | "bench">("wheel");
  let input = $state<Input>({ ...RELEASED });
  let error = $state("");
  let seenButtons = $state(12);
  let menuOpen = $state(false);
  // Inline name editor: creating a profile or renaming the current one.
  let naming = $state<null | "new" | "rename">(null);
  let nameDraft = $state("");

  let selected = $derived(status?.selected ?? null);
  let maxRange = $derived(selected?.max_range ?? 900);
  // Steering: 0..65535 → degrees within the wheel's physical range.
  let angle = $derived(((input.steering - 32768) / 32768) * (maxRange / 2));
  let pedal = (v: number) => Math.round(((255 - v) / 255) * 100);
  let pressed = (i: number) => (input.buttons & (1 << i)) !== 0;

  $effect(() => {
    // Grow the button grid to the highest button seen, in rows of 4.
    const highest = 31 - Math.clz32(input.buttons);
    if (highest + 1 > seenButtons) seenButtons = Math.ceil((highest + 1) / 4) * 4;
  });

  // Outside Tauri (plain `pnpm dev` in a browser) show a simulated wheel,
  // so the UI can be worked on without hardware.
  function demo() {
    const w: Wheel = {
      devnode: "/dev/input/demo", id: "045e:0034",
      name: "Demo — Microsoft SideWinder Force Feedback Wheel (USB)",
      model: "Microsoft SideWinder Force Feedback Wheel", max_range: 240,
    };
    wheels = [w];
    status = {
      selected: w, caps: { gain: true, autocenter: true }, gain: 100, autocenter: 0,
      center_wheel: false, profiles: ["Assetto Corsa", "DiRT Rally 2.0", "WRC 8"],
      profile: "WRC 8", dirty: false, unsupported: ["range"], error: null,
    };
    const t0 = performance.now();
    const id = setInterval(() => {
      const t = (performance.now() - t0) / 1000;
      const wave = (f: number, p = 0) => (Math.sin(t * f + p) + 1) / 2;
      input = {
        steering: Math.round(32768 + Math.sin(t * 0.9) * 26000),
        throttle: Math.round(255 - wave(1.3) * 255),
        brake: Math.round(255 - Math.max(0, Math.sin(t * 0.7 + 2)) * 200),
        clutch: 255,
        hat_x: Math.round(Math.sin(t * 0.5)),
        hat_y: 0,
        buttons: (Math.floor(t * 2) % 8 === 0 ? 1 : 0) | (Math.floor(t) % 5 === 0 ? 1 << 3 : 0),
      };
    }, 33);
    return () => clearInterval(id);
  }

  onMount(() => {
    if (!TAURI) return demo();
    const offs = [
      listen<Wheel[]>("wheels", (e) => (wheels = e.payload)),
      listen<Status>("status", (e) => {
        status = e.payload;
        if (!e.payload.selected) input = { ...RELEASED };
      }),
      listen<Input>("input", (e) => (input = e.payload)),
    ];
    invoke<Wheel[]>("get_wheels").then((w) => (wheels = w));
    invoke<Status>("get_status").then((s) => (status = s));
    return () => offs.forEach((p) => p.then((off) => off()));
  });

  /** Calls a command that returns the new status; shows its error, if any. */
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

  function setCenterWheel(value: boolean) {
    if (status) status.center_wheel = value;
    run("set_center_wheel", { value });
  }

  async function pickProfile(name: string) {
    if (!status) return;
    if (status.dirty && status.profile) {
      const discard = await ask(`As alterações em "${status.profile}" não foram salvas. Trocar mesmo assim?`, {
        title: "Oversteer", kind: "warning", okLabel: "Trocar", cancelLabel: "Cancelar",
      });
      if (!discard) {
        status = { ...status };
        return;
      }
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
        title: "Oversteer", kind: "warning", okLabel: "Substituir", cancelLabel: "Cancelar",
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
      title: "Oversteer", kind: "warning", okLabel: "Apagar", cancelLabel: "Cancelar",
    });
    if (yes) run("delete_profile", { name });
  }

  async function importProfile() {
    menuOpen = false;
    const path = await open({ filters: [{ name: "Perfil do Oversteer", extensions: ["ini"] }] });
    if (typeof path === "string") run("import_profile", { path });
  }

  async function exportProfile() {
    menuOpen = false;
    const name = status?.profile;
    if (!name) return;
    const path = await save({
      defaultPath: `${name}.ini`,
      filters: [{ name: "Perfil do Oversteer", extensions: ["ini"] }],
    });
    if (!path) return;
    try {
      await invoke("export_profile", { name, path });
      error = "";
    } catch (e) {
      error = String(e);
    }
  }
</script>

<div class="app">
  <header>
    <div class="brand">
      <svg viewBox="0 0 24 24" class="logo" aria-hidden="true">
        <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2" />
        <circle cx="12" cy="12" r="2.2" fill="currentColor" />
        <path d="M3.5 10.5h6M14.5 10.5h6M12 14.2V21" stroke="currentColor" stroke-width="2" fill="none" />
      </svg>
      <span>Oversteer</span>
    </div>

    <nav class="tabs" aria-label="Seções">
      <button class:on={tab === "wheel"} onclick={() => (tab = "wheel")}>Volante</button>
      <button class:on={tab === "bench"} onclick={() => (tab = "bench")}>Testes de FFB</button>
    </nav>

    <div class="device">
      {#if wheels.length > 0}
        <span class="dot ok"></span>
        <select
          value={selected?.devnode ?? ""}
          onchange={(e) => choose((e.currentTarget as HTMLSelectElement).value)}
        >
          {#each wheels as w (w.devnode)}
            <option value={w.devnode}>{w.name}</option>
          {/each}
        </select>
      {:else}
        <span class="dot"></span>
        <span class="muted">Nenhum volante conectado</span>
      {/if}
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
    <div class="profilebar">
      <span class="pb-label">Perfil</span>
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
          <button type="submit" class="primary" disabled={!nameDraft.trim()}>
            {naming === "new" ? "Criar" : "Renomear"}
          </button>
          <button type="button" class="ghost" onclick={() => (naming = null)}>Cancelar</button>
        </form>
      {:else}
        <select
          value={status.profile ?? ""}
          onchange={(e) => pickProfile((e.currentTarget as HTMLSelectElement).value)}
        >
          <option value="">— Sem perfil —</option>
          {#each status.profiles as p (p)}
            <option value={p}>{p}</option>
          {/each}
        </select>
        {#if status.profile}
          <button class="primary" disabled={!status.dirty} onclick={() => run("save_profile", { name: null, overwrite: false })}>
            {status.dirty ? "Salvar alterações" : "Salvo"}
          </button>
        {:else}
          <button class="primary" onclick={() => startNaming("new")}>Salvar como perfil</button>
        {/if}
        <div class="menu-wrap">
          <button class="ghost icon" aria-label="Mais ações" onclick={() => (menuOpen = !menuOpen)}>⋯</button>
          {#if menuOpen}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="menu-backdrop" onclick={() => (menuOpen = false)}></div>
            <div class="menu" role="menu">
              <button role="menuitem" onclick={() => startNaming("new")}>Novo perfil…</button>
              <button role="menuitem" disabled={!status.profile} onclick={() => startNaming("rename")}>Renomear…</button>
              <button role="menuitem" onclick={importProfile}>Importar…</button>
              <button role="menuitem" disabled={!status.profile} onclick={exportProfile}>Exportar…</button>
              <hr />
              <button role="menuitem" class="danger" disabled={!status.profile} onclick={deleteProfile}>Apagar</button>
            </div>
          {/if}
        </div>
      {/if}
    </div>
    {#if status.unsupported.length > 0}
      <div class="note">
        Este perfil tem ajustes que este volante não suporta e foram ignorados:
        {status.unsupported.map((k) => SETTING_NAMES[k] ?? k).join(", ")}.
      </div>
    {/if}
  {/if}

  {#if !selected}
    <section class="empty">
      <svg viewBox="0 0 120 120" class="empty-wheel" aria-hidden="true">
        <circle cx="60" cy="60" r="46" />
        <circle cx="60" cy="60" r="10" />
        <path d="M16 54h34M70 54h34M60 70v36" />
      </svg>
      <h2>Conecte um volante</h2>
      <p class="muted">Ele aparece aqui sozinho assim que for detectado.</p>
    </section>
  {:else}
    <main>
      <section class="card live">
        <div class="card-head">
          <h2>Teste ao vivo</h2>
          <span class="tag">{selected.id} · {selected.max_range}°</span>
        </div>

        <div class="live-grid">
          <div class="wheel-box">
            <svg viewBox="-110 -110 220 220" class="wheel">
              <!-- range arc -->
              <path class="arc" d="M -95 0 A 95 95 0 0 1 95 0" />
              <g style="transform: rotate({angle}deg)">
                <circle r="78" class="rim" />
                <circle r="62" class="rim-inner" />
                <path class="spoke" d="M -62 -6 L -16 -6 M 16 -6 L 62 -6 M 0 16 L 0 62" />
                <circle r="16" class="hub" />
                <rect x="-3" y="-82" width="6" height="14" rx="3" class="marker" />
              </g>
            </svg>
            <div class="readout">
              <span class="big">{angle >= 0 ? "+" : ""}{angle.toFixed(0)}°</span>
              <span class="muted">{input.steering}</span>
            </div>
          </div>

          <div class="pedals">
            {#each [["Embreagem", input.clutch, "clutch"], ["Freio", input.brake, "brake"], ["Acelerador", input.throttle, "throttle"]] as [label, v, kind] (kind)}
              <div class="pedal">
                <div class="bar">
                  <div class="fill {kind}" style="height: {pedal(v as number)}%"></div>
                </div>
                <span class="pct">{pedal(v as number)}%</span>
                <span class="label">{label}</span>
              </div>
            {/each}
          </div>
        </div>

        <div class="controls-row">
          <div class="hat" aria-label="Direcional">
            <div class="hat-dot" style="transform: translate({input.hat_x * 14}px, {input.hat_y * 14}px)"></div>
          </div>
          <div class="buttons">
            {#each Array(seenButtons) as _, i (i)}
              <span class="btn" class:on={pressed(i)}>B{i}</span>
            {/each}
          </div>
        </div>
      </section>

      <section class="card ff">
        <div class="card-head">
          <h2>Force feedback</h2>
        </div>

        {#if status?.caps && (status.caps.gain || status.caps.autocenter)}
          <label class="slider" class:disabled={!status.caps.gain}>
            <div class="slider-head">
              <span>Ganho global</span>
              <span class="value">{status.gain}%</span>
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
              <span class="value">{status.autocenter}%</span>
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
              <p class="hint">Puxa o volante para o centro ao conectar ou carregar o perfil.</p>
            </div>
            <input
              type="checkbox"
              checked={status.center_wheel}
              disabled={!status.caps.autocenter}
              onchange={(e) => setCenterWheel((e.currentTarget as HTMLInputElement).checked)}
            />
          </label>
        {:else}
          <p class="muted">Este volante não oferece ajustes de force feedback.</p>
        {/if}

        <div class="info">
          <div><span class="muted">Modelo</span><span>{selected.model}</span></div>
          <div><span class="muted">Dispositivo</span><span class="mono">{selected.devnode}</span></div>
        </div>
      </section>
    </main>
  {/if}
  {/if}
</div>

<style>
  :global(:root) {
    --bg: #0d0f13;
    --card: #15181f;
    --line: #232834;
    --text: #e8eaf0;
    --muted: #8a92a6;
    --accent: #4f8cff;
    --throttle: #3ecf8e;
    --brake: #ff5d5d;
    --clutch: #f5b544;
    color-scheme: dark;
  }
  :global(body) {
    margin: 0;
    font-family: Inter, "Segoe UI", system-ui, sans-serif;
    background: var(--bg);
    color: var(--text);
    -webkit-font-smoothing: antialiased;
    user-select: none;
  }
  .app { min-height: 100vh; display: flex; flex-direction: column; }
  header {
    display: flex; align-items: center; justify-content: space-between;
    padding: 14px 22px; border-bottom: 1px solid var(--line);
  }
  .brand { display: flex; align-items: center; gap: 10px; font-weight: 650; font-size: 16px; letter-spacing: -0.01em; }
  .logo { width: 22px; height: 22px; color: var(--accent); }
  .tabs { display: flex; gap: 4px; background: #11141a; border: 1px solid var(--line); border-radius: 10px; padding: 3px; }
  .tabs button {
    font: inherit; font-size: 13px; color: var(--muted); background: none; border: 0;
    padding: 6px 14px; border-radius: 7px; cursor: pointer;
  }
  .tabs button.on { background: var(--card); color: var(--text); box-shadow: 0 0 0 1px var(--line); }
  .device { display: flex; align-items: center; gap: 10px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: #4a5060; }
  .dot.ok { background: var(--throttle); box-shadow: 0 0 8px var(--throttle); }
  select {
    background: var(--card); color: var(--text); border: 1px solid var(--line);
    border-radius: 8px; padding: 7px 10px; font: inherit; font-size: 13px; outline: none;
  }
  .muted { color: var(--muted); }
  .banner {
    margin: 14px 22px 0; padding: 10px 14px; border-radius: 10px;
    background: #3a1a1d; border: 1px solid #5c2a2f; color: #ffb4b4; font-size: 13px;
  }

  .empty { flex: 1; display: grid; place-content: center; text-align: center; gap: 6px; padding: 40px; }
  .empty h2 { margin: 12px 0 0; font-weight: 600; }
  .empty-wheel { width: 120px; margin: 0 auto; fill: none; stroke: #2c3240; stroke-width: 6; stroke-linecap: round; }

  main {
    flex: 1; display: grid; gap: 18px; padding: 18px 22px 22px; align-items: start;
    grid-template-columns: minmax(0, 1.6fr) minmax(280px, 1fr);
  }
  @media (max-width: 820px) { main { grid-template-columns: 1fr; } }
  .card { background: var(--card); border: 1px solid var(--line); border-radius: 14px; padding: 18px; }
  .card-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; color: #c4cad8; }
  .tag { font-size: 12px; color: var(--muted); background: #1c2029; border: 1px solid var(--line); padding: 2px 8px; border-radius: 999px; font-variant-numeric: tabular-nums; }

  .live-grid { display: grid; grid-template-columns: 1fr auto; gap: 24px; align-items: center; }
  .wheel-box { display: flex; flex-direction: column; align-items: center; gap: 6px; }
  .wheel { width: min(100%, 280px); overflow: visible; }
  .wheel g { transition: transform 40ms linear; }
  .arc { fill: none; stroke: #232834; stroke-width: 2; stroke-dasharray: 2 6; }
  .rim { fill: none; stroke: #e8eaf0; stroke-width: 12; }
  .rim-inner { fill: none; stroke: #2a3040; stroke-width: 2; }
  .spoke { stroke: #e8eaf0; stroke-width: 12; stroke-linecap: round; }
  .hub { fill: #1c2029; stroke: #e8eaf0; stroke-width: 4; }
  .marker { fill: var(--accent); }
  .readout { display: flex; align-items: baseline; gap: 10px; font-variant-numeric: tabular-nums; }
  .big { font-size: 28px; font-weight: 650; letter-spacing: -0.02em; }

  .pedals { display: flex; gap: 16px; }
  .pedal { display: flex; flex-direction: column; align-items: center; gap: 6px; }
  .bar { width: 34px; height: 180px; background: #1c2029; border: 1px solid var(--line); border-radius: 8px; overflow: hidden; display: flex; align-items: flex-end; }
  .fill { width: 100%; border-radius: 6px 6px 0 0; transition: height 40ms linear; }
  .fill.throttle { background: var(--throttle); }
  .fill.brake { background: var(--brake); }
  .fill.clutch { background: var(--clutch); }
  .pct { font-size: 13px; font-variant-numeric: tabular-nums; }
  .label { font-size: 11px; color: var(--muted); }

  .controls-row { display: flex; gap: 18px; align-items: center; margin-top: 18px; padding-top: 16px; border-top: 1px solid var(--line); }
  .hat { width: 44px; height: 44px; flex: none; border-radius: 50%; background: #1c2029; border: 1px solid var(--line); display: grid; place-items: center; }
  .hat-dot { width: 12px; height: 12px; border-radius: 50%; background: var(--accent); transition: transform 60ms; }
  .buttons { display: flex; flex-wrap: wrap; gap: 6px; }
  .btn { min-width: 34px; text-align: center; padding: 5px 0; border-radius: 7px; font-size: 11px; color: var(--muted); background: #1c2029; border: 1px solid var(--line); font-variant-numeric: tabular-nums; }
  .btn.on { color: #0d0f13; background: var(--accent); border-color: var(--accent); }

  .slider { display: block; margin-bottom: 20px; }
  .slider.disabled { opacity: 0.45; }
  .slider-head { display: flex; justify-content: space-between; font-size: 13px; margin-bottom: 8px; }
  .value { font-variant-numeric: tabular-nums; color: var(--accent); font-weight: 600; }
  .hint { margin: 6px 0 0; font-size: 12px; color: var(--muted); }
  input[type="range"] {
    -webkit-appearance: none; appearance: none; width: 100%; height: 6px; border-radius: 999px; outline: none;
    background: linear-gradient(to right, var(--accent) var(--p), #262b37 var(--p));
  }
  input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none; width: 18px; height: 18px; border-radius: 50%;
    background: #fff; border: 3px solid var(--accent); cursor: pointer;
  }
  .info { border-top: 1px solid var(--line); padding-top: 14px; display: grid; gap: 8px; font-size: 12px; }
  .info div { display: flex; justify-content: space-between; gap: 12px; }
  .mono { font-family: ui-monospace, monospace; }
  .profilebar {
    display: flex; align-items: center; gap: 10px; padding: 12px 22px;
    border-bottom: 1px solid var(--line); background: #11141a;
  }
  .pb-label { font-size: 12px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; }
  .profilebar select { min-width: 220px; }
  .naming { display: flex; gap: 8px; align-items: center; }
  .name-input {
    background: var(--card); color: var(--text); border: 1px solid var(--accent);
    border-radius: 8px; padding: 7px 10px; font: inherit; font-size: 13px; outline: none; min-width: 220px;
  }
  button {
    font: inherit; font-size: 13px; border-radius: 8px; padding: 7px 12px; cursor: pointer;
    border: 1px solid var(--line); background: var(--card); color: var(--text);
  }
  button:disabled { opacity: 0.5; cursor: default; }
  button.primary { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 600; }
  button.primary:disabled { background: #1c2029; border-color: var(--line); color: var(--muted); opacity: 1; }
  button.ghost { background: transparent; }
  button.icon { padding: 5px 10px; font-size: 16px; line-height: 1; }
  .menu-wrap { position: relative; }
  .menu-backdrop { position: fixed; inset: 0; z-index: 9; }
  .menu {
    position: absolute; top: calc(100% + 6px); left: 0; z-index: 10; min-width: 180px;
    background: #1a1e27; border: 1px solid var(--line); border-radius: 10px; padding: 6px;
    display: grid; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  }
  .menu button { text-align: left; border: 0; background: transparent; padding: 8px 10px; }
  .menu button:not(:disabled):hover { background: #252b37; }
  .menu .danger { color: #ff8a8a; }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
  .note {
    margin: 12px 22px 0; padding: 9px 14px; border-radius: 10px; font-size: 12px;
    background: #2a2414; border: 1px solid #4a3d1c; color: #f3d38a;
  }
  .toggle { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 20px; font-size: 13px; }
  .toggle.disabled { opacity: 0.45; }
  .toggle input {
    appearance: none; -webkit-appearance: none; flex: none; width: 38px; height: 22px; border-radius: 999px;
    background: #262b37; position: relative; cursor: pointer; transition: background 120ms;
  }
  .toggle input::after {
    content: ""; position: absolute; top: 3px; left: 3px; width: 16px; height: 16px; border-radius: 50%;
    background: #fff; transition: transform 120ms;
  }
  .toggle input:checked { background: var(--accent); }
  .toggle input:checked::after { transform: translateX(16px); }
</style>
