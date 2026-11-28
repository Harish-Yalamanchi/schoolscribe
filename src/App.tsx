import { useState } from "react";
import { RecordingBar } from "./components/RecordingBar";
import { MicHintBanner } from "./components/MicHintBanner";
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
  const [listKey, setListKey] = useState(0);
  const [wantNotice, setWantNotice] = useState(false);

  const navigate = (v: View) => {
    setView(v);
    setOpenId(null);
  };

  const handleStop = async () => {
    const m = await stop();
    if (m) {
      toast.success("Meeting saved.");
      setListKey((k) => k + 1);
      setView("meetings");
      setAutoSummaryFor(settings?.autoSummary ? m.id : null);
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
        <main className="min-h-0 flex-1 overflow-y-auto p-6">
          {view === "record" && (
            <RecordView onStop={handleStop} wantNotice={wantNotice} onNoticeHandled={() => setWantNotice(false)} />
          )}
          {view === "meetings" &&
            (openId ? (
              <MeetingDetailView
                key={openId}
                id={openId}
                autoSummarize={autoSummaryFor === openId}
                onBack={() => setOpenId(null)}
                onDeleted={() => {
                  setListKey((k) => k + 1);
                  setOpenId(null);
                }}
              />
            ) : (
              <MeetingsView refreshKey={listKey} onOpen={setOpenId} />
            ))}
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
          <Shell />
        </RecordingProvider>
      </SettingsProvider>
    </ToastProvider>
  );
}
