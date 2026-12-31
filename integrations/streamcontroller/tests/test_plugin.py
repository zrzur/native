"""python -m unittest discover -s tests   (needs websocket-client, and Node for the fake Zrzur)"""

import importlib.util
import json
import logging
import os
import queue
import socket
import subprocess
import sys
import threading
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
MOCK = os.path.join(ROOT, "..", "mock", "cli.mjs")
sys.path.insert(0, HERE)
import stubs

stubs.install()
# StreamController imports a plugin as a package named after its folder
spec = importlib.util.spec_from_file_location("zrzur_calls", os.path.join(ROOT, "__init__.py"), submodule_search_locations=[ROOT])
package = importlib.util.module_from_spec(spec)
sys.modules["zrzur_calls"] = package
spec.loader.exec_module(package)
from zrzur_calls import actions, link as link_module, main  # noqa: E402

FAST = {"pauses": (0.03, 0.06, 0.1), "greet": 0.5, "answer": 0.4}


def wait(test, seconds=4, what="it"):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if test():
            return
        time.sleep(0.005)
    raise AssertionError(f"waited too long for {what}")


def free_ports(n=3):
    """Never the real ports: a real Zrzur may be open on this computer"""
    held = [socket.socket() for _ in range(n)]
    for s in held:
        s.bind(("127.0.0.1", 0))
    ports = [s.getsockname()[1] for s in held]
    for s in held:
        s.close()
    return ports


class Mock:
    def __init__(self, ports):
        self.process = subprocess.Popen(["node", MOCK, ",".join(map(str, ports))], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, text=True, encoding="utf8")
        self.heard, self._answers = [], queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()
        self.port = self._answers.get(timeout=15)["port"]

    def _read(self):
        for line in self.process.stdout:
            m = json.loads(line)
            if m["event"] == "heard":
                self.heard.append(m["message"])
            elif m["event"] in ("ok", "started", "error"):
                self._answers.put(m)

    def tell(self, **command):
        self.process.stdin.write(json.dumps(command) + "\n")
        self.process.stdin.flush()
        return self._answers.get(timeout=5)

    def actions(self):
        self.tell(info=True)  # everything said before this answer has been read then
        return [{k: v for k, v in m.items() if k != "type"} for m in list(self.heard) if m["type"] == "do"]

    def close(self):
        self.process.stdin.close()
        self.process.wait(5)
        self.process.stdout.close()


class Case(unittest.TestCase):
    def setUp(self):
        stubs.log.clear()
        self.ports = free_ports()
        self.mock = Mock(self.ports)
        self.addCleanup(self.mock.close)

    def plugin(self, saved=None):
        real, ports = link_module.Link, self.ports
        main.Link = lambda **k: real(**k, ports=ports, **FAST)
        self.addCleanup(setattr, main, "Link", real)
        first = stubs.PluginBase.get_settings
        if saved is not None:
            stubs.PluginBase.get_settings = lambda p: dict(saved)
        try:
            plugin = main.ZrzurCalls()
        finally:
            stubs.PluginBase.get_settings = first
        if saved:
            plugin.set_settings(saved)
        self.addCleanup(plugin.link.stop)
        return plugin

    def key(self, plugin, kind, **settings):
        action = kind(plugin)
        action.settings = settings
        action.ready()
        return action

    def known(self):
        self.mock.tell(tokens=["known"])
        return self.plugin({"token": "known"})

    def live(self, plugin):
        wait(lambda: plugin.link.state is not None, what="the state")

    def press(self, action, event="down"):
        action.assigners[event].callback(None)


