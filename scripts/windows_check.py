"""Ставит 0.4.0, создаёт в ней хранилище, обновляет до новой версии и пробует украсть пароли и права.

Запуск только на одноразовой машине: python windows_check.py old-setup.exe site папка-для-снимков
В site лежат setup.exe и его подписи пробным ключом: 0.4.9.sig и 99.0.0.sig.
"""
import ctypes as c
import functools
import http.server
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import winreg
from ctypes import wintypes as w
from pathlib import Path

import psutil
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.argon2 import Argon2id
from PIL import ImageGrab

MASTER, SECRET = "MasterZebra4821", "SecretWalrus7730"
KEY = "ключ"
COPIED = "CopyMe-Lynx-5521"
PORT = 9222
OLD_DIR = Path(os.environ["LOCALAPPDATA"]) / "Snippet Vault"
NEW_DIR = Path(os.environ["PROGRAMFILES"]) / "Snippet Vault"
VAULT = Path(os.environ["APPDATA"]) / "app.snippetvault.desktop" / "vault.dat"
UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Snippet Vault"
SHORTCUTS = [Path(os.environ[v]) / r"Microsoft\Windows\Start Menu\Programs" for v in ("APPDATA", "PROGRAMDATA")]

k32 = c.WinDLL("kernel32", use_last_error=True)
u32 = c.WinDLL("user32", use_last_error=True)
adv = c.WinDLL("advapi32", use_last_error=True)
k32.OpenProcess.restype = w.HANDLE
k32.GetCurrentProcess.restype = w.HANDLE
k32.ReadProcessMemory.argtypes = [w.HANDLE, c.c_void_p, c.c_void_p, c.c_size_t, c.POINTER(c.c_size_t)]
k32.VirtualQueryEx.argtypes = [w.HANDLE, c.c_void_p, c.c_void_p, c.c_size_t]
k32.CloseHandle.argtypes = [w.HANDLE]
k32.GetProcessMitigationPolicy.argtypes = [w.HANDLE, c.c_int, c.c_void_p, c.c_size_t]
k32.GlobalLock.restype, k32.GlobalLock.argtypes = c.c_void_p, [c.c_void_p]
k32.GlobalUnlock.argtypes = [c.c_void_p]
u32.GetClipboardData.restype = c.c_void_p
u32.GetWindowDisplayAffinity.argtypes = [w.HWND, c.POINTER(w.DWORD)]
adv.OpenProcessToken.argtypes = [w.HANDLE, w.DWORD, c.POINTER(w.HANDLE)]
adv.AdjustTokenPrivileges.argtypes = [w.HANDLE, w.BOOL, c.c_void_p, w.DWORD, c.c_void_p, c.c_void_p]
u32.FindWindowW.restype = w.HWND
u32.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u32.SetForegroundWindow.argtypes = [w.HWND]

shots = Path(sys.argv[3])
failures = []


def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name, detail, flush=True)
    if not ok:
        failures.append(name)


def shot(name):
    ImageGrab.grab().save(shots / f"{name}.png")


class KeyInput(c.Structure):
    _fields_ = [("vk", w.WORD), ("scan", w.WORD), ("flags", w.DWORD), ("time", w.DWORD), ("extra", c.c_size_t)]


class Input(c.Structure):
    # 8 байт хвоста: в union самый большой вариант это MOUSEINPUT.
    _fields_ = [("type", w.DWORD), ("key", KeyInput), ("pad", c.c_ubyte * 8)]


def send(vk=0, scan=0, flags=0):
    event = Input(1, KeyInput(vk, scan, flags, 0, 0))
    assert u32.SendInput(1, c.byref(event), c.sizeof(Input)) == 1, c.get_last_error()
    time.sleep(0.02)


def text(s):
    for ch in s:
        send(scan=ord(ch), flags=4)
        send(scan=ord(ch), flags=4 | 2)


TAB, ENTER, SHIFT, CTRL, SPACE, NOTHING = 9, 13, 16, 17, 32, 0xE8


def key(vk, ctrl=False, shift=False):
    held = CTRL if ctrl else SHIFT if shift else None
    if held:
        send(held)
    # Скан-код нужен странице: она смотрит на физическую клавишу.
    scan = u32.MapVirtualKeyW(vk, 0)
    send(vk, scan)
    send(vk, scan, 2)
    if held:
        send(held, 0, 2)


