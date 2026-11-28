import { useState } from "react";
import { SpellCheck } from "lucide-react";
import { api, type SegmentRow } from "../api";
import { Button } from "./ui";
import { useToast } from "./Toast";
import { errorMessage } from "../lib/format";

/** Notice that speech-to-text often mishears names, with a quick "Fix a name" (replace a wrong
 *  spelling everywhere in this meeting's summary and, if ticked, its transcript). */
export function FixNameCard({
  meetingId,
  onFixed,
}: {
  meetingId: string;
  onFixed: (summary: string | null, segments: SegmentRow[]) => void;
}) {
  const toast = useToast();
  const [open, setOpen] = useState(false);
  const [wrong, setWrong] = useState("");
  const [right, setRight] = useState("");
  const [inTranscript, setInTranscript] = useState(true);
  const [busy, setBusy] = useState(false);

  const apply = async () => {
    setBusy(true);
    try {
      const r = await api.fixName(meetingId, wrong, right, inTranscript);
      onFixed(r.summary, r.segments);
      const parts = [r.summaryChanged ? "the summary" : "", r.linesChanged ? `${r.linesChanged} transcript line${r.linesChanged > 1 ? "s" : ""}` : ""].filter(Boolean);
      if (parts.length) {
        toast.success(`"${wrong.trim()}" changed to "${right.trim()}" in ${parts.join(" and ")}.`);
        setWrong("");
        setRight("");
      } else {
        toast.error(`"${wrong.trim()}" wasn't found. Spelling and capital letters must match exactly.`);
      }
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't fix the name."));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div role="note" className="mb-5 rounded-lg border border-line border-l-4 border-l-primary bg-surface p-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <SpellCheck className="size-4 shrink-0 text-primary" aria-hidden />
        <p className="flex-1">
          <span className="font-medium">Names are often misheard.</span> Speech-to-text can spell people's names
          wrong, so check them in the summary and transcript before you share anything.
        </p>
        {!open && <Button onClick={() => setOpen(true)}>Fix a name</Button>}
      </div>
      {open && (
        <div className="mt-3 flex flex-wrap items-end gap-2">
          <div>
            <label htmlFor={`fn-wrong-${meetingId}`} className="mb-1 block text-xs text-muted">Written as</label>
            <input id={`fn-wrong-${meetingId}`} value={wrong} onChange={(e) => setWrong(e.target.value)} placeholder="e.g. Leam" className="w-40 rounded-md border border-line bg-bg px-2 py-1.5" />
          </div>
          <div>
            <label htmlFor={`fn-right-${meetingId}`} className="mb-1 block text-xs text-muted">Should be</label>
            <input id={`fn-right-${meetingId}`} value={right} onChange={(e) => setRight(e.target.value)} placeholder="e.g. Liam" className="w-40 rounded-md border border-line bg-bg px-2 py-1.5" />
          </div>
          <label className="flex items-center gap-2 pb-1.5 text-xs">
            <input type="checkbox" checked={inTranscript} onChange={(e) => setInTranscript(e.target.checked)} className="accent-primary" />
            Also in the transcript
          </label>
          <Button variant="primary" disabled={busy || !wrong.trim() || !right.trim()} onClick={apply}>
            {busy ? "Fixing…" : "Replace everywhere"}
          </Button>
          <Button onClick={() => setOpen(false)} disabled={busy}>Close</Button>
        </div>
      )}
    </div>
  );
}
