import { useEffect, useState, type FormEvent } from "react";
import { api, errorText } from "./api";
import { MIN_PASSWORD } from "./Gate";
import { Dialog, SecretInput } from "./ui";

const DELAYS = [10, 20, 30, 60, 120];

export function SettingsDialog({ vaultPath, onClose }: { vaultPath: string; onClose: () => void }) {
  const [secs, setSecs] = useState<number | null>(null);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [repeat, setRepeat] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState(false);

  useEffect(() => {
    api.getSettings().then((s) => setSecs(s.clipboard_clear_secs), (e) => setError(errorText(e)));
  }, []);

  async function changeDelay(value: number) {
    try {
      await api.setSettings({ clipboard_clear_secs: value });
      setSecs(value);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function changePassword(e: FormEvent) {
    e.preventDefault();
    setDone(false);
    if ([...next].length < MIN_PASSWORD) return setError(`Нужно не меньше ${MIN_PASSWORD} символов`);
    if (next !== repeat) return setError("Новые пароли не совпадают");
    setBusy(true);
    setError("");
    try {
      await api.changePassword(current, next);
      setCurrent("");
      setNext("");
      setRepeat("");
      setDone(true);
    } catch (err) {
      setError(errorText(err));
    }
    setBusy(false);
  }

  return (
    <Dialog title="Настройки" onClose={onClose}>
      <label className="inline">
        Очищать буфер после копирования секрета через
        <select value={secs ?? ""} onChange={(e) => void changeDelay(Number(e.target.value))}>
          {secs !== null && !DELAYS.includes(secs) && <option value={secs}>{secs} с</option>}
          {DELAYS.map((d) => <option key={d} value={d}>{d} с</option>)}
        </select>
      </label>
      <form onSubmit={changePassword}>
        <h3>Сменить мастер-пароль</h3>
        <label>Текущий<SecretInput value={current} onChange={(e) => setCurrent(e.target.value)} /></label>
        <label>Новый<SecretInput value={next} onChange={(e) => setNext(e.target.value)} /></label>
        <label>Новый ещё раз<SecretInput value={repeat} onChange={(e) => setRepeat(e.target.value)} /></label>
        <div className="buttons">
          <p className={done ? "ok" : "error"} role="alert">{done ? "Мастер-пароль изменён" : error}</p>
          <button className="primary" disabled={busy || !current || !next}>{busy ? "Подождите…" : "Сменить пароль"}</button>
        </div>
      </form>
      <p className="path">Файл хранилища: {vaultPath}</p>
    </Dialog>
  );
}
