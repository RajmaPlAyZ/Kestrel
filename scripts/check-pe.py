"""Verify release architecture, static CRT linkage, and embedded-runtime identity."""
from pathlib import Path
import hashlib
import sys

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "herdr" / "scripts"))
from package_windows_conpty import pe_machine, validate_static_msvc_runtime

application = root / "target/release/kestrel-native.exe"
runtime = root / "herdr/target/x86_64-pc-windows-msvc/release/herdr.exe"
staged = max((root / "target/release/build").glob("kestrel-native-*/out/herdr-runtime.bin"), key=lambda path: path.stat().st_mtime_ns)
for path in (application, runtime, staged):
    data = path.read_bytes()
    if pe_machine(data) != 0x8664:
        raise SystemExit(f"Expected Windows x64 PE image: {path}")
    validate_static_msvc_runtime(data, str(path))
    print(f"SHA256 {hashlib.sha256(data).hexdigest()} {path.relative_to(root)}")
if hashlib.sha256(staged.read_bytes()).digest() != hashlib.sha256(runtime.read_bytes()).digest():
    raise SystemExit("Embedded runtime differs from the source-built release runtime")
