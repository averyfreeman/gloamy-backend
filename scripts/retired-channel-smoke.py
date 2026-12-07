"""Verify retired channel config compatibility against a temporary daemon."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen

daemon = Path(__file__).resolve().parents[1] / "target/debug/gloamyd"
env = {k: v for k, v in os.environ.items() if not k.startswith(("GLOAMY_", "OPENAI_")) and k not in {"API_KEY", "RUST_LOG"}}
with tempfile.TemporaryDirectory(prefix="gloamy-retired-channels-") as folder:
    root = Path(folder)
    cmd = [str(daemon), "--config-dir", folder]
    subprocess.run([*cmd, "desktop-info"], env=env, check=True, capture_output=True)
    path = root / "config.toml"
    data = path.read_text().replace("require_pairing = true", "require_pairing = false")
    data += """
[channels_config.linq]
api_token = "fixture-linq"
from_phone = "+15551234567"
signing_secret = "fixture-signing"
allowed_senders = []
[channels_config.wati]
api_token = "fixture-wati"
allowed_numbers = []
"""
    path.write_text(data)
    log = root / "gateway.log"
    with log.open("w") as output:
        process = subprocess.Popen([*cmd, "gateway", "--port", "0"], env=env, stdout=output, stderr=output)
    try:
        for _ in range(100):
            content = log.read_text()
            match = re.search(r"Gateway listening on (http://127\.0\.0\.1:\d+)", content)
            if match:
                break
            if process.poll() is not None:
                raise RuntimeError(content)
            time.sleep(0.1)
        else:
            raise RuntimeError("daemon not ready")
        base = match[1]
        def response_status(method, route):
            try:
                with urlopen(Request(base + route, method=method), timeout=5) as response:
                    return response.status
            except HTTPError as error:
                return error.code

        for method, route in (("POST", "/linq"), ("GET", "/wati"), ("POST", "/wati")):
            fallback = response_status(method, "/fixture-unknown-channel")
            assert fallback in (404, 405), fallback
            assert response_status(method, route) == fallback, (method, route)
        with urlopen(base + "/api/status", timeout=5) as response:
            channels = json.load(response)["channels"]
            assert not {"Linq", "WATI"} & channels.keys()
        with urlopen(base + "/api/config", timeout=5) as response:
            config = json.load(response)["content"]
            assert "[channels_config.linq]" in config and "[channels_config.wati]" in config
            assert not any(secret in config for secret in ("fixture-linq", "fixture-signing", "fixture-wati"))
        with urlopen(base + "/api/openapi.json", timeout=5) as response:
            routes = json.load(response)["paths"]
            assert "/linq" not in routes and "/wati" not in routes
            assert {"get", "post"} <= routes["/whatsapp"].keys()
        assert path.read_text() == data
        assert "[channels_config.linq] is retired" in content
        assert "[channels_config.wati] is retired" in content
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
print("Retirement smoke passed: legacy config preserved, callbacks removed, credentials masked, direct Meta routes retained.")
