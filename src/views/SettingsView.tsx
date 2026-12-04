import { useEffect, useState, type ReactNode } from "react";
import { Card, PageTitle } from "../components/ui";
import { ModelsCard } from "../components/ModelsCard";
import { useToast } from "../components/Toast";
import { useSettings } from "../lib/settings";
import { errorMessage } from "../lib/format";
import { api, RETENTION_DAYS, type PendingDeletion, type Settings } from "../api";
import { Button } from "../components/ui";
import { X } from "lucide-react";

function Row({ label, hint, control, id }: { label: string; hint?: string; control: ReactNode; id: string }) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-3 py-3 first:pt-0 last:pb-0">
      <div className="min-w-0 flex-1">
        <label htmlFor={id} className="text-sm font-medium">{label}</label>
        {hint && <p className="mt-0.5 text-xs text-muted">{hint}</p>}
      </div>
      {control}
    </div>
  );
}

function Toggle({ id, checked, onChange }: { id: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <input
      id={id}
      type="checkbox"
      role="switch"
      checked={checked}
      onChange={(e) => onChange(e.target.checked)}
      className="mt-1 size-5 accent-[var(--color-primary,#1E40FF)]"
    />
  );
}

const selectCls = "rounded-lg border border-line bg-surface px-3 py-1.5 text-sm";

