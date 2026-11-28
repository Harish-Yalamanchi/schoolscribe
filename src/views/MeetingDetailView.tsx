import { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { ArrowLeft, Copy, FileDown, FolderOpen, Trash2, VolumeX } from "lucide-react";
import { api, RETENTION_DAYS, type Meeting, type SegmentRow } from "../api";
import { EmailCard } from "../components/EmailCard";
import { FixNameCard } from "../components/FixNameCard";
import { Button, Card } from "../components/ui";
import { useToast } from "../components/Toast";
import { SpeakerTag, SpeakersPanel } from "../components/Speakers";
import { SummaryCard } from "../components/SummaryCard";
import { deletesOn, errorMessage, exportFileName, formatDateTime, formatDuration, formatStamp } from "../lib/format";

export function MeetingDetailView({ id, onBack, onDeleted, autoSummarize = false }: { id: string; onBack: () => void; onDeleted: () => void; autoSummarize?: boolean }) {
  const toast = useToast();
  const [meeting, setMeeting] = useState<Meeting | null>(null);
  const [segments, setSegments] = useState<SegmentRow[]>([]);
  const [title, setTitle] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<null | "meeting" | "audio">(null);
  const [summary, setSummary] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .getMeeting(id)
      .then((r) => {
        if (!alive) return;
        setMeeting(r.meeting);
        setSegments(r.segments);
        setSummary(r.summary);
        setTitle(r.meeting.title);
      })
      .catch((e) => alive && setLoadError(errorMessage(e, "Couldn't open this meeting.")));
    return () => {
      alive = false;
    };
  }, [id]);

  const saveTitle = async () => {
    const t = title.trim();
    if (!meeting || t === meeting.title) return setTitle(meeting?.title ?? "");
    if (!t) {
      setTitle(meeting.title);
      return toast.error("A meeting needs a title.");
    }
    try {
      await api.renameMeeting(id, t);
      setMeeting({ ...meeting, title: t });
      setTitle(t);
      toast.success("Title saved.");
    } catch (e) {
      setTitle(meeting.title);
      toast.error(errorMessage(e, "Couldn't rename the meeting."));
    }
  };

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(await api.meetingText(id));
      toast.success("Transcript copied.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't copy the transcript."));
    }
  };

  const exportAs = async (format: "txt" | "md") => {
    try {
      const path = await save({
        defaultPath: exportFileName(meeting?.title ?? "Meeting", format),
        filters: [{ name: format === "md" ? "Markdown" : "Text", extensions: [format] }],
      });
      if (!path) return;
      await api.exportMeeting(id, format, path);
      toast.success("Exported.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't export the meeting."));
    }
  };

  const remove = async () => {
    try {
      const r = await api.deleteMeeting(id);
      if (r.filePending) {
        toast.error("Meeting deleted. Its audio file is open in another program; SummaryAI will delete it as soon as it can.");
      } else {
        toast.success("Meeting and audio deleted.");
      }
      onDeleted();
    } catch (e) {
      setConfirming(null);
      toast.error(errorMessage(e, "Couldn't delete the meeting."));
    }
  };

  const removeAudio = async () => {
    setConfirming(null);
    try {
      const r = await api.deleteAudio(id);
      if (meeting) setMeeting({ ...meeting, audioPath: "" });
      if (r.filePending) toast.error("The audio file is open in another program; SummaryAI will delete it as soon as it can.");
      else toast.success("Audio deleted. The transcript and minutes are kept.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't delete the audio."));
    }
  };

  const openFolder = () =>
    api.openRecordingsFolder().catch((e) => toast.error(errorMessage(e, "Couldn't open the recordings folder.")));

  return (
    <div className="max-w-3xl">
      <button onClick={onBack} className="mb-4 inline-flex items-center gap-1.5 text-sm font-medium text-muted hover:text-ink">
        <ArrowLeft className="size-4" aria-hidden /> All meetings
      </button>
      {loadError ? (
        <p role="alert" className="text-danger">{loadError}</p>
      ) : !meeting ? (
        <p className="text-muted">Loading…</p>
      ) : (
        <>
          <label htmlFor="mt" className="sr-only">Meeting title</label>
          <input
            id="mt"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={saveTitle}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            className="w-full rounded-lg border border-transparent bg-transparent px-2 py-1 text-2xl font-semibold hover:border-line focus:border-line focus:bg-surface"
          />
          <p className="mt-1 px-2 text-sm text-muted">
            {formatDateTime(meeting.startedAt)} · {formatDuration(meeting.durationMs)}
            {meeting.status === "interrupted" && " · Interrupted (the app closed before this meeting was finished)"}
            {" · "}
            {deletesOn(meeting.startedAt, RETENTION_DAYS)} (automatic)
            {meeting.audioPath === "" && " · Audio deleted"}
          </p>
          <div className="my-5 flex flex-wrap gap-2">
            <Button onClick={copy}><Copy className="size-4" aria-hidden />Copy</Button>
            <Button onClick={() => exportAs("txt")}><FileDown className="size-4" aria-hidden />Export .txt</Button>
            <Button onClick={() => exportAs("md")}><FileDown className="size-4" aria-hidden />Export .md</Button>
            <Button onClick={openFolder}><FolderOpen className="size-4" aria-hidden />Open recordings folder</Button>
            <span className="ml-auto" />
            {meeting.audioPath !== "" && (
              <Button variant="ghost" className="!text-danger" onClick={() => setConfirming("audio")}>
                <VolumeX className="size-4" aria-hidden />Delete audio now
              </Button>
            )}
            <Button variant="ghost" className="!text-danger" onClick={() => setConfirming("meeting")}>
              <Trash2 className="size-4" aria-hidden />Delete
            </Button>
          </div>
          {confirming && (
            <div role="alertdialog" aria-label="Confirm delete" className="mb-5 flex flex-wrap items-center gap-3 rounded-lg border border-danger bg-surface p-4 text-sm">
              <p className="flex-1">
                {confirming === "meeting"
                  ? "Delete this meeting, its transcript, minutes and audio recording? This can't be undone."
                  : "Delete the audio recording now? The transcript and minutes stay; speaker clips and Identify speakers won't work any more. This can't be undone."}
              </p>
              <Button onClick={() => setConfirming(null)}>Keep it</Button>
              <Button variant="danger" onClick={confirming === "meeting" ? remove : removeAudio}>Delete</Button>
            </div>
          )}
          {segments.length > 0 && (
            <FixNameCard
              meetingId={id}
              onFixed={(s, segs) => {
                setSummary(s);
                setSegments(segs);
              }}
            />
          )}
          <SpeakersPanel meetingId={id} segments={segments} onSegments={setSegments} hasAudio={meeting.audioPath !== ""} />
          <SummaryCard meetingId={id} template={meeting.template} summary={summary} hasTranscript={segments.length > 0} onSummary={setSummary} autoStart={autoSummarize && !summary && segments.length > 0} />
          {summary && <EmailCard key={id} meetingId={id} summary={summary} segments={segments} />}
          <Card>
            <h2 className="mb-3 text-sm font-semibold">Transcript</h2>
            {segments.length === 0 ? (
              <p className="text-sm text-muted">No speech was transcribed in this meeting.</p>
            ) : (
              <div className="space-y-2">
                {segments.map((s) => (
                  <p key={s.id} className="text-[15px] leading-relaxed">
                    <span className="mr-2 font-mono text-xs text-muted">{formatStamp(s.startMs)}</span>
                <SpeakerTag name={s.speaker} />
                    {s.text}
                  </p>
                ))}
              </div>
            )}
          </Card>
        </>
      )}
    </div>
  );
}
