"""A fake GitHub for LSTR's end-to-end test.

It plays the parts LSTR talks to: the GitHub App API (JWT-checked
installation tokens, installations, commit statuses), OAuth sign-in, and
git hosting over smart HTTP. Endpoints under `/_` drive the test:

- `GET /_as/<login>`: who the next OAuth sign-in is
- `POST /_hook/<event>`: signs the JSON body like GitHub and sends it to
  LSTR's webhook, answering with LSTR's status and body
- `GET /_statuses`: every commit status LSTR posted, oldest first
"""

import argparse
import hashlib
import hmac
import json
import subprocess
import threading
import urllib.error
import urllib.parse
import urllib.request
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import jwt
from cryptography.hazmat.primitives import serialization

parser = argparse.ArgumentParser()
parser.add_argument("--port", type=int, default=9000)
parser.add_argument("--fixtures", required=True)
parser.add_argument("--app-key", required=True)
parser.add_argument("--webhook-secret", required=True)
parser.add_argument("--git-root", required=True)
parser.add_argument("--git", default="git")
parser.add_argument("--lstr", default="http://127.0.0.1:8433")
args = parser.parse_args()

with open(args.fixtures) as f:
    FIXTURES = json.load(f)
APP_ID = str(FIXTURES["app_id"])
USERS = {u["login"]: u for u in FIXTURES["users"]}
INSTALLATIONS = {i["id"]: i for i in FIXTURES["installations"]}
CLIENT = FIXTURES["client"]

with open(args.app_key, "rb") as f:
    PUBLIC_KEY = serialization.load_pem_private_key(
        f.read(), password=None
    ).public_key()
with open(args.webhook_secret, "rb") as f:
    SECRET = f.read().strip()

lock = threading.Lock()
statuses = []
signed_in_as = [None]


class Handler(BaseHTTPRequestHandler):
    def reply(self, code, body=None, headers=None):
        data = b"" if body is None else json.dumps(body).encode()
        self.send_response(code)
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        if body is not None:
            self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        length = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(length)

    def bearer(self):
        auth = self.headers.get("Authorization", "")
        return auth[7:] if auth.startswith("Bearer ") else None

    def app_jwt_ok(self):
        try:
            claims = jwt.decode(self.bearer(), PUBLIC_KEY, algorithms=["RS256"])
        except jwt.PyJWTError as err:
            self.log_message("bad app JWT: %s", err)
            return False
        return claims.get("iss") == APP_ID

    def installation(self):
        token = self.bearer() or ""
        if token.startswith("inst:"):
            return INSTALLATIONS.get(int(token[5:]))
        return None

    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        path, query = url.path, urllib.parse.parse_qs(url.query)

        if path.startswith("/_as/"):
            signed_in_as[0] = path[5:]
            return self.reply(200, {"login": signed_in_as[0]})
        if path == "/_statuses":
            with lock:
                return self.reply(200, statuses)

        if path == "/login/oauth/authorize":
            if query.get("client_id") != [CLIENT["id"]]:
                return self.reply(400, {"error": "bad client"})
            target = "{}?{}".format(
                query["redirect_uri"][0],
                urllib.parse.urlencode(
                    {"code": signed_in_as[0], "state": query["state"][0]}
                ),
            )
            return self.reply(302, headers={"Location": target})
        if path == "/user":
            token = self.bearer() or ""
            user = USERS.get(token[5:]) if token.startswith("user:") else None
            return self.reply(200, user) if user else self.reply(401, {})

        if path == "/app/installations":
            if not self.app_jwt_ok():
                return self.reply(401, {})
            page = int(query.get("page", ["1"])[0])
            listed = [
                {"id": i["id"], "account": i["account"]}
                for i in INSTALLATIONS.values()
            ]
            return self.reply(200, listed if page == 1 else [])
        if path == "/installation/repositories":
            inst = self.installation()
            if not inst:
                return self.reply(401, {})
            page = int(query.get("page", ["1"])[0])
            repos = inst["repositories"] if page == 1 else []
            return self.reply(
                200, {"total_count": len(repos), "repositories": repos}
            )

        if ".git/" in path:
            return self.git(path, url.query)
        self.reply(404, {"message": "Not Found"})

    def do_POST(self):
        path = urllib.parse.urlsplit(self.path).path

        if path.startswith("/_hook/"):
            return self.send_hook(path[7:], self.body())

        if path == "/login/oauth/access_token":
            form = urllib.parse.parse_qs(self.body().decode())
            ok = form.get("client_id") == [CLIENT["id"]] and form.get(
                "client_secret"
            ) == [CLIENT["secret"]]
            if not ok or form["code"][0] not in USERS:
                return self.reply(200, {"error": "bad_verification_code"})
            return self.reply(200, {"access_token": "user:" + form["code"][0]})

        parts = path.strip("/").split("/")
        # /app/installations/<id>/access_tokens
        if parts[:2] == ["app", "installations"] and parts[3:] == ["access_tokens"]:
            if not self.app_jwt_ok() or int(parts[2]) not in INSTALLATIONS:
                return self.reply(401, {})
            return self.reply(
                201, {"token": "inst:" + parts[2], "expires_at": "2099-01-01T00:00:00Z"}
            )
        # /repos/<owner>/<name>/statuses/<sha>
        if len(parts) == 5 and parts[0] == "repos" and parts[3] == "statuses":
            inst = self.installation()
            repo = parts[1] + "/" + parts[2]
            if not inst or repo not in [r["full_name"] for r in inst["repositories"]]:
                return self.reply(404, {"message": "Not Found"})
            status = json.loads(self.body())
            status.update(repo=repo, sha=parts[4])
            with lock:
                statuses.append(status)
            return self.reply(201, status)

        if ".git/" in path:
            return self.git(path, "")
        self.reply(404, {"message": "Not Found"})

    def send_hook(self, event, body):
        signature = hmac.new(SECRET, body, hashlib.sha256).hexdigest()
        req = urllib.request.Request(
            args.lstr + "/webhook",
            data=body,
            headers={
                "Content-Type": "application/json",
                "X-GitHub-Event": event,
                "X-GitHub-Delivery": str(uuid.uuid4()),
                "X-Hub-Signature-256": "sha256=" + signature,
            },
        )
        try:
            with urllib.request.urlopen(req) as res:
                code, text = res.status, res.read().decode()
        except urllib.error.HTTPError as err:
            code, text = err.code, err.read().decode()
        self.reply(200, {"status": code, "body": text.strip()})

    def git(self, path, query):
        """Smart HTTP through `git http-backend`, as a CGI."""
        body = self.body() if self.command == "POST" else b""
        env = {
            "GIT_PROJECT_ROOT": args.git_root,
            "GIT_HTTP_EXPORT_ALL": "1",
            "PATH_INFO": path,
            "QUERY_STRING": query,
            "REQUEST_METHOD": self.command,
            "CONTENT_TYPE": self.headers.get("Content-Type", ""),
            "CONTENT_LENGTH": str(len(body)),
            "REMOTE_ADDR": "127.0.0.1",
        }
        out = subprocess.run(
            [args.git, "http-backend"], input=body, env=env, capture_output=True
        )
        head, _, data = out.stdout.partition(b"\r\n\r\n")
        code, headers = 200, {}
        for line in head.decode().split("\r\n"):
            name, _, value = line.partition(": ")
            if name.lower() == "status":
                code = int(value.split()[0])
            elif name:
                headers[name] = value
        self.send_response(code)
        for k, v in headers.items():
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


ThreadingHTTPServer(("127.0.0.1", args.port), Handler).serve_forever()
