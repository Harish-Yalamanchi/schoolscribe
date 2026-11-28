import { useEffect, useRef, useState } from "react";
import { Copy, Mic, MicOff } from "lucide-react";
import { Button } from "./ui";
import { useToast } from "./Toast";

/** Full-window participant notice shown before every recording. Start stays disabled until the
 *  teacher confirms they told everyone; Rust checks the one-use confirmation too. */
export function NoticeScreen({
  script,
  busy,
  onStart,
  onCancel,
}: {
  script: string;
  busy: boolean;
  onStart: () => void;
  onCancel: () => void;
}) {
  const toast = useToast();
  const [told, setTold] = useState(false);
  const box = useRef<HTMLInputElement>(null);

  const latest = useRef({ busy, onCancel });
  latest.current = { busy, onCancel };
  useEffect(() => {
    box.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !latest.current.busy) latest.current.onCancel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(script);
      toast.success("Notice copied. Paste it into the call chat.");
    } catch {
      toast.error("Couldn't copy the notice.");
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="notice-title"
      className="fixed inset-0 z-50 flex items-center justify-center overflow-y-auto bg-bg p-6"
    >
      <div className="w-full max-w-2xl space-y-6">
        <div className="flex items-center gap-4">
          <span className="flex size-14 shrink-0 items-center justify-center rounded-full bg-tint">
            <MicOff className="size-7 text-muted" aria-hidden />
          </span>
          <div>
            <h1 id="notice-title" className="text-3xl font-bold">Recording is off. Tell everyone first.</h1>
            <p className="mt-1 text-muted">Read this out, and paste it into the call chat for anyone online.</p>
          </div>
        </div>

        <blockquote className="rounded-xl border-2 border-primary bg-surface p-5 text-lg leading-relaxed">{script}</blockquote>

        <div className="flex flex-wrap gap-2">
          <Button onClick={copy}>
            <Copy className="size-4" aria-hidden />
            Copy for the call chat
          </Button>
          <span className="self-center text-xs text-muted">You can change this wording in Settings.</span>
        </div>

        <label className="flex cursor-pointer items-start gap-3 rounded-xl border border-line bg-surface p-4">
          <input
            ref={box}
            type="checkbox"
            checked={told}
            onChange={(e) => setTold(e.target.checked)}
            className="mt-1 size-6 shrink-0 accent-primary"
          />
          <span className="text-base font-medium">
            I have told everyone in the room and on the call that I'm recording, and nobody objected.
          </span>
        </label>

        <div className="flex gap-3">
          <Button onClick={onCancel} disabled={busy}>Back</Button>
          <Button variant="primary" className="flex-1 !py-4 text-lg" disabled={!told || busy} onClick={onStart}>
            <Mic className="size-6" aria-hidden />
            {busy ? "Starting…" : "Start recording"}
          </Button>
        </div>
        <p className="text-xs text-muted">
          This confirmation is for one recording and lasts 2 minutes. It is not proof of consent; follow your
          school's recording policy.
        </p>
      </div>
    </div>
  );
}