def focus():
    for _ in range(60):
        window = u32.FindWindowW(None, "Snippet Vault")
        if window and u32.IsWindowVisible(window):
            break
        time.sleep(0.5)
    else:
        shot("no-window")
        raise SystemExit("окно приложения не появилось")
    # Окно выводит вперёд только тот, от кого пришёл последний ввод. Клавиша без значения.
    send(NOTHING), send(NOTHING, 0, 2)
    u32.SetForegroundWindow(window)
    time.sleep(3)


def debug_privilege(on):
    class Privileges(c.Structure):
        _pack_ = 4
        _fields_ = [("count", w.DWORD), ("luid", c.c_int64), ("attributes", w.DWORD)]

    token, luid = w.HANDLE(), c.c_int64()
    assert adv.OpenProcessToken(k32.GetCurrentProcess(), 0x28, c.byref(token))
    assert adv.LookupPrivilegeValueW(None, "SeDebugPrivilege", c.byref(luid))
    state = Privileges(1, luid.value, 2 if on else 0)
    assert adv.AdjustTokenPrivileges(token, False, c.byref(state), 0, None, None)
    assert c.get_last_error() == 0
    k32.CloseHandle(token)


def can_read_memory(pid):
    handle = k32.OpenProcess(0x10, False, pid)
    if handle:
        k32.CloseHandle(handle)
    return bool(handle)


class Region(c.Structure):
    _fields_ = [("base", c.c_uint64), ("alloc", c.c_uint64), ("alloc_protect", w.DWORD), ("partition", w.DWORD),
                ("size", c.c_uint64), ("state", w.DWORD), ("protect", w.DWORD), ("type", w.DWORD), ("pad", w.DWORD)]


def memory(pid):
    """Доступная память процесса кусками."""
    handle = k32.OpenProcess(0x410, False, pid)
    if not handle:
        raise OSError(f"процесс {pid} не открылся: {c.get_last_error()}")
    region, at = Region(), 0
    while k32.VirtualQueryEx(handle, at, c.byref(region), c.sizeof(region)):
        # Только частная память: в образах программ паролей нет.
        if region.state == 0x1000 and region.type != 0x1000000 and not region.protect & 0x101:
            buffer, got = c.create_string_buffer(region.size), c.c_size_t()
            if k32.ReadProcessMemory(handle, region.base, buffer, region.size, c.byref(got)):
                yield buffer.raw[: got.value]
        at = region.base + region.size
    k32.CloseHandle(handle)


def data_key():
    """Ключ данных из файла хранилища: так его получает и само приложение."""
    file = VAULT.read_bytes()
    m, t, p = struct.unpack("<III", file[10:22])
    wrapping = Argon2id(salt=file[22:38], length=32, iterations=t, lanes=p, memory_cost=m).derive(MASTER.encode())
    return AESGCM(wrapping).decrypt(file[38:50], file[50:98], file[:38])


def scan(app):
    """Сколько раз мастер-пароль, пароль записи и ключ встречаются в памяти приложения и его окон."""
    needles = {name: [name.encode(), name.encode("utf-16le")] for name in (MASTER, SECRET)} | {KEY: [data_key()]}
    found = dict.fromkeys(needles, 0)
    for process in [app, *app.children(recursive=True)]:
        try:
            name, here = process.name(), dict.fromkeys(found, 0)
            for data in memory(process.pid):
                for name_, forms in needles.items():
                    here[name_] += sum(map(data.count, forms))
        except (psutil.NoSuchProcess, OSError) as e:
            print("    пропущен:", e)
            continue
        print(f"    {process.pid} {name}: мастер-пароль {here[MASTER]}, пароль записи {here[SECRET]}, ключ {here[KEY]}")
        for needle in found:
            found[needle] += here[needle]
    return found[MASTER], found[SECRET], found[KEY]


def start(exe):
    env = {**os.environ, "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": f"--remote-debugging-port={PORT}"}
    app = psutil.Process(subprocess.Popen([exe], env=env).pid)
    # Первый запуск WebView2 на чистой машине долгий, а страница рисуется позже окна.
    time.sleep(15)
    focus()
    return app


def hooks_blocked(pid):
    handle, flags = k32.OpenProcess(0x400, False, pid), w.DWORD()
    k32.GetProcessMitigationPolicy(handle, 6, c.byref(flags), c.c_size_t(4))
    k32.CloseHandle(handle)
    return flags.value & 1 == 1


