"""Classify the checked-out candidate, never just the last commit of a PR.

Ordinary documentation and a narrow set of delivery checks have separate
verification paths. Mixed changes, unknown inputs and manual builds stay full.
"""
import json
import os
import posixpath
import re
import subprocess
from pathlib import Path
from urllib.parse import unquote, urlsplit

PROSE = {
    "README.md", "AGENTS.md", "BUILD.md", "CONTRIBUTING.md", "CHANGELOG.md",
    "SECURITY.md", "CODE_OF_CONDUCT.md", "design-qa.md",
    ".github/CD.md", ".github/CI.md", ".github/PULL_REQUEST_TEMPLATE.md",
    ".github/pull_request_template.md", "design-system/README.md",
    "apps/web/AGENTS.md", "web/AGENTS.md", "apps/desktop/UPSTREAM.md",
    "apps/desktop/src/whats-new/README.md",
    "apps/desktop/src-tauri/src/oceanway_images/README.md",
}
GUIDE = re.compile(r"docs/(?:guides?/|runbooks/|history/)?[\w.-]+\.md")
INPUT = re.compile(r"api|schema|contract|fixture|generated|prompt|skill|snapshot|template|testdata", re.I)


def git(*args):
    return subprocess.check_output(["git", *args])


def prose(path):
    return path in PROSE or (GUIDE.fullmatch(path) is not None and not INPUT.search(path))


def classify(base, head, *, governance=False):
    """Return documentation paths or None for full checks. A rename includes a deletion."""
    if not base or not re.fullmatch(r"[a-f0-9]{40}", base) or base == "0" * 40:
        return None
    if subprocess.run(["git", "cat-file", "-e", base + "^{commit}"], stderr=subprocess.DEVNULL).returncode:
        return None
    data = git("diff", "--raw", "-z", "--no-renames", "--no-ext-diff", base, head, "--")
    fields = iter(data.split(b"\0")[:-1])
    paths = []
    for record in fields:
        old, new, _, _, status = record.split()
        path = os.fsdecode(next(fields))
        if (old, new, status) not in {
            (b":000000", b"100644", b"A"), (b":100644", b"100644", b"M"),
        } or not (prose(path) or (governance and path in GOVERNANCE)):
            return None
        paths.append(path)
    return paths or None


# None of these files is consumed by the desktop app. Jobs that actually
# build packages are compared separately against the base workflow below.
WORKFLOWS = {
    ".github/workflows/build.yml": b"  build:\n",
    ".github/workflows/media-mcp.yml": b"  media:\n",
}
GOVERNANCE = set(WORKFLOWS) | {
    ".github/ci_scope.py", ".github/test_ci_scope.py",
    ".github/check_delivery.py", ".github/test_check_delivery.py",
    "deploy/delivery.json",
}


def native_job(workflow, path):
    """Only PR triggers and the scope job may vary without a native run."""
    marker = WORKFLOWS[path]
    if workflow.count(marker) != 1 or workflow.count(b"\njobs:\n  scope:\n") != 1:
        raise ValueError("Missing or ambiguous native job")
    header, jobs = workflow.split(b"\njobs:\n  scope:\n")
    prefix, event, events = header.partition(b"\non:\n")
    if not event:
        raise ValueError("Missing workflow events")
    # Include *all* top-level keys after 'on', including env and defaults.
    shared = re.split(rb"(?m)^(?=[^ \t\r\n#])", events, maxsplit=1)
    if len(shared) != 2:
        raise ValueError("Missing workflow permissions")
    body = jobs.split(marker, 1)[1]
    # Allow the additional governance case and the new summary wording only.
    body = body.replace(b"            docs|governance)\n", b"            docs)\n")
    body = body.replace(b'echo "$MODE checks passed. No native build',
                        b'echo "Documentation verified. No native build')
    return prefix, shared[1], body


def select(base, head):
    paths = classify(base, head, governance=True)
    if not paths:
        return "full", []
    for path in set(paths) & WORKFLOWS.keys():
        if subprocess.run(["git", "cat-file", "-e", f"{base}:{path}"],
                          stderr=subprocess.DEVNULL).returncode:
            return "full", []
        if native_job(git("show", f"{base}:{path}"), path) != native_job(git("show", f"{head}:{path}"), path):
            return "full", []
    return ("governance" if set(paths) & GOVERNANCE else "docs"), paths


def check_document(head, path):
    text = git("show", f"{head}:{path}").decode("utf-8")
    if not text.strip() or "\0" in text or re.search(r"^(<<<<<<< |>>>>>>> )", text, re.M):
        raise ValueError(f"Empty, binary or conflicted document: {path!r}")
    # Internal inline links only. Cross-repo AGENTS links require a full workspace.
    text = re.sub(r"(?ms)^ *```.*?^ *```[^\n]*|`[^`\n]*`", "", text)
    for link in re.finditer(r"\]\(\s*(?:<([^>\n]+)>|([^\s)]+))", text):
        url = urlsplit(link[1] or link[2])
        if url.scheme or url.netloc or not url.path or url.path.startswith("/"):
            continue
        dest = posixpath.normpath(posixpath.join(posixpath.dirname(path), unquote(url.path)))
        if dest in {".", ".."} or dest.startswith("../"):
            continue
        if subprocess.run(["git", "cat-file", "-e", f"{head}:{dest}"], stderr=subprocess.DEVNULL).returncode:
            raise ValueError(f"Broken repository link in {path!r}: {dest!r}")


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    name = os.environ["GITHUB_EVENT_NAME"]
    head = git("rev-parse", "HEAD").decode().strip()
    if head != os.environ["GITHUB_SHA"]:
        raise ValueError("Checked out a different candidate")
    base = None
    if name == "pull_request":
        pr = event["pull_request"]
        # A different checkout or a non-merge candidate cannot prove documentation-only scope.
        parents = git("show", "-s", "--format=%P", head).decode().split()
        if parents == [pr["base"]["sha"], pr["head"]["sha"]]:
            base = parents[0]

    mode, paths = select(base, head)
    if paths:
        git("diff", "--check", base, head)
        for path in paths:
            if prose(path):
                check_document(head, path)
    print(f"candidate={head} base={base} mode={mode} inputs={paths!r}")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"mode={mode}", file=output)


if __name__ == "__main__":
    main()
