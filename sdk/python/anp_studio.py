"""Adapter for AIDE Agent Live Studio /api/live."""
import http.client
import json
from urllib.parse import urlsplit


class Studio:
    def __init__(self, origin, token):
        url = urlsplit(origin)
        if not token or not url.hostname or url.username or url.path not in ("", "/") or url.query or url.fragment:
            raise ValueError("expected origin and token")
        if url.scheme == "https":
            client = http.client.HTTPSConnection
        elif url.scheme == "http" and url.hostname in ("127.0.0.1", "::1"):
            client = http.client.HTTPConnection
        else:
            raise ValueError("expected HTTPS or loopback")
        self._client = lambda: client(url.hostname, url.port, timeout=5)
        self._token = token

    def _request(self, command=None):
        conn = self._client()
        try:
            conn.request("GET" if command is None else "POST", "/api/live",
                         None if command is None else json.dumps(command),
                         {"X-Aide-Token": self._token, "Content-Type": "application/json"})
            response = conn.getresponse()
            if response.status != 200:
                raise RuntimeError(f"Studio HTTP {response.status}")
            body = response.read(1048577)
            if len(body) > 1048576:
                raise ValueError("response limit")
            return json.loads(body)["current"]
        finally:
            conn.close()

    def start(self, steps):
        """Start an explicitly authorized workflow. Never retry automatically."""
        return self._request(dict(action="start", steps=steps))["run"]

    def snapshot(self):
        run = self._request()
        if run is None:
            return None
        return dict(protocol="ai-native/live/0.1", run=run["run"],
                    agents=[s["agent"] for s in run["steps"]],
                    events=[{k: event[k] for k in ("seq", "step", "ms", "kind")}
                            for event in run["events"]])

    def command(self, action, run, step):
        """Only after explicit operator authorization. Never retry automatically."""
        if action not in ("approve", "cancel"):
            raise ValueError("unsupported action")
        self._request(dict(action=action, run=run, step=step))