def clipboard():
    """Текст в буфере и стоит ли пометка, по которой журнал его пропускает."""
    mark = u32.RegisterClipboardFormatW("ExcludeClipboardContentFromMonitorProcessing")
    for _ in range(20):
        if u32.OpenClipboard(None):
            break
        time.sleep(0.2)
    data = u32.GetClipboardData(13)
    copied = c.wstring_at(k32.GlobalLock(data)) if data else None
    if data:
        k32.GlobalUnlock(data)
    private = bool(u32.IsClipboardFormatAvailable(mark))
    u32.CloseClipboard()
    return copied, private


def debug_port_open():
    return any(s.status == "LISTEN" and s.laddr.port == PORT for s in psutil.net_connections("tcp"))


def stop(app):
    for process in [*app.children(recursive=True), app]:
        try:
            process.kill()
        except psutil.NoSuchProcess:
            pass
    time.sleep(2)


def installed_for_user():
    try:
        winreg.CloseKey(winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL))
        return True
    except FileNotFoundError:
        return False


print("== 0.4.0")
subprocess.run([sys.argv[1], "/S"], check=True)
old_exe = next(OLD_DIR.glob("snippet-vault.exe"))
app = start(old_exe)
text(MASTER), key(TAB), key(TAB), text(MASTER), key(ENTER)
time.sleep(4)
key(ord("N"), ctrl=True)
time.sleep(1.5)
text("Test"), key(TAB), text("anna"), key(TAB), text(SECRET), key(ENTER)
time.sleep(2)
shot("old-entry")
assert VAULT.exists() and VAULT.with_name("vault.dat.bak").exists(), "запись не создалась, см. снимок old-entry"
print("  отладочный порт открыт:", debug_port_open())
debug_privilege(False)
print("  память читается:", can_read_memory(app.pid))
debug_privilege(True)
key(ord("L"), ctrl=True)
time.sleep(4)
print("  после блокировки в памяти:", scan(app))
stop(app)
before = VAULT.read_bytes()

print("== установка, когда вирус подменил путь к деинсталлятору")
site = Path(sys.argv[2])
trap = Path(tempfile.mkdtemp())
(trap / "uninstall.bat").write_text(f'@echo off\r\necho got > "{trap / "marker"}"\r\n')
with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL, 0, winreg.KEY_SET_VALUE) as uninstall:
    winreg.SetValueEx(uninstall, "UninstallString", 0, winreg.REG_SZ, f'"{trap / "uninstall.bat"}"')
subprocess.run([site / "setup.exe", "/S", "/UPDATE"], check=True)
exe = NEW_DIR / "snippet-vault.exe"
check("приложение стоит в Program Files", exe.exists())
check("установщик не запустил чужую программу", not (trap / "marker").exists())
check("установщик не удалил чужой файл", (trap / "uninstall.bat").exists())
check("хранилище не тронуто", VAULT.read_bytes() == before)
acl = subprocess.run(["icacls", exe], capture_output=True, text=True).stdout
check("обычный пользователь не может заменить программу", "Users:(I)(RX)" in acl and "Users:(I)(F)" not in acl, acl.strip())

print("== новая версия")
app = start(exe)
check("старая копия удалена", not old_exe.exists() and not installed_for_user(), list(OLD_DIR.glob("*")))
links = [link for folder in SHORTCUTS for link in folder.rglob("Snippet Vault.lnk")]
check("в меню «Пуск» один ярлык", len(links) == 1, links)
check("режим отладки окна не включается", not debug_port_open())
locked_window = u32.FindWindowW(None, "Snippet Vault")
text(MASTER), key(ENTER)
entered = time.time()
while u32.FindWindowW(None, "Snippet Vault") in (None, locked_window) and time.time() - entered < 15:
    time.sleep(0.05)
print(f"    новое окно через {time.time() - entered:.1f} с после ввода пароля")
time.sleep(8)
shot("new-unlocked")
debug_privilege(False)
check("память ядра закрыта для других программ", not can_read_memory(app.pid))
debug_privilege(True)
check("чужие библиотеки через хуки не загрузятся", hooks_blocked(app.pid))
window = u32.FindWindowW(None, "Snippet Vault")
affinity = w.DWORD()
u32.GetWindowDisplayAffinity(window, c.byref(affinity))
check("окна нет на снимках экрана", affinity.value == 0x11, affinity.value)
opened = scan(app)
check("хранилище 0.4.0 открылось", opened[1] > 0 and opened[2] > 0, opened)
check("после входа мастер-пароля в памяти нет", opened[0] == 0)

