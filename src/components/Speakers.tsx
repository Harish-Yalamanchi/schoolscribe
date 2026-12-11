import { useEffect, useRef, useState } from "react";
import { Check, Lightbulb, Pencil, Play, Square, Users, X } from "lucide-react";
import { appList, useMicStatus } from "../lib/mic";
import { api, type SegmentRow } from "../api";
import { Button, Card } from "./ui";
import { useToast } from "./Toast";
import { errorMessage } from "../lib/format";
import { suggestNames } from "../lib/speakerNames";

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
  hasAudio,
}: {
  meetingId: string;
  segments: SegmentRow[];
  onSegments: (s: SegmentRow[]) => void;
  hasAudio: boolean;
}) {
  const toast = useToast();
  const mic = useMicStatus();
  const [playing, setPlaying] = useState<string | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);
  const url = useRef<string | null>(null);
  // Bumped on every stop/start/unmount, so a clip that arrives late is dropped, not played.
  const seq = useRef(0);
  const stopClip = () => {
    seq.current++;
    audio.current?.pause();
    audio.current = null;
    if (url.current) URL.revokeObjectURL(url.current);
    url.current = null;
    setPlaying(null);
  };
  // Never leave a clip (pupils' voices) in memory after leaving the page.
  useEffect(() => stopClip, []);
  const play = async (name: string) => {
    if (playing === name) return stopClip();
    stopClip();
    const mine = seq.current;
    setPlaying(name);
    try {
      const bytes = await api.speakerClip(meetingId, name);
      if (seq.current !== mine) return; // stopped, switched speaker or left the page meanwhile
      url.current = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
      const a = new Audio(url.current);
      audio.current = a;
      a.onended = stopClip;
      await a.play();
    } catch (e) {
      if (seq.current !== mine) return;
      stopClip();
      toast.error(errorMessage(e, "Couldn't play this speaker."));
    }
  };
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState("");

  const speakers: string[] = [];
  for (const s of segments) if (s.speaker && !speakers.includes(s.speaker)) speakers.push(s.speaker);
  const hasUnsplitOthers = segments.some((s) => !s.speaker || s.speaker === "Others");

  const identify = async () => {
    if (
      mic.state === "in-use" &&
      !window.confirm(
        `${appList(mic.apps)} is using the microphone, so you may be in a call. Identifying speakers keeps the processor busy for a minute or so. Run it now anyway?`,
      )
    ) {
      return;
    }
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

  const [dismissed, setDismissed] = useState<string[]>([]);
  const hints = suggestNames(segments).filter((h) => !dismissed.includes(`${h.speaker}=${h.name}`));

  const save = async (old: string) => {
    setEditing(null);
    await rename(old, draft.trim());
  };

  const rename = async (old: string, name: string) => {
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
        <Button className="ml-auto" onClick={identify} disabled={busy || !hasAudio} title={hasAudio ? undefined : "The audio was deleted"}>
          <Users className="size-4" aria-hidden />
          {busy ? "Listening for voices…" : speakers.some((n) => n !== "You" && n !== "Others") ? "Identify again" : "Identify speakers"}
        </Button>
      </div>
      {speakers.length === 0 ? (
        <p className="text-sm text-muted">
          Find out who said what: SchoolScribe tells the voices apart on this laptop (about a minute, and by itself after each recording), then suggests names people said, like "Hi, I'm Priya", for you to confirm.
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
              <li key={name} className="inline-flex items-center gap-1">
                {hasAudio && (
                  <button
                    onClick={() => play(name)}
                    className="rounded-md p-1 text-muted hover:bg-tint hover:text-ink focus-visible:outline-2"
                    aria-label={playing === name ? `Stop ${name}` : `Play a short clip of ${name}`}
                    title={playing === name ? "Stop" : "Play a short clip of this voice"}
                  >
                    {playing === name ? <Square className="size-3.5" aria-hidden /> : <Play className="size-3.5" aria-hidden />}
                  </button>
                )}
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
      {hints.length > 0 && (
        <ul className="mt-4 space-y-2" aria-label="Name suggestions">
          {hints.map((h) => (
            <li key={`${h.speaker}=${h.name}`} className="flex flex-wrap items-center gap-2 rounded-lg bg-tint px-3 py-2 text-sm">
              <Lightbulb className="size-4 shrink-0 text-accent" aria-hidden />
              <span className="min-w-0 flex-1">
                Is <SpeakerTag name={h.speaker} /> <strong>{h.name}</strong>?
                <span className="block truncate text-xs text-muted" title={h.evidence}>From: "{h.evidence}"</span>
              </span>
              <Button onClick={() => rename(h.speaker, h.name)}>Use {h.name}</Button>
              <button
                onClick={() => setDismissed((d) => [...d, `${h.speaker}=${h.name}`])}
                className="rounded-md p-1 text-muted hover:bg-surface hover:text-ink"
                aria-label={`No, ${h.speaker} isn't ${h.name}`}
                title="No"
              >
                <X className="size-4" aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      )}
      {hasUnsplitOthers && speakers.length > 0 && !busy && (
        <p className="mt-3 text-xs text-muted">
          Tip: "Identify speakers" splits the voices into Speaker 1, 2… Identifying again resets those names.
        </p>
      )}
    </Card>
  );
}
