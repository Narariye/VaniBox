/** @type {import('tailwindcss').Config} */
export default {
  darkMode: "class",
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        app: {
          bg: "var(--app-bg)",
          panel: "var(--app-panel)",
          rail: "var(--app-rail)",
          tile: "var(--app-tile)",
          "tile-active": "var(--app-tile-active)",
          border: "var(--app-border)",
          text: "var(--app-text)",
          muted: "var(--app-muted)",
          dim: "var(--app-dim)",
          accent: "var(--app-accent)",
          "accent-fg": "var(--app-accent-fg)",
          success: "var(--app-success)",
          warning: "var(--app-warning)",
          danger: "var(--app-danger)",
          "danger-fg": "var(--app-danger-fg)",
        },
      },
      fontFamily: {
        display: "var(--font-display)",
        body: "var(--font-body)",
        mono: "var(--font-mono)",
      },
    },
  },
  plugins: [],
};
