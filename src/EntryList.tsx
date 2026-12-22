import { Check, Copy, KeyRound, Link, SquareAsterisk, Star } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { EntryView, Kind } from "./api";
import { fieldKey, fieldLabel, primaryField, subtitle } from "./entries";
import type { CopyFn } from "./VaultScreen";

const ROW = 56;
const OVERSCAN = 6;

export const KIND_ICON: Record<Kind, typeof Link> = { password: KeyRound, token: SquareAsterisk, link: Link };

interface Props {
  entries: EntryView[];
  selectedId: string | null;
  copied: string | null;
  onSelect: (id: string) => void;
  onCopy: CopyFn;
}

/** Рисует только видимые строки, чтобы список на тысячи записей не тормозил поиск. */
export function EntryList({ entries, selectedId, copied, onSelect, onCopy }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 600 });

  useEffect(() => {
    const box = ref.current!;
    const measure = () => setView({ top: box.scrollTop, height: box.clientHeight });
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    return () => observer.disconnect();
  }, []);

  const selectedIndex = entries.findIndex((e) => e.id === selectedId);
  useEffect(() => {
    const box = ref.current!;
    const y = selectedIndex * ROW;
    if (selectedIndex < 0) return;
    if (y < box.scrollTop) box.scrollTop = y;
    else if (y + ROW > box.scrollTop + box.clientHeight) box.scrollTop = y + ROW - box.clientHeight;
  }, [selectedIndex, selectedId]);

  const first = Math.max(0, Math.floor(view.top / ROW) - OVERSCAN);
  const last = Math.ceil((view.top + view.height) / ROW) + OVERSCAN;

  return (
    <div ref={ref} className="list"
      onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}>
      <ul style={{ height: entries.length * ROW }}>
        {entries.slice(first, last).map((e, i) => {
          const Icon = KIND_ICON[e.kind];
          const main = primaryField(e);
          const done = main && copied === `${e.id}/${fieldKey(main.field)}`;
          return (
            <li key={e.id} style={{ top: (first + i) * ROW }} data-selected={e.id === selectedId}>
              <button type="button" className="row" aria-current={e.id === selectedId} onClick={() => onSelect(e.id)}>
                <Icon />
                <span className="row-text">
                  <b>{e.title}</b>
                  <small>{subtitle(e)}</small>
                </span>
                {e.favorite && <Star className="fav" aria-label="Избранное" />}
              </button>
              {main && (
                <button type="button" className={`icon-btn copy ${done ? "done" : ""}`}
                  title={`Скопировать: ${fieldLabel(main).toLowerCase()}`}
                  aria-label={`Скопировать ${fieldLabel(main).toLowerCase()}: ${e.title}`}
                  onClick={() => onCopy(e.id, main.field)}>
                  {done ? <Check /> : <Copy />}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
