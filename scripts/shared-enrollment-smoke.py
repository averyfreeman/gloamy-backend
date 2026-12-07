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
from threading import Event, Thread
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


@contextmanager
def fixture_model():
    pending, release = Event(), Event()

    class Model(BaseHTTPRequestHandler):
        def do_POST(self):
            if self.path != "/v1/chat/completions":
                self.send_error(404)
                return
            payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            assert not payload.get("tools"), "shared text chat must not send host tool definitions"
            users = [message["content"] for message in payload["messages"] if message["role"] == "user"]
            if users[-1] == "Hold this turn":
                pending.set()
                if not release.wait(timeout=4):
                    self.send_error(500)
                    return
            response = json.dumps({"choices": [{"message": {
                "role": "assistant", "content": "Previous user turns: " + " | ".join(users)
            }, "finish_reason": "stop"}]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(response)))
            self.end_headers()
            self.wfile.write(response)

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/v1", pending, release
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

def main():
    with tempfile.TemporaryDirectory(prefix="gloamy-shared-smoke-", dir="/tmp") as scratch, fixture_model() as (provider, pending, release):
        root = Path(scratch)
        (root / "config.toml").write_text(
            f'default_temperature = 0.0\ndefault_provider = "openai"\n'
            f'default_model = "fixture-model"\napi_key = "fixture-only"\napi_url = "{provider}"\n'
            '[gateway]\nwebhook_rate_limit_per_minute = 6\n'
        )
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
            assert fetch(base, "/api/chat", body={"message": "No session"})[0] == 401
            status, started = fetch(base, "/api/chat", token=second["token"],
                                    body={"message": "Prepare an office brief for Sam"})
            assert status == 200, f"shared chat start returned {status}"
            conversation = started["thread_id"]
            assert started["response"] == "Previous user turns: Prepare an office brief for Sam"
            assert fetch(base, f"/api/session/{conversation}", token=other["token"])[0] == 404
            assert fetch(base, "/api/chat", token=other["token"],
                         body={"thread_id": conversation, "message": "Who is the brief for?"})[0] == 404
            assert fetch(base, "/api/history", token=other["token"]) == (200, {"history": []})
            status, reply = fetch(base, "/api/chat", token=second["token"],
                                  body={"session_id": conversation, "message": "Add a reminder"})
            assert status == 200 and reply["thread_id"] == conversation
            assert reply["response"] == "Previous user turns: Prepare an office brief for Sam | Add a reminder"
            status, history = fetch(base, "/api/history", token=second["token"])
            assert status == 200 and [item["id"] for item in history["history"]] == [conversation]
            status, extra = fetch(base, "/api/chat", token=second["token"], body={"message": "Another thread"})
            assert status == 200
            with ThreadPoolExecutor(max_workers=1) as pool:
                turn_body = {"session_id": extra["thread_id"], "message": "Hold this turn"}
                running = pool.submit(fetch, base, "/api/chat", token=second["token"], body=turn_body)
                try:
                    assert pending.wait(timeout=3)
                    assert fetch(base, "/api/chat", token=second["token"], body=turn_body)[0] == 409
                finally:
                    release.set()
                assert running.result()[0] == 200


            profile = root / "client.toml"
            cli = [CLI, "--client-config", profile, "--url", base]
            env = {"PATH": os.defpath, "GLOAMY_PAIRING_CODE": invite(root, first["employee_id"])["code"]}
            subprocess.run([*cli, "login"], env=env, check=True, capture_output=True)
            status = json.loads(subprocess.check_output([*cli, "status"], env={"PATH": os.defpath}))
            assert status["employee_id"] == first["employee_id"]
            repl = subprocess.run(
                [*cli, "agent"], input="First CLI turn\nSecond CLI turn\n/quit\n",
                text=True, capture_output=True, check=True, env={"PATH": os.defpath},
            )
            assert "Previous user turns: First CLI turn | Second CLI turn" in repl.stdout
            assert fetch(base, "/api/chat", token=second["token"], body={"message": "Over the shared quota"})[0] == 429
            token = next(
                line.partition("=")[2].strip().strip('"')
                for line in profile.read_text().splitlines() if line.startswith("token =")
            )
            subprocess.run([*cli, "logout"], env={"PATH": os.defpath}, check=True, capture_output=True)
            assert "token =" not in profile.read_text()
            assert fetch(base, "/api/auth/session", token=token)[0] == 401
        with launch(root) as base:
            assert fetch(base, "/api/auth/session", token=second["token"])[0] == 200
            status, thread = fetch(base, f"/api/session/{conversation}", token=second["token"])
            assert status == 200 and len(thread["messages"]) == 4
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


    print("Shared gateway smoke passed: enrollment, concurrent turns, CLI history, cross-employee isolation, restart, revocation and TLS proxy authentication.")


if __name__ == "__main__":
    main()