class Pairing(Case):
    def test_ports_and_pauses_of_the_protocol(self):
        link = link_module.Link()
        self.assertEqual(link._ports, (48663, 48664, 48665))
        self.assertEqual(link._pauses, (1, 2, 4, 8, 15))

    def test_nothing_is_asked_before_the_first_key(self):
        plugin = self.plugin()
        time.sleep(0.1)
        self.assertEqual(self.mock.tell(info=True)["headers"], [])
        self.assertTrue(plugin.registered)
        self.assertEqual(len(plugin.holders), 6)

    def test_yes(self):
        plugin = self.plugin()
        key = self.key(plugin, actions.Mute)
        self.live(plugin)
        self.assertEqual(self.mock.heard[0], {"type": "hello", "version": 1, "name": "StreamController"})
        self.assertEqual(plugin.get_settings(), {"token": self.mock.tell(info=True)["tokens"][0]})
        wait(lambda: key.media[-1] == "mute-0")
        self.assertEqual(key.label, "")

    def test_no_then_a_press_asks_again(self):
        self.mock.tell(answer="no")
        plugin = self.plugin()
        key = self.key(plugin, actions.Mute)
        wait(lambda: key.label == "Drücken:\nverbinden")
        self.assertEqual(plugin.get_settings(), {"refused": True})
        time.sleep(0.4)
        self.assertEqual(self.mock.tell(answer="yes")["asked"], 1)
        self.press(key)
        self.live(plugin)
        self.assertNotIn("refused", plugin.get_settings())
        self.assertEqual(self.mock.actions(), [])

    def test_a_no_is_remembered_and_connect_asks_again(self):
        plugin = self.plugin({"refused": True})
        key = self.key(plugin, actions.Leave)
        time.sleep(0.15)
        self.assertEqual(self.mock.tell(info=True)["headers"], [])
        row = key.get_config_rows()[0]
        self.assertTrue(row.child.visible)
        row.child.signals["clicked"]()
        self.live(plugin)
        wait(lambda: not row.child.visible)
        self.assertEqual(row.subtitle, "Mit Zrzur verbunden")

    def test_no_answer(self):
        self.mock.tell(answer="nothing", askMs=250)
        plugin = self.plugin()
        key = self.key(plugin, actions.Mute)
        wait(lambda: key.label == "In Zrzur\nerlauben")
        wait(lambda: key.label == "Drücken:\nverbinden")
        time.sleep(0.2)
        self.assertEqual(self.mock.tell(info=True)["asked"], 1)

    def test_known_token(self):
        plugin = self.known()
        self.key(plugin, actions.Mute)
        self.live(plugin)
        self.assertEqual([m["type"] for m in self.mock.heard[:2]], ["hello", "proof"])
        self.assertNotIn("known", json.dumps(self.mock.heard))  # the token itself was never said
        self.assertEqual(self.mock.tell(info=True)["asked"], 0)

    def test_a_program_that_only_holds_the_port_gets_nothing(self):
        self.mock.tell(tokens=["known"], liar=True)
        plugin = self.plugin({"token": "known"})
        self.key(plugin, actions.Mute)
        time.sleep(0.5)
        self.assertTrue(self.mock.heard)
        self.assertEqual({m["type"] for m in self.mock.heard}, {"hello"})
        self.assertNotIn("known", json.dumps(self.mock.heard))
        self.assertEqual(plugin.get_settings(), {"token": "known"})

    def test_the_proof_is_the_one_the_app_makes(self):
        self.assertEqual(link_module.proof("known", "zrzur", 48663, "aa", "bb"), "764b34a90b5ce3989a9ad205e52f5d2ac4291d28a2329b9a894ee9171d56f98a")
        self.assertEqual(link_module.id_of("known"), "e56a01d2f06d4e31")

    def test_dropped_token(self):
        plugin = self.plugin({"token": "old"})
        self.key(plugin, actions.Mute)
        self.live(plugin)
        now = self.mock.tell(info=True)
        self.assertEqual(now["asked"], 1)
        self.assertEqual(plugin.get_settings(), {"token": now["tokens"][0]})


class Connection(Case):
    def test_comes_back_after_the_app_closes(self):
        plugin = self.known()
        key = self.key(plugin, actions.Mute)
        self.live(plugin)
        self.mock.tell(stop=True)
        wait(lambda: key.media[-1] == "mute-away")
        self.assertEqual(key.label, "Zrzur:\nEinstellungen")
        self.mock.tell(start=True)
        wait(lambda: key.media[-1] == "mute-0")

    def test_next_port_if_the_first_is_taken(self):
        self.mock.tell(stop=True)
        with socket.create_server(("127.0.0.1", self.ports[0])):  # accepts and says nothing
            self.assertEqual(self.mock.tell(start=True)["port"], self.ports[1])
            plugin = self.plugin()
            self.key(plugin, actions.Mute)
            self.live(plugin)

    def test_no_origin(self):
        plugin = self.plugin()
        self.key(plugin, actions.Mute)
        self.live(plugin)
        now = self.mock.tell(info=True)
        self.assertNotIn("origin", now["headers"][0])
        self.assertEqual(now["refusedOrigins"], 0)

    def test_never_through_a_proxy(self):
        os.environ.update(http_proxy="http://127.0.0.1:9", no_proxy="example.com")
        self.addCleanup(lambda: [os.environ.pop(k) for k in ("http_proxy", "no_proxy")])
        plugin = self.plugin()
        self.key(plugin, actions.Mute)
        self.live(plugin)

    def test_the_token_is_never_logged(self):
        heard = []
        handler = logging.Handler()
        handler.emit = lambda r: heard.append(r.getMessage())
        logging.getLogger().addHandler(handler)
        self.addCleanup(logging.getLogger().removeHandler, handler)
        plugin = self.plugin()
        self.key(plugin, actions.Mute)
        self.live(plugin)
        token = plugin.get_settings()["token"]
        self.mock.tell(drop=True)
        wait(lambda: len(stubs.log) >= 4)
        self.assertNotIn(token, "".join(stubs.log + heard))


