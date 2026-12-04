import { useState } from "react";
import type { AskSource } from "./api";
import { AskPanel } from "./components/AskPanel";
import { PageTitle } from "./components/ui";
import { RecordingBar } from "./components/RecordingBar";
import { MicHintBanner } from "./components/MicHintBanner";
import { UpdateBanner } from "./components/UpdateBanner";
import { SetupGate } from "./components/SetupScreen";
import { Sidebar, type View } from "./components/Sidebar";
import { ToastProvider, useToast } from "./components/Toast";
import { RecordingProvider, useRecording } from "./lib/recording";
import { SettingsProvider, useSettings } from "./lib/settings";
import { MeetingDetailView } from "./views/MeetingDetailView";
import { MeetingsView } from "./views/MeetingsView";
import { RecordView } from "./views/RecordView";
import { SettingsView } from "./views/SettingsView";

function Shell() {
  const toast = useToast();
  const { stop } = useRecording();
  const { settings } = useSettings();
  const [autoSummaryFor, setAutoSummaryFor] = useState<string | null>(null);
  const [view, setView] = useState<View>("record");
  const [openId, setOpenId] = useState<string | null>(null);
  const [focus, setFocus] = useState<AskSource | null>(null);
  const [listKey, setListKey] = useState(0);
  const [wantNotice, setWantNotice] = useState(false);

  const navigate = (v: View) => {
    setView(v);
    setOpenId(null);
    setFocus(null);
  };

  /** A source in an Ask answer was clicked: open its meeting at that place. */
  const openSource = (s: AskSource) => {
    setView("meetings");
    setFocus(s);
    setOpenId(s.meetingId);
  };

  const handleStop = async () => {
    const m = await stop();
    if (m) {
      toast.success("Meeting saved.");
      setListKey((k) => k + 1);
      setView("meetings");
      setAutoSummaryFor(settings?.autoSummary ? m.id : null);
      setFocus(null);
      setOpenId(m.id);
    }
  };

  return (
    <div className="flex h-full">
      <Sidebar view={view} onNavigate={navigate} />
      <div className="flex min-w-0 flex-1 flex-col">
        <RecordingBar onStop={handleStop} noticeText={settings?.consentText ?? ""} />
        <MicHintBanner
          onStop={handleStop}
          onSetUp={() => {
            navigate("record");
            setWantNotice(true);
          }}
        />
        <UpdateBanner />
        <main className="min-h-0 flex-1 overflow-y-auto p-6">
          {view === "record" && (
            <RecordView onStop={handleStop} wantNotice={wantNotice} onNoticeHandled={() => setWantNotice(false)} />
          )}
          {view === "meetings" &&
            (openId ? (
              <MeetingDetailView
                key={`${openId}-${focus?.n ?? ""}-${focus?.kind ?? ""}-${focus?.startMs ?? ""}`}
                id={openId}
                focus={focus?.meetingId === openId ? focus : null}
                autoSummarize={autoSummaryFor === openId}
                onBack={() => {
                  setOpenId(null);
                  setFocus(null);
                }}
                onDeleted={() => {
                  setListKey((k) => k + 1);
                  setOpenId(null);
                }}
              />
            ) : (
              <MeetingsView refreshKey={listKey} onOpen={setOpenId} />
            ))}
          {/* Kept mounted so answers stay while you look at a source and come back. */}
          <div className={view === "ask" ? "max-w-3xl" : "hidden"}>
            <PageTitle>Ask</PageTitle>
            <AskPanel meetingId={null} onOpenSource={openSource} />
          </div>
          {view === "settings" && <SettingsView />}
        </main>
      </div>
    </div>
  );
}

export default function App() {
  return (
    <ToastProvider>
      <SettingsProvider>
        <RecordingProvider>
          {/* Required models first: the app shell appears only once they are installed. */}
          <SetupGate>
            <Shell />
          </SetupGate>
        </RecordingProvider>
      </SettingsProvider>
    </ToastProvider>
  );
}
