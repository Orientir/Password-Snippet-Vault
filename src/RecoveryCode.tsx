import { useState } from "react";
import { api, errorText } from "./api";

/** Код виден один раз, поэтому дальше пускает только отметка, что его сохранили. */
export function RecoveryCode({ code, onDone }: { code: string; onDone: () => void }) {
  const [saved, setSaved] = useState(false);
  const [message, setMessage] = useState("");

  async function copy() {
    try {
      await api.copyRecoveryCode(code);
      setMessage("Скопировано. Буфер очистится через 2 минуты");
    } catch (e) {
      setMessage(errorText(e));
    }
  }

  return (
    <form className="recovery" onSubmit={(e) => {
      e.preventDefault();
      onDone();
    }}>
      <p>
        Если забудете мастер-пароль, этот код откроет хранилище. Запишите его на бумаге или сдайте
        в сейф. Не храните его на этом же компьютере: код открывает все записи.
      </p>
      <output className="code mono" aria-label="Код восстановления" onCopy={(e) => {
        e.preventDefault();
        void copy();
      }}>{code}</output>
      <div className="inline">
        <span className="hint" role="status">{message}</span>
        <button type="button" onClick={() => void copy()}>Скопировать</button>
      </div>
      <label className="check">
        <input type="checkbox" autoFocus data-autofocus checked={saved} onChange={(e) => setSaved(e.target.checked)} />
        Код сохранён в надёжном месте
      </label>
      <button className="primary" disabled={!saved}>Продолжить</button>
    </form>
  );
}
