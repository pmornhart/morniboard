"""Packt die fertige .exe mit Update.bat, Deinstallieren.bat und Anleitungen zu MorniBoard.zip."""
import hashlib, shutil, sys, zipfile
from pathlib import Path
W = Path(__file__).resolve().parent.parent
A = W / "ausgabe"; A.mkdir(exist_ok=True)
exe = A / "MorniBoard.exe"
if Path(sys.argv[1]).resolve() != exe: shutil.copy(sys.argv[1], exe)
(A / "MorniBoard.exe.sha256").write_text(hashlib.sha256(exe.read_bytes()).hexdigest() + "  MorniBoard.exe\n")
with zipfile.ZipFile(A / "MorniBoard.zip", "w", zipfile.ZIP_DEFLATED) as z:
    z.write(exe, "MorniBoard/MorniBoard.exe")
    for n in ("Update.bat", "Deinstallieren.bat", "ANLEITUNG.txt"):
        z.writestr(f"MorniBoard/{n}", (W / "paket" / n).read_text("utf-8").replace("\r\n", "\n").replace("\n", "\r\n").encode("utf-8-sig" if n.endswith("txt") else "ascii"))
    z.write(W / "docs" / "MorniBoard-Doku.docx", "MorniBoard/MorniBoard-Doku.docx")
    for f in sorted((W / "erweiterung").iterdir()): z.write(f, f"MorniBoard/Browser-Erweiterung/{f.name}")
print("fertig:", *(f"{f.name} {f.stat().st_size // 1024} KB" for f in sorted(A.iterdir())))
