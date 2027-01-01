# Exact Linux atomic no-replace primitive; no copy or userspace fallback.
atomic_upload() {
    python3 - "$@" <<'PYTHON'
import ctypes
import errno
import os
import sys
import tempfile

try:
    rename = ctypes.CDLL(None, use_errno=True).renameat2
except AttributeError:
    sys.exit("open-runner: atomic no-replace source publication is unavailable")
rename.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int,
                   ctypes.c_char_p, ctypes.c_uint]
rename.restype = ctypes.c_int

def move(source, target):
    if rename(-100, os.fsencode(source), -100, os.fsencode(target), 1) != 0:
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code))

try:
    if sys.argv[1] == "move":
        move(sys.argv[2], sys.argv[3])
    elif sys.argv[1] == "check":
        root = sys.argv[2]
        # Two private empty probe directories on the exact source/destination
        # filesystems, hidden from all legacy job listings/clean glob patterns.
        with tempfile.TemporaryDirectory(prefix=".rename-probe-", dir=os.path.join(root, "uploads")) as src:
            with tempfile.TemporaryDirectory(prefix=".rename-probe-", dir=os.path.join(root, "jobs")) as dst:
                try:
                    move(src, dst)
                except OSError as exc:
                    if exc.errno != errno.EEXIST:
                        raise
                else:
                    sys.exit("open-runner: atomic rename unexpectedly replaced probe")
                child = os.path.join(dst, "moved")
                move(src, child)
                os.rmdir(child)
    else:
        sys.exit("open-runner: invalid atomic upload action")
except OSError as exc:
    sys.exit("open-runner: atomic source publication refused: " + exc.strerror)
PYTHON
}
