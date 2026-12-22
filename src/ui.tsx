import { Eye, EyeOff, X } from "lucide-react";
import { useEffect, useRef, useState, type InputHTMLAttributes, type ReactNode } from "react";

interface IconButtonProps {
  label: string;
  onClick: () => void;
  children: ReactNode;
  className?: string;
  pressed?: boolean;
}

export function IconButton({ label, onClick, children, className = "", pressed }: IconButtonProps) {
  return (
    <button type="button" className={`icon-btn ${className}`} title={label} aria-label={label}
      aria-pressed={pressed} onClick={onClick}>
      {children}
    </button>
  );
}

/** Поле, скрытое точками, с кнопкой «Показать». */
export function SecretInput(props: InputHTMLAttributes<HTMLInputElement>) {
  const [shown, setShown] = useState(false);
  return (
    <span className="secret-input">
      <input {...props} type={shown ? "text" : "password"} autoComplete="off" spellCheck={false} />
      <IconButton label={shown ? "Скрыть" : "Показать"} onClick={() => setShown(!shown)}>
        {shown ? <EyeOff /> : <Eye />}
      </IconButton>
    </span>
  );
}

interface DialogProps {
  title: string;
  onClose: () => void;
  /** false не даёт случайно закрыть окно клавишей Esc. */
  canDismiss?: boolean;
  children: ReactNode;
}

export function Dialog({ title, onClose, canDismiss = true, children }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    if (!dialog.open) dialog.showModal();
    // showModal ставит фокус на первую кнопку, то есть на крестик.
    dialog.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, []);
  return (
    <dialog ref={ref} aria-label={title}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        if (canDismiss) onClose();
      }}
      onCancel={(e) => e.preventDefault()}>
      <header>
        <h2>{title}</h2>
        <IconButton label="Закрыть" onClick={onClose}><X /></IconButton>
      </header>
      {children}
    </dialog>
  );
}