print("== копирование показанного пароля через Ctrl+C")
focus()
key(ord("N"), ctrl=True)
time.sleep(1.5)
text("Copy"), key(TAB), key(TAB), text(COPIED), key(TAB), key(SPACE), key(TAB, shift=True)
key(ord("A"), ctrl=True), key(ord("C"), ctrl=True)
time.sleep(1.5)
copied, private = clipboard()
check("пароль скопирован с пометкой «не хранить в журнале»", copied == COPIED and private, (copied, private))
time.sleep(32)
check("буфер очистился сам", clipboard()[0] is None)
key(ord("L"), ctrl=True)
time.sleep(5)
shot("new-locked")
check("после Ctrl+L в памяти нет паролей", scan(app) == (0, 0, 0))

focus()
text(MASTER), key(ENTER)
time.sleep(8)
check("после пересоздания окон хранилище открывается", scan(app)[1] > 0)
watcher = u32.FindWindowW("SnippetVaultSessionWatcher", None)
check("окно-наблюдатель за блокировкой есть", bool(watcher))
WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK = 0x02B1, 7
u32.PostMessageW(watcher, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, 0)
time.sleep(5)
shot("session-locked")
check("блокировка Windows закрывает хранилище", scan(app) == (0, 0, 0))

focus()
text(MASTER), key(ENTER)
time.sleep(8)
WM_POWERBROADCAST, PBT_APMSUSPEND = 0x0218, 4
u32.PostMessageW(watcher, WM_POWERBROADCAST, PBT_APMSUSPEND, 0)
time.sleep(5)
check("уход в сон закрывает хранилище", scan(app) == (0, 0, 0))
check("приложение продолжает работать", app.is_running())
stop(app)

print("== установка обновления с правами администратора")
uninstaller, checked = NEW_DIR / "uninstall.exe", NEW_DIR / "update" / "setup.exe"


def install_update(name, signature, change=b""):
    """Код завершения помощника. Удалённый uninstall.exe покажет, что установщик отработал."""
    folder = Path(tempfile.mkdtemp())
    (folder / "update.bin").write_bytes((site / "setup.exe").read_bytes() + change)
    shutil.copy(site / signature, folder / "update.sig")
    uninstaller.unlink(missing_ok=True)
    code = subprocess.run([exe, "--install-update", folder]).returncode
    print("   ", name, "код", code)
    return code


def wait_for(path, seconds=90):
    for _ in range(seconds):
        if path.exists():
            return True
        time.sleep(1)
    return False


def stop_all():
    for process in psutil.process_iter(["name"]):
        if process.info["name"] == "snippet-vault.exe":
            stop(process)


check("подменённый файл отклонён", install_update("подмена", "99.0.0.sig", b"x") != 0 and not checked.exists())
check("старая версия отклонена", install_update("старая", "0.4.9.sig") != 0 and not checked.exists())
check("подписанная новая версия принята", install_update("новая", "99.0.0.sig") == 0)
check("установщик отработал", wait_for(uninstaller))
time.sleep(15)
stop_all()

print("== кнопка «Обновить»")
latest = {"version": "99.0.0", "platforms": {"windows-x86_64": {
    "url": "http://127.0.0.1:8123/setup.exe", "signature": (site / "99.0.0.sig").read_text().strip()}}}
(site / "latest.json").write_text(json.dumps(latest))
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=site)
server = http.server.ThreadingHTTPServer(("127.0.0.1", 8123), handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
uninstaller.unlink()
app = start(exe)
# Фокус в поле пароля, кнопка стоит прямо перед ним.
time.sleep(5)
key(TAB, shift=True), key(ENTER)
check("обновление по кнопке установилось", wait_for(uninstaller))
time.sleep(15)
running = [p for p in psutil.process_iter(["name"]) if p.info["name"] == "snippet-vault.exe"]
check("после обновления приложение запустилось снова", len(running) == 1 and running[0].pid != app.pid, running)
check("хранилище на месте", VAULT.read_bytes() == before)
stop_all()

sys.exit(f"Не прошли: {', '.join(failures)}" if failures else 0)
