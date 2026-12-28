import { useState } from "react";
import { api, errorText, type Config } from "./api";

export function BackupSetting({ config, onChanged }: { config: Config; onChanged: () => void }) {
  const [message, setMessage] = useState("");

  async function run(action: () => Promise<string>) {
    setMessage("");
    try {
      setMessage(await action());
      onChanged();
    } catch (e) {
      setMessage(errorText(e));
    }
  }

  const choose = () => run(async () => ((await api.chooseBackupDir()) ? "Первая копия сохранена" : ""));
  const stop = () => run(async () => {
    await api.stopBackups();
    return "Копии выключены. Уже сохранённые файлы остались в папке";
  });
  const save = () => run(async () => ((await api.exportBackup()) ? "Копия сохранена" : ""));

  return (
    <section className="setting">
      <h3>Резервные копии</h3>
      {config.backup_dir ? (
        <p className="path">Копия после каждого изменения: {config.backup_dir}</p>
      ) : (
        <p className="hint">Выберите папку на другом диске, в сети или в облаке. Если компьютер сломается, записи уцелеют.</p>
      )}
      {config.backup_error && <p className="error" role="alert">{errorText(config.backup_error)}</p>}
      <div className="buttons start">
        <button type="button" onClick={() => void choose()}>{config.backup_dir ? "Сменить папку" : "Выбрать папку"}</button>
        {config.backup_dir && <button type="button" onClick={() => void stop()}>Выключить</button>}
        <button type="button" onClick={() => void save()}>Сохранить копию…</button>
      </div>
      <p className="hint">
        Копии зашифрованы и открываются тем мастер-паролем, который был при их создании.
      </p>
      {message && <p className="hint" role="status">{message}</p>}
    </section>
  );
}
