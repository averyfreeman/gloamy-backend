"""Exercise every domain profile through a loopback daemon and deterministic model."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from threading import Thread
from time import monotonic, sleep
from urllib.error import HTTPError
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
CATALOG = json.loads((ROOT / "src/skills/domain_profiles.json").read_text())


class FixtureProvider(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(request)
        response = json.dumps({
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "Fixture reply"},
                         "finish_reason": "stop"}],
        }).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(response)))
        self.end_headers()
        self.wfile.write(response)

    def log_message(self, *args):
        pass


def request(base, route, body=None):
    data = json.dumps(body).encode() if body is not None else None
    with urlopen(Request(base + route, data=data, headers={"Content-Type": "application/json"}), timeout=10) as reply:
        return json.load(reply)


@contextmanager
def launch(root, model):
    skills = root / "workspace/skills"
    source = ROOT / "contrib/skills-macos"
    skills.mkdir(parents=True, exist_ok=True)
    for package in source.iterdir():
        if package.is_dir():
            shutil.copytree(package, skills / package.name)
    (root / "config.toml").write_text(
        f'default_provider = "openai"\ndefault_model = "gpt-6-sol"\ndefault_temperature = 0.0\n'
        f'api_key = "fixture-only"\napi_url = "http://127.0.0.1:{model.server_port}/v1"\n'
        '[gateway]\nrequire_pairing = false\nwebhook_rate_limit_per_minute = 60\n'
        '[autonomy]\nlevel = "readonly"\nworkspace_only = true\nallowed_commands = []\nforbidden_paths = []\nmax_actions_per_hour = 30\nmax_cost_per_day_cents = 1\n'
        '[skills]\nopen_skills_enabled = false\n'
    )
    (root / "config.toml").chmod(0o600)
    log = root / "gateway.log"
    with log.open("w") as stream, subprocess.Popen(
        [ROOT / "target/debug/gloamyd", "--config-dir", root, "gateway", "--host", "127.0.0.1", "--port", "0"],
        stdout=stream, stderr=subprocess.STDOUT, cwd=root, env={"PATH": os.defpath},
    ) as process:
        try:
            until = monotonic() + 20
            while monotonic() < until and process.poll() is None:
                match = re.search(r"Gateway listening on (http://127\.0\.0\.1:\d+)", log.read_text())
                if match:
                    yield match[1]
                    return
                sleep(0.1)
            raise RuntimeError(f"Fixture daemon not ready:\n{log.read_text()}")
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


def command(base, client_config, *args):
    result = subprocess.check_output(
        [ROOT / "target/debug/gloamy-cli", "--url", base, "--client-config", client_config,
         "profile", *args],
        env={"PATH": os.defpath},
    )
    return json.loads(result)


def check(base, model, client_config):
    profiles = CATALOG["profiles"]
    expected = {profile["id"] for profile in profiles}
    actual = {item["id"] for item in request(base, "/api/profiles")["profiles"]}
    assert actual == expected, f"Profile IDs differ: missing {expected - actual}, extra {actual - expected}"
    assert all(re.fullmatch(r"[a-z0-9-]+", profile["id"]) for profile in request(base, "/api/profiles")["profiles"])
    assert all(re.fullmatch(r"[A-Za-z0-9 ]+", profile["name"]) for profile in request(base, "/api/profiles")["profiles"])
    for path in ("/api/profiles/office-assistant", "/api/profiles/office-assistant/conversations"):
        try:
            request(base, path, {} if path.endswith("conversations") else None)
        except HTTPError as error:
            assert error.code == 404, (path, error.code)
        else:
            raise AssertionError(f"Retired Office Assistant endpoint still exists: {path}")
    assert {item["id"] for item in command(base, client_config, "list")["profiles"]} == expected
    assert command(base, client_config, "show", "finance")["domains"] == ["finance"]
    for profile in profiles:
        route = f"/api/profiles/{profile['id']}"
        preview = request(base, route)
        assert preview["ready"] and preview["domains"] == profile["domains"]
        expected_preview_ids = {skill["id"] for skill in profile["skills"]}
        expected_prompt_names = set(expected_preview_ids)
        for skill in preview["skills"]:
            if skill["status"] == "ready" and skill["id"].startswith("macos/"):
                expected_preview_ids.add(skill["id"])
                expected_prompt_names.add(skill["id"].removeprefix("macos/"))
        assert {skill["id"] for skill in preview["skills"] if skill["status"] == "ready"} == expected_preview_ids
        started = (command(base, client_config, "start", profile["id"]) if profile["id"] == "finance"
                   else request(base, route + "/conversations", {}))
        assert started["profile_id"] == profile["id"]
        thread = started["thread_id"]
        request(base, "/api/chat", {"session_id": thread, "message": profile["example"]})
        request(base, "/api/chat", {"session_id": thread, "message": "Fixture: summarize the prior decision."})
        for turn in model.requests[-2:]:
            system = "\n".join(msg["content"] for msg in turn["messages"] if msg["role"] == "system")
            section = re.search(r"<available_skills>(.*?)</available_skills>", system, re.S)
            assert section and set(re.findall(r"<name>(.*?)</name>", section[1])) == expected_prompt_names, profile["id"]
            for skill in profile["skills"]:
                assert skill["guidance"] in system, skill["id"]
        saved = request(base, "/api/session/" + thread)
        assert saved["skill_profile"]["id"] == profile["id"]
        assert saved["skill_profile"]["catalog_revision"] == preview["catalog_revision"]
        print(f"Verified preview, shared macOS scope, prompt and continuation: {profile['id']}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="gloamy-domain-") as folder, ThreadingHTTPServer(("127.0.0.1", 0), FixtureProvider) as model:
        model.requests = []
        worker = Thread(target=model.serve_forever, daemon=True)
        worker.start()
        try:
            with launch(Path(folder), model) as base:
                check(base, model, Path(folder) / "client.toml")
        finally:
            model.shutdown()
            worker.join()
