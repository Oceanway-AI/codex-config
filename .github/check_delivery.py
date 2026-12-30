"""Check the versioned product inventory offline. Targets confer no authority."""
import argparse
import json
from pathlib import Path

PROJECT = "codex-config"
EXPECTED = {
    'config-desktop': (
        {'windows-x64': 'desktop', 'macos-intel': 'desktop', 'macos-arm64': 'desktop'},
        {'preview': None, 'production': None},
    ),
}


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate JSON key")
    return result


def check(directory):
    path = directory / "delivery.json"
    if not path.is_file() or path.resolve() != path.absolute():
        raise ValueError("Expected a regular declaration without symbolic links")
    with path.open("rb") as stream:
        data = stream.read(1_048_577)
    if len(data) > 1_048_576:
        raise ValueError("Oversized declaration")
    doc = json.loads(data.decode("utf-8"), object_pairs_hook=unique)
    if (not isinstance(doc, dict) or doc.keys() != {"schema", "project", "units"}
            or doc["schema"] != "ow.delivery/v2" or doc["project"] != PROJECT
            or not isinstance(doc["units"], list)):
        raise ValueError("Unexpected delivery schema, project or fields")

    remaining = EXPECTED.copy()
    routes = {}
    for unit in doc["units"]:
        if not isinstance(unit, dict) or unit.keys() != {"service", "artifacts", "environments"}:
            raise ValueError("Invalid deployment unit")
        service = unit["service"]
        if not isinstance(service, str) or service not in remaining:
            raise ValueError("Unknown or duplicate service")
        artifacts, targets = remaining.pop(service)
        if unit["artifacts"] != artifacts:
            raise ValueError(f"Unexpected artifact set for {service}")
        if unit["environments"] != {env: {"target": host} for env, host in targets.items()}:
            raise ValueError(f"Unexpected environments, targets or fields for {service}")
        routes.update({f"{service}/{env}": host for env, host in targets.items()})
    if remaining:
        raise ValueError("Missing deployment unit")
    return {"project": PROJECT, "routes": routes, "executionAuthorized": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=Path("deploy"),
                        help="directory containing delivery.json")
    print(json.dumps(check(parser.parse_args().candidate)))
