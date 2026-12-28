import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export type Kind = "password" | "token" | "link";

export type FieldRef =
  | "url" | "login" | "password" | "service" | "token" | "expires_at" | "note" | "description"
  | { custom: number };

export interface FieldView {
  field: FieldRef;
  label: string | null;
  secret: boolean;
  /** У секретных полей всегда null: значение приходит только из revealField. */
  value: string | null;
}

export interface EntryView {
  id: string;
  kind: Kind;
  title: string;
  favorite: boolean;
  tags: string[];
  created_at: number;
  updated_at: number;
  fields: FieldView[];
}

export interface CustomField {
  label: string;
  value: string;
  hidden: boolean;
}

export type EntryData =
  | { kind: "password"; url: string; login: string; password: string; note: string }
  | { kind: "token"; service: string; token: string; expires_at: string; note: string }
  | { kind: "link"; url: string; description: string };

export type EntryDraft = EntryData & {
  title: string;
  tags: string[];
  custom: CustomField[];
  favorite: boolean;
};

export interface Settings {
  clipboard_clear_secs: number;
}

export interface Config {
  hotkey: string;
  hotkey_error: string | null;
  idle_lock_secs: number;
  check_updates: boolean;
  backup_dir: string | null;
  backup_error: string | null;
  version: string;
}

export interface Update {
  version: string;
}

export interface Status {
  exists: boolean;
  unlocked: boolean;
  has_recovery: boolean;
  weak_password: boolean;
  process_protected: boolean;
  path: string;
}

export const api = {
  status: () => invoke<Status>("status"),
  /** Возвращает код восстановления, как и recover, changePassword и newRecoveryCode. */
  createVault: (password: string) => invoke<string>("create_vault", { password }),
  recover: (code: string, password: string) => invoke<string>("recover", { code, password }),
  unlock: (password: string) => invoke<void>("unlock", { password }),
  /** Пересоздаёт окна, чтобы в их памяти не остались введённый пароль и показанный код. */
  forgetTyped: () => invoke<void>("forget_typed"),
  lock: () => invoke<void>("lock"),
  list: () => invoke<EntryView[]>("list_entries"),
  get: (id: string) => invoke<EntryDraft & { id: string }>("get_entry", { id }),
  save: (id: string | null, draft: EntryDraft) => invoke<string>("save_entry", { id, draft }),
  remove: (id: string) => invoke<void>("delete_entry", { id }),
  setFavorite: (id: string, favorite: boolean) => invoke<void>("set_favorite", { id, favorite }),
  reveal: (id: string, field: FieldRef) => invoke<string>("reveal_field", { id, field }),
  /** Через сколько секунд буфер очистится; null, если поле не секретное. */
  copy: (id: string, field: FieldRef) => invoke<number | null>("copy_field", { id, field }),
  openUrl: (id: string) => invoke<void>("open_url", { id }),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  changePassword: (current: string, next: string) => invoke<string>("change_password", { current, new: next }),
  newRecoveryCode: (current: string) => invoke<string>("new_recovery_code", { current }),
  /** Копирует выделенный секрет мимо журнала буфера, потом буфер очистится. */
  copySecretText: (text: string) => invoke<void>("copy_secret_text", { text }),
  copyRecoveryCode: (code: string) => invoke<void>("copy_recovery_code", { code }),
  /** Здесь и ниже false: окно выбора файла закрыли. */
  chooseBackupDir: () => invoke<boolean>("choose_backup_dir"),
  stopBackups: () => invoke<void>("stop_backups"),
  exportBackup: () => invoke<boolean>("export_backup"),
  restoreBackup: () => invoke<boolean>("restore_backup"),
  getConfig: () => invoke<Config>("get_config"),
  setHotkey: (hotkey: string) => invoke<void>("set_hotkey", { hotkey }),
  setIdleLock: (secs: number) => invoke<void>("set_idle_lock", { secs }),
  setCheckUpdates: (enabled: boolean) => invoke<void>("set_check_updates", { enabled }),
  getUpdate: () => invoke<Update | null>("get_update"),
  checkUpdate: () => invoke<Update | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  touch: () => invoke<void>("touch"),
  /** Закреплённое мини-окно остаётся на экране, когда переходят в другую программу. */
  pinLauncher: (pinned: boolean) => invoke<void>("pin_launcher", { pinned }),
  hideLauncher: (returnFocus: boolean) => invoke<void>("hide_launcher", { returnFocus }),
  openMain: () => invoke<void>("open_main"),
};

/** Подписка на событие приложения. Возвращает отписку, готовую для useEffect. */
export function onAppEvent(name: "vault-changed" | "launcher-shown" | "update-found", handler: () => void): () => void {
  const off = getCurrentWebviewWindow().listen(name, handler);
  return () => void off.then((f) => f());
}

export function errorText(e: unknown): string {
  const s = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
  return s.charAt(0).toUpperCase() + s.slice(1);
}
