import { Files, KeyRound, Link, Lock, Plus, Search, Settings as Gear, SquareAsterisk, Star, Tag } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorText, onAppEvent, type EntryView, type FieldRef, type Kind, type Status } from "./api";
import { collectTags, fieldKey, matches, primaryField, sameTag, type Filter } from "./entries";
import { search } from "./fuzzy";
import { EntryDetail } from "./EntryDetail";
import { EntryForm } from "./EntryForm";
import { EntryList } from "./EntryList";
import { SettingsDialog } from "./SettingsDialog";
import { IconButton } from "./ui";

type Modal = { type: "form"; id: string | null; kind: Kind } | { type: "settings" } | null;

export type CopyFn = (id: string, field: FieldRef) => void;

interface Props {
  status: Status;
  onLocked: () => void;
  onStatusChanged: () => void;
}

export function VaultScreen({ status, onLocked, onStatusChanged }: Props) {
  const [entries, setEntries] = useState<EntryView[] | null>(null);
  const [filter, setFilter] = useState<Filter>({ by: "all" });
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [modal, setModal] = useState<Modal>(null);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState<string | null>(null);
  const [backupError, setBackupError] = useState<string | null>(null);
  const [clearAt, setClearAt] = useState<number | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const attempt = useCallback(async <T,>(action: () => Promise<T>) => {
    try {
      setError("");
      return await action();
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  const reload = useCallback(() => attempt(async () => {
    setEntries(await api.list());
    setBackupError((await api.getConfig()).backup_error);
  }), [attempt]);
  useEffect(() => void reload(), [reload]);
  useEffect(() => onAppEvent("vault-changed", () => void reload()), [reload]);

  const visible = useMemo(
    () => search((entries ?? []).filter((e) => matches(e, filter)), query),
    [entries, filter, query],
  );
  const tags = useMemo(() => collectTags(entries ?? []), [entries]);
  const selected = visible.find((e) => e.id === selectedId) ?? visible[0] ?? null;

  const copy: CopyFn = useCallback((id, field) => void attempt(async () => {
    const secs = await api.copy(id, field);
    setCopied(`${id}/${fieldKey(field)}`);
    setClearAt(secs === null ? null : Date.now() + secs * 1000);
  }), [attempt]);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(null), 1500);
    return () => clearTimeout(timer);
  }, [copied, clearAt]);

  const lock = useCallback(async () => {
    await api.lock();
    onLocked();
  }, [onLocked]);

  const newKind: Kind = filter.by === "kind" ? filter.kind : "password";
  const openNew = useCallback(() => setModal({ type: "form", id: null, kind: newKind }), [newKind]);

  // e.code не зависит от раскладки: Ctrl+F работает и на русской.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey) return;
      if (e.code === "KeyL") void lock();
      else if (modal) return;
      else if (e.code === "KeyF") searchRef.current?.select();
      else if (e.code === "KeyN") openNew();
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lock, modal, openNew]);

  function onSearchKey(e: React.KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      const i = visible.findIndex((v) => v.id === selected?.id) + step;
      if (visible[i]) setSelectedId(visible[i].id);
    } else if (e.key === "Enter" && selected) {
      copy(selected.id, primaryField(selected).field);
    } else if (e.key === "Escape") {
      setQuery("");
    }
  }

  async function remove(id: string) {
    await attempt(() => api.remove(id));
    setSelectedId(null);
    await reload();
  }

  async function toggleFavorite(e: EntryView) {
    setSelectedId(e.id);
    await attempt(() => api.setFavorite(e.id, !e.favorite));
    await reload();
  }

  if (!entries) return error ? <p className="error">{error}</p> : null;

  const count = (f: Filter) => entries.filter((e) => matches(e, f)).length;
  const nav = (f: Filter, label: string, icon: ReactNode, n = count(f)) => (
    <button type="button" key={label} className="nav" aria-current={sameFilter(f, filter)} onClick={() => setFilter(f)}>
      {icon}
      <span>{label}</span>
      <small>{n || ""}</small>
    </button>
  );

  const advice = status.weak_password
    ? "Ваш мастер-пароль легко подобрать. Смените его в настройках."
    : !status.has_recovery && "Создайте код восстановления: без него забытый мастер-пароль не вернуть.";

  return (
    <>
    {!status.process_protected && (
      <div className="update" role="alert">
        <p>Windows не включила защиту памяти приложения. Перезапустите его и проверьте компьютер антивирусом.</p>
      </div>
    )}
    {advice && (
      <div className="update" role="status">
        <p>{advice}</p>
        <button type="button" onClick={() => setModal({ type: "settings" })}>Открыть настройки</button>
      </div>
    )}
    <div className="shell">
      <aside>
        <nav aria-label="Категории">
          {nav({ by: "all" }, "Все", <Files />)}
          {nav({ by: "favorite" }, "Избранное", <Star />)}
          {nav({ by: "kind", kind: "password" }, "Пароли", <KeyRound />)}
          {nav({ by: "kind", kind: "token" }, "Токены", <SquareAsterisk />)}
          {nav({ by: "kind", kind: "link" }, "Ссылки", <Link />)}
        </nav>
        {tags.length > 0 && (
          <nav aria-label="Теги" className="tags-nav">
            <h2>Теги</h2>
            {tags.map((t) => nav({ by: "tag", tag: t.tag }, t.tag, <Tag />, t.count))}
          </nav>
        )}
        <footer>
          <IconButton label="Настройки" onClick={() => setModal({ type: "settings" })}><Gear /></IconButton>
          <button type="button" className="nav" title="Ctrl+L" onClick={lock}>
            <Lock />
            <span>Заблокировать</span>
          </button>
        </footer>
      </aside>

      <section className="list-pane" aria-label="Записи">
        <div className="toolbar">
          <label className="search">
            <Search />
            <input ref={searchRef} autoFocus type="search" placeholder="Поиск" aria-label="Поиск" value={query}
              autoComplete="off" spellCheck={false} onChange={(e) => {
                setQuery(e.target.value);
                setSelectedId(null);
              }} onKeyDown={onSearchKey} />
          </label>
          <IconButton label="Новая запись (Ctrl+N)" className="add" onClick={openNew}><Plus /></IconButton>
        </div>
        {visible.length ? (
          <EntryList entries={visible} selectedId={selected?.id ?? null} copied={copied}
            onSelect={setSelectedId} onCopy={copy} />
        ) : (
          <div className="empty">
            {entries.length ? (
              <p>{query ? `По запросу «${query}» ничего нет` : "Здесь пока нет записей"}</p>
            ) : (
              <>
                <p>Сохраните первый пароль, токен или ссылку</p>
                <button type="button" className="primary" onClick={openNew}>Новая запись</button>
              </>
            )}
          </div>
        )}
      </section>

      <section className="detail-pane" aria-label="Запись">
        {selected && (
          <EntryDetail key={`${selected.id}-${selected.updated_at}`} entry={selected} copied={copied} onCopy={copy}
            onReveal={(field) => attempt(() => api.reveal(selected.id, field))}
            onOpen={() => void attempt(() => api.openUrl(selected.id))}
            onEdit={() => setModal({ type: "form", id: selected.id, kind: selected.kind })}
            onFavorite={() => void toggleFavorite(selected)}
            onDelete={() => void remove(selected.id)} />
        )}
      </section>

      <div className="status" role="status">
        {error ? <span className="error">{error}</span>
          : backupError ? <span className="error">{errorText(backupError)}</span>
          : clearAt && <ClipboardCountdown key={clearAt} until={clearAt} onDone={() => setClearAt(null)} />}
      </div>

      {modal?.type === "form" && (
        <EntryForm id={modal.id} initialKind={modal.kind} knownTags={tags.map((t) => t.tag)}
          onClose={() => setModal(null)}
          onSaved={async (id) => {
            await reload();
            setModal(null);
            setSelectedId(id);
          }} />
      )}
      {modal?.type === "settings" && (
        <SettingsDialog status={status} onStatusChanged={onStatusChanged} onClose={() => {
          setModal(null);
          void reload();
        }} />
      )}
    </div>
    </>
  );
}

function sameFilter(a: Filter, b: Filter) {
  if (a.by === "kind" && b.by === "kind") return a.kind === b.kind;
  if (a.by === "tag" && b.by === "tag") return sameTag(a.tag, b.tag);
  return a.by === b.by;
}

function ClipboardCountdown({ until, onDone }: { until: number; onDone: () => void }) {
  const [left, setLeft] = useState(() => Math.ceil((until - Date.now()) / 1000));
  useEffect(() => {
    const timer = setInterval(() => {
      const next = Math.ceil((until - Date.now()) / 1000);
      if (next > 0) setLeft(next);
      else onDone();
    }, 250);
    return () => clearInterval(timer);
  }, [until, onDone]);
  return <span>Скопировано. Буфер очистится через {left} с</span>;
}