export function SettingsView() {
  const toast = useToast();
  const { settings, update } = useSettings();
  const [consent, setConsent] = useState("");
  const [problems, setProblems] = useState<PendingDeletion[]>([]);
  const [version, setVersion] = useState("");
  useEffect(() => {
    api.deletionProblems().then(setProblems).catch(() => setProblems([]));
    api.updateStatus().then((s) => setVersion(s.currentVersion)).catch(() => undefined);
  }, []);

  useEffect(() => {
    if (settings) setConsent(settings.consentText);
  }, [settings?.consentText]);

  const set = async (patch: Partial<Settings>) => {
    try {
      await update(patch);
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't save the setting."));
    }
  };

  return (
    <div className="max-w-2xl space-y-5">
      <PageTitle>Settings</PageTitle>

      {settings && (
        <>
          <Card>
            <h2 className="mb-3 text-lg font-semibold">Privacy and storage</h2>
            <div className="divide-y divide-line">
              <div className="py-3 first:pt-0">
                <p className="text-sm font-medium">Meetings are deleted automatically after {RETENTION_DAYS} days</p>
                <p className="mt-0.5 text-xs text-muted">
                  The transcript, minutes and audio recording are removed {RETENTION_DAYS} days after the meeting, when
                  SchoolScribe starts and every hour while it is open. Copy or export anything you need to keep into your
                  school's system before then. You can also delete the audio or a whole meeting yourself at any time.
                </p>
                {problems.length > 0 && (
                  <div role="alert" className="mt-3 rounded-lg border border-danger p-3 text-xs">
                    <p className="font-medium text-danger">
                      {problems.length} recording{problems.length > 1 ? "s" : ""} could not be deleted yet. SchoolScribe keeps trying every hour.
                    </p>
                    <ul className="mt-1 list-disc pl-4 text-muted">
                      {problems.slice(0, 5).map((p) => (
                        <li key={p.path} className="break-all">{p.path} — {p.lastError ?? "unknown problem"}</li>
                      ))}
                    </ul>
                    <Button className="mt-2" onClick={() => api.openRecordingsFolder().catch(() => undefined)}>Open the recordings folder</Button>
                  </div>
                )}
              </div>
              <div className="py-3">
                <label htmlFor="consent-text" className="text-sm font-medium">Recording notice</label>
                <p className="mt-0.5 text-xs text-muted">
                  Shown before every recording, to read out and paste in the chat.
                </p>
                <textarea
                  id="consent-text"
                  rows={4}
                  value={consent}
                  onChange={(e) => setConsent(e.target.value)}
                  onBlur={() => consent !== settings.consentText && set({ consentText: consent })}
                  className="mt-1.5 w-full rounded-lg border border-line bg-surface px-3 py-2 text-sm"
                />
              </div>
              <Row
                id="mic-hints"
                label="Offer to record when another app uses the microphone"
                hint="When Teams, Zoom, a browser call or any other app starts using the microphone, SchoolScribe asks if you want to record — and asks whether to stop when it stops. It never records or stops by itself. It only looks at which apps use the microphone (Windows sound settings), never at what they hear. Windows only for now."
                control={<Toggle id="mic-hints" checked={settings.micActivityHints} onChange={(v) => set({ micActivityHints: v })} />}
              />
              <div className="py-3 last:pb-0">
                <p className="text-sm font-medium">No internet use except model downloads and updates</p>
                <p className="mt-0.5 text-xs text-muted">
                  SchoolScribe has no analytics or telemetry. It connects to the internet only to download its AI models
                  and, once a day, to check github.com for a signed update. Recordings, transcripts, minutes and emails
                  never leave this laptop.
                </p>
              </div>
            </div>
          </Card>

          <Card>
            <h2 className="mb-1 text-lg font-semibold">Parent email name check</h2>
            <p className="mb-3 text-xs text-muted">
              Words you marked "always allow" (school terms the check flagged). They never override a name from the
              meeting or a name after Mr/Ms/Dr.
            </p>
            {settings.nameCheckAllow.length === 0 ? (
              <p className="text-sm text-muted">None yet.</p>
            ) : (
              <ul className="flex flex-wrap gap-2">
                {settings.nameCheckAllow.map((w) => (
                  <li key={w} className="inline-flex items-center gap-1 rounded-md bg-tint px-2 py-1 text-sm">
                    {w}
                    <button
                      aria-label={`Stop allowing ${w}`}
                      onClick={() => set({ nameCheckAllow: settings.nameCheckAllow.filter((x) => x !== w) })}
                      className="text-muted hover:text-ink"
                    >
                      <X className="size-3.5" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Card>

          <Card>
            <h2 className="mb-3 text-lg font-semibold">Minutes</h2>
            <Row
              id="auto-sum"
              label="Write the minutes automatically when I stop recording"
              hint="Runs on this laptop at low priority. Off by default so the laptop stays free straight after a meeting."
              control={<Toggle id="auto-sum" checked={settings.autoSummary} onChange={(v) => set({ autoSummary: v })} />}
            />
          </Card>

          <Card>
            <h2 className="mb-3 text-lg font-semibold">Accessibility</h2>
            <Row
              id="text-size"
              label="Text size"
              control={
                <select id="text-size" className={selectCls} value={settings.textSize}
                  onChange={(e) => set({ textSize: Number(e.target.value) })}>
                  <option value={100}>Normal</option>
                  <option value={125}>Large (125%)</option>
                  <option value={150}>Extra large (150%)</option>
                </select>
              }
            />
          </Card>
        </>
      )}

      <ModelsCard />

      {settings && (
        <details className="rounded-xl border border-line bg-surface p-5">
          <summary className="cursor-pointer text-lg font-semibold">Advanced</summary>
          <div className="mt-3">
            <Row
              id="awake"
              label="Keep the laptop awake while recording"
              hint="Stops the computer sleeping in the middle of a meeting."
              control={<Toggle id="awake" checked={settings.keepAwake} onChange={(v) => set({ keepAwake: v })} />}
            />
          </div>
        </details>
      )}

      <Card>
        <h2 className="text-lg font-semibold">About</h2>
        <p className="mt-2 text-sm text-muted">
          SchoolScribe{version ? ` ${version}` : ""} — private, on-device. Speech: NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0) via sherpa-onnx. Minutes:
          Google Gemma 4 E2B (Apache 2.0) via llama.cpp. Speakers: WeSpeaker ResNet34 (CC-BY-4.0). The microphone is
          chosen automatically (virtual devices are skipped); you can change it on the Record screen.
        </p>
        <p className="mt-2 text-xs text-muted">
          Updates install automatically: a signed update downloads in the background and you choose when to restart.
        </p>
      </Card>
    </div>
  );
}
