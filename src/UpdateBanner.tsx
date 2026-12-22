import { useCallback, useEffect, useState } from "react";
import { api, errorText, onAppEvent, type Update } from "./api";

export function UpdateBanner() {
  const [update, setUpdate] = useState<Update | null>(null);
  const [postponed, setPostponed] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const refresh = useCallback(() => void api.getUpdate().then(setUpdate), []);
  useEffect(refresh, [refresh]);
  useEffect(() => onAppEvent("update-found", refresh), [refresh]);

  if (!update || update.version === postponed) return null;

  async function install() {
    setBusy(true);
    setError("");
    try {
      await api.installUpdate();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <div className="update" role="status">
      <p>
        {error ? <span className="error">{error}</span>
          : busy ? "Скачиваю обновление. Приложение перезапустится само."
          : `Доступна версия ${update.version}`}
      </p>
      <button type="button" disabled={busy} onClick={() => setPostponed(update.version)}>Позже</button>
      <button type="button" className="primary" disabled={busy} onClick={() => void install()}>Обновить</button>
    </div>
  );
}
