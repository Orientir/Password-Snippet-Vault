import { useEffect, useState } from "react";
import { api, errorText } from "./api";

const MODIFIERS = ["Control", "Shift", "Alt", "Meta"];
/** Alt+Space Windows отдаёт системному меню окна, поэтому нажатием его не поймать. */
const PRESETS = ["Ctrl+Shift+Space", "Alt+Space"];

const pretty = (hotkey: string) => hotkey.replace(/\b(Key|Digit)(?=\w$)/, "").replaceAll("+", " + ");

export function HotkeySetting({ value, problem }: { value: string; problem: string | null }) {
  const [hotkey, setHotkey] = useState(value);
  const [recording, setRecording] = useState(false);
  const [error, setError] = useState(problem ? errorText(problem) : "");

  async function apply(next: string) {
    setRecording(false);
    try {
      await api.setHotkey(next);
      setHotkey(next);
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
  }

  useEffect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setRecording(false);
      if (MODIFIERS.includes(e.key)) return;
      const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"];
      void apply([...mods.filter(Boolean), e.code].join("+"));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [recording]);

  return (
    <div className="setting">
      <span>Вызов мини-окна: <b>{pretty(hotkey)}</b></span>
      <div className="hotkey">
        {PRESETS.filter((p) => p !== hotkey).map((p) => (
          <button type="button" key={p} onClick={() => void apply(p)}>{pretty(p)}</button>
        ))}
        <button type="button" aria-pressed={recording} onClick={() => setRecording(!recording)}>
          {recording ? "Нажмите сочетание…" : "Своё сочетание"}
        </button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </div>
  );
}
