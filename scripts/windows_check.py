"""Ставит 0.4.0, создаёт в ней хранилище, обновляет до новой версии и пробует украсть пароли.

Запуск только на одноразовой машине: python windows_check.py old-setup.exe new-setup.exe папка-для-снимков
"""
import ctypes as c
import os
import subprocess
import sys
import time
import winreg
from ctypes import wintypes as w
from pathlib import Path

import psutil
from PIL import ImageGrab

MASTER, SECRET = "MasterZebra4821", "SecretWalrus7730"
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
    image = ImageGrab.grab()
    image.save(shots / f"{name}.png")
    if os.environ.get("PROBE"):
        import base64, io
        out = io.BytesIO(); image.convert("L").resize((800, 800 * image.height // image.width)).save(out, "JPEG", quality=35)
        print(f"SHOT {name} {base64.b64encode(out.getvalue()).decode()}", flush=True)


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


TAB, ENTER, SPACE, CTRL, NOTHING = 9, 13, 32, 17, 0xE8


def key(vk, ctrl=False):
    if ctrl:
        send(CTRL)
    # Скан-код нужен странице: она смотрит на физическую клавишу.
    scan = u32.MapVirtualKeyW(vk, 0)
    send(vk, scan)
    send(vk, scan, 2)
    if ctrl:
        send(CTRL, 0, 2)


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


def scan(app):
    """Сколько раз мастер-пароль и пароль записи встречаются в памяти приложения и его окон."""
    found = {MASTER: 0, SECRET: 0}
    for process in [app, *app.children(recursive=True)]:
        try:
            name, here = process.name(), dict.fromkeys(found, 0)
            for data in memory(process.pid):
                for needle in found:
                    here[needle] += data.count(needle.encode()) + data.count(needle.encode("utf-16le"))
        except (psutil.NoSuchProcess, OSError) as e:
            print("    пропущен:", e)
            continue
        print(f"    {process.pid} {name}: мастер-пароль {here[MASTER]}, пароль записи {here[SECRET]}")
        for needle in found:
            found[needle] += here[needle]
    return found[MASTER], found[SECRET]


def start(exe):
    env = {**os.environ, "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": f"--remote-debugging-port={PORT}"}
    app = psutil.Process(subprocess.Popen([exe], env=env).pid)
    # Первый запуск WebView2 на чистой машине долгий, а страница рисуется позже окна.
    time.sleep(15)
    focus()
    return app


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
shot("old-start")
text(MASTER), key(TAB), key(TAB), text(MASTER), key(ENTER)
shot("old-typed")
time.sleep(4)
shot("old-created")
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
if sys.argv[2] == "-":
    sys.exit()

print("== обновление")
subprocess.run([sys.argv[2], "/S", "/UPDATE"], check=True)
exe = NEW_DIR / "snippet-vault.exe"
check("приложение стоит в Program Files", exe.exists())
check("старая копия удалена", not old_exe.exists() and not installed_for_user(), list(OLD_DIR.glob("*")))
check("хранилище не тронуто", VAULT.read_bytes() == before)
links = [link for folder in SHORTCUTS for link in folder.rglob("Snippet Vault.lnk")]
check("в меню «Пуск» один ярлык", len(links) == 1, links)
acl = subprocess.run(["icacls", exe], capture_output=True, text=True).stdout
check("обычный пользователь не может заменить программу", "Users:(I)(RX)" in acl and "Users:(I)(F)" not in acl, acl.strip())

print("== новая версия")
app = start(exe)
check("режим отладки окна не включается", not debug_port_open())
text(MASTER), key(ENTER)
time.sleep(4)
shot("new-unlocked")
debug_privilege(False)
check("память ядра закрыта для других программ", not can_read_memory(app.pid))
debug_privilege(True)
key(TAB), key(TAB)
opened = scan(app)
check("хранилище 0.4.0 открылось", opened[1] > 0, opened)
key(ord("L"), ctrl=True)
time.sleep(5)
shot("new-locked")
check("после Ctrl+L в памяти нет паролей", scan(app) == (0, 0))

focus()
text(MASTER), key(ENTER)
time.sleep(4)
check("после пересоздания окон хранилище открывается", scan(app)[1] > 0)
watcher = u32.FindWindowW("SnippetVaultSessionWatcher", None)
check("окно-наблюдатель за блокировкой есть", bool(watcher))
WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK = 0x02B1, 7
u32.PostMessageW(watcher, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, 0)
time.sleep(5)
shot("session-locked")
check("блокировка Windows закрывает хранилище", scan(app) == (0, 0))

focus()
text(MASTER), key(ENTER)
time.sleep(4)
WM_POWERBROADCAST, PBT_APMSUSPEND = 0x0218, 4
u32.PostMessageW(watcher, WM_POWERBROADCAST, PBT_APMSUSPEND, 0)
time.sleep(5)
check("уход в сон закрывает хранилище", scan(app) == (0, 0))
check("приложение продолжает работать", app.is_running())
stop(app)

sys.exit(f"Не прошли: {', '.join(failures)}" if failures else 0)
