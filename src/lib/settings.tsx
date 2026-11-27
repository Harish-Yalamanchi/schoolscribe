import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { api, type Settings } from "../api";

interface SettingsCtx {
  settings: Settings | null;
  update: (patch: Partial<Settings>) => Promise<void>;
}

const Ctx = createContext<SettingsCtx>({ settings: null, update: async () => {} });

export const useSettings = () => useContext(Ctx);

function applyTextSize(pct: number) {
  // Tailwind sizes are in rem, so scaling the root font scales the whole app.
  document.documentElement.style.fontSize = `${pct}%`;
}

export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings | null>(null);

  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        setSettings(s);
        applyTextSize(s.textSize);
      })
      .catch(() => {});
  }, []);

  const update = async (patch: Partial<Settings>) => {
    if (!settings) return;
    const saved = await api.saveSettings({ ...settings, ...patch });
    setSettings(saved);
    applyTextSize(saved.textSize);
  };

  return <Ctx.Provider value={{ settings, update }}>{children}</Ctx.Provider>;
}
