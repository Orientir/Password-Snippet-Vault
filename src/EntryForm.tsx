import { Plus, Trash2 } from "lucide-react";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { api, errorText, type CustomField, type EntryDraft, type Kind } from "./api";
import { KIND_LABEL } from "./entries";
import { Dialog, IconButton, SecretInput } from "./ui";

/** Плоское состояние формы: при смене типа общие поля сохраняются. */
const EMPTY = {
  title: "", url: "", login: "", password: "", service: "", token: "", expires_at: "",
  note: "", description: "", tags: "", favorite: false,
};
type Values = typeof EMPTY;

function toDraft(kind: Kind, v: Values, custom: CustomField[]): EntryDraft {
  const common = { title: v.title, tags: v.tags.split(","), custom, favorite: v.favorite };
  switch (kind) {
    case "password": return { ...common, kind, url: v.url, login: v.login, password: v.password, note: v.note };
    case "token": return { ...common, kind, service: v.service, token: v.token, expires_at: v.expires_at, note: v.note };
    case "link": return { ...common, kind, url: v.url, description: v.description };
  }
}

interface Props {
  id: string | null;
  initialKind: Kind;
  initialTitle?: string;
  knownTags: string[];
  onClose: () => void;
  onSaved: (id: string) => Promise<void>;
}

export function EntryForm({ id, initialKind, initialTitle = "", knownTags, onClose, onSaved }: Props) {
  const [kind, setKind] = useState(initialKind);
  const [values, setValues] = useState<Values | null>(id ? null : { ...EMPTY, title: initialTitle });
  const [custom, setCustom] = useState<CustomField[]>([]);
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!id) return;
    api.get(id).then(
      ({ custom, tags, ...rest }) => {
        setValues({ ...EMPTY, ...rest, tags: tags.join(", ") });
        setCustom(custom);
      },
      (e) => setError(errorText(e)),
    );
  }, [id]);

  const set = (patch: Partial<Values>) => {
    setDirty(true);
    setValues((v) => v && { ...v, ...patch });
  };
  const setField = (i: number, patch: Partial<CustomField>) => {
    setDirty(true);
    setCustom((list) => list.map((f, n) => (n === i ? { ...f, ...patch } : f)));
  };

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await onSaved(await api.save(id, toDraft(kind, values!, custom)));
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  const input = (name: Exclude<keyof Values, "favorite">, label: ReactNode, extra: object = {}) => (
    <label>
      {label}
      <input value={values![name]} autoComplete="off" spellCheck={false}
        onChange={(e) => set({ [name]: e.target.value })} {...extra} />
    </label>
  );
  const secret = (name: "password" | "token", label: string) => (
    <label>
      {label}
      <SecretInput className="mono" value={values![name]} onChange={(e) => set({ [name]: e.target.value })} />
    </label>
  );
  const area = (name: "note" | "description", label: string) => (
    <label>
      {label}
      <textarea rows={3} value={values![name]} onChange={(e) => set({ [name]: e.target.value })} />
    </label>
  );

  return (
    <Dialog title={id ? "Изменить запись" : "Новая запись"} onClose={onClose} canDismiss={!dirty}>
      {!values ? <p className="error">{error}</p> : (
        <form onSubmit={submit}>
          {!id && (
            <fieldset className="kinds">
              <legend>Тип записи</legend>
              {(Object.keys(KIND_LABEL) as Kind[]).map((k) => (
                <label key={k}>
                  <input type="radio" name="kind" checked={kind === k} onChange={() => setKind(k)} />
                  {KIND_LABEL[k]}
                </label>
              ))}
            </fieldset>
          )}
          {input("title", "Название", { autoFocus: true, "data-autofocus": true })}
          {kind === "password" && <>{input("login", "Логин или email")}{secret("password", "Пароль")}{input("url", "Адрес сайта")}</>}
          {kind === "token" && <>
            {secret("token", "Значение токена")}
            {input("service", "Сервис")}
            {input("expires_at", "Срок действия (необязательно)", { type: "date" })}
          </>}
          {kind === "link" && <>{input("url", "Адрес сайта")}{area("description", "Описание")}</>}
          {kind !== "link" && area("note", "Заметка")}
          {input("tags", "Теги через запятую", { list: "known-tags" })}
          <datalist id="known-tags">{knownTags.map((t) => <option key={t} value={t} />)}</datalist>

          {custom.map((f, i) => {
            const value = {
              value: f.value, "aria-label": "Значение", placeholder: "Значение",
              onChange: (e: React.ChangeEvent<HTMLInputElement>) => setField(i, { value: e.target.value }),
            };
            return (
              <div className="custom" key={i}>
                <input value={f.label} placeholder="Название поля" aria-label="Название поля" autoComplete="off"
                  onChange={(e) => setField(i, { label: e.target.value })} />
                {f.hidden ? <SecretInput {...value} /> : <input {...value} autoComplete="off" />}
                <label className="check">
                  <input type="checkbox" checked={f.hidden} onChange={(e) => setField(i, { hidden: e.target.checked })} />
                  Скрывать
                </label>
                <IconButton label="Убрать поле" onClick={() => {
                  setDirty(true);
                  setCustom(custom.filter((_, n) => n !== i));
                }}><Trash2 /></IconButton>
              </div>
            );
          })}
          <button type="button" className="add-field"
            onClick={() => setCustom([...custom, { label: "", value: "", hidden: true }])}>
            <Plus /> Добавить поле
          </button>

          <div className="buttons">
            <p className="error" role="alert">{error}</p>
            <button type="button" onClick={onClose}>Отмена</button>
            <button className="primary" disabled={busy}>Сохранить</button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
