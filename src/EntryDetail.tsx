import { Check, Copy, ExternalLink, Eye, EyeOff, Pencil, Star, Trash2 } from "lucide-react";
import { useState } from "react";
import type { EntryView, FieldRef, FieldView } from "./api";
import { expiry, fieldKey, fieldLabel, formatDate, KIND_LABEL } from "./entries";
import { Dialog, IconButton } from "./ui";
import type { CopyFn } from "./VaultScreen";

interface Props {
  entry: EntryView;
  copied: string | null;
  onCopy: CopyFn;
  onReveal: (field: FieldRef) => Promise<string | undefined>;
  onOpen: () => void;
  onEdit: () => void;
  onFavorite: () => void;
  onDelete: () => void;
}

export function EntryDetail({ entry, copied, onCopy, onReveal, onOpen, onEdit, onFavorite, onDelete }: Props) {
  const [confirming, setConfirming] = useState(false);
  return (
    <article>
      <header className="detail-head">
        <div>
          <p className="kind">{KIND_LABEL[entry.kind]}</p>
          <h1>{entry.title}</h1>
        </div>
        <div className="actions">
          <IconButton label={entry.favorite ? "Убрать из избранного" : "В избранное"} pressed={entry.favorite}
            className="star" onClick={onFavorite}><Star /></IconButton>
          <IconButton label="Изменить" onClick={onEdit}><Pencil /></IconButton>
          <IconButton label="Удалить" onClick={() => setConfirming(true)}><Trash2 /></IconButton>
        </div>
      </header>

      <dl>
        {entry.fields.map((f) => (
          <Field key={fieldKey(f.field)} field={f} copied={copied === `${entry.id}/${fieldKey(f.field)}`}
            onCopy={() => onCopy(entry.id, f.field)} onReveal={() => onReveal(f.field)} onOpen={onOpen} />
        ))}
      </dl>

      {entry.tags.length > 0 && (
        <ul className="tags" aria-label="Теги">{entry.tags.map((t) => <li key={t}>{t}</li>)}</ul>
      )}
      <p className="dates">Изменено {formatDate(entry.updated_at)}</p>

      {confirming && (
        <Dialog title="Удалить запись?" onClose={() => setConfirming(false)}>
          <p>«{entry.title}» исчезнет из хранилища. Вернуть её не получится.</p>
          <div className="buttons">
            <button type="button" onClick={() => setConfirming(false)}>Отмена</button>
            <button type="button" className="danger" onClick={onDelete}>Удалить</button>
          </div>
        </Dialog>
      )}
    </article>
  );
}

interface FieldProps {
  field: FieldView;
  copied: boolean;
  onCopy: () => void;
  onReveal: () => Promise<string | undefined>;
  onOpen: () => void;
}

function Field({ field, copied, onCopy, onReveal, onOpen }: FieldProps) {
  const [revealed, setRevealed] = useState<string | null>(null);
  const name = fieldLabel(field);
  const value = field.secret ? revealed : field.value;
  const expires = field.field === "expires_at" && field.value ? expiry(field.value) : null;

  return (
    <div className="field">
      <dt>{name}</dt>
      <dd className={field.secret ? "mono" : ""} onCopy={(e) => {
        if (!field.secret) return;
        // Обычное копирование попало бы в журнал Win+V и осталось в буфере навсегда.
        e.preventDefault();
        onCopy();
      }} onDragStart={(e) => field.secret && e.preventDefault()}>
        {value === null ? <span aria-label="Скрыто">••••••••••</span>
          : expires ? formatDate(value) : value}
        {expires?.text && <span className={expires.urgent ? "badge urgent" : "badge"}>{expires.text}</span>}
      </dd>
      <div className="actions">
        {field.secret && (
          <IconButton label={`${revealed === null ? "Показать" : "Скрыть"}: ${name}`}
            onClick={async () => setRevealed(revealed === null ? (await onReveal()) ?? null : null)}>
            {revealed === null ? <Eye /> : <EyeOff />}
          </IconButton>
        )}
        {field.field === "url" && <IconButton label="Открыть в браузере" onClick={onOpen}><ExternalLink /></IconButton>}
        <IconButton label={`Скопировать: ${name}`} className={copied ? "copy done" : "copy"} onClick={onCopy}>
          {copied ? <Check /> : <Copy />}
        </IconButton>
      </div>
    </div>
  );
}
