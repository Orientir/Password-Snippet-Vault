import { LockKeyhole, Plus, Search, Star } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent, type MouseEvent } from "react";
import { api, errorText, onAppEvent, type EntryView, type FieldView, type Status } from "./api";
import { collectTags, fieldLabel, primaryField, secondaryFields, subtitle } from "./entries";
import { EntryForm } from "./EntryForm";
import { KIND_ICON } from "./EntryList";
import { search } from "./fuzzy";
import { IconButton } from "./ui";

/** Больше на экран быстрого доступа не нужно: дальше уточняют запрос. */
const MAX_RESULTS = 50;

export function Launcher() {
  const [status, setStatus] = useState<Status | null>(null);
  const [entries, setEntries] = useState<EntryView[]>([]);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [adding, setAdding] = useState(false);
  const addingRef = useRef(false);
  const inputRef = useRef<HTMLInputElement>(null);
  /** Где был указатель: окно открывается прямо под ним, и это ещё не выбор мышью. */
  const pointer = useRef<string | null>(null);
  const listRef = useRef<HTMLUListElement>(null);

  const refresh = useCallback(async () => {
    try {
      const next = await api.status();
      setEntries(next.unlocked ? await api.list() : []);
      setStatus(next);
      if (!next.unlocked) setAdding(false);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => void refresh(), [refresh]);
  useEffect(() => onAppEvent("vault-changed", () => void refresh()), [refresh]);
  useEffect(() => {
    addingRef.current = adding;
    void api.pinLauncher(adding);
    if (!adding) inputRef.current?.focus();
  }, [adding]);
  useEffect(() => onAppEvent("launcher-shown", () => {
    // Начатую запись не теряем, даже если окно успели спрятать.
    if (addingRef.current) return;
    setQuery("");
    setIndex(0);
    setPassword("");
    setError("");
    pointer.current = null;
    inputRef.current?.focus();
  }), []);
  useEffect(() => inputRef.current?.focus(), [status]);

  const results = useMemo(() => search(entries, query).slice(0, MAX_RESULTS), [entries, query]);
  const current = results[index];

  useEffect(() => {
    listRef.current?.children[index]?.scrollIntoView({ block: "nearest" });
  }, [index, results]);

  /** Окно закрывается только после успеха, иначе ошибку никто не увидит. */
  async function finish(action: () => Promise<unknown>, returnFocus: boolean) {
    try {
      await action();
      await api.hideLauncher(returnFocus);
    } catch (e) {
      setError(errorText(e));
    }
  }

  const copy = (entry: EntryView, field: FieldView | undefined) => {
    if (field) void finish(() => api.copy(entry.id, field.field), true);
  };
  const activate = (entry: EntryView) => {
    if (entry.kind === "link") void finish(() => api.openUrl(entry.id), false);
    else copy(entry, primaryField(entry));
  };

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      return void api.hideLauncher(true);
    }
    if (!status?.unlocked) return;
    if ((e.ctrlKey || e.metaKey) && e.code === "KeyN") {
      e.preventDefault();
      return setAdding(true);
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      if (results.length) setIndex((index + step + results.length) % results.length);
    } else if (!current) {
      return;
    } else if (e.key === "Enter") {
      e.preventDefault();
      activate(current);
    } else if ((e.ctrlKey || e.metaKey) && !e.altKey && e.code === "KeyC") {
      e.preventDefault();
      copy(current, secondaryFields(current)[e.shiftKey ? 1 : 0]);
    }
  }

  function onPointer(e: MouseEvent, i: number) {
    const at = `${e.screenX},${e.screenY}`;
    if (pointer.current && pointer.current !== at) setIndex(i);
    pointer.current = at;
  }

  /** Показывает новую запись выбранной: Enter сразу скопирует её. */
  async function onSaved(id: string) {
    const next = await api.list();
    const title = next.find((e) => e.id === id)?.title ?? "";
    setEntries(next);
    setQuery(title);
    setIndex(Math.max(0, search(next, title).slice(0, MAX_RESULTS).findIndex((e) => e.id === id)));
    setAdding(false);
  }

  async function unlock(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await api.unlock(password);
      setPassword("");
      await refresh();
    } catch (err) {
      setError(errorText(err));
    }
    setBusy(false);
  }

  if (!status) return null;

  if (!status.unlocked) {
    return (
      <main className="launcher" onKeyDown={onKeyDown}>
        {status.exists ? (
          <form className="launcher-search" onSubmit={unlock}>
            <LockKeyhole />
            <input ref={inputRef} type="password" autoFocus placeholder="Мастер-пароль" aria-label="Мастер-пароль"
              autoComplete="off" value={password} readOnly={busy} onChange={(e) => setPassword(e.target.value)} />
          </form>
        ) : (
          <div className="empty">
            <p>Сначала создайте хранилище</p>
            <button type="button" className="primary" autoFocus onClick={() => void api.openMain()}>Открыть приложение</button>
          </div>
        )}
        <p className="error launcher-error" role="alert">{error}</p>
      </main>
    );
  }

  const [second, third] = current ? secondaryFields(current) : [];
  const main = current && primaryField(current);
  return (
    <>
      <main className="launcher" onKeyDown={onKeyDown}>
        <div className="launcher-search">
          <Search />
          <input ref={inputRef} autoFocus placeholder="Поиск" aria-label="Поиск" autoComplete="off" spellCheck={false}
            role="combobox" aria-expanded="true" aria-controls="results" aria-activedescendant={current && `r-${current.id}`}
            value={query} onChange={(e) => {
              setQuery(e.target.value);
              setIndex(0);
              setError("");
            }} />
          <IconButton label="Новая запись (Ctrl+N)" onClick={() => setAdding(true)}><Plus /></IconButton>
        </div>
        <ul ref={listRef} id="results" role="listbox" aria-label="Записи">
          {results.map((e, i) => {
            const Icon = KIND_ICON[e.kind];
            return (
              <li key={e.id} id={`r-${e.id}`} role="option" aria-selected={i === index}
                onClick={() => activate(e)} onMouseMove={(ev) => onPointer(ev, i)}>
                <Icon />
                <span className="row-text">
                  <b>{e.title}</b>
                  <small>{subtitle(e)}</small>
                </span>
                {e.favorite && <Star className="fav" aria-label="Избранное" />}
              </li>
            );
          })}
        </ul>
        {!results.length && (
          <div className="empty">
            <p>{query ? `По запросу «${query}» ничего нет` : "Записей пока нет"}</p>
            <button type="button" className="primary" onClick={() => setAdding(true)}>Новая запись</button>
          </div>
        )}
        <footer>
          {error ? <span className="error" role="alert">{error}</span> : current && (
            <>
              {current.kind === "link" ? <Hint keys="Enter" text="открыть" /> : main && <Hint keys="Enter" text={fieldLabel(main)} />}
              {second && <Hint keys="Ctrl+C" text={fieldLabel(second)} />}
              {third && <Hint keys="Ctrl+Shift+C" text={fieldLabel(third)} />}
          </>
        )}
      </footer>
    </main>
    {adding && (
      <EntryForm id={null} initialKind="password" initialTitle={query} knownTags={collectTags(entries).map((t) => t.tag)}
        onClose={() => setAdding(false)} onSaved={onSaved} />
    )}
    </>
  );
}

const Hint = ({ keys, text }: { keys: string; text: string }) => (
  <span><kbd>{keys}</kbd> {text.toLowerCase()}</span>
);
