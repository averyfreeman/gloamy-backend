"""Exercise the shared enrollment boundary through the actual daemon."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import sqlite3
import socket
import ssl
import subprocess
import tempfile
from threading import Thread
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen

DAEMON = Path("target/debug/gloamyd").resolve()
CLI = DAEMON.with_name("gloamy-cli")

def control_status(root):
    control = root / f"gloamy-{os.geteuid()}" / "control.sock"
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(1)
        conn.connect(str(control))
        conn.sendall(b'{"op":"status"}\n')
        with conn.makefile() as file:
            return json.loads(file.readline())

@contextmanager
def launch(root):
    try:
        control_status(root)
    except (FileNotFoundError, ConnectionRefusedError):
        pass
    else:
        raise RuntimeError("The local control socket is already serving a daemon")
    cmd = [DAEMON, "daemon", "--shared", "--config-dir", root, "--port", "0"]
    with (root / "daemon.log").open("w") as log, subprocess.Popen(cmd, stdout=log, stderr=log) as process:
        try:
            for _ in range(150):
                try:
                    status = control_status(root)
                    if status["ready"]:
                        yield status["api_base_url"]
                        break
                except (FileNotFoundError, ConnectionRefusedError):
                    pass
                if process.poll() is not None:
                    raise RuntimeError((root / "daemon.log").read_text())
                time.sleep(.1)
            else:
                raise TimeoutError("daemon did not report readiness")
        finally:
            if process.poll() is None:
                process.send_signal(signal.SIGINT)
                assert process.wait(timeout=15) == 0, (root / "daemon.log").read_text()

def fetch(base, route, *, body=None, token=None, code=None, extra=None, context=None):
    headers = {"Content-Type": "application/json", **(extra or {})}
    if token is not None:
        headers["Authorization"] = f"Bearer {token}"
    if code is not None:
        headers["X-Pairing-Code"] = code
    req = Request(base+route, data=json.dumps(body).encode() if body is not None else None,
                  headers=headers)
    try:
        with urlopen(req, timeout=5, context=context) as response:
            return response.status, json.load(response)
    except HTTPError as error:
        return error.code, None

@contextmanager
def tls_proxy(root, upstream):
    cert = root / "proxy.pem"
    key = root / "proxy.key"
    subprocess.run([
        "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
        "-out", cert, "-keyout", key,
    ], check=True, capture_output=True)

    class Proxy(BaseHTTPRequestHandler):
        def forward(self):
            length = int(self.headers.get("Content-Length", "0"))
            request = Request(upstream + self.path, data=self.rfile.read(length) if length else None,
                              headers=dict(self.headers), method=self.command)
            try:
                response = urlopen(request, timeout=5)
            except HTTPError as error:
                response = error
            with response:
                self.send_response(response.code)
                for name in ("Content-Type", "Set-Cookie", "Cache-Control"):
                    if value := response.headers.get(name):
                        self.send_header(name, value)
                self.end_headers()
                self.wfile.write(response.read())

        do_GET = forward
        do_POST = forward

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Proxy) as server:
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert, key)
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield f"https://127.0.0.1:{server.server_port}", ssl.create_default_context(cafile=str(cert))
        finally:
            server.shutdown()
            worker.join()


def invite(root, employee_id=None):
    args = [DAEMON, "--config-dir", root, "invite"]
    if employee_id:
        args += ["--employee-id", employee_id]
    return json.loads(subprocess.check_output(args, text=True, timeout=5))

def login(base, invitation):
    return fetch(base, "/api/auth/login", body={"client": "fixture"},
                 code=invitation["code"])

with tempfile.TemporaryDirectory(prefix="gloamy-shared-smoke-", dir="/tmp") as scratch:
    root = Path(scratch)
    (root / "config.toml").write_text("default_temperature = 0.0\n")
    (root / "config.toml").chmod(0o600)
    with launch(root) as base:
        assert fetch(base, "/api/auth/login", body={}, extra={"Sec-Fetch-Site":"same-origin"})[0] == 401
        assert fetch(base, "/api/status", extra={"Sec-Fetch-Site":"same-origin"})[0] == 401

        expired = invite(root)
        with sqlite3.connect(root / "employee-sessions/sessions.sqlite") as db:
            db.execute("UPDATE invitations SET expires_at = 0 WHERE employee_id = ?", (expired["employee_id"],))
        assert login(base, expired)[0] == 401
        invitation = invite(root)
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(lambda _: login(base, invitation), range(2)))
        assert sorted(status for status, _ in results) == [200, 401]
        first = next(result for status, result in results if status == 200)
        second_status, second = login(base, invite(root, first["employee_id"]))
        other_status, other = login(base, invite(root))
        assert (second_status, other_status) == (200, 200)
        assert first["employee_id"] == second["employee_id"] != other["employee_id"]
        assert first["token"] != second["token"] != other["token"]
        assert fetch(base, "/api/auth/logout", token=first["token"], body={})[0] == 200
        assert fetch(base, "/api/auth/session", token=first["token"])[0] == 401
        assert fetch(base, "/api/auth/session", token=second["token"])[0] == 200
        assert fetch(base, "/api/chat", token=second["token"], body={})[0] == 404

        profile = root / "client.toml"
        cli = [CLI, "--client-config", profile, "--url", base]
        env = {"PATH": os.defpath, "GLOAMY_PAIRING_CODE": invite(root, first["employee_id"])["code"]}
        subprocess.run([*cli, "login"], env=env, check=True, capture_output=True)
        status = json.loads(subprocess.check_output([*cli, "status"], env={"PATH": os.defpath}))
        assert status["employee_id"] == first["employee_id"]
        token = next(
            line.partition("=")[2].strip().strip('"')
            for line in profile.read_text().splitlines() if line.startswith("token =")
        )
        subprocess.run([*cli, "logout"], env={"PATH": os.defpath}, check=True, capture_output=True)
        assert "token =" not in profile.read_text()
        assert fetch(base, "/api/auth/session", token=token)[0] == 401
    with launch(root) as base:
        assert fetch(base, "/api/auth/session", token=second["token"])[0] == 200
        subprocess.run([DAEMON, "--config-dir", root, "revoke-employee", first["employee_id"]], check=True, capture_output=True)
        assert fetch(base, "/api/auth/session", token=second["token"])[0] == 401
        assert fetch(base, "/api/auth/session", token=other["token"])[0] == 200
        with tls_proxy(root, base) as (proxy, tls_context):
            same_origin = {"Sec-Fetch-Site": "same-origin"}
            assert fetch(proxy, "/api/auth/login", body={}, extra=same_origin, context=tls_context)[0] == 401
            assert fetch(proxy, "/api/status", extra=same_origin, context=tls_context)[0] == 401
            authenticated = Request(proxy + "/api/status",
                                    headers={"Authorization": f"Bearer {other['token']}"})
            with urlopen(authenticated, timeout=5, context=tls_context) as response:
                assert response.status == 200
                assert response.headers["Cache-Control"] == "no-store"


print("Shared enrollment passed: owner pairing, one-time redemption, distinct IDs, device logout, restart, revocation and TLS proxy authentication.")
