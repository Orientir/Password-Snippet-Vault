import { useState } from "react";
import { api, errorText, type Config } from "./api";

export function UpdateSetting({ config }: { config: Config }) {
  const [enabled, setEnabled] = useState(config.check_updates);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  async function toggle(next: boolean) {
    try {
      await api.setCheckUpdates(next);
      setEnabled(next);
    } catch (e) {
      setMessage(errorText(e));
    }
  }

  async function check() {
    setBusy(true);
    setMessage("");
    try {
      const found = await api.checkUpdate();
      setMessage(found ? `Доступна версия ${found.version}. Закройте настройки и нажмите «Обновить».` : "У вас последняя версия");
    } catch (e) {
      setMessage(errorText(e));
    }
    setBusy(false);
  }

  return (
    <div className="setting">
      <label className="check">
        <input type="checkbox" checked={enabled} onChange={(e) => void toggle(e.target.checked)} />
        Проверять обновления на GitHub
      </label>
      <div className="inline">
        <span className="hint">Версия {config.version}. Записи и пароли никуда не отправляются.</span>
        <button type="button" disabled={busy} onClick={() => void check()}>{busy ? "Проверяю…" : "Проверить"}</button>
      </div>
      {message && <p className="hint" role="status">{message}</p>}
    </div>
  );
}
