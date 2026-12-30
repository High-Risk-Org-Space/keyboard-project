#!/usr/bin/env python3
"""Simulated-event test against a real fcitx5 daemon.

Talks to the daemon exactly like a real frontend (fcitx5-gtk / -qt / -xim
all funnel into this DBus protocol): CreateInputContext, FocusIn,
SetCapability, ProcessKeyEvent, and the CommitString /
UpdateClientSideUI signals a client application would receive.

Exercised: daemon addon loading (.so + .conf), input-method selection,
KbImeEngine/KbImeAdapter/kb-ffi/kb-core, starter dictionary, candidate
UI updates, commit delivery, password capability, EN/ZH toggle.
Not exercised: a real GTK/Qt widget, XIM, Wayland text-input, rendering.

Assumes fcitx5 is already running on the session bus with kb-ime
installed and selected (see scripts/ci/linux-sim.sh). Exit code is
non-zero if any check fails.
"""

import random
import sys
import time

import dbus
import dbus.mainloop.glib
from gi.repository import GLib

CHECKS = 0
FAILURES = 0


def check(ok, label):
    global CHECKS, FAILURES
    CHECKS += 1
    if ok:
        print(f"PASS: {label}", flush=True)
    else:
        FAILURES += 1
        print(f"FAIL: {label}", flush=True)


def check_eq(got, want, label):
    check(got == want, f"{label} == [{want}] (got [{got}])")


# X11 keysyms / state masks (the DBus frontend protocol uses these).
KEYSYM = {
    "space": 0x20,
    "Return": 0xFF0D,
    "Escape": 0xFF1B,
    "BackSpace": 0xFF08,
    "Shift_L": 0xFFE1,
    "Down": 0xFF54,
    "Tab": 0xFF09,
}
STATE_SHIFT = 1 << 0
STATE_CTRL = 1 << 2

# fcitx::CapabilityFlag bit positions. Parsed from the installed header by
# the CI script and passed via env so a fcitx5 version bump cannot silently
# change what this test sends; defaults match fcitx5 5.x headers.
import os

CAP_CLIENT_SIDE_UI = int(os.environ.get("KB_CAP_CLIENT_SIDE_UI", str(1 << 0)))
CAP_PREEDIT = int(os.environ.get("KB_CAP_PREEDIT", str(1 << 1)))
CAP_PASSWORD = int(os.environ.get("KB_CAP_PASSWORD", str(1 << 3)))


class Client:
    def __init__(self):
        dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
        self.bus = dbus.SessionBus()
        self.loop = GLib.MainLoop()
        self.commits = []
        self.ui_updates = []  # (preedit, [candidate texts], cursor index)
        self.preedit_updates = []  # formatted preedit strings
        self.forwarded = 0
        self.time_ms = 0

        # Wait for the daemon to own its bus name.
        deadline = time.time() + 30
        while time.time() < deadline:
            if self.bus.name_has_owner("org.fcitx.Fcitx5"):
                break
            time.sleep(0.2)
        else:
            raise RuntimeError("fcitx5 did not appear on the session bus")

        im_obj = self.bus.get_object(
            "org.fcitx.Fcitx5", "/org/freedesktop/portal/inputmethod"
        )
        self.im = dbus.Interface(im_obj, "org.fcitx.Fcitx.InputMethod1")
        path, _uuid = self.im.CreateInputContext(
            [("program", "kb-dbus-sim"), ("display", os.environ.get("DISPLAY", ""))]
        )
        print(f"input context: {path}", flush=True)
        ic_obj = self.bus.get_object("org.fcitx.Fcitx5", path)
        self.ic = dbus.Interface(ic_obj, "org.fcitx.Fcitx.InputContext1")
        ic_obj.connect_to_signal(
            "CommitString", self._on_commit,
            dbus_interface="org.fcitx.Fcitx.InputContext1",
        )
        ic_obj.connect_to_signal(
            "UpdateClientSideUI", self._on_ui,
            dbus_interface="org.fcitx.Fcitx.InputContext1",
        )
        ctrl_obj = self.bus.get_object("org.fcitx.Fcitx5", "/controller")
        self.controller = dbus.Interface(
            ctrl_obj, "org.fcitx.Fcitx.Controller1")
        ic_obj.connect_to_signal(
            "UpdateFormattedPreedit", self._on_preedit,
            dbus_interface="org.fcitx.Fcitx.InputContext1",
        )
        ic_obj.connect_to_signal(
            "ForwardKey", self._on_forward,
            dbus_interface="org.fcitx.Fcitx.InputContext1",
        )

    def _on_commit(self, text):
        self.commits.append(str(text))

    def _on_ui(self, preedit, cursor, aux_up, aux_down, candidates,
               candidate_index, layout_hint, has_prev, has_next):
        # preedit/aux are a(si) formatted-text segments; candidates a(ss).
        preedit_text = "".join(str(seg[0]) for seg in preedit)
        texts = [str(c[0]) for c in candidates]
        self.ui_updates.append((preedit_text, texts, int(candidate_index)))

    def _on_preedit(self, segments, cursor):
        self.preedit_updates.append(
            "".join(str(seg[0]) for seg in segments))

    def _on_forward(self, *args):
        self.forwarded += 1

    def pump(self, seconds=0.15):
        """Run the GLib main loop briefly so signals are delivered."""
        ctx = GLib.MainContext.default()
        deadline = time.time() + seconds
        while time.time() < deadline:
            while ctx.pending():
                ctx.iteration(False)
            time.sleep(0.01)

    def key(self, keysym, state=0, release=False):
        self.time_ms += 10
        handled = self.ic.ProcessKeyEvent(
            dbus.UInt32(keysym), dbus.UInt32(0), dbus.UInt32(state),
            dbus.Boolean(release), dbus.UInt32(self.time_ms),
        )
        self.pump(0.05)
        return bool(handled)

    def press(self, name):
        sym = KEYSYM[name] if name in KEYSYM else ord(name)
        return self.key(sym)

    def type_text(self, text):
        return all(self.press(c) for c in text)

    def solo_shift(self):
        self.key(KEYSYM["Shift_L"], STATE_SHIFT, release=False)
        return self.key(KEYSYM["Shift_L"], STATE_SHIFT, release=True)

    def last_candidates(self):
        for _preedit, cands, _idx in reversed(self.ui_updates):
            if cands:
                return cands
        return []

    def all_commits(self):
        return "".join(self.commits)


