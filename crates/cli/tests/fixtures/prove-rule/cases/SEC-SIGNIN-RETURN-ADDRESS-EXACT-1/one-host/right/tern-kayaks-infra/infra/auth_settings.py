"""Brings the sign-in settings of our two Supabase projects in line with this file.

    python -m infra.auth_settings preview            shows what would change
    python -m infra.auth_settings live --apply       changes it

`live` is the project behind ternkayaks.example, where guests book their courses. `preview` holds
invented guests and serves the pages that Vercel builds for each pull request.
"""

import argparse
import sys
from dataclasses import dataclass, field
from typing import Any

import httpx
from pydantic import SecretStr
from pydantic_settings import BaseSettings

API = "https://api.supabase.com/v1"


class Secrets(BaseSettings):
    supabase_access_token: SecretStr
    smtp_password: SecretStr
    google_client_secret: SecretStr


@dataclass(frozen=True)
class Project:
    ref: str
    site_url: str
    return_addresses: list[str]
    sender_name: str
    google_client_id: str
    emails_an_hour: int = 60
    extra: dict[str, Any] = field(default_factory=dict)


PROJECTS = {
    "live": Project(
        ref="qhvwzkrmtdnbxeyopals",
        site_url="https://www.ternkayaks.example",
        return_addresses=[
            "https://www.ternkayaks.example/auth/callback",
            "https://book.ternkayaks.example/auth/callback",
            "https://book.ternkayaks.example/auth/new-password",
            "example.ternkayaks.guide://login-callback/",
        ],
        sender_name="Tern Kayaks",
        google_client_id="604218837715-live.apps.googleusercontent.com",
        emails_an_hour=300,
    ),
    "preview": Project(
        ref="jdyfgcupwoqzrtnmkhbe",
        site_url="https://tern-kayaks-preview.vercel.app",
        return_addresses=[
            "http://localhost:3000/**",
            "https://*-tern-kayaks.vercel.app/**",
        ],
        sender_name="Tern Kayaks (preview)",
        google_client_id="604218837715-preview.apps.googleusercontent.com",
        extra={"mailer_autoconfirm": True},
    ),
}

# Settings whose value Supabase doesn't show again; they are sent with every change.
HIDDEN = {"smtp_pass", "external_google_secret"}


def wanted_settings(project: Project, secrets: Secrets) -> dict[str, Any]:
    """The part of the project's sign-in settings that this file decides."""
    return {
        "site_url": project.site_url,
        "uri_allow_list": ",".join(project.return_addresses),
        "disable_signup": False,
        "external_email_enabled": True,
        "external_anonymous_users_enabled": False,
        "mailer_autoconfirm": False,
        "mailer_secure_email_change_enabled": True,
        "mailer_otp_exp": 3600,
        "password_min_length": 12,
        "jwt_exp": 3600,
        "refresh_token_rotation_enabled": True,
        "security_refresh_token_reuse_interval": 10,
        "external_google_enabled": True,
        "external_google_client_id": project.google_client_id,
        "external_google_secret": secrets.google_client_secret.get_secret_value(),
        "smtp_admin_email": "hello@ternkayaks.example",
        "smtp_host": "smtp.ternkayaks.example",
        "smtp_port": "587",
        "smtp_user": "supabase",
        "smtp_pass": secrets.smtp_password.get_secret_value(),
        "smtp_sender_name": project.sender_name,
        "rate_limit_email_sent": project.emails_an_hour,
        **project.extra,
    }


class SupabaseError(Exception):
    """The management API refused a request or gave no usable answer."""


class AuthSettings:
    def __init__(self, project: Project, token: SecretStr) -> None:
        self._path = f"/projects/{project.ref}/config/auth"
        self._http = httpx.Client(
            base_url=API,
            headers={"Authorization": f"Bearer {token.get_secret_value()}"},
            timeout=20,
        )

    def _send(self, method: str, body: dict[str, Any] | None = None) -> dict[str, Any]:
        try:
            answer = self._http.request(method, self._path, json=body)
        except httpx.HTTPError as error:
            raise SupabaseError(f"no answer: {type(error).__name__}") from error
        if answer.is_error:
            raise SupabaseError(f"{method} was answered with {answer.status_code}")
        return answer.json()

    def read(self) -> dict[str, Any]:
        return self._send("GET")

    def change(self, settings: dict[str, Any]) -> None:
        self._send("PATCH", settings)


def differences(current: dict[str, Any], wanted: dict[str, Any]) -> list[str]:
    lines = []
    for name, value in sorted(wanted.items()):
        if name in HIDDEN:
            continue
        now = current.get(name)
        if now != value:
            lines.append(f"  {name}\n    now:    {now!r}\n    wanted: {value!r}")
    return lines


def agrees(name: str) -> bool:
    answer = input(f"Change the sign-in settings of the {name} project? Type its name: ")
    return answer.strip() == name


def main() -> int:
    parser = argparse.ArgumentParser(description="Sign-in settings of our Supabase projects")
    parser.add_argument("project", choices=sorted(PROJECTS))
    parser.add_argument("--apply", action="store_true", help="change the settings, after a question")
    args = parser.parse_args()

    project = PROJECTS[args.project]
    secrets = Secrets()  # type: ignore[call-arg]
    remote = AuthSettings(project, secrets.supabase_access_token)
    wanted = wanted_settings(project, secrets)
    try:
        changes = differences(remote.read(), wanted)
        print("\n".join(changes) if changes else "Nothing differs.")
        if not args.apply:
            return 0
        if args.project == "live" and not agrees(args.project):
            print("Nothing was changed.")
            return 1
        remote.change(wanted)
        left = differences(remote.read(), wanted)
    except SupabaseError as error:
        print(f"Supabase: {error}", file=sys.stderr)
        return 1
    if left:
        print("These settings did not take:\n" + "\n".join(left), file=sys.stderr)
        return 1
    print(f"The {args.project} project is up to date.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
