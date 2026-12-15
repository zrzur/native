"""Smoke test of zrzur-ffi through its generated Python bindings.

    python crates/zrzur-ffi/tests/smoke.py [API base] [path to zrzur_ffi.dll]

Needs no account: reads the instance's public root, checks that signed-in
calls refuse without a token and that a made-up token is refused by the
server as a typed error, opens the events socket with that token to see
events reach a Python callback, and runs the pure logic calls.
"""
import os
import shutil
import sys
import tempfile
import threading
import asyncio

HERE = os.path.dirname(os.path.abspath(__file__))
CRATE = os.path.dirname(HERE)
BASE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:54702"
LIB = sys.argv[2] if len(sys.argv) > 2 else os.path.join(
    os.environ.get("CARGO_TARGET_DIR", "E:/zrzur-work/core-target"), "release", "zrzur_ffi.dll")

# the bindings load the library from their own folder
work = tempfile.mkdtemp(prefix="zrzur-ffi-smoke-")
shutil.copy(os.path.join(CRATE, "bindings", "python", "zrzur_ffi.py"), work)
shutil.copy(LIB, work)
sys.path.insert(0, work)
import zrzur_ffi as z  # noqa: E402

ok = 0


def check(name, cond, detail=""):
    global ok
    print(("PASS " if cond else "FAIL ") + name + (f"  [{detail}]" if detail else ""))
    if not cond:
        sys.exit(1)
    ok += 1


print(z.core_version())

# --- pure logic ---------------------------------------------------------
check("permission_value SendMessage", z.permission_value("SendMessage") == 1 << 22)
check("has_permission", z.has_permission(z.permission_value("ViewChannel") | 1, "ViewChannel"))
try:
    z.permission_value("NotAPermission")
    check("unknown permission refused", False)
except z.ZrzurError.InvalidArgument as e:
    check("unknown permission refused (typed error)", True, str(e))

plain = z.markdown_to_plain_text("**Hello** _world_ ||secret|| `code`")
check("markdown_to_plain_text", "Hello world" in plain and "secret" not in plain, plain)

locales = z.available_locales()
check("seven locales", [l.code for l in locales] == ["en", "ar", "de", "fr", "es", "ru", "zh-Hans"],
      ", ".join(f"{l.code}{'(rtl)' if l.rtl else ''}" for l in locales))
for code in ("en", "ar", "de", "zh-Hans"):
    print(f"     translate({code}, 'Save') = {z.translate(code, 'Save', None)!r}")
check("translate ar differs from en", z.translate("ar", "Save", None) != z.translate("en", "Save", None))
check("translate_with", "Maher" in z.translate_with("en", "{0} joined", None, {"0": "Maher"}))

facts = z.NotificationFacts(
    self_id="me", author_id="you", channel_id="c1", viewing_channel_id=None, focused=False,
    visible=False, author_blocked=False, author_ignored=False,
    channel_kind=z.NotifyChannelKind.TEXT_CHANNEL, channel_muted=False, pending_request=False,
    mentioned=False, level=z.NotifyLevel.ALL, presence=z.Presence.ONLINE)
check("notify: plain message notifies", z.notification_decision(facts).is_notify())
facts.presence = z.Presence.BUSY
d = z.notification_decision(facts)
check("notify: busy is quiet", d.is_quiet() and d.reason == z.QuietReason.BUSY, str(d))
facts.presence = z.Presence.ONLINE
facts.viewing_channel_id, facts.focused, facts.visible = "c1", True, True
d = z.notification_decision(facts)
check("notify: reading the channel is quiet", d.is_quiet() and d.reason == z.QuietReason.OWN_OR_READING)


# --- the client, no account ---------------------------------------------
async def main():
    c = z.ZrzurClient(BASE)
    info = await c.instance_info()
    check("instance_info (GET /)", bool(info.version) and bool(info.ws_url),
          f"version {info.version}, ws {info.ws_url}, files {info.files_url}")
    check("not signed in", not c.is_signed_in())
    try:
        await c.fetch_me()
        check("fetch_me refuses without token", False)
    except z.ZrzurError.NotSignedIn:
        check("fetch_me refuses without token (NotSignedIn)", True)

    c.set_session_token("not-a-real-session-token")
    try:
        await c.fetch_me()
        check("made-up token refused", False)
    except z.ZrzurError.Server as e:
        check("made-up token refused by the server (typed)", e.status == 401, f"{e.kind} {e.status}")

    events = []
    done = threading.Event()

    class Listener(z.EventListener):
        def on_event(self, event):
            events.append(event)
            if event.is_logged_out() or event.is_disconnected() or len(events) > 5:
                done.set()

    await c.connect_events(Listener())
    await asyncio.get_running_loop().run_in_executor(None, done.wait, 20)
    c.disconnect_events()
    for e in events:
        print("     event:", e)
    check("events reach the Python callback", len(events) >= 2 and events[0].is_connecting())
    check("servers() empty before Ready", c.servers() == [])


asyncio.run(main())
print(f"\n{ok} checks passed")

