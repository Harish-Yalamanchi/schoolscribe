import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Mic, Pause, Play, Square, X, TriangleAlert } from "lucide-react";
import { api, type DeviceInfo, type Template } from "../api";
import { Button, Card, Meter, PageTitle } from "../components/ui";
import { formatStamp } from "../lib/format";
import { useModels } from "../lib/models";
import { useRecording } from "../lib/recording";
import { useToast } from "../components/Toast";
import { SpeakerTag } from "../components/Speakers";
import { useSettings } from "../lib/settings";
import { NoticeScreen } from "../components/NoticeScreen";
import { errorMessage } from "../lib/format";

function micLabel(d: DeviceInfo): string {
  let s = d.name;
  if (d.isRecommended) s += " (recommended)";
  if (d.isVirtual) s += " — virtual – may not pick up your voice";
  return s;
}

function pickDefaultMic(list: DeviceInfo[]): string {
  const pick =
    list.find((d) => d.isRecommended) ??
    list.find((d) => d.isSystemDefault && !d.isVirtual) ??
    list.find((d) => !d.isVirtual) ??
    list[0];
  return pick?.name ?? "";
}

export function RecordView({
  onStop,
  wantNotice = false,
  onNoticeHandled,
}: {
  onStop: () => void;
  wantNotice?: boolean;
  onNoticeHandled?: () => void;
}) {
  const models = useModels();
  const toast = useToast();
  const { rec, active, segments, drafts, notes, setNotes, notesState, levels, warning, dismissWarning, start, pause, resume, busy } =
    useRecording();
  const [title, setTitle] = useState("");
  const [mics, setMics] = useState<DeviceInfo[]>([]);
  const { settings } = useSettings();
  const [templates, setTemplates] = useState<Template[]>([]);
  const [template, setTemplate] = useState("staff");
  useEffect(() => {
    api.listTemplates().then(setTemplates).catch(() => setTemplates([]));
  }, []);
  const [showNotice, setShowNotice] = useState(false);
  const [starting, setStarting] = useState(false);
  // Another screen (the "an app is using the microphone" hint) asked to set up a recording.
  useEffect(() => {
    if (wantNotice) {
      setShowNotice(true);
      onNoticeHandled?.();
    }
  }, [wantNotice, onNoticeHandled]);
  const begin = async () => {
    setStarting(true);
    try {
      const consentToken = await api.confirmParticipantsTold();
      const ok = await start({ title: title.trim(), micName: mic || null, captureSystem: system, template, consentToken });
      if (ok) setShowNotice(false);
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't start recording."));
    } finally {
      setStarting(false);
    }
  };
  const [mic, setMic] = useState("");
  const [micsLoaded, setMicsLoaded] = useState(false);
  const [system, setSystem] = useState(true);

  useEffect(() => {
    let alive = true;
    api
      .listMicrophones()
      .then((l) => {
        if (!alive) return;
        setMics(l);
        setMic(pickDefaultMic(l));
      })
      .catch(() => alive && toast.error("Couldn't list your microphones. Check that one is plugged in and allowed in your computer's privacy settings."))
      .finally(() => alive && setMicsLoaded(true));
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Auto-scroll unless the user scrolled up.
  const listRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const onScroll = () => {
    const el = listRef.current;
    if (el) stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
  };
  useLayoutEffect(() => {
    const el = listRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [segments, drafts]);

  const warningBanner = warning && (
    <div role="alert" className="mb-4 flex items-start gap-3 rounded-lg border border-line border-l-4 border-l-danger bg-surface p-3 text-sm">
      <TriangleAlert className="mt-0.5 size-5 shrink-0 text-danger" aria-hidden />
      <p className="flex-1">{warning.message}</p>
      <button onClick={dismissWarning} aria-label="Dismiss warning" className="rounded p-0.5 text-muted hover:text-ink">
        <X className="size-4" />
      </button>
    </div>
  );

  if (!active) {
    if (!models.status) {
      return (
        <div>
          <PageTitle>Record</PageTitle>
          {models.error ? <p role="alert" className="text-danger">{models.error}</p> : <p className="text-muted">Loading…</p>}
        </div>
      );
    }
    if (!models.status.installed) {
      // Normally impossible: the setup screen installs it before the app opens.
      return (
        <div>
          <PageTitle>Record</PageTitle>
          <Card>
            <p className="text-sm">
              The speech model is missing, so recording isn't possible right now. Close and reopen SchoolScribe to
              download it again.
            </p>
          </Card>
        </div>
      );
    }
    const selected = mics.find((d) => d.name === mic);
    return (
      <div className="max-w-2xl">
        <PageTitle>Record</PageTitle>
        {warningBanner}
        {showNotice && settings && (
          <NoticeScreen script={settings.consentText} busy={starting || busy} onStart={begin} onCancel={() => setShowNotice(false)} />
        )}
        <Card className="space-y-5">
          <div>
            <label htmlFor="title" className="mb-1.5 block text-sm font-medium">Meeting title</label>
            <input
              id="title"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder="e.g. Year 5 planning"
              className="w-full rounded-lg border border-line bg-bg px-3 py-2.5 text-sm placeholder:text-muted"
            />
          </div>
          <div>
            <label htmlFor="template" className="mb-1.5 block text-sm font-medium">Type of meeting</label>
            <select
              id="template"
              value={template}
              onChange={(e) => setTemplate(e.target.value)}
              className="w-full rounded-lg border border-line bg-bg px-3 py-2.5 text-sm"
            >
              {templates.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
            </select>
            <p className="mt-1 text-xs text-muted">
              {templates.find((t) => t.id === template)?.description ?? ""} The minutes follow this layout; you can change it later.
            </p>
          </div>
          <div>
            <label htmlFor="mic" className="mb-1.5 block text-sm font-medium">Microphone</label>
            <select
              id="mic"
              value={mic}
              onChange={(e) => setMic(e.target.value)}
              disabled={mics.length === 0}
              className="w-full rounded-lg border border-line bg-bg px-3 py-2.5 text-sm"
            >
              {mics.length === 0 && <option value="">{micsLoaded ? "No microphone found" : "Looking for microphones…"}</option>}
              {mics.map((d) => (
                <option key={d.name} value={d.name}>{micLabel(d)}</option>
              ))}
            </select>
            {selected?.isVirtual && (
              <p className="mt-1.5 text-xs text-muted">This looks like a virtual microphone and may not pick up your voice.</p>
            )}
          </div>
          <label className="flex cursor-pointer items-start gap-3">
            <input
              type="checkbox"
              checked={system}
              onChange={(e) => setSystem(e.target.checked)}
              className="mt-0.5 size-5 accent-primary"
            />
            <span>
              <span className="block text-sm font-medium">Include call audio (Teams/Zoom)</span>
              <span className="block text-xs text-muted">Also records what you hear from other people on the call.</span>
            </span>
          </label>
          <Button
            variant="primary"
            className="w-full !py-4 text-lg"
            disabled={busy || !settings || (mics.length > 0 && !mic)}
            onClick={() => setShowNotice(true)}
          >
            <Mic className="size-6" aria-hidden />
            Next: tell everyone
          </Button>
          <p className="text-center text-xs text-muted">
            Next you'll see a notice to read out before recording starts. Meetings are deleted automatically after 21 days.
          </p>
        </Card>
      </div>
    );
  }

  const paused = rec.state === "paused";
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageTitle
        right={
          <div className="flex gap-2">
            <Button onClick={paused ? resume : pause} disabled={busy}>
              {paused ? <Play className="size-4" aria-hidden /> : <Pause className="size-4" aria-hidden />}
              {paused ? "Resume" : "Pause"}
            </Button>
            <Button variant="danger" onClick={onStop} disabled={busy}>
              <Square className="size-4" aria-hidden />
              Stop
            </Button>
          </div>
        }
      >
        {rec.meeting?.title || "Recording"}
      </PageTitle>
      {warningBanner}
      <Card className="mb-4 space-y-2">
        <Meter label={rec.micName ? "Microphone" : "Mic"} value={levels.mic} />
        <Meter label="Call audio" value={levels.system} />
        {rec.micName && <p className="text-xs text-muted">Using: {rec.micName}</p>}
      </Card>
      <div className="flex min-h-0 flex-1 gap-4">
        <Card className="flex min-h-0 min-w-0 flex-[3] flex-col !p-0">
          <h2 className="border-b border-line px-5 py-3 text-sm font-semibold">
            Live transcript
            <span className="ml-2 text-xs font-normal text-muted">Names are often misheard; you can fix them after the meeting.</span>
          </h2>
          <div ref={listRef} onScroll={onScroll} className="flex-1 space-y-2 overflow-y-auto px-5 py-4" aria-live="off">
            {segments.length === 0 && drafts.length === 0 ? (
              <p className="text-sm text-muted">{paused ? "Paused." : "Listening… text appears here a few seconds after people speak."}</p>
            ) : (
              <>
                {segments.map((s, i) => (
                  <p key={`${s.startMs}-${s.track}-${i}`} className="text-[15px] leading-relaxed">
                    <span className="mr-2 font-mono text-xs text-muted">{formatStamp(s.startMs)}</span>
                    <SpeakerTag name={s.speaker} />
                    {s.text}
                  </p>
                ))}
                {drafts.map((d) => (
                  <p key={`draft-${d.track}`} className="text-[15px] italic leading-relaxed text-muted" title="Being said now; the final text replaces this">
                    <span className="mr-2 font-mono text-xs not-italic">{formatStamp(d.startMs)}</span>
                    <SpeakerTag name={d.speaker} />
                    {d.text}…
                  </p>
                ))}
              </>
            )}
          </div>
        </Card>
        <Card className="flex min-h-0 min-w-[220px] flex-[2] flex-col !p-0">
          <h2 className="flex items-center justify-between border-b border-line px-5 py-3 text-sm font-semibold">
            <label htmlFor="live-notes">Your notes</label>
            <span className={`text-xs font-normal ${notesState === "error" ? "text-danger" : "text-muted"}`} aria-live="polite">
              {notesState === "saving" ? "Saving…" : notesState === "error" ? "Not saved — retrying when you type" : notes ? "Saved with this meeting" : ""}
            </span>
          </h2>
          <textarea
            id="live-notes"
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder="Type notes as you go. They're saved with the meeting and given to the summary model with the transcript."
            className="min-h-0 flex-1 resize-none rounded-b-xl bg-transparent px-5 py-4 text-[15px] leading-relaxed placeholder:text-muted focus:outline-none"
          />
        </Card>
      </div>
    </div>
  );
}
