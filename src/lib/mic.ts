import { useEffect, useState } from "react";
import { api, events, type MicStatus } from "../api";

const UNKNOWN: MicStatus = { state: "unknown", apps: [], reason: null };

/** Which other apps are using the microphone right now (from the Rust watcher). */
export function useMicStatus(): MicStatus {
  const [s, setS] = useState<MicStatus>(UNKNOWN);
  useEffect(() => {
    let alive = true;
    api.micActivity().then((v) => alive && setS(v)).catch(() => undefined);
    const un = events.onMicActivity((v) => alive && setS(v));
    return () => {
      alive = false;
      un.then((f) => f()).catch(() => undefined);
    };
  }, []);
  return s;
}

/** "Microsoft Teams", "Microsoft Teams and Google Chrome", "Zoom, Teams and Chrome". */
export function appList(apps: string[]): string {
  if (apps.length === 0) return "Another app";
  if (apps.length === 1) return apps[0];
  return `${apps.slice(0, -1).join(", ")} and ${apps[apps.length - 1]}`;
}
