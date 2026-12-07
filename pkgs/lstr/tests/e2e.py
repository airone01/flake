# LSTR end to end: a fake GitHub (fake_github.py) and LSTR's real service.
# e2e.nix prepends SYSTEM and SECRET.
import json
import re
import shlex

LSTR = "http://127.0.0.1:8433"
FAKE = "http://127.0.0.1:9000"


def get(url: str) -> str:
    return machine.succeed(f"curl -sf {shlex.quote(url)}")


def code(args: str) -> str:
    return machine.succeed(f"curl -s -o /dev/null -w '%{{http_code}}' {args}")


def hook(event: str, payload: dict) -> dict:
    """Sends a webhook through the fake, signed like GitHub does."""
    body = shlex.quote(json.dumps(payload))
    return json.loads(
        machine.succeed(f"curl -sf -X POST --data-binary {body} {FAKE}/_hook/{event}")
    )


REPO = {"id": 1, "full_name": "me/flake", "private": False, "default_branch": "main"}


def push(before: str, after: str, branch: str = "main") -> dict:
    return hook(
        "push",
        {
            "ref": f"refs/heads/{branch}",
            "before": before,
            "after": after,
            "repository": REPO,
            "installation": {"id": 10},
        },
    )


def queued(reply: dict) -> int:
    assert reply["status"] == 202, reply
    return int(reply["body"].split()[1])


def wait_job(job_id: int) -> dict:
    found: dict = {}

    def finished(_: bool) -> bool:
        for job in json.loads(get(f"{LSTR}/jobs.json")):
            if job["id"] == job_id and job["state"] not in ("queued", "running"):
                found.update(job)
                return True
        return False

    retry(finished, timeout_seconds=600)
    return found


def statuses(sha: str) -> dict:
    """The last status of each context on a commit."""
    final = {}
    for s in json.loads(get(f"{FAKE}/_statuses")):
        if s["sha"] == sha:
            final[s["context"]] = s
    return final


def flake(
    a: str = '"echo A1 > $out"',
    b: str = '"echo B1 > $out"',
    check: str = '"echo ok > $out"',
) -> str:
    """A flake without inputs, so it evaluates and builds offline. Its
    nixosConfiguration is just the attributes LSTR reads."""
    return """{
  outputs = _: let
    system = "SYSTEM";
    mk = name: script: derivation {
      inherit name system;
      builder = "/bin/sh";
      args = ["-c" script];
    };
  in {
    packages.${system} = {
      a = mk "a" (A);
      b = mk "b" (B);
    };
    checks.${system}.c = mk "c" (C);
    nixosConfigurations.machine = {
      pkgs.stdenv.hostPlatform.system = system;
      config.system.build.toplevel = mk "machine" "echo M > $out";
    };
  };
}
""".replace("SYSTEM", SYSTEM).replace("(A)", f"({a})").replace("(B)", f"({b})").replace("(C)", f"({check})")


def commit(message: str, content: str) -> str:
    machine.succeed(f"cat > /root/work/flake.nix <<'EOF'\n{content}EOF")
    machine.succeed(
        "cd /root/work && git add -A"
        f" && git -c user.name=t -c user.email=t@t commit -qm {shlex.quote(message)}"
        " && git push -q origin HEAD:main"
    )
    return machine.succeed("git -C /root/work rev-parse HEAD").strip()


def sign_in(login: str) -> tuple[str, str]:
    """Signs in through the fake's OAuth. Returns curl's cookie arguments
    and the session's CSRF token."""
    jar = f"/tmp/{login}.cookies"
    get(f"{FAKE}/_as/{login}")
    machine.succeed(f"curl -sf -c {jar} -b {jar} -L -o /dev/null {LSTR}/auth/github")
    account = machine.succeed(f"curl -sf -b {jar} {LSTR}/account")
    assert f"Signed in as <strong>{login}</strong>" in account, account
    match = re.search(r'name="csrf" value="([0-9a-f]+)"', account)
    assert match
    return f"-b {jar}", match.group(1)


start_all()
machine.wait_for_unit("fake-github.service")
machine.wait_for_open_port(9000)
machine.systemctl("start lstr.service")
machine.wait_for_open_port(8433)

machine.succeed(
    "mkdir -p /srv/git/me && git init -q --bare /srv/git/me/flake.git"
    " && git init -q -b main /root/work"
    " && git -C /root/work remote add origin /srv/git/me/flake.git"
)
c0 = commit("init", flake())
c1 = commit("change b", flake(b='"echo B2 > $out"'))

with subtest("startup sync finds the installation; the repo waits for approval"):
    machine.wait_until_succeeds("journalctl -u lstr | grep -q 'Synced installations: 1 repositories'")
    assert code(f"{LSTR}/repos/me/flake") == "404"
    assert push(c0, c1) == {"status": 200, "body": "repository not enabled"}

with subtest("bad signatures are refused"):
    assert code(f"-X POST -H 'X-GitHub-Event: ping' -H 'X-Hub-Signature-256: sha256=00' -d '{{}}' {LSTR}/webhook") == "401"
    assert hook("ping", {"zen": "hi"}) == {"status": 200, "body": "ignored"}

