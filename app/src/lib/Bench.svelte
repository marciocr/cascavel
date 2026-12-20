<script lang="ts">
  // FFB performance tests: the three tests from the Python app, their
  // results and charts, CSV import/export.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import Chart from "./Chart.svelte";

  type Pt = [number, number];
  type Metrics = {
    latency_ms: number | null;
    max_velocity_rpm: number;
    mean_accel: number | null;
    mean_decel: number;
    max_accel: number;
    time_to_max_accel_ms: number;
    max_decel: number;
    time_to_max_decel_ms: number;
    residual_decel: number;
    estimated_snr_db: number;
    minimum_level_percent: number;
  };
  type Report = {
    metrics: Metrics;
    charts: {
      linear_input: Pt[]; linear_output: Pt[]; step_input: Pt[];
      position: Pt[]; position_smooth: Pt[]; velocity: Pt[]; velocity_smooth: Pt[];
      accel: Pt[]; accel_smooth: Pt[];
    };
  };
  type Progress =
    | { state: "preparing"; test: number }
    | { state: "waiting_start" }
    | { state: "feeling"; level_percent: number }
    | { state: "running"; test: number };
  type BenchEvent =
    | ({ kind: "progress" } & Progress)
    | { kind: "done"; report: Report }
    | { kind: "failed"; message: string }
    | { kind: "cancelled" };

  let { wheelName, canRun, tauri }: { wheelName: string | null; canRun: boolean; tauri: boolean } = $props();

  let phase = $state<"idle" | "intro" | "running">("idle");
  let progress = $state<Progress | null>(null);
  let report = $state<Report | null>(null);
  let message = $state("");

  let step = $derived(
    !progress ? 0 : progress.state === "running" || progress.state === "preparing" ? progress.test : 1,
  );

  onMount(() => {
    if (!tauri) {
      report = demoReport();
      return;
    }
    invoke<{ running: boolean; report: Report | null }>("bench_last").then((s) => {
      report = s.report;
      if (s.running) phase = "running";
    });
    const off = listen<BenchEvent>("bench", ({ payload: e }) => {
      if (e.kind === "progress") {
        phase = "running";
        const { kind: _k, ...p } = e;
        progress = p as Progress;
      } else {
        phase = "idle";
        progress = null;
        if (e.kind === "done") {
          report = e.report;
          message = "";
        } else if (e.kind === "failed") message = e.message;
        else message = "Testes cancelados.";
      }
    });
    return () => off.then((f) => f());
  });

  async function start() {
    message = "";
    if (!tauri) return;
    try {
      phase = "running";
      progress = { state: "preparing", test: 1 };
      await invoke("bench_start");
    } catch (e) {
      phase = "idle";
      message = String(e);
    }
  }
  const action = () => tauri && invoke("bench_action");
  const cancel = () => tauri && invoke("bench_cancel");

  async function importCsv() {
    const path = await open({ filters: [{ name: "Dados de teste", extensions: ["csv"] }] });
    if (typeof path !== "string") return;
    try {
      report = await invoke<Report>("bench_import", { path });
      message = "";
    } catch (e) {
      message = String(e);
    }
  }

  async function exportCsv() {
    const stamp = new Date().toISOString().replace(/[-:T]/g, "").slice(0, 14);
    const path = await save({
      defaultPath: `report-${stamp}.csv`,
      filters: [{ name: "Dados de teste", extensions: ["csv"] }],
    });
    if (!path) return;
    try {
      await invoke("bench_export", { path });
      message = "";
    } catch (e) {
      message = String(e);
    }
  }

  const n0 = (v: number | null) => (v === null ? "—" : v.toFixed(0));
  let cards = $derived(
    report
      ? [
          ["Latência", n0(report.metrics.latency_ms), "ms", "Tempo até o volante começar a se mexer"],
          ["Velocidade máx.", n0(report.metrics.max_velocity_rpm), "RPM", ""],
          ["Aceleração média", n0(report.metrics.mean_accel), "RPM/s", ""],
          ["Desaceleração média", n0(report.metrics.mean_decel), "RPM/s", ""],
          ["Aceleração máx.", n0(report.metrics.max_accel), "RPM/s", `em ${n0(report.metrics.time_to_max_accel_ms)} ms`],
          ["Desaceleração máx.", n0(report.metrics.max_decel), "RPM/s", `em ${n0(report.metrics.time_to_max_decel_ms)} ms`],
          ["Desaceleração residual", n0(report.metrics.residual_decel), "RPM/s", "Freio ao soltar a força"],
          ["Relação sinal/ruído", n0(report.metrics.estimated_snr_db), "dB", "Maior = leitura mais limpa"],
          ["Força mínima sentida", report.metrics.minimum_level_percent.toFixed(1), "%", "Teste 1"],
        ]
      : [],
  );

  // Simulated results for working on the UI in a plain browser.
  function demoReport(): Report {
    const T = (n: number, dt: number, f: (t: number) => number): Pt[] =>
      Array.from({ length: n }, (_, i) => [i * dt, f(i * dt)]);
    const inp = (t: number) => (t < 0.1 ? 0 : t < 0.4 ? 1 : t < 0.7 ? -1 : t < 1.0 ? 1 : 0);
    const pos = (t: number) => Math.sin(Math.max(0, t - 0.12) * 5.2) * 0.9 * Math.exp(-Math.max(0, t - 1) * 2);
    const vel = (t: number) => Math.cos(Math.max(0, t - 0.12) * 5.2) * 60 * (t > 0.12 ? 1 : 0);
    return {
      metrics: {
        latency_ms: 23, max_velocity_rpm: 59, mean_accel: 242, mean_decel: 1437, max_accel: 1042,
        time_to_max_accel_ms: 46, max_decel: 2127, time_to_max_decel_ms: 20, residual_decel: 510,
        estimated_snr_db: 16, minimum_level_percent: 1.7,
      },
      charts: {
        linear_input: T(160, 0.1, (t) => Math.min(1, Math.floor(t / 0.3) / 50)),
        linear_output: T(52, 0.3, (t) => Math.min(1, Math.max(0, t / 15 - 0.05) ** 0.8)),
        step_input: T(300, 0.005, inp),
        position: T(300, 0.005, (t) => pos(t) + (Math.random() - 0.5) * 0.02),
        position_smooth: T(300, 0.005, pos),
        velocity: T(300, 0.005, (t) => vel(t) + (Math.random() - 0.5) * 12),
        velocity_smooth: T(300, 0.005, vel),
        accel: T(300, 0.005, (t) => -Math.sin(Math.max(0, t - 0.12) * 5.2) * 900 + (Math.random() - 0.5) * 300),
        accel_smooth: T(300, 0.005, (t) => -Math.sin(Math.max(0, t - 0.12) * 5.2) * 900),
      },
    };
  }

  const C = { input: "#4f8cff", out: "#c084fc", raw: "#f5b54466", smooth: "#f5b544", vraw: "#3ecf8e55", v: "#3ecf8e", araw: "#ff5d5d55", a: "#ff5d5d" };
