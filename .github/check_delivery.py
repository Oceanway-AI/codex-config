# Product-side guard for the unaccepted routes in this checkout.
# Full bundle verification and the independent trust store live in Infrastructure.
import json
from pathlib import Path


def require(ok):
    if not ok:
        raise ValueError("Invalid delivery declaration or unreviewed route")


def unique(pairs):
    require(len(dict(pairs)) == len(pairs))
    return dict(pairs)


doc = json.loads(Path("deploy/delivery.json").read_text(), object_pairs_hook=unique)
require(doc.keys() == {"schema", "project", "units"})
require(doc["project"] == "codex-config" and doc["schema"] == "ow.delivery/v1")
expected = {'config-desktop': ({'windows-x64': 'desktop',
                     'macos-intel': 'desktop',
                     'macos-arm64': 'desktop'},
                    {'preview': None, 'production': None})}
for unit in doc["units"]:
    require(unit.keys() == {"service", "artifacts", "environments"})
    artifacts, targets = expected.pop(unit["service"])
    require(unit["artifacts"] == artifacts)
    require(unit["environments"] == {
        key: {"target": host, "adapter": None, "acceptance": None}
        for key, host in targets.items()
    })
require(not expected)
