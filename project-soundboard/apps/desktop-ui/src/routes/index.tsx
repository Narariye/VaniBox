import { useEffect, useState, type ReactElement } from "react";
import { Icons } from "../components/Icons";
import { SoundboardsPage } from "../features/soundboards/SoundboardsPage";
import { VoiceStudioPage } from "../features/voice-studio/VoiceStudioPage";
import { MixerPage } from "../features/mixer/MixerPage";
import { HotkeysPage } from "../features/hotkeys/HotkeysPage";
import { LibraryPage } from "../features/library/LibraryPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { RemotePage } from "../features/remote/RemotePage";
import { DiagnosticsPage } from "../features/diagnostics/DiagnosticsPage";

export interface AppRoute {
  path: string;
  label: string;
  icon: (props: { className?: string }) => ReactElement;
  element: ReactElement;
}

export const ROUTES: AppRoute[] = [
  { path: "soundboard", label: "Soundboard", icon: Icons.Grid, element: <SoundboardsPage /> },
  { path: "voice-studio", label: "Voice Studio", icon: Icons.Mic, element: <VoiceStudioPage /> },
  { path: "mixer", label: "Mixer", icon: Icons.Sliders, element: <MixerPage /> },
  { path: "hotkeys", label: "Hotkeys", icon: Icons.Keyboard, element: <HotkeysPage /> },
  { path: "library", label: "Library", icon: Icons.Library, element: <LibraryPage /> },
  { path: "settings", label: "Settings", icon: Icons.Settings, element: <SettingsPage /> },
  { path: "remote", label: "Remote", icon: Icons.Smartphone, element: <RemotePage /> },
  { path: "diagnostics", label: "Diagnostics", icon: Icons.Activity, element: <DiagnosticsPage /> },
];

export function useHashRoute(): AppRoute {
  const read = () => window.location.hash.replace(/^#\/?/, "");
  const [hash, setHash] = useState(read);
  useEffect(() => {
    const onChange = () => setHash(read());
    window.addEventListener("hashchange", onChange);
    return () => window.removeEventListener("hashchange", onChange);
  }, []);
  return ROUTES.find((r) => r.path === hash) ?? ROUTES[0];
}
