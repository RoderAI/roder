"""Submit a release MSIX to the existing Roder Flash Store product."""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
import zipfile


STORE = "https://manage.devcenter.microsoft.com"
APP = "/v1.0/my/applications/9MTZKB7Z7CMJ"
IDENTITY = "Composal.RoderFlash"
PUBLISHER = "CN=0F9B7690-78E5-4419-B7FC-7A1074613E9D"
SERVERS = {"linux-aarch64", "linux-x86_64", "macos-aarch64", "macos-x86_64"}


class NoRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def request(operation, url, *, method="GET", headers=None, body=None):
    req = urllib.request.Request(url, data=body, headers=headers or {}, method=method)
    try:
        with urllib.request.build_opener(NoRedirects).open(req, timeout=120) as response:
            result = response.read()
            return json.loads(result) if result else {}
    except urllib.error.HTTPError as error:
        raise RuntimeError(f"{operation} failed (HTTP {error.code}). Check Partner Center.") from None
    except (OSError, ValueError):
        # The Azure upload URL is itself a credential. Never print the URL or raw response.
        raise RuntimeError(f"{operation} did not return a usable response.") from None


def access_token():
    tenant = os.environ["STORE_TENANT_ID"]
    client = os.environ["STORE_CLIENT_ID"]
    uuid_pattern = r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}"
    if not all(re.fullmatch(uuid_pattern, value) for value in (tenant, client)):
        raise ValueError("Configure STORE_TENANT_ID and STORE_CLIENT_ID in the Microsoft Store environment.")
    oidc_url = os.environ["ACTIONS_ID_TOKEN_REQUEST_URL"]
    query = urllib.parse.urlencode({"audience": "api://AzureADTokenExchange"})
    oidc = request(
        "GitHub workload identity",
        oidc_url + ("&" if "?" in oidc_url else "?") + query,
        headers={"Authorization": "Bearer " + os.environ["ACTIONS_ID_TOKEN_REQUEST_TOKEN"]},
    )
    token = request(
        "Microsoft Entra token exchange",
        f"https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token",
        method="POST",
        headers={"Content-Type": "application/x-www-form-urlencoded"},
        body=urllib.parse.urlencode({
            "client_id": client,
            "scope": f"{STORE}/.default",
            "grant_type": "client_credentials",
            "client_assertion_type": "urn:ietf:params:oauth:client-assertion-type:jwt-bearer",
            "client_assertion": oidc["value"],
        }).encode(),
    )
    return token["access_token"]


def package_version(value):
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){3}", value):
        raise ValueError("The Store returned an invalid package version.")
    return tuple(map(int, value.split(".")))


def inspect_package(path):
    with zipfile.ZipFile(path) as package:
        identity = ET.fromstring(package.read("AppxManifest.xml")).find("{*}Identity").attrib
        if (identity["Name"], identity["Publisher"], identity["ProcessorArchitecture"]) != (
            IDENTITY, PUBLISHER, "x64"
        ):
            raise ValueError("The package is not the Roder Flash x64 Store build.")
        prefix = "Resources/flash-servers/"
        servers = json.loads(package.read(prefix + "manifest.json"))
        if set(servers) != SERVERS:
            raise ValueError("Use the full Windows release MSIX with all four SSH servers.")
        for name, metadata in servers.items():
            with package.open(f"{prefix}{name}.gz") as compressed, gzip.GzipFile(fileobj=compressed) as server:
                if hashlib.file_digest(server, "sha256").hexdigest() != metadata["sha256"]:
                    raise ValueError(f"Invalid bundled SSH server: {name}.")
    return identity["Version"]


def upload(url, msix):
    target = urllib.parse.urlsplit(url)
    if target.scheme != "https" or not (target.hostname or "").endswith(".blob.core.windows.net"):
        raise ValueError("Partner Center did not return an Azure Blob Storage upload URL.")
    with tempfile.TemporaryFile() as archive:
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_STORED) as package:
            package.write(msix, msix.name)
        size = archive.tell()
        archive.seek(0)
        request("Store package upload", url, method="PUT", headers={
            "Content-Type": "application/zip",
            "Content-Length": str(size),
            "x-ms-blob-type": "BlockBlob",
            "x-ms-version": "2023-11-03",
        }, body=archive)


