"""Finalize a reviewed tag on the trusted release PC, outside GitHub Actions."""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import zipfile

REPO = "SpaceCorps/open-runner"
WIN = "x86_64-pc-windows-msvc"
MAC = "aarch64-apple-darwin"


def run(*args):
    subprocess.run(args, check=True)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify_windows(binary):
    # Windows PowerShell may inherit incompatible PowerShell 7 modules.
    os.environ["OPEN_RUNNER_SIGNED_EXE"] = str(binary)
    run("powershell.exe", "-NoProfile", "-Command",
        "$ErrorActionPreference='Stop'; $env:PSModulePath=$PSHOME+'\\Modules'; "
        "$s=Get-AuthenticodeSignature -LiteralPath $env:OPEN_RUNNER_SIGNED_EXE; "
        "if ($s.Status -ne 'Valid' -or !$s.TimeStamperCertificate -or "
        "$s.SignerCertificate.GetNameInfo('SimpleName',$false) -ne 'SpaceCorps Technology AB') {exit 1}")


def build_and_sign_mac(source, binary, host, tag):
    require(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.@-]*", host), "Use an SSH host alias")
    remote = output("ssh", host, "mktemp -d /tmp/open-runner-sign.XXXXXXXX")
    require(re.fullmatch(r"/tmp/open-runner-sign\.[a-zA-Z0-9]+", remote), "Unexpected temp path")
    try:
        run("scp", source, "scripts/sign-macos.sh", f"{host}:{remote}/")
        run("ssh", host, f"bash {remote}/sign-macos.sh {digest(source)} {tag}")
        signed = output("ssh", host, f"cat {remote}/signed.sha256")
        run("scp", f"{host}:{remote}/open-runner", binary)
        require(digest(binary) == signed, "Signed Mac binary changed in transit")
    finally:
        run("ssh", host, f"rm -rf -- {remote}")


def publish(tag, run_id, folder):
    require(re.fullmatch(r"v\d+\.\d+\.\d+", tag) and run_id.isdigit(), "Invalid tag or run ID")
    sha = output("git", "rev-parse", "HEAD")
    require(output("git", "rev-parse", tag + "^{commit}") == sha, "Check out the reviewed tag")
    require(not output("git", "status", "--porcelain"), "Use a clean checkout")
    run("git", "merge-base", "--is-ancestor", sha, "origin/main")
    state = output("gh", "api", f"repos/{REPO}/actions/runs/{run_id}", "--jq",
                   '[.path,.event,.head_sha,.conclusion] | join(" ")')
    require(state == f".github/workflows/release.yml push {sha} success", "Wrong or unfinished release run")
    signer = os.environ["WINDOWS_SIGN_SCRIPT"]
    bash = os.environ.get("GIT_BASH", "bash")
    mac = os.environ["MAC_SIGN_HOST"]
    run(bash, signer, "--check")
    run("gh", "run", "download", run_id, "-R", REPO, "--pattern", "package-*", "--dir", folder)
    packages = {}
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", WIN, MAC]:
        name = f"open-runner-{tag}-{target}"
        archive = folder / ("package-" + target) / (name + (".zip" if target == WIN else ".tar.gz"))
        source = archive.with_name("mac-source.tar.gz") if target == MAC else archive
        run("gh", "attestation", "verify", source, "-R", REPO, "--deny-self-hosted-runners",
            "--signer-workflow", REPO + "/.github/workflows/release.yml",
            "--source-ref", "refs/tags/" + tag, "--source-digest", sha)
        packages[target] = (name, source, archive)
    assets = []
    for target, (name, source, archive) in packages.items():
        assets.append(archive)
        if target not in (WIN, MAC):
            continue
        binary = folder / ("open-runner.exe" if target == WIN else "open-runner")
        member = name + "/" + binary.name
        docs = ["README.md", "LICENSE", "THIRD-PARTY-NOTICES.txt"]
        if target == WIN:
            with zipfile.ZipFile(archive) as z:
                binary.write_bytes(z.read(member))
            run(bash, signer, binary.as_posix())
            run(bash, signer, "--verify-only", binary.as_posix())
            verify_windows(binary)
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
                z.write(binary, member)
                for doc in docs:
                    z.write(doc, name + "/" + doc)
        else:
            build_and_sign_mac(source, binary, mac, tag)
            with tarfile.open(archive, "w:gz") as t:
                info = t.gettarinfo(str(binary), arcname=member)
                info.mode = 0o755
                with binary.open("rb") as f:
                    t.addfile(info, f)
                for doc in docs:
                    t.add(doc, arcname=name + "/" + doc)
    sums = folder / "SHA256SUMS"
    sums.write_text("".join(f"{digest(a)}  {a.name}\n" for a in assets), encoding="ascii", newline="\n")
    remote = output("gh", "api", f"repos/{REPO}/commits/{tag}", "--jq", ".sha")
    require(remote == sha, "The remote tag changed")
    notes = Path("docs/releases") / f"{tag}.md"
    highlights = notes.read_text(encoding="utf-8").strip() + "\n\n" if notes.is_file() else ""
    run("gh", "release", "create", tag, "-R", REPO, "--verify-tag", "--generate-notes",
        "--title", f"Open Runner {tag}", "--notes",
        highlights + f"[Setup and first job](https://github.com/{REPO}/blob/{tag}/README.md#setting-up)\n\n"
        "Windows includes timestamped Authenticode signing. The macOS executable is Developer ID signed "
        "and notarized. Linux archives have GitHub build provenance. Verify downloads against SHA256SUMS.",
        *assets, sums)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="open-runner-release-") as tmp:
        publish(sys.argv[1], sys.argv[2], Path(tmp))
