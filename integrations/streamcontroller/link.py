"""The one connection to Zrzur, shared by all keys. It speaks docs/CALL-CONTROL.md.

It knows nothing about StreamController, so it can be tested without it.
"""

import hashlib
import hmac
import json
import secrets
import socket
import threading
import time

import websocket  # websocket-client, which StreamController brings along

PORTS = (48663, 48664, 48665)
FLAGS = ("signedIn", "inCall", "muted", "deafened", "camera", "sharing")

IDLE, OFF, ASKING, READY, REFUSED = "idle", "off", "asking", "ready", "refused"


def _sha256(text):
    return hashlib.sha256(text.encode()).hexdigest()


def id_of(token):
    """Which permission this is, without the token"""
    return _sha256(_sha256(token))[:16]


def proof(token, who, port, mine, theirs):
    """`who` proves to the other side, on this port, that it knows the token"""
    return hmac.new(_sha256(token).encode(), f"{who}:{port}:{mine}:{theirs}".encode(), "sha256").hexdigest()


def _parse(text):
    try:
        message = json.loads(text)
    except (TypeError, ValueError):
        return {}
    return message if isinstance(message, dict) else {}


class _Wait:
    def __init__(self, action):
        self.action = action
        self.over = threading.Event()
        self.ok = False

    def answer(self, ok):
        self.ok = ok
        self.over.set()