def submit(store, app, msix, version, publish_mode):
    published = app.get("lastPublishedApplicationSubmission") or {}
    published_id = str(published.get("id", "0"))
    if not published_id.isdecimal() or published_id == "0":
        raise ValueError("The initial Roder Flash release must be published before CI can submit updates.")
    pending_id = str((app.get("pendingApplicationSubmission") or {}).get("id") or "0")
    if pending_id != "0" and pending_id != published_id:
        raise ValueError("Partner Center already has a pending submission. Finish it before submitting another update.")
    previous = store("Read published submission", f"{APP}/submissions/{published_id}")
    old_packages = previous["applicationPackages"]
    if not any(item["architecture"].casefold() == "x64" for item in old_packages):
        raise ValueError("The published submission has no x64 package to update.")
    if any(package_version(version) <= package_version(item["version"]) for item in old_packages):
        raise ValueError(f"MSIX version {version} must be newer than the published package versions.")
    if (previous.get("pricing") or {}).get("priceId") != "Free":
        raise ValueError("The API did not return the expected Free price. Use Partner Center to verify pricing.")

    draft = store("Create update submission", f"{APP}/submissions", "POST")
    submission_id = str(draft["id"])
    if not submission_id.isdecimal():
        raise ValueError("Partner Center did not return a valid submission ID.")
    print(f"Created Store submission {submission_id} for MSIX {version}.", flush=True)
    upload_url = draft.pop("fileUploadUrl")
    draft["targetPublishMode"] = publish_mode
    for item in draft["applicationPackages"]:
        if item["architecture"].casefold() == "x64":
            item["fileStatus"] = "PendingDelete"
    draft["applicationPackages"].append({
        "fileName": msix.name,
        "fileStatus": "PendingUpload",
        "minimumDirectXVersion": "None",
        "minimumSystemRam": "None",
    })
    submission = f"{APP}/submissions/{submission_id}"
    updated = store("Update submission package", submission, "PUT", draft)
    if updated.get("targetPublishMode") != publish_mode:
        raise RuntimeError("Partner Center did not confirm the requested publishing mode.")
    upload(upload_url, msix)
    outcome = store("Submit update for certification", f"{submission}/commit", "POST")
    status = outcome.get("status")
    if status not in {"CommitStarted", "PreProcessing", "Certification", "PendingPublication"}:
        raise RuntimeError("Partner Center did not confirm certification intake. Check the submission in Partner Center.")
    print(f"Store submission {submission_id}: {status}. Publishing mode: {publish_mode}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("msix", type=Path, nargs="?", help="full Windows Flash release MSIX")
    parser.add_argument("--publish-after-certification", action="store_true",
                        help="publish automatically after Microsoft approves this update")
    args = parser.parse_args()
    if args.publish_after_certification and not args.msix:
        parser.error("--publish-after-certification requires a release MSIX")

    version = inspect_package(args.msix) if args.msix else None
    token = access_token()

    def store(operation, path, method="GET", payload=None):
        return request(operation, STORE + path, method=method, headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        }, body=json.dumps(payload).encode() if payload is not None else None)

    app = store("Read Roder Flash product", APP)
    if app["packageIdentityName"] != IDENTITY or app["publisherName"] != PUBLISHER:
        raise ValueError("The Partner Center product identity does not match Roder Flash.")
    if args.msix:
        submit(store, app, args.msix, version, "Immediate" if args.publish_after_certification else "Manual")
    else:
        print("Partner Center connection verified for Roder Flash.")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, ValueError, RuntimeError, OSError, zipfile.BadZipFile, ET.ParseError) as error:
        sys.exit(f"Microsoft Store: {error}")