with subtest("only admins approve"):
    owner, owner_csrf = sign_in("me")
    assert code(f"{owner} -d csrf={owner_csrf} -d action=approve {LSTR}/repos/me/flake") == "403"
    admin, admin_csrf = sign_in("boss")
    assert "Waiting for approval" in machine.succeed(f"curl -sf {admin} {LSTR}/admin")
    assert code(f"{admin} -d csrf={admin_csrf} -d action=approve {LSTR}/repos/me/flake") == "303"
    assert "me/flake" in get(f"{LSTR}/repos")

with subtest("a push builds what changed and reports it"):
    job = wait_job(queued(push(c0, c1)))
    assert job["state"] == "success", job
    st = statuses(c1)
    assert st["LSTR"]["state"] == "success", st
    b = st[f"LSTR/packages/{SYSTEM}/b"]
    assert (b["state"], b["description"]) == ("success", "Built"), b
    assert st[f"LSTR/packages/{SYSTEM}/a"]["description"] == "Unchanged", st
    assert st["LSTR/nixosConfigurations/machine"]["description"] == "Unchanged", st
    assert st[f"LSTR/checks/{SYSTEM}/c"]["description"] == "Unchanged", st
    log_url = f"/jobs/{job['id']}/packages_{SYSTEM}_b.log"
    assert b["target_url"] == LSTR + log_url, b
    assert "nix build" in get(LSTR + log_url)

with subtest("build failures fail the commit, with the error in the log"):
    c2 = commit("break a", flake(a='"echo boom >&2; exit 1"', b='"echo B2 > $out"'))
    job = wait_job(queued(push(c1, c2)))
    assert job["state"] == "failure", job
    st = statuses(c2)
    assert st["LSTR"]["state"] == "failure", st
    assert st[f"LSTR/packages/{SYSTEM}/a"]["state"] == "failure", st
    assert st[f"LSTR/packages/{SYSTEM}/b"]["description"] == "Unchanged", st
    assert "boom" in get(f"{LSTR}/jobs/{job['id']}/packages_{SYSTEM}_a.log")

with subtest("checks are built, and failing ones fail the commit"):
    c2b = commit("failing check", flake(a='"echo boom >&2; exit 1"', b='"echo B2 > $out"', check='"echo check failed >&2; exit 1"'))
    job = wait_job(queued(push(c2, c2b)))
    assert job["state"] == "failure", job
    st = statuses(c2b)
    assert st[f"LSTR/checks/{SYSTEM}/c"]["state"] == "failure", st
    assert "check failed" in get(f"{LSTR}/jobs/{job['id']}/checks_{SYSTEM}_c.log")
    c2 = commit("fixed check", flake(a='"echo boom >&2; exit 1"', b='"echo B2 > $out"'))

with subtest("a failing shared dependency builds once, and fails every target needing it"):
    shared = """{
  outputs = _: let
    system = "SYSTEM";
    mk = name: script: derivation {
      inherit name system;
      builder = "/bin/sh";
      args = ["-c" script];
    };
    dep = mk "dep" "echo dep-ran; exit 1";
  in {
    packages.${system} = {
      a = mk "a" "cat ${dep} > $out";
      b = mk "b" "cat ${dep} > $out";
    };
  };
}
""".replace("SYSTEM", SYSTEM)
    c2s = commit("shared failure", shared)
    job = wait_job(queued(push(c2, c2s)))
    assert job["state"] == "failure", job
    st = statuses(c2s)
    for name in ("a", "b"):
        s = st[f"LSTR/packages/{SYSTEM}/{name}"]
        assert (s["state"], s["description"]) == ("failure", "Dependency dep failed (also breaks 1 other target)"), s
        assert "dep-ran" in get(f"{LSTR}/jobs/{job['id']}/packages_{SYSTEM}_{name}.log")
    build_log = get(f"{LSTR}/jobs/{job['id']}/build.log")
    assert build_log.count("building '") == 1, build_log

with subtest("evaluation is pure: a flake can't read LSTR's secrets"):
    c3 = commit("read a secret", flake(a='builtins.readFile "/run/credentials/lstr.service/webhook_secret"'))
    job = wait_job(queued(push(c2, c3)))
    assert job["state"] == "error", job
    assert "forbidden in pure evaluation mode" in job["message"], job
    assert statuses(c3)["LSTR"]["state"] == "error"
    seen = machine.succeed(
        f"curl -s {LSTR}/jobs/{job['id']}; cat /var/lib/lstr/jobs/{job['id']}/*.log 2>/dev/null || true; journalctl -u lstr"
    )
    assert SECRET not in seen

with subtest("forks' PRs and other branches are ignored"):
    fork = {
        "action": "opened",
        "repository": REPO,
        "pull_request": {
            "number": 1,
            "base": {"sha": c0},
            "head": {"sha": c1, "repo": {"id": 2, "full_name": "evil/flake"}},
        },
    }
    assert hook("pull_request", fork) == {"status": 200, "body": "ignored"}
    assert push(c0, c1, branch="dev") == {"status": 200, "body": "other branch"}
