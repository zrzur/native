"""Stand-ins for the parts of StreamController and GTK that the plugin touches.

They have the names and arguments of StreamController 1.5.0-beta.16, and only record what is asked.
"""

import csv
import enum
import html
import json
import os
import sys
import tempfile
import types


def module(name, **content):
    m = types.ModuleType(name)
    m.__dict__.update(content)
    sys.modules[name] = m
    parent, _, child = name.rpartition(".")
    if parent:
        setattr(sys.modules.get(parent) or module(parent), child, m)
    m.__path__ = []
    return m


class Events(enum.Enum):
    DOWN = "down"
    UP = "up"
    SHORT_TOUCH_PRESS = "touch"


def kind(name):
    return type(name, (), {"Events": Events})


class Input:
    Key, Dial, Touchscreen = kind("Key"), kind("Dial"), kind("Touchscreen")


class EventAssigner:
    def __init__(self, id, ui_label, callback, default_events=None, default_event=None, tooltip=None):
        self.id, self.callback, self.default_events = id, callback, default_events


class ActionCore:
    def __init__(self, plugin_base):
        self.plugin_base = plugin_base
        self.on_ready_called = False
        self.present = True
        self.assigners, self.settings = {}, {}
        self.media, self.label, self.errors = [], None, 0

    def add_event_assigner(self, assigner):
        self.assigners[assigner.id] = assigner

    def ready(self):
        self.on_ready_called = True
        self.on_ready()

    def get_is_present(self):
        return self.present

    def get_settings(self):
        return dict(self.settings)

    def set_settings(self, settings):
        self.settings = settings

    def set_media(self, image=None, media_path=None, size=None, valign=None, halign=None, fps=30, loop=True, update=True):
        assert os.path.isfile(media_path), media_path
        self.media.append(os.path.basename(media_path)[:-4])

    def set_bottom_label(self, text, color=None, font_family=None, font_size=None, outline_width=None,
                         outline_color=None, font_weight=None, font_style=None, update=True):
        self.label = text

    def show_error(self, duration=-1):
        self.errors += 1

    def on_removed_from_cache(self):
        pass

    def on_remove(self):
        pass


class LocaleManager:
    def __init__(self, path):
        self.language = "de_AT"
        with open(path, newline="", encoding="utf8") as f:
            rows = list(csv.reader(f, delimiter=";", quotechar='"', skipinitialspace=True))
        self.available_locales = rows[0][1:]
        self.data = {r[0]: dict(zip(self.available_locales, [v.replace("\\n", "\n") for v in r[1:]])) for r in rows[1:]}

    def set_language(self, language):
        self.language = language

    def get_best_match(self, language):
        found = [a for a in self.available_locales if a.startswith(language.split("_")[0])]
        return found[0] if found else "en_US"

    def get(self, key, fallback=None):
        return html.escape(self.data.get(key, {}).get(self.language, key))


class PluginBase:
    def __init__(self, use_legacy_locale=True, legacy_dir="locales"):
        self.PATH = os.path.dirname(os.path.abspath(sys.modules[type(self).__module__].__file__))
        self.settings_path = os.path.join(tempfile.mkdtemp(), "settings.json")
        self.locale_manager = LocaleManager(os.path.join(self.PATH, "locales.csv"))
        self.holders, self.registered = [], False

    def add_action_holder(self, holder):
        self.holders.append(holder)

    def register(self, *a, **k):
        self.registered = True

    def get_settings(self):
        if not os.path.exists(self.settings_path):
            return {}
        with open(self.settings_path) as f:
            return json.load(f)

    def set_settings(self, settings):
        with open(self.settings_path, "w") as f:
            json.dump(settings, f)

    def on_uninstall(self):
        pass


class Holder:
    def __init__(self, plugin_base, action_name, action_core=None, icon=None, action_id_suffix=None, action_support=None, description=None):
        self.__dict__.update(locals())


class Widget:
    """Any GTK widget: remembers what it was given"""

    def __init__(self, **given):
        self.given, self.signals = given, {}

    @classmethod
    def new_from_file(cls, path):
        assert os.path.isfile(path), path
        return cls()

    @classmethod
    def new(cls, items):
        return items

    def connect(self, signal, callback):
        self.signals[signal] = callback

    def add_suffix(self, child):
        self.child = child

    def set_subtitle(self, text):
        self.subtitle = text

    def set_visible(self, on):
        self.visible = on

    def set_selected(self, i):
        self.selected = i

    def get_selected(self):
        return self.selected


class SignalManager:
    def __init__(self):
        self.connected = {}

    def connect_signal(self, signal, callback):
        self.connected[signal] = callback


log = []


def install():
    logger = types.SimpleNamespace(**{n: lambda t, n=n: log.append(t) for n in ("info", "warning", "error", "debug")})
    module("loguru", logger=logger)
    module("globals", signal_manager=SignalManager())
    gi = module("gi", require_version=lambda *a: None)
    gtk = types.SimpleNamespace(Image=Widget, Button=Widget, StringList=Widget, Align=types.SimpleNamespace(CENTER=3))
    gi.repository = module("gi.repository", Gtk=gtk, Adw=types.SimpleNamespace(ActionRow=Widget, ComboRow=Widget),
                           GLib=types.SimpleNamespace(idle_add=lambda f, *a: f(*a)))
    support = types.SimpleNamespace(SUPPORTED=2, UNTESTED=1, UNSUPPORTED=0)
    module("src")
    module("src.Signals", Signals=types.SimpleNamespace(ChangePage="page", AppQuit="quit"))
    module("src.backend.DeckManagement.InputIdentifier", Input=Input)
    module("src.backend.PluginManager.ActionCore", ActionCore=ActionCore)
    module("src.backend.PluginManager.EventAssigner", EventAssigner=EventAssigner)
    module("src.backend.PluginManager.ActionHolder", ActionHolder=Holder)
    module("src.backend.PluginManager.ActionInputSupport", ActionInputSupport=support)
    module("src.backend.PluginManager.PluginBase", PluginBase=PluginBase)