class Link:
    def __init__(self, token=None, refused=False, on_change=None, on_keep=None, log=None,
                 name="StreamController", ports=PORTS, pauses=(1, 2, 4, 8, 15), greet=4, answer=3):
        self.status = REFUSED if refused else IDLE
        self.state = None
        self._token = token
        self._on_change = on_change or (lambda: None)  # the status or the state is new
        self._on_keep = on_keep or (lambda token, refused: None)  # keep both
        self._log = log or (lambda text: None)
        self._name = name
        self._ports = ports
        self._pauses = pauses
        self._greet = greet
        self._answer = answer
        self._lock = threading.RLock()
        self._wake = threading.Event()
        self._stopped = False
        self._thread = None
        self._socket = None
        self._waiting = []
        self._talking = set()
        self._early = {}  # keys whose "up" came before their "down", and when
        self._tries = 0

    # ---- for the keys ----

    def start(self):
        """Connects and stays connected. After a "no" it waits for press()."""
        with self._lock:
            if self._thread or self._stopped:
                return
            self._thread = threading.Thread(target=self._run, name="zrzur-link", daemon=True)
            self._thread.start()

    def press(self):
        """A person wants the connection now: a key or the Connect button."""
        with self._lock:
            if self.status in (READY, ASKING):
                return
            was_refused = self.status == REFUSED
            self._tries = 0
        if was_refused:
            self._keep(None, False)
            self._set(OFF)
        self._wake.set()

    def stop(self):
        self._stopped = True
        self._wake.set()
        self.renew()

    def renew(self):
        """Ends the connection; the thread makes a new one. Zrzur mutes if a key was held."""
        ws = self._socket
        if ws:
            try:
                ws.abort()
            except OSError:
                pass

    def do(self, action, to=None, hold=False):
        """Sends one action. True for `done`, False for everything else."""
        return self._result(self._send(action, to, hold))

    def talk(self, key):
        """Push to talk, key down."""
        with self._lock:
            if self.status != READY:
                return False
            if time.monotonic() - self._early.pop(key, -1) < 0.5:
                return True  # a very short press: its "up" overtook it, so it is over
            self._talking.add(key)
            if len(self._talking) > 1:
                return True  # another key holds the microphone open already
            wait = self._send("mute", "off", True)
        return self._result(wait)

    def hush(self, key):
        """Push to talk, key up.

        StreamController runs "down" and "up" in threads of their own, so either may be first."""
        with self._lock:
            if key not in self._talking:
                if self.status == READY:
                    self._early[key] = time.monotonic()
                return True
            self._talking.discard(key)
            if self._talking:
                return True
            wait = self._send("mute", "on")
        if self._result(wait):
            return True
        # never leave a microphone open: Zrzur mutes when the connection ends
        self.renew()
        return False

    @property
    def talking(self):
        with self._lock:
            return set(self._talking)

    # ---- inside ----

    def _send(self, action, to=None, hold=False):
        message = {"type": "do", "action": action}
        if to:
            message["to"] = to
        if hold:
            message["hold"] = True
        wait = _Wait(action)
        with self._lock:
            if self.status != READY or self._socket is None:
                wait.answer(False)
                return wait
            self._waiting.append(wait)
            try:
                self._socket.send(json.dumps(message))
            except (OSError, websocket.WebSocketException):
                self._waiting.remove(wait)
                wait.answer(False)
        return wait

    def _result(self, wait):
        if not wait.over.wait(self._answer):
            with self._lock:
                if wait in self._waiting:
                    self._waiting.remove(wait)
        return wait.ok

    def _set(self, status):
        with self._lock:
            if self.status == status:
                return
            self.status = status
        self._log(f"Zrzur: {status}")
        self._on_change()

    def _keep(self, token, refused):
        self._token = token
        self._on_keep(token, refused)

    def _run(self):
        if self.status != REFUSED:
            self._set(OFF)
        while not self._stopped:
            if self.status == REFUSED:
                self._wake.wait()  # no clock runs here
                self._wake.clear()
                continue
            for port in self._ports:
                if self._stopped or self._visit(port):
                    break
            if self._stopped or self.status == REFUSED:
                continue
            pause = self._pauses[min(self._tries, len(self._pauses) - 1)]
            self._tries += 1
            self._wake.wait(pause)
            self._wake.clear()

    def _visit(self, port):
        """One connection, from hello to its end. False if Zrzur is not on this port."""
        plain = None
        try:
            # Our own socket: websocket-client would send even 127.0.0.1 through a proxy
            # when http_proxy is set.
            plain = socket.create_connection(("127.0.0.1", port), timeout=self._greet)
            ws = websocket.create_connection(
                f"ws://127.0.0.1:{port}/", socket=plain, timeout=self._greet, suppress_origin=True, redirect_limit=0,
            )
        except (OSError, ValueError, websocket.WebSocketException):
            if plain:
                plain.close()
            return False
        known = False
        try:
            hello = {"type": "hello", "version": 1, "name": self._name}
            token, nonce, proven = self._token, secrets.token_hex(32), False
            if token:
                # the token itself never leaves: another program may hold this port
                hello.update(id=id_of(token), nonce=nonce)
            ws.send(json.dumps(hello))
            while not self._stopped:
                text = ws.recv()
                if text == "":  # it closes
                    break
                message = _parse(text)
                if not known:
                    kind = message.get("type")
                    if kind == "prove" and token and not proven:
                        theirs = str(message.get("nonce"))
                        shown = str(message.get("proof")).encode()
                        if not hmac.compare_digest(shown, proof(token, "zrzur", port, nonce, theirs).encode()):
                            return False
                        proven = True
                        ws.send(json.dumps({"type": "proof", "proof": proof(token, "controller", port, nonce, theirs)}))
                        continue
                    if not (proven if kind == "ready" else kind in ("ask", "refused")):
                        return False
                    known = True
                    ws.settimeout(None)
                    self._socket = ws
                self._hear(message)
                if self.status == REFUSED:
                    break
        except (OSError, websocket.WebSocketException):
            pass
        finally:
            self._socket = None
            try:
                ws.close(timeout=0)
            except (OSError, websocket.WebSocketException):
                pass
            if known:
                self._lost()
        return known

    def _lost(self):
        with self._lock:
            self.state = None
            self._talking.clear()
            self._early.clear()
            waiting, self._waiting = self._waiting, []
        for wait in waiting:
            wait.answer(False)
        if self.status != REFUSED:
            self._set(OFF)

    def _hear(self, message):
        kind = message.get("type")
        if kind == "ready":
            self._tries = 0
            self._set(READY)
        elif kind == "ask":
            self._set(ASKING)
        elif kind == "allowed":
            token = message.get("token")
            if isinstance(token, str) and token:
                self._keep(token, False)
            self._tries = 0
            self._set(READY)
        elif kind == "refused":
            self._keep(None, True)
            self._set(REFUSED)
        elif kind == "state" and self.status == READY:
            self.state = {flag: message.get(flag) is True for flag in FLAGS}
            self._on_change()
        elif kind in ("done", "failed"):
            with self._lock:
                wait = next((w for w in self._waiting if w.action == message.get("action")), None)
                if wait:
                    self._waiting.remove(wait)
            if wait:
                wait.answer(kind == "done")
