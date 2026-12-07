import { useEffect, useMemo, useRef, useState } from "react";
import { Copy, ListChecks, Mail, ShieldAlert, X } from "lucide-react";
import { api, type Audience, type EmailTool, type SegmentRow, type SummaryPoint } from "../api";
import { Button, Card } from "./ui";
import { useToast } from "./Toast";
import { errorMessage } from "../lib/format";
import { useSettings } from "../lib/settings";
import { canAlwaysAllow, checkNames, knownNamesFrom, REASON_TEXT, unapproved, type Flag } from "../lib/nameCheck";

const AUDIENCES: { id: Audience; label: string }[] = [
  { id: "colleague", label: "Colleague" },
  { id: "parent", label: "Parent/carer" },
  { id: "leadership", label: "Leadership" },
];

const TOOLS: { id: EmailTool; label: string }[] = [
  { id: "shorten", label: "Shorten" },
  { id: "formal", label: "More formal" },
  { id: "clarity", label: "Fix clarity" },
];

/** Draft an email from ticked points of the minutes. Copy only — SchoolScribe never sends email.
 *  Parent emails: the name check must be cleared and the teacher confirms it only mentions their
 *  child before Copy (or Ctrl+C) works. Approvals reset on any change. */
export function EmailCard({ meetingId, summary, segments }: { meetingId: string; summary: string; segments: SegmentRow[] }) {
  const toast = useToast();
  const { settings, update } = useSettings();
  const [points, setPoints] = useState<SummaryPoint[]>([]);
  const [ticked, setTicked] = useState<Set<number>>(new Set());
  const [audience, setAudience] = useState<Audience>("colleague");
  const [child, setChild] = useState("");
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  // Approvals belong to one exact (meeting, audience, child, text); any change voids them at once
  // (computed during render, so there is no moment where old approvals count for new text).
  const sig = [meetingId, audience, child, draft].join("\u0000");
  const [approval, setApproval] = useState<{ sig: string; keys: Set<string>; onlyChild: boolean }>({ sig: "", keys: new Set(), onlyChild: false });
  const current = approval.sig === sig ? approval : { sig, keys: new Set<string>(), onlyChild: false };
  const approved = current.keys;
  const onlyChild = current.onlyChild;
  const setApproved = (keys: Set<string>) => setApproval({ ...current, keys });
  const setOnlyChild = (v: boolean) => setApproval({ ...current, onlyChild: v });
  const area = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    let alive = true;
    api
      .summaryPoints(meetingId)
      .then((p) => {
        if (!alive) return;
        setPoints(p);
        setTicked(new Set());
      })
      .catch(() => alive && setPoints([]));
    return () => {
      alive = false;
    };
  }, [meetingId, summary]);

  const parent = audience === "parent";
  const knownNames = useMemo(() => {
    const speakers = [...new Set(segments.map((s) => s.speaker ?? "").filter(Boolean))];
    return knownNamesFrom([summary, ...segments.map((s) => s.text)], speakers);
  }, [summary, segments]);
  const tickedTexts = points.filter((p) => ticked.has(p.id)).map((p) => p.text);
  const allow = settings?.nameCheckAllow ?? [];

  const flags: Flag[] = useMemo(
    () => (parent && draft ? checkNames({ text: draft, childName: child, knownNames, allow, points: tickedTexts }) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [parent, draft, child, knownNames, JSON.stringify(allow), JSON.stringify(tickedTexts)],
  );
  const pending = unapproved(flags, approved);
  const advisory = [...new Map(flags.filter((f) => !f.blocking).map((f) => [f.key, f])).values()];
  const blockingByKey = [...new Map(flags.filter((f) => f.blocking).map((f) => [f.key, f])).values()];
  const canCopy = draft.trim() !== "" && (!parent || (child.trim() !== "" && pending.length === 0 && onlyChild));

  const pointWarning = (text: string): string[] =>
    parent
      ? [...new Set(checkNames({ text, childName: child, knownNames, allow, points: [text] }).filter((f) => f.blocking).map((f) => f.word))]
      : [];

  const run = async (label: string, fn: () => Promise<string>) => {
    setBusy(label);
    try {
      setDraft(await fn());
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't write the email."));
    } finally {
      setBusy(null);
    }
  };

  const draftIt = () => {
    if (ticked.size === 0) return toast.error("Tick at least one point first.");
    if (parent && !child.trim()) return toast.error("Type the child's first name first.");
    void run("Drafting…", () => api.draftEmail(meetingId, [...ticked], audience, parent ? child.trim() : null));
  };

  const insertActions = () => {
    const actions = points.filter((p) => /^(action items|possible tasks)/i.test(p.section));
    const list = (actions.length ? actions : points.filter((p) => ticked.has(p.id))).map((p) => `- ${p.text}`);
    if (list.length === 0) return toast.error("The minutes have no tasks.");
    const el = area.current;
    const at = el ? el.selectionStart : draft.length;
    const block = `\n\nTasks:\n${list.join("\n")}\n`;
    setDraft(draft.slice(0, at) + block + draft.slice(at));
  };

  const copy = async () => {
    if (!canCopy) return;
    try {
      await navigator.clipboard.writeText(draft);
      toast.success("Email copied. Paste it into your email app — SchoolScribe never sends email.");
    } catch {
      toast.error("Couldn't copy the email.");
    }
  };

  const blockCopy = (e: React.ClipboardEvent | React.DragEvent) => {
    if (canCopy) return;
    e.preventDefault();
    toast.error(parent ? "Check the names and confirm the email only mentions the child before copying." : "Nothing to copy yet.");
  };

  // A draft belongs to the audience it was written for. Switching clears it, so a parent email
  // can't be copied as a "colleague" email to skip the name check.
  const changeAudience = (a: Audience) => {
    if (a === audience) return;
    if (draft.trim()) toast.success("Draft cleared. Draft again for the new reader.");
    setDraft("");
    setAudience(a);
  };

  const toggle = (id: number) => {
    const next = new Set(ticked);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setTicked(next);
  };

  if (points.length === 0) return null;

  return (
    <Card className="mb-5">
      <div className="mb-3 flex items-center gap-2">
        <Mail className="size-4 text-muted" aria-hidden />
        <h2 className="text-sm font-semibold">Draft an email</h2>
        <span className="text-xs text-muted">— copy only; SchoolScribe never sends email</span>
      </div>

      <fieldset className="mb-3">
        <legend className="mb-1.5 flex w-full items-center gap-2 text-xs font-medium text-muted">
          <span className="flex-1">1. Tick the points to include (only these are given to the model)</span>
          <Button
            className="!px-2 !py-0.5 text-xs"
            disabled={busy !== null}
            onClick={() => setTicked(ticked.size === points.length ? new Set() : new Set(points.map((p) => p.id)))}
          >
            {ticked.size === points.length ? "Clear all" : "Tick all"}
          </Button>
        </legend>
        <ul className="max-h-56 space-y-1 overflow-y-auto rounded-lg border border-line p-2">
          {points.map((p) => {
            const warn = ticked.has(p.id) ? pointWarning(p.text) : [];
            return (
              <li key={p.id}>
                <label className="flex cursor-pointer items-start gap-2 rounded px-1 py-0.5 text-sm hover:bg-tint">
                  <input type="checkbox" checked={ticked.has(p.id)} onChange={() => toggle(p.id)} className="mt-1 accent-primary" />
                  <span>
                    {p.section && <span className="mr-1 text-xs text-muted">{p.section}:</span>}
                    {p.text}
                    {warn.length > 0 && <span className="ml-1 text-xs font-medium text-danger">(mentions {warn.join(", ")})</span>}
                  </span>
                </label>
              </li>
            );
          })}
        </ul>
      </fieldset>

      <div className="mb-3 flex flex-wrap items-end gap-3">
        <fieldset>
          <legend className="mb-1.5 text-xs font-medium text-muted">2. Who is it for?</legend>
          <div className="flex gap-1 rounded-lg border border-line p-1">
            {AUDIENCES.map((a) => (
              <label key={a.id} className={`cursor-pointer rounded-md px-3 py-1 text-sm ${audience === a.id ? "bg-primary text-on-primary" : "hover:bg-tint"}`}>
                <input type="radio" name={`aud-${meetingId}`} className="sr-only" checked={audience === a.id} disabled={busy !== null} onChange={() => changeAudience(a.id)} />
                {a.label}
              </label>
            ))}
          </div>
        </fieldset>
        {parent && (
          <div>
            <label htmlFor={`child-${meetingId}`} className="mb-1.5 block text-xs font-medium text-muted">Child's name</label>
            <input
              id={`child-${meetingId}`}
              value={child}
              onChange={(e) => setChild(e.target.value)}
              placeholder="e.g. Mia"
              className="w-44 rounded-lg border border-line bg-bg px-3 py-1.5 text-sm"
            />
          </div>
        )}
        <Button variant="primary" onClick={draftIt} disabled={busy !== null || ticked.size === 0}>
          <Mail className="size-4" aria-hidden />
          {busy === "Drafting…" ? "Drafting…" : draft ? "Draft again" : "Draft email"}
        </Button>
        {busy && <Button onClick={() => api.cancelSummary()}><X className="size-4" aria-hidden />Cancel</Button>}
      </div>

      {(draft || busy) && (
        <>
          <div className="mb-2 flex flex-wrap gap-2">
            {TOOLS.map((t) => (
              <Button key={t.id} disabled={busy !== null || !draft.trim()} onClick={() => run(`${t.label}…`, () => api.rewriteEmail(draft, t.id))}>
                {busy === `${t.label}…` ? `${t.label}…` : t.label}
              </Button>
            ))}
            <Button disabled={busy !== null} onClick={insertActions} title="Adds the action items from the minutes as they are (no AI)">
              <ListChecks className="size-4" aria-hidden />Insert tasks
            </Button>
          </div>
          <label htmlFor={`draft-${meetingId}`} className="sr-only">Email draft</label>
          <textarea
            id={`draft-${meetingId}`}
            ref={area}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onCopy={blockCopy}
            onCut={blockCopy}
            onDragStart={blockCopy}
            onContextMenu={(e) => {
              // The browser menu (Copy, Share…) mustn't bypass the check either.
              if (!canCopy) e.preventDefault();
            }}
            rows={12}
            disabled={busy !== null}
            className="w-full rounded-lg border border-line bg-bg px-3 py-2 text-[15px] leading-relaxed"
          />
          <p className="mb-3 mt-1 text-xs text-muted">
            Check every fact and every name before you send it: speech-to-text often mishears names, and the model can make mistakes.
          </p>

          {parent && draft && (
            <div className="mb-3 space-y-2 rounded-lg border border-line p-3">
              <p className="flex items-center gap-2 text-sm font-medium">
                <ShieldAlert className="size-4 text-danger" aria-hidden />
                Name check {pending.length === 0 ? "— all clear" : `— ${pending.length} to check`}
              </p>
              {blockingByKey.length === 0 ? (
                <p className="text-xs text-muted">No other names found. The check can miss a name typed in lower case, so read it once more.</p>
              ) : (
                <ul className="space-y-1">
                  {blockingByKey.map((f) => (
                    <li key={f.key} className="flex flex-wrap items-center gap-2 text-sm">
                      <span className={`font-semibold ${approved.has(f.key) ? "text-muted line-through" : "text-danger"}`}>{f.word}</span>
                      <span className="text-xs text-muted">{REASON_TEXT[f.reason]}</span>
                      {!approved.has(f.key) && (
                        <>
                          <Button className="!px-2 !py-0.5 text-xs" onClick={() => setApproved(new Set([...approved, f.key]))}>
                            It's fine here
                          </Button>
                          {canAlwaysAllow(f.reason) && settings && (
                            <Button
                              className="!px-2 !py-0.5 text-xs"
                              title="For school words (not names): never flag this word again"
                              onClick={() => {
                                if (
                                  !window.confirm(
                                    `Never flag "${f.word}" again, in any email? Only do this for school words, never for a person's name.`,
                                  )
                                ) {
                                  return;
                                }
                                update({ nameCheckAllow: [...settings.nameCheckAllow, f.word] }).catch(() =>
                                  toast.error("Couldn't save the word."),
                                );
                              }}
                            >
                              Always allow (not a name)
                            </Button>
                          )}
                        </>
                      )}
                    </li>
                  ))}
                </ul>
              )}
              {advisory.length > 0 && (
                <p className="text-xs text-muted">
                  Check these numbers — they aren't in your ticked points: {advisory.map((f) => f.word).join(", ")}
                </p>
              )}
              <label className="flex cursor-pointer items-start gap-2 text-sm">
                <input type="checkbox" checked={onlyChild} onChange={(e) => setOnlyChild(e.target.checked)} className="mt-1 accent-primary" disabled={!child.trim()} />
                <span>This email only mentions {child.trim() || "the child"} — no other pupil.</span>
              </label>
            </div>
          )}

          <Button variant="primary" onClick={copy} disabled={!canCopy || busy !== null}>
            <Copy className="size-4" aria-hidden />Copy email
          </Button>
        </>
      )}
    </Card>
  );
}
