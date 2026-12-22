import { LockKeyhole } from "lucide-react";
import { useState, type FormEvent } from "react";
import { api, errorText } from "./api";
import { SecretInput } from "./ui";

export const MIN_PASSWORD = 10;

interface Props {
  isNew: boolean;
  path: string;
  onUnlocked: () => void;
}

export function Gate({ isNew, path, onUnlocked }: Props) {
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (isNew && [...password].length < MIN_PASSWORD) {
      return setError(`Нужно не меньше ${MIN_PASSWORD} символов`);
    }
    if (isNew && password !== repeat) return setError("Пароли не совпадают");
    setBusy(true);
    setError("");
    try {
      await (isNew ? api.createVault(password) : api.unlock(password));
      onUnlocked();
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  return (
    <main className="gate">
      <form onSubmit={submit}>
        <LockKeyhole className="gate-icon" />
        <h1>{isNew ? "Создайте мастер-пароль" : "Хранилище заблокировано"}</h1>
        {isNew && (
          <p>
            Он открывает все записи и нигде не сохраняется. Если его забыть, восстановить данные
            будет невозможно.
          </p>
        )}
        <label>
          Мастер-пароль
          <SecretInput autoFocus value={password} onChange={(e) => setPassword(e.target.value)} />
        </label>
        {isNew && (
          <label>
            Ещё раз
            <SecretInput value={repeat} onChange={(e) => setRepeat(e.target.value)} />
          </label>
        )}
        <p className="error" role="alert">{error}</p>
        <button className="primary" disabled={busy || !password}>
          {busy ? "Подождите…" : isNew ? "Создать хранилище" : "Открыть"}
        </button>
        {isNew && <p className="path">Файл хранилища: {path}</p>}
      </form>
    </main>
  );
}
