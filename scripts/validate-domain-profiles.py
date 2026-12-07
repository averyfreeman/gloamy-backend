"""Check that the reviewed scope is grounded in the pinned Claude-Skills Git revision."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def validate(repo, catalog):
    revision = catalog["source_revision"]
    assert re.fullmatch(r"[0-9a-f]{40}", revision), "Expected a full commit ID"

    def blob(path):
        return subprocess.check_output(["git", "-C", repo, "show", f"{revision}:{path}"])

    upstream = json.loads(blob("skills.json"))
    counts = Counter(entry["domain"] for entry in upstream["skills"])
    index = {(entry["domain"], entry["name"], entry["path"]) for entry in upstream["skills"]}
    domains = set()
    skills = set()
    profiles = catalog["profiles"]
    assert len(profiles) == len({row["id"] for row in profiles}) == 9
    for profile in profiles:
        group = set(profile["domains"])
        assert group and not (domains & group), profile["id"]
        domains.update(group)
        assert profile["inventory_count"] == sum(counts[domain] for domain in group), profile["id"]
        assert profile["example"].strip(), profile["id"]
        reviewed = Counter()
        for skill in profile["skills"]:
            domain, name = skill["id"].split("/", 1)
            assert skill["id"] not in skills, skill["id"]
            skills.add(skill["id"])
            path = PurePosixPath(skill["source_path"])
            assert domain in group and path.parts[0] == domain and path.name == "SKILL.md"
            assert path.parent.name == name and ".." not in path.parts
            assert (domain, name, str(path)) in index, skill["id"]
            source = blob(str(path))
            assert source.startswith(b"---\n") and len(source) > 500, skill["id"]
            assert hashlib.sha256(source).hexdigest() == skill["source_sha256"], skill["id"]
            assert 70 <= len(skill["guidance"]) <= 500, skill["id"]
            reviewed[domain] += 1
        assert reviewed == Counter({domain: 2 for domain in group}), profile["id"]
    assert domains == set(counts), domains ^ set(counts)
    print(f"Validated {len(profiles)} profiles, {len(domains)} source domains and {len(skills)} reviewed skill sources at {revision[:12]}.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("claude_skills", type=Path, help="Local Claude-Skills Git checkout")
    args = parser.parse_args()
    validate(args.claude_skills, json.loads((ROOT / "src/skills/domain_profiles.json").read_text()))
