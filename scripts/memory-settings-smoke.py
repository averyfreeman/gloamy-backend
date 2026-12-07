"""Exercise the thin CLI and revisioned Memory settings against a temporary local daemon."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

daemon = Path(__file__).resolve().parents[1] / "target/debug/gloamyd"
cli = daemon.with_name("gloamy-cli")
with tempfile.TemporaryDirectory(prefix="gloamy-memory-settings-") as directory:
    path = Path(directory, "config.toml")
    base = [str(daemon), "--config-dir", directory]
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("GLOAMY_", "OPENAI_")) and k not in {"API_KEY", "RUST_LOG"}}
    subprocess.run([*base, "desktop-info"], env=env, check=True, capture_output=True)
    config = path.read_text()
    assert "require_pairing = true" in config
    config = config.replace("require_pairing = true", "require_pairing = false")
    sentinel = '[fixture_extension]\nopaque = "keep" # retain this comment\n'
    path.write_text(config + "\n" + sentinel)

    def launch():
        log = Path(directory, "daemon.log")
        with log.open("w") as output:
            process = subprocess.Popen([*base, "gateway", "--port", "0"], env=env, stdout=output, stderr=output)
        try:
            for _ in range(160):
                current = log.read_text()
                match = re.search(r"Gateway listening on (http://127\.0\.0\.1:\d+)", current)
                if match:
                    return process, match[1]
                if process.poll() is not None:
                    break
                time.sleep(0.1)
            raise RuntimeError("Gateway didn't start for Memory settings smoke")
        except BaseException:
            stop(process)
            raise

    def stop(process):
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)

    def from_cli(url, *args):
        result = subprocess.run([str(cli), "--url", url, "--client-config", str(Path(directory, "client.toml")), "config", *args],
                                env=env, check=True, capture_output=True)
        return json.loads(result.stdout)

    def patch(url, payload):
        req = urllib.request.Request(url + "/api/settings/memory", method="PATCH",
                                     data=json.dumps(payload).encode(),
                                     headers={"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=5) as resp:
                return resp.status
        except urllib.error.HTTPError as error:
            return error.code

    process, url = launch()
    try:
        settings = from_cli(url, "memory")
        assert settings["configured_backend"] == settings["running_backend"] == "sqlite", settings
        original_revision = settings["revision"]
        assert patch(url, {"backend": "invalid", "revision": original_revision}) == 400
        assert patch(url, {"backend": "none", "revision": original_revision, "unknown": True}) == 422
        changed = from_cli(url, "set-memory", "--backend", "markdown", "--revision", original_revision)
        assert changed["configured_backend"] == "markdown" and changed["running_backend"] == "sqlite"
        assert changed["restart_required"]
        assert patch(url, {"backend": "none", "revision": original_revision}) == 409
        assert sentinel in path.read_text()
    finally:
        stop(process)
    process, url = launch()
    try:
        final = from_cli(url, "memory")
        assert final["running_backend"] == final["configured_backend"] == "markdown", final
        assert not final["restart_required"]
    finally:
        stop(process)
    path.write_text(path.read_text().replace("require_pairing = false", "require_pairing = true"))
    process, url = launch()
    try:
        assert patch(url, {"backend": "none", "revision": final["revision"]}) == 401
    finally:
        stop(process)
print("Memory settings smoke passed: CLI, authorization, validation, conflict, preserved TOML, and daemon restart.")
