"""The keys. What they show follows the app, never the press."""

import html
import os

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, GLib, Gtk

from src.backend.DeckManagement.InputIdentifier import Input
from src.backend.PluginManager.ActionCore import ActionCore
from src.backend.PluginManager.EventAssigner import EventAssigner

from .link import ASKING, READY, REFUSED

MODES = ("toggle", "talk", "on", "off")
MODE_TEXTS = ("modeToggle", "modeTalk", "modeOn", "modeOff")


class CallAction(ActionCore):
    ACTION = ""
    FLAG = None  # what turns the key to its second state
    CALL = False  # only useful in a call

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.has_configuration = True
        self._shown = None
        self._rows = None
        self.add_event_assigner(EventAssigner(
            id="down", ui_label=self.words(self.ACTION), callback=self.on_down,
            default_events=[Input.Key.Events.DOWN, Input.Dial.Events.DOWN],
        ))
        self.add_event_assigner(EventAssigner(
            id="up", ui_label=self.words("modeTalk") + " (2)", callback=self.on_up,
            default_events=[Input.Key.Events.UP, Input.Dial.Events.UP],
        ))
        self.add_event_assigner(EventAssigner(
            id="touch", ui_label=self.words(self.ACTION) + " (2)", callback=self.on_touch,
            default_events=[Input.Dial.Events.SHORT_TOUCH_PRESS],
        ))

    def words(self, key):
        """A text for a place that does not read markup"""
        return html.unescape(self.plugin_base.locale_manager.get(key))

    @property
    def link(self):
        return self.plugin_base.link

    # ---- life ----

    def on_ready(self):
        self._shown = None  # the page may have been away
        self.plugin_base.join(self)
        self.draw()

    def on_removed_from_cache(self):
        self._gone()
        super().on_removed_from_cache()

    def on_remove(self):
        self._gone()
        super().on_remove()

    def _gone(self):
        self.plugin_base.part(self)
        if self in self.link.talking:
            self.plugin_base.later(self.link.hush, self)

    # ---- presses. StreamController gives each its own thread ----

    @property
    def mode(self):
        return "toggle"

    def on_down(self, data=None):
        if self.mode != "talk":
            return self.act()
        if self._connected():
            self._told(self.link.talk(self))

    def on_up(self, data=None):
        if self.mode == "talk":
            self._told(self.link.hush(self))

    def on_touch(self, data=None):
        # a touch has no "up", so it cannot hold the microphone open
        if self.mode != "talk":
            self.act()

    def act(self):
        if self._connected():
            to = "toggle" if self.FLAG else None
            self._told(self.link.do(self.ACTION, self.mode if self.ACTION == "mute" else to))

    def _connected(self):
        if self.link.status == READY:
            return True
        self.link.press()
        self._told(False)
        return False

    def _told(self, ok):
        if not ok and self.on_ready_called:
            self.show_error(duration=2)

    # ---- what people see ----

    def look(self):
        """The picture and the text below it, or None if nothing is known yet"""
        status, state = self.link.status, self.link.state
        if status != READY:
            note = {ASKING: "keyAsking", REFUSED: "keyRefused"}.get(status, "keyOff")
            return f"{self.ACTION}-away", self.words(note)
        if state is None:
            return None
        name = f"{self.ACTION}-{int(state[self.FLAG])}" if self.FLAG else self.ACTION
        if self.CALL and not (state["signedIn"] and state["inCall"]):
            name += "-quiet"
        return name, ""

    def draw(self):
        self._draw_rows()
        look = self.look()
        if look is None or look == self._shown or not self.on_ready_called or not self.get_is_present():
            return
        self._shown = look
        picture, text = look
        self.set_bottom_label(text, font_size=11, update=False)
        self.set_media(media_path=os.path.join(self.plugin_base.PATH, "assets", f"{picture}.png"), size=1.0)

    # ---- settings ----

    def get_config_rows(self):
        lm = self.plugin_base.locale_manager
        row = Adw.ActionRow(title=lm.get("connection"))
        button = Gtk.Button(label=self.words("connect"), valign=Gtk.Align.CENTER)
        button.connect("clicked", lambda *_: self.link.press())
        row.add_suffix(button)
        self._rows = (row, button)
        self._fill_rows()
        return [row]

    def _draw_rows(self):
        if self._rows:
            GLib.idle_add(self._fill_rows)

    def _fill_rows(self):
        row, button = self._rows
        lm = self.plugin_base.locale_manager
        status = self.link.status
        known = status if status in (ASKING, READY, REFUSED) else "off"
        text = lm.get(known)
        if known == "off":
            text += ". " + lm.get("where")
        row.set_subtitle(text)
        button.set_visible(known in ("off", REFUSED))
        return False


class Mute(CallAction):
    ACTION = "mute"
    FLAG = "muted"

    @property
    def mode(self):
        mode = self.get_settings().get("mode")
        return mode if mode in MODES else "toggle"

    def get_config_rows(self):
        row = Adw.ComboRow(
            title=self.plugin_base.locale_manager.get("mode"),
            model=Gtk.StringList.new([self.words(t) for t in MODE_TEXTS]),
        )
        row.set_selected(MODES.index(self.mode))
        row.connect("notify::selected", self.on_mode)
        return [row, *super().get_config_rows()]

    def on_mode(self, row, *_):
        settings = self.get_settings()
        settings["mode"] = MODES[row.get_selected()]
        self.set_settings(settings)
        if settings["mode"] != "talk" and self in self.link.talking:
            self.plugin_base.later(self.link.hush, self)


class Deafen(CallAction):
    ACTION = "deafen"
    FLAG = "deafened"


class Camera(CallAction):
    ACTION = "camera"
    FLAG = "camera"
    CALL = True


class Share(CallAction):
    ACTION = "share"
    FLAG = "sharing"
    CALL = True


class Leave(CallAction):
    ACTION = "leave"
    CALL = True


class Show(CallAction):
    ACTION = "show"
