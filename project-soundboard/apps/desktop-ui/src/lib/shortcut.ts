import type React from "react";

type KeySource = Pick<KeyboardEvent | React.KeyboardEvent, "code" | "key" | "ctrlKey" | "shiftKey" | "altKey">;

export function formatKeyEvent(e: KeySource): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return null;

  let mainKey: string | null = null;
  const code = e.code || "";

  if (/^Digit([0-9])$/.test(code)) {
    mainKey = code.slice(5);
  } else if (/^Key([A-Z])$/.test(code)) {
    mainKey = code.slice(3);
  } else if (/^Numpad([0-9])$/.test(code)) {
    mainKey = `Numpad${code.slice(6)}`;
  } else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
    mainKey = code;
  } else {
    switch (code) {
      case "NumpadAdd":
        mainKey = "Numpad+";
        break;
      case "NumpadSubtract":
        mainKey = "Numpad-";
        break;
      case "NumpadMultiply":
        mainKey = "Numpad*";
        break;
      case "NumpadDivide":
        mainKey = "Numpad/";
        break;
      case "NumpadDecimal":
        mainKey = "Numpad.";
        break;
      case "Space":
        mainKey = "Space";
        break;
      case "Enter":
      case "NumpadEnter":
        mainKey = "Enter";
        break;
      case "Escape":
        mainKey = "Escape";
        break;
      case "Tab":
        mainKey = "Tab";
        break;
      case "Insert":
        mainKey = "Insert";
        break;
      case "Delete":
        mainKey = "Delete";
        break;
      case "Home":
        mainKey = "Home";
        break;
      case "End":
        mainKey = "End";
        break;
      case "PageUp":
        mainKey = "PageUp";
        break;
      case "PageDown":
        mainKey = "PageDown";
        break;
      case "ArrowUp":
        mainKey = "Up";
        break;
      case "ArrowDown":
        mainKey = "Down";
        break;
      case "ArrowLeft":
        mainKey = "Left";
        break;
      case "ArrowRight":
        mainKey = "Right";
        break;
      default:
        if (e.key.length === 1 && /^[a-z0-9]$/i.test(e.key)) {
          mainKey = e.key.toUpperCase();
        }
        break;
    }
  }

  if (!mainKey) return null;

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.shiftKey) parts.push("Shift");
  if (e.altKey) parts.push("Alt");
  parts.push(mainKey);
  return parts.join("+");
}
