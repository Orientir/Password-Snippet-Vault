import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, type Status } from "./api";
import { Gate } from "./Gate";
import { VaultScreen } from "./VaultScreen";
import "./styles.css";

function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const refresh = () => api.status().then(setStatus);
  useEffect(() => void refresh(), []);

  if (!status) return null;
  return status.unlocked ? (
    <VaultScreen vaultPath={status.path} onLocked={refresh} />
  ) : (
    <Gate key={String(status.exists)} isNew={!status.exists} path={status.path} onUnlocked={refresh} />
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
