import { create } from "zustand";

export type UiStyle = "signal" | "glass" | "cartoon";
export type ColorMode = "dark" | "light";

interface ThemeState {
  style: UiStyle;
  mode: ColorMode;
  setStyle: (style: UiStyle) => void;
  setMode: (mode: ColorMode) => void;
}

const STYLE_KEY = "ps_ui_style";
const MODE_KEY = "ps_ui_mode";

function applyDomTheme(style: UiStyle, mode: ColorMode) {
  const root = document.documentElement;
  root.setAttribute("data-style", style);
  root.classList.toggle("dark", mode === "dark");
}

function readInitialStyle(): UiStyle {
  const saved = localStorage.getItem(STYLE_KEY);
  if (saved === "signal" || saved === "glass" || saved === "cartoon") return saved;
  return "signal";
}

function readInitialMode(): ColorMode {
  const saved = localStorage.getItem(MODE_KEY);
  if (saved === "dark" || saved === "light") return saved;
  return "dark";
}

const initialStyle = readInitialStyle();
const initialMode = readInitialMode();
applyDomTheme(initialStyle, initialMode);

export const useThemeStore = create<ThemeState>((set, get) => ({
  style: initialStyle,
  mode: initialMode,
  setStyle: (style) => {
    localStorage.setItem(STYLE_KEY, style);
    applyDomTheme(style, get().mode);
    set({ style });
  },
  setMode: (mode) => {
    localStorage.setItem(MODE_KEY, mode);
    applyDomTheme(get().style, mode);
    set({ mode });
  },
}));
