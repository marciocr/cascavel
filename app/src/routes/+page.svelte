<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Wheel = { id: string; name: string; max_range: number };

  let wheels = $state<Wheel[]>([]);
  let error = $state("");

  invoke<Wheel[]>("supported_wheels")
    .then((list) => (wheels = list))
    .catch((e) => (error = String(e)));
</script>

<main>
  <header>
    <h1>Oversteer</h1>
    <p class="sub">Fase 0 — esqueleto Rust + Tauri. Detecção do volante chega na fase 1.</p>
  </header>

  {#if error}
    <p class="error">{error}</p>
  {:else}
    <section>
      <h2>Volantes suportados <span class="count">{wheels.length}</span></h2>
      <ul>
        {#each wheels as w (w.id)}
          <li>
            <span class="name">{w.name}</span>
            <span class="meta">{w.id} · {w.max_range}°</span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</main>

<style>
  :global(body) {
    margin: 0;
    font-family: Inter, system-ui, sans-serif;
    background: #0f1115;
    color: #e6e8ee;
  }
  main { max-width: 760px; margin: 0 auto; padding: 32px 24px; }
  h1 { margin: 0; font-size: 28px; letter-spacing: -0.02em; }
  .sub { margin: 4px 0 24px; color: #8b93a7; }
  h2 { font-size: 15px; font-weight: 600; color: #b8bfd0; display: flex; gap: 8px; align-items: center; }
  .count { background: #222733; border-radius: 999px; padding: 1px 8px; font-size: 12px; }
  ul { list-style: none; padding: 0; margin: 0; display: grid; gap: 6px; }
  li {
    display: flex; justify-content: space-between; gap: 16px;
    background: #171a21; border: 1px solid #232835; border-radius: 10px; padding: 10px 14px;
  }
  .meta { color: #8b93a7; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .error { color: #ff6b6b; }
</style>