class Keys(Case):
    def test_a_change_reaches_every_key(self):
        plugin = self.known()
        keys = [self.key(plugin, k) for k in (actions.Mute, actions.Mute, actions.Deafen, actions.Share)]
        self.live(plugin)
        self.mock.tell(set={"muted": True, "deafened": True, "sharing": True})
        wait(lambda: [k.media[-1] for k in keys] == ["mute-1", "mute-1", "deafen-1", "share-1"])
        self.mock.tell(set={"inCall": False, "sharing": False})
        wait(lambda: keys[3].media[-1] == "share-0-quiet")
        self.assertEqual(self.mock.tell(info=True)["connections"], 1)

    def test_each_action(self):
        plugin = self.known()
        keys = [self.key(plugin, k) for k in (actions.Mute, actions.Deafen, actions.Camera, actions.Share, actions.Show, actions.Leave)]
        self.live(plugin)
        for key in keys:
            self.press(key)
            self.press(key, "up")
        self.assertEqual(self.mock.actions(), [
            {"action": "mute", "to": "toggle"}, {"action": "deafen", "to": "toggle"},
            {"action": "camera", "to": "toggle"}, {"action": "share", "to": "toggle"},
            {"action": "show"}, {"action": "leave"},
        ])
        self.assertEqual([k.errors for k in keys], [0] * 6)

    def test_only_mute_and_only_unmute(self):
        plugin = self.known()
        on, off = self.key(plugin, actions.Mute, mode="on"), self.key(plugin, actions.Mute)
        self.live(plugin)
        row = off.get_config_rows()[0]
        row.set_selected(actions.MODES.index("off"))
        row.signals["notify::selected"](row, None)
        self.press(on)
        self.press(off)
        self.assertEqual([a["to"] for a in self.mock.actions()], ["on", "off"])

    def test_a_failed_action_shows_the_error(self):
        plugin = self.known()
        self.mock.tell(set={"inCall": False}, silent=["deafen"])
        camera, deafen = self.key(plugin, actions.Camera), self.key(plugin, actions.Deafen)
        self.live(plugin)
        self.press(camera)
        self.assertEqual(camera.errors, 1)
        self.press(deafen)  # no answer
        self.assertEqual(deafen.errors, 1)
        self.mock.tell(stop=True)
        wait(lambda: plugin.link.state is None)
        self.press(camera)  # no connection
        self.assertEqual(camera.errors, 2)

    def test_a_key_that_is_gone_is_not_drawn(self):
        plugin = self.known()
        gone, stays = self.key(plugin, actions.Mute), self.key(plugin, actions.Mute)
        self.live(plugin)
        wait(lambda: gone.media[-1] == "mute-0")
        gone.on_removed_from_cache()
        self.mock.tell(set={"muted": True})
        wait(lambda: stays.media[-1] == "mute-1")
        self.assertEqual(gone.media[-1], "mute-0")

    def test_every_text_in_every_language(self):
        lm = self.plugin().locale_manager
        self.assertEqual(lm.available_locales, ["en_US", "ar_SA", "de_DE", "fr_FR", "es_ES", "ru_RU", "zh_CN"])
        for key, texts in lm.data.items():
            self.assertEqual(len([t for t in texts.values() if t]), 7, key)


DOWN = {"action": "mute", "to": "off", "hold": True}
UP = {"action": "mute", "to": "on"}


class PushToTalk(Case):
    def setUp(self):
        super().setUp()
        self.calls = self.known()
        self.one = self.key(self.calls, actions.Mute, mode="talk")
        self.live(self.calls)

    def test_down_and_up(self):
        self.press(self.one)
        wait(lambda: self.one.media[-1] == "mute-0")
        self.press(self.one, "up")
        wait(lambda: self.one.media[-1] == "mute-1")
        self.assertEqual(self.mock.actions(), [DOWN, UP])

    def test_up_overtakes_down(self):
        self.press(self.one, "up")
        self.press(self.one)
        self.assertEqual(self.mock.actions(), [])
        self.press(self.one)
        self.press(self.one, "up")
        self.assertEqual(self.mock.actions(), [DOWN, UP])

    def test_a_touch_does_not_open_the_microphone(self):
        self.press(self.one, "touch")
        self.assertEqual(self.mock.actions(), [])

    def test_two_keys(self):
        two = self.key(self.calls, actions.Mute, mode="talk")
        self.press(self.one)
        self.press(two)
        self.press(self.one, "up")
        self.assertEqual(self.mock.actions(), [DOWN])
        self.press(two, "up")
        self.assertEqual(self.mock.actions(), [DOWN, UP])

    def test_the_page_changes_while_held(self):
        self.press(self.one)
        self.one.present = False
        sys.modules["globals"].signal_manager.connected["page"](None, "a", "b")
        wait(lambda: self.mock.actions() == [DOWN, UP])

    def test_the_connection_ends_while_held(self):
        self.press(self.one)
        self.mock.tell(drop=True)
        wait(lambda: self.mock.tell(info=True)["state"]["muted"])
        self.live(self.calls)
        self.press(self.one, "up")
        self.assertEqual(self.mock.actions(), [DOWN])

    def test_an_unanswered_up_ends_the_connection(self):
        self.press(self.one)
        self.mock.tell(silent=["mute"])
        self.press(self.one, "up")
        wait(lambda: self.mock.tell(info=True)["state"]["muted"])
        self.assertEqual(self.one.errors, 1)
        wait(lambda: len(self.mock.tell(info=True)["headers"]) == 2)


if __name__ == "__main__":
    unittest.main()
