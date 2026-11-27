import { useEffect, useState, type ReactNode } from "react";
import { Card, PageTitle } from "../components/ui";
import { ModelsCard } from "../components/ModelsCard";
import { useToast } from "../components/Toast";
import { useSettings } from "../lib/settings";
import { errorMessage } from "../lib/format";
import type { Settings } from "../api";

const DAYS: { value: number; label: string }[] = [
  { value: 0, label: "Never" },
  { value: 1, label: "After 1 day" },
  { value: 7, label: "After 7 days" },
  { value: 30, label: "After 30 days" },
  { value: 90, label: "After 90 days" },
  { value: 365, label: "After 1 year" },
];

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
              <Row
                id="del-audio"
                label="Delete meeting recordings"
                hint="Removes the audio file only; the transcript and minutes stay."
                control={
                  <select id="del-audio" className={selectCls} value={settings.deleteAudioAfterDays}
                    onChange={(e) => set({ deleteAudioAfterDays: Number(e.target.value) })}>
                    {DAYS.map((d) => <option key={d.value} value={d.value}>{d.label}</option>)}
                  </select>
                }
              />
              <Row
                id="del-meet"
                label="Delete whole meetings"
                hint="Removes the transcript, minutes and audio. Check your school's records policy first."
                control={
                  <select id="del-meet" className={selectCls} value={settings.deleteMeetingsAfterDays}
                    onChange={(e) => set({ deleteMeetingsAfterDays: Number(e.target.value) })}>
                    {DAYS.map((d) => <option key={d.value} value={d.value}>{d.label}</option>)}
                  </select>
                }
              />
              <Row
                id="consent"
                label="Remind me to tell everyone before recording"
                control={<Toggle id="consent" checked={settings.consentReminder} onChange={(v) => set({ consentReminder: v })} />}
              />
              {settings.consentReminder && (
                <div className="py-3">
                  <label htmlFor="consent-text" className="text-sm font-medium">Reminder wording</label>
                  <textarea
                    id="consent-text"
                    rows={3}
                    value={consent}
                    onChange={(e) => setConsent(e.target.value)}
                    onBlur={() => consent !== settings.consentText && set({ consentText: consent })}
                    className="mt-1.5 w-full rounded-lg border border-line bg-surface px-3 py-2 text-sm"
                  />
                  <p className="text-xs text-muted">The reminder is not proof of consent; follow your school's recording policy.</p>
                </div>
              )}
            </div>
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
              hint="Stops Windows sleeping in the middle of a meeting."
              control={<Toggle id="awake" checked={settings.keepAwake} onChange={(v) => set({ keepAwake: v })} />}
            />
          </div>
        </details>
      )}

      <Card>
        <h2 className="text-lg font-semibold">About</h2>
        <p className="mt-2 text-sm text-muted">
          SummaryAI 0.3 — private, on-device. Speech: NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0) via sherpa-onnx. Minutes:
          Google Gemma 4 E2B (Apache 2.0) via llama.cpp. Speakers: WeSpeaker ResNet34 (CC-BY-4.0). The microphone is
          chosen automatically (virtual devices are skipped); you can change it on the Record screen.
        </p>
      </Card>
    </div>
  );
}
