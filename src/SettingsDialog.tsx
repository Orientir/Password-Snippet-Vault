import { useEffect, useState, type FormEvent } from "react";
import { api, errorText, type Config, type Status } from "./api";
import { BackupSetting } from "./BackupSetting";
import { MIN_PASSWORD } from "./Gate";
import { HotkeySetting } from "./HotkeySetting";
import { RecoveryCode } from "./RecoveryCode";
import { UpdateSetting } from "./UpdateSetting";
import { Dialog, SecretInput } from "./ui";

const DELAYS = [10, 20, 30, 60, 120];
const IDLE_MINUTES = [1, 5, 15, 30, 60];

interface Props {
  status: Status;
  onStatusChanged: () => void;
  onClose: () => void;
}

export function SettingsDialog({ status, onStatusChanged, onClose }: Props) {
  const [secs, setSecs] = useState<number | null>(null);
  const [config, setConfig] = useState<Config | null>(null);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [repeat, setRepeat] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [issued, setIssued] = useState("");
  const [codePassword, setCodePassword] = useState("");
  const [codeError, setCodeError] = useState("");

  useEffect(() => {
    api.getSettings().then((s) => setSecs(s.clipboard_clear_secs), (e) => setError(errorText(e)));
    loadConfig();
  }, []);

  function loadConfig() {
    void api.getConfig().then(setConfig);
  }

  async function changeIdle(secs: number) {
    try {
      await api.setIdleLock(secs);
      setConfig((c) => c && { ...c, idle_lock_secs: secs });
    } catch (e) {
      setError(errorText(e));
    }
  }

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
    if ([...next].length < MIN_PASSWORD) return setError(`Нужно не меньше ${MIN_PASSWORD} символов`);
    if (next !== repeat) return setError("Новые пароли не совпадают");
    setBusy(true);
    setError("");
    try {
      setIssued(await api.changePassword(current, next));
      setCurrent("");
      setNext("");
      setRepeat("");
      onStatusChanged();
    } catch (err) {
      setError(errorText(err));
    }
    setBusy(false);
  }

  async function newCode(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setCodeError("");
    try {
      setIssued(await api.newRecoveryCode(codePassword));
      setCodePassword("");
      onStatusChanged();
    } catch (err) {
      setCodeError(errorText(err));
    }
    setBusy(false);
  }

  if (issued) {
    return (
      <Dialog key="code" title="Новый код восстановления" onClose={() => setIssued("")} canDismiss={false}>
        <RecoveryCode code={issued} onDone={() => void api.forgetTyped()} />
        <p className="hint">Прежний код больше не действует.</p>
      </Dialog>
    );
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
      {config && (
        <>
          <label className="inline setting-row">
            Блокировать, если приложением не пользуются
            <select value={config.idle_lock_secs} onChange={(e) => void changeIdle(Number(e.target.value))}>
              {!IDLE_MINUTES.includes(config.idle_lock_secs / 60) && (
                <option value={config.idle_lock_secs}>{Math.round(config.idle_lock_secs / 60)} мин</option>
              )}
              {IDLE_MINUTES.map((m) => <option key={m} value={m * 60}>{m} мин</option>)}
            </select>
          </label>
          <HotkeySetting value={config.hotkey} problem={config.hotkey_error} />
          <UpdateSetting config={config} />
          <BackupSetting config={config} onChanged={loadConfig} />
          <p className="hint tray-hint">Крестик убирает окно в трей. Выйти можно из меню значка в трее.</p>
        </>
      )}
      <details open={!status.has_recovery && !status.weak_password}>
        <summary>{status.has_recovery ? "Заменить код восстановления" : "Создать код восстановления"}</summary>
        <form onSubmit={newCode}>
          <p className="hint">
            Код откроет хранилище, если вы забудете мастер-пароль.
            {status.has_recovery && " Резервные копии с прежним кодом удалятся из папки, останется сегодняшняя."}
          </p>
          <label>Мастер-пароль<SecretInput value={codePassword} onChange={(e) => setCodePassword(e.target.value)} /></label>
          <div className="buttons">
            <p className="error" role="alert">{codeError}</p>
            <button className="primary" disabled={busy || !codePassword}>{busy ? "Подождите…" : "Получить код"}</button>
          </div>
        </form>
      </details>
      <details open={status.weak_password}>
        <summary>Сменить мастер-пароль</summary>
        <form onSubmit={changePassword}>
          <p className="hint">Резервные копии с прежним паролем удалятся из папки, останется сегодняшняя с новым.</p>
          <label>Текущий<SecretInput value={current} onChange={(e) => setCurrent(e.target.value)} /></label>
          <label>Новый<SecretInput value={next} onChange={(e) => setNext(e.target.value)} /></label>
          <label>Новый ещё раз<SecretInput value={repeat} onChange={(e) => setRepeat(e.target.value)} /></label>
          <div className="buttons">
            <p className="error" role="alert">{error}</p>
            <button className="primary" disabled={busy || !current || !next}>{busy ? "Подождите…" : "Сменить пароль"}</button>
          </div>
        </form>
      </details>
      <p className="path">Файл хранилища: {status.path}</p>
    </Dialog>
  );
}
