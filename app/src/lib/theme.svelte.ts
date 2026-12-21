export type AccentId = "lime" | "amber" | "red" | "blue";

export type AccentPreset = {
  id: AccentId;
  label: string;
  color: string;
  ink: string;
  glow: string;
  soft: string;
  border: string;
  isDefault?: boolean;
};

export const ACCENT_PRESETS: AccentPreset[] = [
  {
    id: "lime",
    label: "Verde Cascavel",
    color: "#a3e635",
    ink: "#090c10",
    glow: "rgba(163, 230, 53, 0.22)",
    soft: "rgba(163, 230, 53, 0.12)",
    border: "rgba(163, 230, 53, 0.45)",
    isDefault: true,
  },
  {
    id: "amber",
    label: "Âmbar Racing",
    color: "#f59e0b",
    ink: "#090c10",
    glow: "rgba(245, 158, 11, 0.22)",
    soft: "rgba(245, 158, 11, 0.12)",
    border: "rgba(245, 158, 11, 0.45)",
  },
  {
    id: "red",
    label: "Vermelho Corsa",
    color: "#f43f5e",
    ink: "#ffffff",
    glow: "rgba(244, 63, 94, 0.24)",
    soft: "rgba(244, 63, 94, 0.13)",
    border: "rgba(244, 63, 94, 0.48)",
  },
  {
    id: "blue",
    label: "Azul Elétrico",
    color: "#38bdf8",
    ink: "#081018",
    glow: "rgba(56, 189, 248, 0.22)",
    soft: "rgba(56, 189, 248, 0.12)",
    border: "rgba(56, 189, 248, 0.45)",
  },
];

const STORAGE_KEY = "cascavel.accent";
const DEFAULT_ID: AccentId = "lime";

function findPreset(id: string | null | undefined): AccentPreset {
  return ACCENT_PRESETS.find((p) => p.id === id) ?? ACCENT_PRESETS[0];
}

function applyPreset(preset: AccentPreset) {
  if (typeof document === "undefined") return;
  const s = document.documentElement.style;
  s.setProperty("--accent", preset.color);
  s.setProperty("--accent-ink", preset.ink);
  s.setProperty("--accent-glow", preset.glow);
  s.setProperty("--accent-soft", preset.soft);
  s.setProperty("--accent-border", preset.border);
}

class ThemeState {
  accent = $state<AccentId>(DEFAULT_ID);

  get current(): AccentPreset {
    return findPreset(this.accent);
  }

  init(): () => void {
    if (typeof window === "undefined") return () => {};
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      const preset = findPreset(saved);
      this.accent = preset.id;
      applyPreset(preset);
    } catch {
      applyPreset(findPreset(DEFAULT_ID));
    }

    const onStorage = (e: StorageEvent) => {
      if (e.key !== STORAGE_KEY) return;
      const preset = findPreset(e.newValue);
      this.accent = preset.id;
      applyPreset(preset);
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }

  setAccent(id: AccentId) {
    const preset = findPreset(id);
    this.accent = preset.id;
    applyPreset(preset);
    if (typeof window !== "undefined") {
      try {
        window.localStorage.setItem(STORAGE_KEY, preset.id);
      } catch {
        // Ignore storage errors (e.g. restricted webview).
      }
    }
  }
}

export const theme = new ThemeState();
