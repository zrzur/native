"""Zrzur Calls: control a Zrzur call from StreamController."""

import os
import threading

import globals as gl
from gi.repository import Gtk
from loguru import logger as log

from src.backend.DeckManagement.InputIdentifier import Input
from src.backend.PluginManager.ActionHolder import ActionHolder
from src.backend.PluginManager.ActionInputSupport import ActionInputSupport
from src.backend.PluginManager.PluginBase import PluginBase
from src.Signals import Signals

from .actions import Camera, Deafen, Leave, Mute, Share, Show
from .link import Link


class ZrzurCalls(PluginBase):
    def __init__(self):
        super().__init__(use_legacy_locale=False)
        self.locale_manager.set_language(self.locale_manager.get_best_match(self.locale_manager.language))

        self._lock = threading.Lock()
        self._actions = set()
        saved = self.get_settings()
        self.link = Link(
            token=saved.get("token"),
            refused=saved.get("refused") is True,
            on_change=self.draw,
            on_keep=self.keep,
            log=log.info,
        )

        for action in (Mute, Deafen, Camera, Share, Leave, Show):
            self.add_action_holder(ActionHolder(
                plugin_base=self,
                action_core=action,
                action_id_suffix=action.__name__,
                action_name=self.locale_manager.get(action.ACTION),
                icon=Gtk.Image.new_from_file(os.path.join(self.PATH, "assets", f"{action.ACTION}-list.png")),
                action_support={
                    Input.Key: ActionInputSupport.SUPPORTED,
                    Input.Dial: ActionInputSupport.UNTESTED,
                    Input.Touchscreen: ActionInputSupport.UNSUPPORTED,
                },
                description=self.locale_manager.get(f"{action.ACTION}Tip"),
            ))
        self.register()

        gl.signal_manager.connect_signal(Signals.ChangePage, self.on_page)
        gl.signal_manager.connect_signal(Signals.AppQuit, self.link.stop)

    def keep(self, token, refused):
        """The token lives in the plugin's own settings file and is never logged"""
        settings = self.get_settings()
        settings.pop("token", None)
        settings.pop("refused", None)
        if token:
            settings["token"] = token
        if refused:
            settings["refused"] = True
        self.set_settings(settings)

    def join(self, action):
        with self._lock:
            self._actions.add(action)
        self.link.start()  # nothing is asked in Zrzur before the first key is there

    def part(self, action):
        with self._lock:
            self._actions.discard(action)

    def draw(self):
        with self._lock:
            actions = list(self._actions)
        for action in actions:
            try:
                action.draw()
            except Exception as e:  # one key that is going away must not stop the others
                log.warning(f"Zrzur: a key could not be drawn ({type(e).__name__})")

    def on_page(self, *_):
        """The page changed under the finger: the key up will never reach the old key"""
        for action in self.link.talking:
            if not action.get_is_present():
                self.later(self.link.hush, action)
        return False

    @staticmethod
    def later(work, *args):
        threading.Thread(target=work, args=args, daemon=True).start()

    def on_uninstall(self):
        self.link.stop()
        super().on_uninstall()
