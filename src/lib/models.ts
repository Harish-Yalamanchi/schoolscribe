import { useCallback, useEffect, useRef, useState } from "react";
import { api, events, type DownloadProgress, type ModelStatus } from "../api";
import { errorMessage } from "./format";

/** Model install status + download with live progress. */
export function useModels() {
  const [status, setStatus] = useState<ModelStatus | null>(null);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [downloading, setDownloading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);

  const refresh = useCallback(async () => {
    try {
      const s = await api.modelStatus();
      if (alive.current) setStatus(s);
    } catch (e) {
      if (alive.current) setError(errorMessage(e, "Couldn't check the speech model."));
    }
  }, []);

  useEffect(() => {
    alive.current = true;
    void refresh();
    let un: (() => void) | undefined;
    events
      .onDownloadProgress((p) => alive.current && setProgress(p))
      .then((u) => (alive.current ? (un = u) : u()))
      .catch(() => undefined);
    return () => {
      alive.current = false;
      un?.();
    };
  }, [refresh]);

  const download = useCallback(async () => {
    setError(null);
    setProgress(null);
    setDownloading(true);
    try {
      await api.downloadModels();
    } catch (e) {
      setError(errorMessage(e, "The download didn't finish. Check your internet connection and try again."));
    } finally {
      setDownloading(false);
      setProgress(null);
      await refresh();
    }
  }, [refresh]);

  return { status, progress, downloading, error, download, refresh };
}
