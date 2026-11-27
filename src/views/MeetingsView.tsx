import { useEffect, useMemo, useState } from "react";
import { Search } from "lucide-react";
import { api, type Meeting } from "../api";
import { Card, PageTitle } from "../components/ui";
import { useToast } from "../components/Toast";
import { errorMessage, formatDateTime, formatDuration } from "../lib/format";

export function MeetingsView({ onOpen, refreshKey }: { onOpen: (id: string) => void; refreshKey: number }) {
  const toast = useToast();
  const [meetings, setMeetings] = useState<Meeting[] | null>(null);
  const [q, setQ] = useState("");

  useEffect(() => {
    let alive = true;
    api
      .listMeetings()
      .then((l) => alive && setMeetings(l))
      .catch((e) => {
        if (alive) {
          setMeetings([]);
          toast.error(errorMessage(e, "Couldn't load your meetings."));
        }
      });
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshKey]);

  const shown = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return (meetings ?? []).filter((m) => !needle || m.title.toLowerCase().includes(needle));
  }, [meetings, q]);

  return (
    <div className="max-w-3xl">
      <PageTitle>Meetings</PageTitle>
      <div className="relative mb-4">
        <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted" aria-hidden />
        <input
          type="search"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          aria-label="Search meetings by title"
          placeholder="Search by title"
          className="w-full rounded-lg border border-line bg-surface py-2.5 pl-9 pr-3 text-sm placeholder:text-muted"
        />
      </div>
      {meetings === null ? (
        <p className="text-muted">Loading…</p>
      ) : shown.length === 0 ? (
        <Card>
          <p className="text-sm text-muted">
            {meetings.length === 0 ? "No meetings yet. Record one and it will show up here." : "No meetings match your search."}
          </p>
        </Card>
      ) : (
        <ul className="space-y-2">
          {shown.map((m) => (
            <li key={m.id}>
              <button
                onClick={() => onOpen(m.id)}
                className="flex w-full items-center gap-4 rounded-xl border border-line bg-surface px-5 py-4 text-left transition hover:border-primary"
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium">{m.title || "Untitled meeting"}</span>
                  <span className="block text-xs text-muted">{formatDateTime(m.startedAt)}</span>
                </span>
                {m.status === "interrupted" && (
                  <span className="rounded-full bg-tint px-2.5 py-0.5 text-xs font-semibold text-danger">Interrupted</span>
                )}
                <span className="text-sm text-muted">{formatDuration(m.durationMs)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
