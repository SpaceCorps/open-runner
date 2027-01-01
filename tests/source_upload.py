"""Local-only fixture: actual GNU tar, flock, staging, rename, no SSH/docker."""
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import time
import unittest

REPO = Path(__file__).resolve().parents[1]
RECEIVE = (REPO / "remote/receive.sh").read_text()
STATUS = (REPO / "remote/uploads.sh").read_text()
ATOMIC = (REPO / "remote/atomic-upload.sh").read_text()


def payload(marker=True, symbolic=False, malformed=False):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w") as archive:
        files = [("meta", b"fixture"), ("work/file.txt", b"source")]
        if marker:
            files.append(("source-complete", b"wrong marker" if malformed else b"open-runner-source-v1\n"))
        for name, value in files:
            info = tarfile.TarInfo(name)
            if symbolic and name == "source-complete":
                info.type = tarfile.SYMTYPE
                info.linkname = "work/file.txt"
                archive.addfile(info)
            else:
                info.size = len(value)
                archive.addfile(info, io.BytesIO(value))
    return out.getvalue()


class Upload(unittest.TestCase):
    def setUp(self):
        self.home = tempfile.TemporaryDirectory()
        self.addCleanup(self.home.cleanup)
        self.root = Path(self.home.name)
        self.env = dict(os.environ, root=self.home.name)
        self.id = "20270101-120000-0123456789abcdef"

    def receiver(self):
        child = subprocess.Popen(
            ["sh", "-c", STATUS + "\n" + ATOMIC + "\n" + RECEIVE],
            env=dict(self.env, id=self.id), stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        self.addCleanup(self.finish_child, child)
        return child

    @staticmethod
    def finish_child(child):
        if not child.stdin.closed:
            child.stdin.close()
        if child.poll() is None:
            child.wait(timeout=10)

    def state(self):
        return subprocess.check_output(
            ["sh", "-c", STATUS + "\nupload_records"], env=self.env, text=True
        ).splitlines()

    def wait_receiving(self):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if self.state() == [f"upload {self.id} receiving"]:
                return
            time.sleep(.025)
        self.fail("receiver did not publish active lease")

    def clean(self):
        return subprocess.check_output(
            ["sh", "-c", STATUS + "\nclean_uploads"], env=self.env, text=True
        ).splitlines()

    def test_preflight_actual_no_replace(self):
        (self.root / "jobs").mkdir()
        (self.root / "uploads").mkdir()
        subprocess.run(["sh", "-c", ATOMIC + '\natomic_upload check "$root"'],
                       env=self.env, check=True, timeout=10)
        self.assertEqual(list((self.root / "jobs").iterdir()), [])
        self.assertEqual(list((self.root / "uploads").iterdir()), [])

    def test_inherited_lease_survives_receiver_shell_death(self):
        child = self.receiver()
        self.wait_receiving()
        deadline = time.monotonic() + 5
        extractor = None
        while time.monotonic() < deadline:
            scan = subprocess.run(
                ["ps", "-o", "pid=", "--ppid", str(child.pid)],
                text=True, capture_output=True, check=False,
            )
            self.assertIn(scan.returncode, (0, 1))
            descendants = scan.stdout.split()
            for pid in descendants:
                proc = Path("/proc") / pid
                try:
                    if (proc / "comm").read_text().strip() == "tar" and (proc / "fd/9").exists():
                        extractor = proc
                        break
                except FileNotFoundError:
                    continue
            if extractor:
                break
            time.sleep(.025)
        self.assertIsNotNone(extractor, "extractor must independently hold inherited lease")
        # Kill only our synthetic receiving shell, not tar or any real receiver.
        child.kill()
        child.wait(timeout=10)
        self.assertEqual(self.state(), [f"upload {self.id} receiving"])
        self.assertEqual(self.clean(), [])
        self.assertTrue((self.root / "uploads" / self.id).exists())
        child.stdin.close()  # extractor naturally sees EOF and releases the lock
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and self.state() != [f"upload {self.id} interrupted"]:
            time.sleep(.025)
        self.assertEqual(self.state(), [f"upload {self.id} interrupted"])
        self.assertEqual(self.clean(), [f"removed interrupted upload {self.id}"])
        self.assertFalse((self.root / "uploads" / self.id).exists())

    def test_clean_skips_unknown_legacy_and_completed(self):
        child = self.receiver()
        self.wait_receiving()
        other = self.root / "uploads" / "20270101-120001-0123456789abcdef"
        other.mkdir()  # no lease: do not infer liveness
        legacy = self.root / "uploads" / "20270101-120001-abcd"
        legacy.mkdir()
        foreign = self.root / "foreign"
        foreign.mkdir()
        alias = self.root / "uploads" / "20270101-120002-0123456789abcdef"
        alias.symlink_to(foreign, target_is_directory=True)
        self.assertEqual(self.clean(), [])
        child.communicate(payload(), timeout=10)
        self.assertEqual(child.returncode, 0)
        self.assertEqual(self.clean(), [])
        self.assertTrue(other.is_dir() and legacy.is_dir() and alias.is_symlink())
        self.assertTrue((self.root / "jobs" / self.id / "work/file.txt").is_file())

    def test_interruption_and_same_id(self):
        first = self.receiver()
        self.wait_receiving()
        self.assertFalse((self.root / "jobs" / self.id).exists())
        duplicate = self.receiver()
        duplicate.communicate(payload(), timeout=10)
        self.assertNotEqual(duplicate.returncode, 0)
        self.assertEqual(self.state(), [f"upload {self.id} receiving"])
        first.communicate(payload()[:600], timeout=10)
        self.assertNotEqual(first.returncode, 0)
        self.assertEqual(self.state(), [f"upload {self.id} interrupted"])
        self.assertFalse((self.root / "jobs" / self.id).exists())
        self.assertTrue((self.root / "uploads" / self.id).exists())
        retry = self.receiver()
        retry.communicate(payload(), timeout=10)
        self.assertNotEqual(retry.returncode, 0)

    def test_complete_tar_without_end_marker_is_not_a_job(self):
        child = self.receiver()
        child.communicate(payload(False), timeout=10)
        self.assertNotEqual(child.returncode, 0)
        self.assertEqual(self.state(), [f"upload {self.id} interrupted"])
        self.assertFalse((self.root / "jobs" / self.id).exists())

    def test_symlink_marker_rejected(self):
        child = self.receiver()
        child.communicate(payload(symbolic=True), timeout=10)
        self.assertNotEqual(child.returncode, 0)
        self.assertEqual(self.state(), [f"upload {self.id} interrupted"])

    def test_wrong_marker_rejected(self):
        child = self.receiver()
        child.communicate(payload(malformed=True), timeout=10)
        self.assertNotEqual(child.returncode, 0)
        self.assertEqual(self.state(), [f"upload {self.id} interrupted"])

    def test_atomic_publish(self):
        child = self.receiver()
        self.wait_receiving()
        self.assertFalse((self.root / "jobs" / self.id).exists())
        child.communicate(payload(), timeout=10)
        self.assertEqual(child.returncode, 0)
        job = self.root / "jobs" / self.id
        self.assertEqual((job / "work/file.txt").read_bytes(), b"source")
        self.assertTrue((job / "source-complete").is_file())
        self.assertFalse((self.root / "uploads" / self.id).exists())
        self.assertEqual(self.state(), [f"upload {self.id} received"])
        (job / "state").write_text("queued\n")
        self.assertEqual(self.state(), [])

    def test_legacy_destination_race_never_overwrites_or_nests(self):
        child = self.receiver()
        self.wait_receiving()
        legacy = self.root / "jobs" / self.id
        legacy.mkdir()
        (legacy / "meta").write_text("legacy-owned")
        child.communicate(payload(), timeout=10)
        self.assertNotEqual(child.returncode, 0)
        self.assertEqual(list(legacy.iterdir()), [legacy / "meta"])
        self.assertEqual((legacy / "meta").read_text(), "legacy-owned")
        self.assertTrue((self.root / "uploads" / self.id).is_dir())
        self.assertEqual(self.state(), [f"upload {self.id} interrupted"])


if __name__ == "__main__":
    unittest.main()
