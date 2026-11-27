import { useState } from "react";
import { Check, Pencil, Users } from "lucide-react";
import { api, type SegmentRow } from "../api";
import { Button, Card } from "./ui";
import { useToast } from "./Toast";
import { errorMessage } from "../lib/format";

// Colour pairs with AA contrast in light and dark (text on tinted background).
const PALETTE = [
  "bg-[#E0E7FF] text-[#1E3A8A] dark:bg-[#1E2A55] dark:text-[#C7D2FE]",
  "bg-[#EDE9FE] text-[#5B21B6] dark:bg-[#2E1F55] dark:text-[#DDD6FE]",
  "bg-[#DCFCE7] text-[#166534] dark:bg-[#123524] dark:text-[#BBF7D0]",
  "bg-[#FFEDD5] text-[#9A3412] dark:bg-[#3B2412] dark:text-[#FED7AA]",
  "bg-[#FCE7F3] text-[#9D174D] dark:bg-[#3B1428] dark:text-[#FBCFE8]",
  "bg-[#E0F2FE] text-[#075985] dark:bg-[#0C2A3D] dark:text-[#BAE6FD]",
];

function colourFor(name: string): string {
  if (name === "You") return PALETTE[0];
  if (name === "Others") return PALETTE[1];
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PALETTE[2 + (h % (PALETTE.length - 2))];
}

export function SpeakerTag({ name }: { name: string | null | undefined }) {
  if (!name) return null;
  return (
    <span className={`mr-2 inline-block rounded-md px-1.5 py-0.5 text-xs font-semibold ${colourFor(name)}`}>{name}</span>
  );
}

/** Speakers of a finished meeting: identify voices, rename "Speaker 1" → "Priya". */
export function SpeakersPanel({
  meetingId,
  segments,
  onSegments,
}: {
  meetingId: string;
  segments: SegmentRow[];
  onSegments: (s: SegmentRow[]) => void;
}) {
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState("");

  const speakers: string[] = [];
  for (const s of segments) if (s.speaker && !speakers.includes(s.speaker)) speakers.push(s.speaker);
  const hasUnsplitOthers = segments.some((s) => !s.speaker || s.speaker === "Others");

  const identify = async () => {
    setBusy(true);
    try {
      onSegments(await api.identifySpeakers(meetingId));
      toast.success("Speakers identified. Click a name to rename it.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't identify the speakers."));
    } finally {
      setBusy(false);
    }
  };

  const save = async (old: string) => {
    const name = draft.trim();
    setEditing(null);
    if (!name || name === old) return;
    try {
      await api.renameSpeaker(meetingId, old, name);
      onSegments(segments.map((s) => (s.speaker === old ? { ...s, speaker: name } : s)));
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't rename the speaker."));
    }
  };

  if (segments.length === 0) return null;

  return (
    <Card className="mb-5">
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">Speakers</h2>
        <Button className="ml-auto" onClick={identify} disabled={busy}>
          <Users className="size-4" aria-hidden />
          {busy ? "Listening for voices…" : speakers.some((n) => n !== "You" && n !== "Others") ? "Identify again" : "Identify speakers"}
        </Button>
      </div>
      {speakers.length === 0 ? (
        <p className="text-sm text-muted">
          Find out who said what: SummaryAI tells the voices apart on this laptop (takes a few seconds).
        </p>
      ) : (
        <ul className="flex flex-wrap gap-2">
          {speakers.map((name) =>
            editing === name ? (
              <li key={name} className="flex items-center gap-1">
                <label htmlFor={`sp-${name}`} className="sr-only">New name for {name}</label>
                <input
                  id={`sp-${name}`}
                  autoFocus
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") save(name);
                    if (e.key === "Escape") setEditing(null);
                  }}
                  onBlur={() => save(name)}
                  className="w-40 rounded-md border border-line bg-surface px-2 py-1 text-sm"
                />
                <Check className="size-4 text-muted" aria-hidden />
              </li>
            ) : (
              <li key={name}>
                <button
                  onClick={() => {
                    setEditing(name);
                    setDraft(name === "Others" || name.startsWith("Speaker ") ? "" : name);
                  }}
                  className="inline-flex items-center gap-1 rounded-md focus-visible:outline-2"
                  title="Rename"
                >
                  <SpeakerTag name={name} />
                  <Pencil className="size-3.5 text-muted" aria-hidden />
                  <span className="sr-only">Rename {name}</span>
                </button>
              </li>
            ),
          )}
        </ul>
      )}
      {hasUnsplitOthers && speakers.length > 0 && !busy && (
        <p className="mt-3 text-xs text-muted">
          Tip: "Identify speakers" splits the other voices into Speaker 1, 2… Identifying again resets those names.
        </p>
      )}
    </Card>
  );
}
