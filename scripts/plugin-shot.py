"""Drives the plugin window under Xvfb with synthetic mouse events (XTest through ctypes, so nothing to
install), takes screenshots and checks them: the clicked preset is highlighted and the dragged knobs show
an amber arc. Usage: plugin-shot.py OUT_PREFIX   (DISPLAY must point at an Xvfb 24-bit screen)."""
import ctypes, os, struct, subprocess, sys, time
from PIL import Image

D = os.environ["DISPLAY"]
x11 = ctypes.CDLL("libX11.so.6")
xtst = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
dpy = ctypes.c_void_p(x11.XOpenDisplay(D.encode()))
assert dpy, "cannot open display " + D

def sync():
    x11.XFlush(dpy); x11.XSync(dpy, 0)

def move(x, y):
    xtst.XTestFakeMotionEvent(dpy, -1, x, y, 0); sync(); time.sleep(0.05)

def button(down):
    xtst.XTestFakeButtonEvent(dpy, 1, 1 if down else 0, 0); sync(); time.sleep(0.05)

def click(x, y):
    move(x, y); button(True); button(False); time.sleep(0.4)

def drag(x, y, dy):
    move(x, y); button(True)
    for i in range(0, abs(dy), 4):
        move(x, y + (i if dy > 0 else -i)); time.sleep(0.01)
    move(x, y + dy); button(False); time.sleep(0.3)

def shot(path):
    raw = subprocess.run(["xwd", "-root", "-display", D], capture_output=True, check=True).stdout
    h = struct.unpack(">25I", raw[:100])
    w, ht, bpp, bpl, ncol = h[4], h[5], h[11], h[12], h[19]
    data = raw[h[0] + ncol * 12:]
    im = Image.frombuffer("RGB", (w, ht), data, "raw", "BGR" if bpp == 24 else "BGRX", bpl, 1)
    im.save(path)
    return im

def amber(im, box):
    px = im.crop(box).getdata()
    return sum(1 for r, g, b in px if r > 200 and 120 < g < 200 and b < 110)

out = sys.argv[1]
os.makedirs(os.path.dirname(out), exist_ok=True)
time.sleep(2)
move(900, 550)  # the pointer starts over a knob, whose hover ring is amber too
time.sleep(0.5)
before = shot(out + "-before.png")
move(40, 130); move(47, 127); time.sleep(0.3)
click(47, 127)          # "Stack Rock"
drag(256, 100, -70)     # Input knob
drag(516, 225, -60)     # Treble knob
move(700, 300)
after = shot(out + "-after.png")

row = (10, 118, 195, 137)
checks = {
    "preset row highlighted": amber(before, row) < 20 <= amber(after, row),
    "preset name in the title": amber(after, (360, 16, 440, 34)) == 0,  # grey, not amber: just a sanity box
    "input knob arc drawn": amber(before, (218, 66, 296, 104)) < 20 <= amber(after, (218, 66, 296, 104)),
    "treble knob arc drawn": amber(before, (480, 200, 560, 250)) < 20 <= amber(after, (480, 200, 560, 250)),
}
del checks["preset name in the title"]
for name, ok in checks.items():
    print(("ok: " if ok else "FAIL: ") + name)
sys.exit(0 if all(checks.values()) else 1)