</script>

<div class="bench">
  {#if message}
    <div class="banner">{message}</div>
  {/if}

  {#if phase === "running"}
    <section class="card run">
      <ol class="steps">
        {#each ["Força mínima", "Linearidade", "Degrau"] as name, i (name)}
          <li class:done={step > i + 1} class:active={step === i + 1}><span>{i + 1}</span>{name}</li>
        {/each}
      </ol>

      {#if progress?.state === "waiting_start"}
        <h2>Teste 1: menor força que você sente</h2>
        <p>Apoie as mãos de leve no volante, sem segurar firme. A força vai subir aos poucos, alternando os lados.</p>
        <p>Aperte <b>Começar</b> (ou qualquer botão do volante) e, assim que sentir o volante se mexer, aperte de novo.</p>
        <div class="actions">
          <button class="primary big" onclick={action}>Começar</button>
          <button class="ghost" onclick={cancel}>Cancelar</button>
        </div>
      {:else if progress?.state === "feeling"}
        <h2>Teste 1: sentiu o volante se mexer?</h2>
        <div class="meter"><div style="width: {Math.min(100, progress.level_percent * 4)}%"></div></div>
        <p class="muted">Força atual: {progress.level_percent.toFixed(1)}%</p>
        <div class="actions">
          <button class="primary big" onclick={action}>Senti</button>
          <button class="ghost" onclick={cancel}>Cancelar</button>
        </div>
      {:else}
        <h2>
          {#if progress?.state === "running"}Teste {progress.test}: solte o volante{:else}Centralizando o volante…{/if}
        </h2>
        <p class="muted">
          {#if progress?.state === "running" && progress.test === 2}
            Empurrões alternados de força crescente, por uns 16 segundos.
          {:else if progress?.state === "running"}
            Força máxima para um lado e para o outro, por uns 2 segundos.
          {:else}
            O volante vai para o centro sozinho.
          {/if}
        </p>
        <div class="spinner"></div>
        <div class="actions"><button class="ghost" onclick={cancel}>Cancelar</button></div>
      {/if}
    </section>
  {:else if phase === "intro"}
    <section class="card run">
      <h2>Antes de começar</h2>
      <ul class="checklist">
        <li>Deixe o espaço em volta do volante livre: nos testes 2 e 3 ele gira sozinho, com força máxima.</li>
        <li>Confira se a fonte do volante está ligada na tomada.</li>
        <li>Feche jogos que estejam usando o volante.</li>
        <li>Leva menos de um minuto. O ganho e a autocentragem voltam ao que estavam no fim.</li>
      </ul>
      <div class="actions">
        <button class="primary big" onclick={start}>Iniciar testes</button>
        <button class="ghost" onclick={() => (phase = "idle")}>Voltar</button>
      </div>
    </section>
  {:else}
    <section class="toolbar">
      <div>
        <h2>Testes de force feedback</h2>
        <p class="muted">
          Mede latência, velocidade, aceleração e a menor força que o motor entrega{wheelName ? ` no ${wheelName}` : ""}.
        </p>
      </div>
      <div class="actions">
        <button class="ghost" onclick={importCsv}>Importar CSV…</button>
        <button class="ghost" disabled={!report || !tauri} onclick={exportCsv}>Exportar CSV…</button>
        <button class="primary" disabled={!canRun} onclick={() => (phase = "intro")}>
          {report ? "Testar de novo" : "Iniciar testes"}
        </button>
      </div>
    </section>

    {#if report}
      <section class="metrics">
        {#each cards as [label, value, unit, hint] (label)}
          <div class="metric">
            <span class="m-label">{label}</span>
            <span class="m-value">{value}<small>{unit}</small></span>
            {#if hint}<span class="m-hint">{hint}</span>{/if}
          </div>
        {/each}
      </section>

      <section class="charts">
        <Chart
          title="Resposta linear"
          leftLabel="Nível de força"
          series={[
            { label: "Força enviada", data: report.charts.linear_input, color: C.input, step: true },
            { label: "Força medida", data: report.charts.linear_output, color: C.out, width: 2 },
          ]}
          zeroAligned={false}
        />
        <Chart
          title="Degrau: posição e velocidade"
          leftLabel="Posição"
          rightLabel="RPM"
          series={[
            { label: "Força enviada", data: report.charts.step_input, color: C.input, step: true },
            { label: "Posição", data: report.charts.position, color: C.raw },
            { label: "Posição (suavizada)", data: report.charts.position_smooth, color: C.smooth, width: 2 },
            { label: "Velocidade", data: report.charts.velocity, color: C.vraw, axis: "right" },
            { label: "Velocidade (suavizada)", data: report.charts.velocity_smooth, color: C.v, axis: "right", width: 2 },
          ]}
        />
        <Chart
          title="Degrau: aceleração"
          leftLabel="Força"
          rightLabel="RPM/s"
          series={[
            { label: "Força enviada", data: report.charts.step_input, color: C.input, step: true },
            { label: "Aceleração", data: report.charts.accel, color: C.araw, axis: "right" },
            { label: "Aceleração (suavizada)", data: report.charts.accel_smooth, color: C.a, axis: "right", width: 2 },
          ]}
        />
      </section>
    {:else}
      <section class="card empty-bench">
        <p>Ainda não há resultados. Rode os testes ou importe um CSV (deste app ou do Oversteer antigo).</p>
      </section>
    {/if}
  {/if}
</div>

<style>
  .bench { padding: 18px 22px 22px; display: grid; gap: 18px; }
  .card { background: var(--card); border: 1px solid var(--line); border-radius: 14px; padding: 18px; }
  h2 { margin: 0 0 6px; font-size: 15px; font-weight: 600; }
  p { margin: 6px 0; font-size: 13px; line-height: 1.5; color: #c9cedb; }
  .muted { color: var(--muted); }
  .banner { padding: 10px 14px; border-radius: 10px; background: #3a1a1d; border: 1px solid #5c2a2f; color: #ffb4b4; font-size: 13px; }
  .toolbar { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; flex-wrap: wrap; }
  .actions { display: flex; gap: 8px; align-items: center; margin-top: 4px; }
  button {
    font: inherit; font-size: 13px; border-radius: 8px; padding: 7px 12px; cursor: pointer;
    border: 1px solid var(--line); background: var(--card); color: var(--text);
  }
  button:disabled { opacity: 0.5; cursor: default; }
  button.primary { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 600; }
  button.ghost { background: transparent; }
  button.big { padding: 10px 22px; font-size: 14px; }
  .run { max-width: 640px; }
  .steps { list-style: none; display: flex; gap: 18px; padding: 0; margin: 0 0 18px; font-size: 12px; color: var(--muted); }
  .steps li { display: flex; align-items: center; gap: 7px; }
  .steps span { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; background: #1c2029; border: 1px solid var(--line); font-size: 11px; }
  .steps li.active { color: var(--text); }
  .steps li.active span { background: var(--accent); border-color: var(--accent); color: #fff; }
  .steps li.done span { background: #1e3a2c; border-color: #2c5a42; color: var(--throttle); }
  .checklist { margin: 8px 0 16px; padding-left: 18px; font-size: 13px; line-height: 1.7; color: #c9cedb; }
  .meter { height: 10px; background: #1c2029; border: 1px solid var(--line); border-radius: 999px; overflow: hidden; margin: 14px 0 4px; }
  .meter div { height: 100%; background: var(--accent); transition: width 80ms linear; }
  .spinner { width: 28px; height: 28px; margin: 14px 0; border-radius: 50%; border: 3px solid #262b37; border-top-color: var(--accent); animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .metrics { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 10px; }
  .metric { background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 12px 14px; display: grid; gap: 2px; }
  .m-label { font-size: 11px; color: var(--muted); }
  .m-value { font-size: 22px; font-weight: 650; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; }
  .m-value small { font-size: 12px; font-weight: 500; color: var(--muted); margin-left: 4px; }
  .m-hint { font-size: 11px; color: #6f778a; }
  .charts { display: grid; grid-template-columns: repeat(auto-fit, minmax(420px, 1fr)); gap: 14px; }
  .empty-bench p { color: var(--muted); }
</style>
