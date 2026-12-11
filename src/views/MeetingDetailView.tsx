import { useEffect, useRef, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  CalendarDays,
  Clock,
  Copy,
  FileDown,
  FileText,
  FolderOpen,
  Mail,
  MessageCircleQuestionMark,
  NotebookPen,
  ScrollText,
  Timer,
  Trash2,
  Users,
  VolumeX,
} from "lucide-react";
import { api, events, RETENTION_DAYS, type AskSource, type Meeting, type SegmentRow } from "../api";
import { AskPanel } from "../components/AskPanel";
import { NotesCard } from "../components/NotesCard";
import { EmailCard } from "../components/EmailCard";
import { FixNameCard } from "../components/FixNameCard";
import { Button, Card } from "../components/ui";
import { useToast } from "../components/Toast";
import { SpeakerTag, SpeakersPanel } from "../components/Speakers";
import { SummaryCard } from "../components/SummaryCard";
import { deletesOn, errorMessage, exportFileName, formatDateTime, formatDuration, formatStamp } from "../lib/format";

type Tab = "summary" | "transcript" | "notes" | "ask" | "email";

export function MeetingDetailView({
  id,
  onBack,
  onDeleted,
  autoSummarize = false,
  focus = null,
}: {
  id: string;
  onBack: () => void;
  onDeleted: () => void;
  autoSummarize?: boolean;
  /** Open at this source (from Ask): a transcript moment, the notes or the minutes. */
  focus?: AskSource | null;
}) {
  const toast = useToast();
  const [meeting, setMeeting] = useState<Meeting | null>(null);
  const [segments, setSegments] = useState<SegmentRow[]>([]);
  const [title, setTitle] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<null | "meeting" | "audio">(null);
  const [summary, setSummary] = useState<string | null>(null);
  const [notes, setNotes] = useState("");
  const [writtenBy, setWrittenBy] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("summary");
  const flashTimer = useRef<number | undefined>(undefined);

  useEffect(() => {
    let alive = true;
    api
      .getMeeting(id)
      .then((r) => {
        if (!alive) return;
        setMeeting(r.meeting);
        setSegments(r.segments);
        setSummary(r.summary);
        setNotes(r.notes ?? "");
        setTitle(r.meeting.title);
      })
      .catch((e) => alive && setLoadError(errorMessage(e, "Couldn't open this meeting.")));
    return () => {
      alive = false;
    };
  }, [id]);

  // Speakers are told apart by themselves after a recording: show the names when they arrive.
  useEffect(() => {
    let alive = true;
    const off = events.onSpeakersUpdated((meetingId) => {
      if (meetingId !== id) return;
      api
        .getMeeting(id)
        .then((r) => alive && setSegments(r.segments))
        .catch(() => {});
    });
    return () => {
      alive = false;
      void off.then((f) => f());
    };
  }, [id]);

  /** Scrolls to an element (once its tab shows) and highlights it for a moment. */
  const flashAt = (goal: string) => {
    setFlash(goal);
    window.setTimeout(() => document.getElementById(goal)?.scrollIntoView({ behavior: "smooth", block: "center" }), 30);
    window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setFlash(null), 2500);
  };

  /** Opens the transcript at the line being said at `ms`. Times in the minutes are whole seconds, so a
   *  line starting later in that second counts too. */
  const jumpToTime = (ms: number, slack = 999) => {
    setTab("transcript");
    let best: SegmentRow | undefined;
    for (const seg of segments) if (seg.startMs <= ms + slack) best = seg;
    const goal = best ?? segments[0];
    if (goal) flashAt(`seg-${goal.id}`);
  };

  /** Opens a source from an Ask answer. */
  const jumpTo = (src: AskSource) => {
    if (src.kind === "notes" || src.kind === "summary") {
      setTab(src.kind);
      flashAt(`${src.kind}-section`);
    } else if (src.startMs !== null) jumpToTime(src.startMs, 0);
    else setTab("transcript");
  };
  const flashCls = (key: string) => (flash === key ? "rounded-xl ring-2 ring-primary ring-offset-2 ring-offset-bg" : "");

  // Opened from an Ask answer: go to the source once the meeting has loaded.
  const focused = useRef(false);
  useEffect(() => {
    if (!focus || focused.current || !meeting) return;
    focused.current = true;
    window.setTimeout(() => jumpTo(focus), 50);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus, meeting]);
  useEffect(() => () => window.clearTimeout(flashTimer.current), []);

  // Which model wrote the summary (or "Edited by you"); refreshed whenever the summary changes.
  useEffect(() => {
    let alive = true;
    if (!summary) {
      setWrittenBy(null);
      return;
    }
    api
      .summaryWrittenBy(id)
      .then((w) => alive && setWrittenBy(w))
      .catch(() => alive && setWrittenBy(null));
    return () => {
      alive = false;
    };
  }, [id, summary]);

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
        toast.error("Meeting deleted. Its audio file is open in another program; SchoolScribe will delete it as soon as it can.");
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
      if (r.filePending) toast.error("The audio file is open in another program; SchoolScribe will delete it as soon as it can.");
      else toast.success("Audio deleted. The transcript and minutes are kept.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't delete the audio."));
    }
  };

  const openFolder = () =>
    api.openRecordingsFolder().catch((e) => toast.error(errorMessage(e, "Couldn't open the recordings folder.")));

  const tabs: Array<{ id: Tab; label: string; Icon: typeof ScrollText; badge?: string }> = [
    { id: "summary", label: "Summary", Icon: ScrollText, badge: summary ? undefined : "not written" },
    { id: "transcript", label: "Transcript", Icon: FileText, badge: segments.length ? String(segments.length) : undefined },
    { id: "notes", label: "Notes", Icon: NotebookPen, badge: notes.trim() ? "•" : undefined },
    { id: "ask", label: "Ask", Icon: MessageCircleQuestionMark },
    { id: "email", label: "Email", Icon: Mail },
  ];
  const onTabKey = (e: React.KeyboardEvent) => {
    const i = tabs.findIndex((t) => t.id === tab);
    if (e.key === "ArrowRight") setTab(tabs[(i + 1) % tabs.length].id);
    else if (e.key === "ArrowLeft") setTab(tabs[(i - 1 + tabs.length) % tabs.length].id);
    else return;
    e.preventDefault();
  };
  const speakerCount = new Set(segments.map((s) => s.speaker).filter(Boolean)).size;

  return (
    <div className="max-w-4xl">
      <button onClick={onBack} className="mb-3 inline-flex items-center gap-1.5 text-sm font-medium text-muted hover:text-ink">
        <ArrowLeft className="size-4" aria-hidden /> All meetings
      </button>
      {loadError ? (
        <p role="alert" className="text-danger">{loadError}</p>
      ) : !meeting ? (
        <p className="text-muted">Loading…</p>
      ) : (
        <>
          <Card className="mb-4 !p-4">
            <label htmlFor="mt" className="sr-only">Meeting title</label>
            <input
              id="mt"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              onBlur={saveTitle}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
              title="Click to rename"
              className="-mx-2 w-full rounded-lg border border-transparent bg-transparent px-2 py-1 text-2xl font-semibold hover:border-line focus:border-line focus:bg-bg"
            />
            <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1.5 text-sm text-muted">
              <span className="inline-flex items-center gap-1.5"><CalendarDays className="size-4" aria-hidden />{formatDateTime(meeting.startedAt)}</span>
              <span className="inline-flex items-center gap-1.5"><Clock className="size-4" aria-hidden />{formatDuration(meeting.durationMs)}</span>
              {speakerCount > 0 && (
                <span className="inline-flex items-center gap-1.5"><Users className="size-4" aria-hidden />{speakerCount} {speakerCount === 1 ? "speaker" : "speakers"}</span>
              )}
              <span className="inline-flex items-center gap-1.5" title="Every meeting is deleted automatically 21 days after it was recorded">
                <Timer className="size-4" aria-hidden />{deletesOn(meeting.startedAt, RETENTION_DAYS)}
              </span>
              {meeting.status === "interrupted" && (
                <span className="rounded-md bg-tint px-2 py-0.5 text-xs font-semibold text-danger" title="The app closed before this meeting was finished">Interrupted</span>
              )}
              {meeting.audioPath === "" && <span className="rounded-md bg-tint px-2 py-0.5 text-xs font-semibold">Audio deleted</span>}
            </div>
            <div className="mt-4 flex flex-wrap gap-2 border-t border-line pt-3">
              <Button onClick={copy}><Copy className="size-4" aria-hidden />Copy</Button>
              <Button onClick={() => exportAs("txt")}><FileDown className="size-4" aria-hidden />.txt</Button>
              <Button onClick={() => exportAs("md")}><FileDown className="size-4" aria-hidden />.md</Button>
              <Button variant="ghost" onClick={openFolder} title="Open recordings folder"><FolderOpen className="size-4" aria-hidden />Recordings folder</Button>
              <span className="ml-auto" />
              {meeting.audioPath !== "" && (
                <Button variant="ghost" className="!text-danger" onClick={() => setConfirming("audio")}>
                  <VolumeX className="size-4" aria-hidden />Delete audio
                </Button>
              )}
              <Button variant="ghost" className="!text-danger" onClick={() => setConfirming("meeting")}>
                <Trash2 className="size-4" aria-hidden />Delete
              </Button>
            </div>
            {confirming && (
              <div role="alertdialog" aria-label="Confirm delete" className="mt-3 flex flex-wrap items-center gap-3 rounded-lg border border-danger bg-bg p-4 text-sm">
                <p className="flex-1">
                  {confirming === "meeting"
                    ? "Delete this meeting, its transcript, notes, minutes and audio recording? This can't be undone."
                    : "Delete the audio recording now? The transcript and minutes stay; speaker clips and Identify speakers won't work any more. This can't be undone."}
                </p>
                <Button onClick={() => setConfirming(null)}>Keep it</Button>
                <Button variant="danger" onClick={confirming === "meeting" ? remove : removeAudio}>Delete</Button>
              </div>
            )}
          </Card>

          <div role="tablist" aria-label="Meeting" onKeyDown={onTabKey} className="sticky -top-6 z-10 -mx-1 mb-4 flex gap-1 overflow-x-auto overflow-y-hidden border-b border-line bg-bg px-1 pt-2">
            {tabs.map(({ id: t, label, Icon, badge }) => {
              const on = tab === t;
              return (
                <button
                  key={t}
                  role="tab"
                  id={`tab-${t}`}
                  aria-selected={on}
                  aria-controls={`panel-${t}`}
                  tabIndex={on ? 0 : -1}
                  onClick={() => setTab(t)}
                  className={`-mb-px inline-flex items-center gap-2 whitespace-nowrap border-b-2 px-4 py-2.5 text-sm font-medium transition ${
                    on ? "border-primary text-primary" : "border-transparent text-muted hover:text-ink"
                  }`}
                >
                  <Icon className="size-4" aria-hidden />
                  {label}
                  {badge && (
                    <span className={`rounded-full px-1.5 text-xs ${on ? "bg-tint text-primary" : "bg-tint text-muted"}`}>{badge}</span>
                  )}
                </button>
              );
            })}
          </div>

          {/* Panels stay mounted (hidden) so work in progress — a summary being written, an answer,
              unsaved notes — survives switching tabs. */}
          <div role="tabpanel" id="panel-summary" aria-labelledby="tab-summary" hidden={tab !== "summary"}>
            <div id="summary-section" className={`scroll-mt-16 ${flashCls("summary-section")}`}>
              <SummaryCard
                meetingId={id}
                template={meeting.template}
                summary={summary}
                hasTranscript={segments.length > 0 || notes.trim() !== ""}
                onSummary={setSummary}
                onTime={segments.length > 0 ? (ms) => jumpToTime(ms) : undefined}
                onNameSpeakers={segments.some((s) => !s.speaker || s.speaker === "Others" || /^Speaker \d+$/.test(s.speaker)) ? () => setTab("transcript") : undefined}
                edited={writtenBy === "Edited by you"}
                autoStart={autoSummarize && !summary && (segments.length > 0 || notes.trim() !== "")}
              />
              {writtenBy && <p className="-mt-3 mb-5 px-1 text-xs text-muted">{writtenBy} · on this computer</p>}
            </div>
            {segments.length > 0 && (
              <FixNameCard
                meetingId={id}
                onFixed={(s, segs) => {
                  setSummary(s);
                  setSegments(segs);
                }}
              />
            )}
          </div>

          <div role="tabpanel" id="panel-transcript" aria-labelledby="tab-transcript" hidden={tab !== "transcript"}>
            <SpeakersPanel meetingId={id} segments={segments} onSegments={setSegments} hasAudio={meeting.audioPath !== ""} />
            <Card>
              {segments.length === 0 ? (
                <p className="text-sm text-muted">No speech was transcribed in this meeting.</p>
              ) : (
                <div className="space-y-1">
                  {segments.map((s, i) => {
                    const newSpeaker = i === 0 || segments[i - 1].speaker !== s.speaker;
                    return (
                      <div
                        key={s.id}
                        id={`seg-${s.id}`}
                        className={`flex scroll-mt-16 gap-3 rounded-md px-2 py-1 text-[15px] leading-relaxed transition-colors ${newSpeaker && i > 0 ? "mt-3" : ""} ${
                          flash === `seg-${s.id}` ? "bg-tint ring-2 ring-primary" : "hover:bg-tint/60"
                        }`}
                      >
                        <span className="w-14 shrink-0 pt-0.5 font-mono text-xs text-muted">{formatStamp(s.startMs)}</span>
                        <p className="min-w-0 flex-1">
                          {newSpeaker && s.speaker && (
                            <span className="mb-0.5 block">
                              <SpeakerTag name={s.speaker} />
                            </span>
                          )}
                          {s.text}
                        </p>
                      </div>
                    );
                  })}
                </div>
              )}
            </Card>
          </div>

          <div role="tabpanel" id="panel-notes" aria-labelledby="tab-notes" hidden={tab !== "notes"}>
            <div id="notes-section" className={`scroll-mt-16 ${flashCls("notes-section")}`}>
              <NotesCard meetingId={id} notes={notes} onNotes={setNotes} />
            </div>
          </div>

          <div role="tabpanel" id="panel-ask" aria-labelledby="tab-ask" hidden={tab !== "ask"}>
            <AskPanel meetingId={id} onOpenSource={jumpTo} />
          </div>

          <div role="tabpanel" id="panel-email" aria-labelledby="tab-email" hidden={tab !== "email"}>
            {summary ? (
              <EmailCard key={id} meetingId={id} summary={summary} segments={segments} />
            ) : (
              <Card>
                <p className="text-sm text-muted">Emails are drafted from the points in the summary. Write the summary first (Summary tab).</p>
              </Card>
            )}
          </div>
        </>
      )}
    </div>
  );
}
