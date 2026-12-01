import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { Card } from "./ui";
import { errorMessage } from "../lib/format";

/** The teacher's notes for a saved meeting. Saves itself a moment after typing stops, when the
 *  box loses focus, and when the page is left. */
export function NotesCard({ meetingId, notes, onNotes }: { meetingId: string; notes: string; onNotes: (text: string) => void }) {
  const [text, setText] = useState(notes);
  const [state, setState] = useState<"saved" | "saving" | "error">("saved");
  const [error, setError] = useState("");
  const pending = useRef<{ timer?: number; text: string | null }>({ text: null });

  const save = async () => {
    const p = pending.current;
    window.clearTimeout(p.timer);
    p.timer = undefined;
    if (p.text === null) return;
    const value = p.text;
    p.text = null;
    try {
      await api.saveNotes(meetingId, value);
      onNotes(value);
      if (pending.current.text === null) setState("saved");
    } catch (e) {
      pending.current.text ??= value;
      setState("error");
      setError(errorMessage(e, "Couldn't save your notes."));
    }
  };
  const saveRef = useRef(save);
  saveRef.current = save;

  // Leaving the page (or another meeting opening) saves what's pending.
  useEffect(() => () => void saveRef.current(), []);

  const change = (value: string) => {
    setText(value);
    setState("saving");
    pending.current.text = value;
    window.clearTimeout(pending.current.timer);
    pending.current.timer = window.setTimeout(() => void saveRef.current(), 800);
  };

  return (
    <Card className="mb-5">
      <div className="mb-2 flex items-center justify-between gap-3">
        <label htmlFor="notes-box" className="text-sm font-semibold">Notes</label>
        <span className={`text-xs ${state === "error" ? "text-danger" : "text-muted"}`} aria-live="polite">
          {state === "saving" ? "Saving…" : state === "error" ? error : text ? "Saved" : ""}
        </span>
      </div>
      <textarea
        id="notes-box"
        value={text}
        onChange={(e) => change(e.target.value)}
        onBlur={() => void save()}
        rows={Math.min(14, Math.max(4, text.split("\n").length + 1))}
        placeholder="Your own notes for this meeting. The summary model reads them together with the transcript."
        className="w-full resize-y rounded-lg border border-line bg-bg px-3 py-2.5 text-[15px] leading-relaxed placeholder:text-muted"
      />
    </Card>
  );
}
