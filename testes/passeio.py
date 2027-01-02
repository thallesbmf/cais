# mexe no Cais gravando o que sai pela placa de som, e diz qual som tocou em cada momento
import base64, ctypes, os, sys, threading, time, zlib
from ctypes import wintypes as w
import numpy as np
np.fromstring = lambda b, dtype=float, **k: np.frombuffer(b, dtype) # o soundcard ainda usa o nome antigo
import soundcard as sc
u = ctypes.windll.user32
u.SetProcessDPIAware(); u.FindWindowW.restype = w.HWND; u.GetForegroundWindow.restype = w.HWND
for f in ("GetWindowRect", "IsZoomed", "IsIconic", "ShowWindow", "SetForegroundWindow", "PostMessageW", "SetWindowPos"): getattr(u, f).argtypes = None
def rect(h):
    r = w.RECT(); u.GetWindowRect(w.HWND(h), ctypes.byref(r)); return r
TAXA = 48000
fala = sc.default_speaker(); print("saida:", fala.name)
ouve = sc.get_microphone(str(fala.id), include_loopback=True)
pedacos, chegadas, fim = [], [], False
def silencio():
    with fala.player(samplerate=TAXA, channels=2, blocksize=960) as p:
        while not fim: p.play(np.zeros((960, 2), "f4"))
def grava():
    with ouve.recorder(samplerate=TAXA, channels=2, blocksize=480) as r:
        while not fim:
            d = r.record(numframes=480); pedacos.append(d.mean(1).astype("f4")); chegadas.append(time.perf_counter())
# sem nada tocando a gravacao para: um fundo de silencio mantem o relogio andando
for f in (silencio, grava): threading.Thread(target=f, daemon=True).start()
time.sleep(3)
ev = []
def marca(n): ev.append((time.perf_counter(), n))
def clica(x, y, n, b="e", depois=1.1, pausa=0.35):
    u.SetCursorPos(int(x), int(y) - 3); time.sleep(.08); u.SetCursorPos(int(x), int(y)); time.sleep(pausa)
    d, s = (8, 16) if b == "d" else (2, 4)
    u.mouse_event(d, 0, 0, 0, 0); time.sleep(.05); marca(n); u.mouse_event(s, 0, 0, 0, 0); time.sleep(depois)
def desce(k): u.keybd_event(k, 0, 0, 0)
def sobe(k): u.keybd_event(k, 0, 2, 0)
def tecla(k, n, depois=1.1):
    marca(n); desce(k); time.sleep(.04); sobe(k); time.sleep(depois)
def foto(n):
    import io; from PIL import ImageGrab
    m = io.BytesIO(); ImageGrab.grab().save(m, "JPEG", quality=80); b = base64.b64encode(m.getvalue()).decode()
    for k in range(0, len(b), 4000): print(f"FOTO|{n}|" + b[k:k + 4000])
def parte(n): ev.append((time.perf_counter(), "---- " + n))
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "passos.py"), encoding="utf-8").read())
time.sleep(1); fim = True; time.sleep(.3)
g = np.concatenate(pedacos)
# a hora de cada amostra: as que chegaram com menos atraso valem para todas
n = np.cumsum([len(p) for p in pedacos]); t0 = min(c - k / TAXA for c, k in zip(chegadas, n))
i16 = (np.clip(g, -1, 1) * 32767).round().astype("<i2"); b = base64.b64encode(zlib.compress(i16.tobytes(), 9)).decode()
for k in range(0, len(b), 4000): print("FOTO|gravacao|" + b[k:k + 4000])
print("GRAVADO", len(g), TAXA)
for t, x in ev: print(f"EVENTO|{t - t0:.4f}|{x}")
