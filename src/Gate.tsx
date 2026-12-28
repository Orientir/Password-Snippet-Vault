import { LockKeyhole } from "lucide-react";
import { useState, type FormEvent } from "react";
import { api, errorText } from "./api";
import { RecoveryCode } from "./RecoveryCode";
import { SecretInput } from "./ui";

export const MIN_PASSWORD = 10;

interface Props {
  isNew: boolean;
  path: string;
  onUnlocked: () => void;
  /** Файл хранилища заменили резервной копией. */
  onRestored: () => void;
}

export function Gate({ isNew, path, onUnlocked, onRestored }: Props) {
  const [recovering, setRecovering] = useState(false);
  const [recoveryCode, setRecoveryCode] = useState("");
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [issued, setIssued] = useState("");
  const choosing = isNew || recovering;

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (choosing && [...password].length < MIN_PASSWORD) {
      return setError(`Нужно не меньше ${MIN_PASSWORD} символов`);
    }
    if (choosing && password !== repeat) return setError("Пароли не совпадают");
    setBusy(true);
    setError("");
    try {
      if (choosing) {
        setIssued(await (isNew ? api.createVault(password) : api.recover(recoveryCode, password)));
        setPassword("");
        setRepeat("");
        setRecoveryCode("");
      } else {
        await api.unlock(password);
        onUnlocked();
      }
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  function switchMode(next: boolean) {
    setRecovering(next);
    setPassword("");
    setRepeat("");
    setRecoveryCode("");
    setError("");
    setMessage("");
  }

  async function restore() {
    setError("");
    setMessage("");
    try {
      if (!(await api.restoreBackup())) return;
      setMessage("Копия восстановлена. Введите её мастер-пароль");
      onRestored();
    } catch (err) {
      setError(errorText(err));
    }
  }

  if (issued) {
    return (
      <main className="gate">
        <div className="gate-box">
          <LockKeyhole className="gate-icon" />
          <h1>Сохраните код восстановления</h1>
          <RecoveryCode code={issued} onDone={() => void api.forgetTyped()} />
        </div>
      </main>
    );
  }

  const title = isNew ? "Создайте мастер-пароль" : recovering ? "Восстановление доступа" : "Хранилище заблокировано";
  return (
    <main className="gate">
      <form className="gate-box" onSubmit={submit}>
        <LockKeyhole className="gate-icon" />
        <h1>{title}</h1>
        {isNew && (
          <p>
            Он открывает все записи и нигде не сохраняется. Лучше всего подойдут четыре
            несвязанных слова.
          </p>
        )}
        {recovering && <p>Введите код, который сохранили при создании хранилища, и придумайте новый мастер-пароль.</p>}
        {recovering && (
          <label>
            Код восстановления
            <input className="mono" autoFocus autoComplete="off" spellCheck={false} value={recoveryCode}
              onChange={(e) => setRecoveryCode(e.target.value)} />
          </label>
        )}
        <label>
          {recovering ? "Новый мастер-пароль" : "Мастер-пароль"}
          <SecretInput key={String(recovering)} autoFocus={!recovering} value={password}
            onChange={(e) => setPassword(e.target.value)} />
        </label>
        {choosing && (
          <label>
            Ещё раз
            <SecretInput value={repeat} onChange={(e) => setRepeat(e.target.value)} />
          </label>
        )}
        <p className={error ? "error" : "ok"} role="alert">{error || message}</p>
        <button className="primary" disabled={busy || !password || (recovering && !recoveryCode)}>
          {busy ? "Подождите…" : isNew ? "Создать хранилище" : recovering ? "Задать новый пароль" : "Открыть"}
        </button>
        <div className="gate-links">
          {!isNew && (
            <button type="button" className="link" disabled={busy} onClick={() => switchMode(!recovering)}>
              {recovering ? "Вернуться к вводу пароля" : "Забыли мастер-пароль?"}
            </button>
          )}
          {!recovering && (
            <button type="button" className="link" disabled={busy} onClick={() => void restore()}>
              Восстановить из копии
            </button>
          )}
        </div>
        {isNew && <p className="path">Файл хранилища: {path}</p>}
      </form>
    </main>
  );
}
