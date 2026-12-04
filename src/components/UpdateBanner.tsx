import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { api, events, type UpdateInfo } from "../api";
import { errorMessage } from "../lib/format";
import { useRecording } from "../lib/recording";
import { useToast } from "./Toast";
import { Button } from "./ui";

/** "SchoolScribe 0.7.1 is ready. Restart now · Later". Shown only for a downloaded, verified
 *  update; never while recording. Nothing installs until "Restart now" is clicked. "Later" hides
 *  it until the next start. */
export function UpdateBanner() {
  const toast = useToast();
  const { active } = useRecording();
  const [ready, setReady] = useState<UpdateInfo | null>(null);
  const [later, setLater] = useState(false);
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    api
      .updateStatus()
      .then((s) => s.ready && setReady(s.ready))
      .catch(() => undefined);
    const un = events.onUpdateReady(setReady);
    return () => {
      un.then((f) => f()).catch(() => undefined);
    };
  }, []);

  if (!ready || later || active) return null;

  const restart = async () => {
    setInstalling(true);
    try {
      await api.updateInstall(); // restarts the app on success
    } catch (e) {
      toast.error(errorMessage(e, "The update couldn't be installed. SchoolScribe will try again later."));
      setInstalling(false);
    }
  };

  return (
    <div role="status" className="flex flex-wrap items-center gap-3 border-b border-line bg-tint px-5 py-2 text-sm">
      <RefreshCw className="size-4 shrink-0 text-primary" aria-hidden />
      <p className="flex-1 font-medium" title={ready.notes || undefined}>
        SchoolScribe {ready.version} is ready.
      </p>
      <Button variant="primary" disabled={installing} onClick={restart}>
        {installing ? "Restarting…" : "Restart now"}
      </Button>
      <Button disabled={installing} onClick={() => setLater(true)}>
        Later
      </Button>
    </div>
  );
}