def main():
    c = Client()
    c.ic.FocusIn()
    c.pump(0.3)
    c.ic.SetSupportedCapability(dbus.UInt64(
        CAP_CLIENT_SIDE_UI | CAP_PREEDIT | CAP_PASSWORD))
    c.ic.SetCapability(dbus.UInt64(CAP_CLIENT_SIDE_UI | CAP_PREEDIT))
    c.pump(0.3)

    current = str(c.controller.CurrentInputMethod())
    print(f"current input method: {current}", flush=True)
    if current != "kb-ime":
        c.controller.SetCurrentIM("kb-ime")
        c.pump(0.3)
        current = str(c.controller.CurrentInputMethod())
    check_eq(current, "kb-ime", "kb-ime is the active input method")

    # 1. Pinyin composition, preedit signal, Space commit.
    # Note: the candidate window itself is server-side (classicui) in
    # this configuration; the DBus frontend emits UpdateFormattedPreedit
    # but no UpdateClientSideUI candidate list (verified by signal dump),
    # so candidate contents are asserted in the C++ harness against the
    # real InputPanel, and here indirectly via selection commits below.
    check(c.type_text("nihao"), "daemon: typing nihao handled")
    check(bool(c.preedit_updates) and "ni" in c.preedit_updates[-1],
          f"daemon: preedit signal shows composition "
          f"(got {c.preedit_updates[-1:]})")
    check(c.press("space"), "daemon: space handled")
    c.pump(0.3)
    check_eq(c.all_commits(), "你好", "daemon: space commits 你好")
    c.commits.clear()

    # 2. Digit selection.
    c.type_text("zhongguo")
    check(c.press("1"), "daemon: digit 1 handled")
    c.pump(0.3)
    check_eq(c.all_commits(), "中国", "daemon: digit 1 commits 中国")
    c.commits.clear()

    # 2b. Candidate selection by index over DBus (mouse-click equivalent).
    c.type_text("ni")
    c.ic.SelectCandidate(dbus.Int32(1))
    c.pump(0.3)
    check_eq(c.all_commits(), "ni",
             "daemon: SelectCandidate(1) commits second candidate ni")
    c.commits.clear()

    # 3. Escape cancels, Enter commits raw.
    c.type_text("wo")
    check(c.press("Escape"), "daemon: escape handled while composing")
    c.pump(0.2)
    check_eq(c.all_commits(), "", "daemon: escape commits nothing")
    c.type_text("xiexie")
    check(c.press("Return"), "daemon: enter handled while composing")
    c.pump(0.3)
    check_eq(c.all_commits(), "xiexie", "daemon: enter commits raw xiexie")
    c.commits.clear()

    # 4. Solo-Shift EN toggle: keys pass through; chord does not toggle.
    c.solo_shift()
    handled = [c.press(ch) for ch in "hello"]
    check(not any(handled), "daemon: EN typing not handled by IME")
    c.pump(0.2)
    check_eq(c.all_commits(), "", "daemon: EN typing commits nothing")
    c.key(KEYSYM["Shift_L"], STATE_SHIFT, release=False)
    c.key(ord("A"), STATE_SHIFT, release=False)
    c.key(KEYSYM["Shift_L"], STATE_SHIFT, release=True)
    check(not c.press("x"), "daemon: shift+A chord did not toggle back to ZH")
    c.solo_shift()
    c.type_text("ni")
    c.press("space")
    c.pump(0.3)
    check_eq(c.all_commits(), "你", "daemon: ZH typing after toggle back")
    c.commits.clear()

    # 5. Clipboard shortcut passes through (no clipboard capture exists).
    check(not c.key(ord("v"), STATE_CTRL),
          "daemon: ctrl+v not handled (paste passes through)")
    check(not c.key(ord("c"), STATE_CTRL),
          "daemon: ctrl+c not handled (copy passes through)")

    # 6. Password capability: nothing handled, no candidates, no commits.
    c.ic.SetCapability(dbus.UInt64(CAP_CLIENT_SIDE_UI | CAP_PREEDIT | CAP_PASSWORD))
    c.pump(0.5)
    check_eq(str(c.controller.CurrentInputMethod()), "kb-ime",
             "daemon: kb-ime stays active in password field "
             "(AllowInputMethodForPassword=True; suppression is the "
             "engine's, not a core IM switch)")
    c.ui_updates.clear()
    c.preedit_updates.clear()
    handled = [c.press(ch) for ch in "nihao123secret"]
    handled.append(c.press("space"))
    c.solo_shift()
    c.pump(0.3)
    check(not any(handled), "daemon: password field keys not handled")
    check_eq(c.all_commits(), "", "daemon: password field commits nothing")
    leaked = [u for u in c.ui_updates if u[1] or u[0]]
    leaked += [t for t in c.preedit_updates if t]
    check(not leaked,
          f"daemon: password field shows no preedit/candidates (got {leaked[:2]})")
    c.ic.SetCapability(dbus.UInt64(CAP_CLIENT_SIDE_UI | CAP_PREEDIT))
    c.pump(0.5)
    # Observed fcitx5 5.1.7 behaviour: clearing the Password capability
    # switches the IC back to the keyboard layout, so reselect kb-ime
    # the way a frontend/user would before typing again.
    if str(c.controller.CurrentInputMethod()) != "kb-ime":
        c.controller.SetCurrentIM("kb-ime")
        c.pump(0.3)
    c.type_text("nihao")
    c.press("space")
    c.pump(0.3)
    check_eq(c.all_commits(), "你好",
             "daemon: typing recovers after password capability cleared")
    c.commits.clear()

    # 7. Random key fuzz: daemon stays alive and functional.
    rng = random.Random(20261215)
    pool = [ord(ch) for ch in "abeghinoqsuxz12590"] + [
        KEYSYM["space"], KEYSYM["Return"], KEYSYM["Escape"],
        KEYSYM["BackSpace"], KEYSYM["Down"], KEYSYM["Tab"],
    ]
    for _ in range(400):
        r = rng.random()
        if r < 0.05:
            c.solo_shift()
        elif r < 0.10:
            c.key(ord("v"), STATE_CTRL)
        else:
            c.key(rng.choice(pool), release=rng.random() < 0.1)
    c.pump(0.5)
    check_eq(str(c.controller.CurrentInputMethod()), "kb-ime",
             "daemon: still responsive after 400 random keys")
    # Recover to ZH + clean composition, whatever state fuzz left behind.
    c.ic.Reset()
    c.pump(0.2)
    c.commits.clear()
    # If fuzz toggled to EN, typing passes through; detect and toggle back.
    if not c.press("n"):
        c.solo_shift()
        check(c.press("n"), "daemon: back in ZH after fuzz")
    for ch in "ihao":
        c.press(ch)
    c.press("space")
    c.pump(0.3)
    check_eq(c.all_commits(), "你好", "daemon: commits 你好 after fuzz")
    c.commits.clear()

    c.ic.FocusOut()
    print(f"fcitx5_dbus_sim: {CHECKS - FAILURES}/{CHECKS} checks passed",
          flush=True)
    return 1 if FAILURES else 0


if __name__ == "__main__":
    sys.exit(main())
