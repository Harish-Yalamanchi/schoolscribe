import { Mic, FolderOpen, MessageCircleQuestionMark, Settings as Cog } from "lucide-react";

export type View = "record" | "meetings" | "ask" | "settings";

const ITEMS: Array<{ id: View; label: string; Icon: typeof Mic }> = [
  { id: "record", label: "Record", Icon: Mic },
  { id: "meetings", label: "Meetings", Icon: FolderOpen },
  { id: "ask", label: "Ask", Icon: MessageCircleQuestionMark },
  { id: "settings", label: "Settings", Icon: Cog },
];

export function Sidebar({ view, onNavigate }: { view: View; onNavigate: (v: View) => void }) {
  return (
    <nav aria-label="Main" className="flex w-[220px] shrink-0 flex-col border-r border-line bg-surface px-3 py-5">
      <div className="mb-6 px-3 text-xl font-bold tracking-tight">
        School<span className="text-accent">Scribe</span>
      </div>
      <ul className="space-y-1">
        {ITEMS.map(({ id, label, Icon }) => {
          const on = view === id;
          return (
            <li key={id}>
              <button
                onClick={() => onNavigate(id)}
                aria-current={on ? "page" : undefined}
                className={`flex w-full items-center gap-3 rounded-lg px-3 py-2.5 text-sm font-medium transition ${
                  on ? "bg-tint text-primary" : "text-muted hover:bg-tint hover:text-ink"
                }`}
              >
                <Icon className="size-5" aria-hidden />
                {label}
              </button>
            </li>
          );
        })}
      </ul>
      <p className="mt-auto px-3 text-xs text-muted">Private, on-device</p>
    </nav>
  );
}
