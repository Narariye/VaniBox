interface ToggleSwitchProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  ariaLabel?: string;
}

export function ToggleSwitch({ checked, onChange, ariaLabel }: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full transition-colors duration-100"
      style={{
        backgroundColor: checked ? "var(--app-accent)" : "var(--app-tile)",
        border: "var(--app-border-w) solid var(--app-border)",
      }}
    >
      <span
        className={`pointer-events-none inline-block h-4 w-4 rounded-full transition-transform duration-100 ${
          checked ? "translate-x-5" : "translate-x-0.5"
        }`}
        style={{
          backgroundColor: checked ? "var(--app-accent-fg)" : "var(--app-muted)",
        }}
      />
    </button>
  );
}
