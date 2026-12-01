import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  api,
  events,
  type Levels,
  type LiveSegment,
  type Meeting,
  type RecordingState,
  type RecordingWarning,
} from "../api";
import { errorMessage } from "./format";
import { applyDraft, clearDraft, draftList, insertLine, type Draft, type Drafts } from "./live";
import { useToast } from "../components/Toast";

const IDLE: RecordingState = { state: "idle", meeting: null, elapsedMs: 0, micName: null };

interface RecordingCtx {
  rec: RecordingState;
  active: boolean;
  elapsedMs: number;
  segments: LiveSegment[];
  /** Greyed "being said now" text, oldest first (never saved). */
  drafts: Draft[];
  /** Notes typed beside the live transcript; saved with the meeting. */
  notes: string;
  setNotes: (text: string) => void;
  /** "saving" while a save is pending, "error" if the last save failed. */
  notesState: "saved" | "saving" | "error";
  levels: Levels;
  warning: RecordingWarning | null;
  dismissWarning: () => void;
  start: (args: {
    title: string;
    micName: string | null;
    captureSystem: boolean;
    template: string | null;
    consentToken: string;
  }) => Promise<boolean>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  stop: () => Promise<Meeting | null>;
  busy: boolean;
}

const Ctx = createContext<RecordingCtx | null>(null);

export function useRecording(): RecordingCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("useRecording outside RecordingProvider");
  return c;
}

export function RecordingProvider({ children }: { children: ReactNode }) {
  const toast = useToast();
  const [rec, setRec] = useState<RecordingState>(IDLE);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [segments, setSegments] = useState<LiveSegment[]>([]);
  const [drafts, setDrafts] = useState<Drafts>({});
  const [notes, setNotesText] = useState("");
  const [notesState, setNotesState] = useState<"saved" | "saving" | "error">("saved");
  const notesRef = useRef({ text: "", meetingId: null as string | null, timer: 0 as number | undefined });
  const [levels, setLevels] = useState<Levels>({ mic: 0, system: 0 });
  const [warning, setWarning] = useState<RecordingWarning | null>(null);
  const [busy, setBusy] = useState(false);
  // Anchor for the local ticking timer.
  const anchor = useRef({ baseMs: 0, at: performance.now() });
  const segMeeting = useRef<string | null>(null);

  const applyState = useCallback((s: RecordingState) => {
    anchor.current = { baseMs: s.elapsedMs, at: performance.now() };
    setElapsedMs(s.elapsedMs);
    setRec(s);
    if (s.state === "idle") {
      setLevels({ mic: 0, system: 0 });
      setDrafts({});
    }
    notesRef.current.meetingId = s.meeting?.id ?? null;
  }, []);

  // Notes are saved to the meeting a moment after typing stops (and once more on Stop), so a
  // crash or power cut keeps them with the recording.
  const saveNotesNow = useCallback(async (): Promise<boolean> => {
    const n = notesRef.current;
    window.clearTimeout(n.timer);
    n.timer = undefined;
    if (!n.meetingId) return true;
    try {
      await api.saveNotes(n.meetingId, n.text);
      setNotesState("saved");
      return true;
    } catch {
      setNotesState("error");
      return false;
    }
  }, []);

  const setNotes = useCallback(
    (text: string) => {
      setNotesText(text);
      notesRef.current.text = text;
      setNotesState("saving");
      window.clearTimeout(notesRef.current.timer);
      notesRef.current.timer = window.setTimeout(() => void saveNotesNow(), 1000);
    },
    [saveNotesNow],
  );

  useEffect(() => {
    let alive = true;
    const unlisten: Array<() => void> = [];
    const keep = (p: Promise<() => void>) =>
      p.then((u) => (alive ? unlisten.push(u) : u())).catch(() => undefined);
    keep(events.onRecordingState(applyState));
    keep(
      events.onSegment((s) => {
        if (segMeeting.current !== s.meetingId) {
          segMeeting.current = s.meetingId;
          setSegments([s]);
          setDrafts({});
        } else {
          setSegments((prev) => insertLine(prev, s));
          setDrafts((prev) => clearDraft(prev, s.track));
        }
      }),
    );
    keep(
      events.onDraft((d) => {
        if (segMeeting.current !== null && segMeeting.current !== d.meetingId) return;
        setDrafts((prev) => applyDraft(prev, d));
      }),
    );
    keep(events.onLevels(setLevels));
    keep(events.onWarning(setWarning));
    api
      .recordingState()
      .then((s) => alive && applyState(s))
      .catch(() => undefined);
    return () => {
      alive = false;
      unlisten.forEach((u) => u());
    };
  }, [applyState]);

  // Local ticking while recording; frozen when paused.
  useEffect(() => {
    if (rec.state !== "recording") return;
    const id = window.setInterval(() => {
      setElapsedMs(anchor.current.baseMs + (performance.now() - anchor.current.at));
    }, 250);
    return () => window.clearInterval(id);
  }, [rec.state]);

  const refresh = useCallback(async () => {
    try {
      applyState(await api.recordingState());
    } catch {
      /* events will catch up */
    }
  }, [applyState]);

  const run = useCallback(
    async <T,>(fn: () => Promise<T>, fail: string): Promise<T | null> => {
      setBusy(true);
      try {
        return await fn();
      } catch (e) {
        toast.error(`${fail} ${errorMessage(e, "")}`.trim());
        return null;
      } finally {
        setBusy(false);
        void refresh();
      }
    },
    [toast, refresh],
  );

  const start: RecordingCtx["start"] = async (args) => {
    segMeeting.current = null;
    setSegments([]);
    setDrafts({});
    window.clearTimeout(notesRef.current.timer);
    notesRef.current = { text: "", meetingId: null, timer: undefined };
    setNotesText("");
    setNotesState("saved");
    setWarning(null);
    const m = await run(() => api.startRecording(args), "Couldn't start recording.");
    return m !== null;
  };
  const pause = async () => void (await run(() => api.pauseRecording(), "Couldn't pause."));
  const resume = async () => void (await run(() => api.resumeRecording(), "Couldn't resume."));
  const stop = async () => {
    const pendingNotes = notesRef.current.timer !== undefined || notesState === "error";
    if (pendingNotes && !(await saveNotesNow())) {
      toast.error("Your notes couldn't be saved. Copy them before stopping, then try Stop again.");
      return null;
    }
    const m = await run(() => api.stopRecording(), "Couldn't stop the recording.");
    if (m) {
      notesRef.current = { text: "", meetingId: null, timer: undefined };
      setNotesText("");
      setNotesState("saved");
    }
    return m;
  };

  const draftArr = useMemo(() => draftList(drafts), [drafts]);
  const active = rec.state === "recording" || rec.state === "paused" || rec.state === "starting" || rec.state === "stopping";

  return (
    <Ctx.Provider
      value={{
        rec,
        active,
        elapsedMs,
        segments,
        drafts: draftArr,
        notes,
        setNotes,
        notesState,
        levels,
        warning,
        dismissWarning: () => setWarning(null),
        start,
        pause,
        resume,
        stop,
        busy,
      }}
    >
      {children}
    </Ctx.Provider>
  );
}
