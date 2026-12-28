import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { StrictMode, useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, onAppEvent, type Status } from "./api";
import { Gate } from "./Gate";
import { Launcher } from "./Launcher";
import { UpdateBanner } from "./UpdateBanner";
import { VaultScreen } from "./VaultScreen";
import "./styles.css";

function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const refresh = useCallback(() => void api.status().then(setStatus), []);
  useEffect(refresh, [refresh]);
  useEffect(() => onAppEvent("vault-changed", refresh), [refresh]);

  if (!status) return null;
  return (
    <div className="app">
      <UpdateBanner />
      {status.unlocked ? (
        <VaultScreen status={status} onLocked={refresh} onStatusChanged={refresh} />
      ) : (
        <Gate key={String(status.exists)} isNew={!status.exists} path={status.path} onUnlocked={refresh} onRestored={refresh} />
      )}
    </div>
  );
}

let lastTouch = 0;
function reportActivity() {
  if (Date.now() - lastTouch < 5000) return;
  lastTouch = Date.now();
  void api.touch();
}
for (const event of ["keydown", "pointerdown", "wheel"]) {
  window.addEventListener(event, reportActivity, { passive: true });
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>{getCurrentWebviewWindow().label === "launcher" ? <Launcher /> : <App />}</StrictMode>,
);
