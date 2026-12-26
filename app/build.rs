use std::{env, fs, path::Path, process::Command};

fn main() {
    for p in ["ui", "assets", "../erweiterung", "../repo.txt", "../ausgabe/com.morni.morniboard.streamDeckPlugin"] {
        println!("cargo:rerun-if-changed={p}");
    }
    if env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/symbol.ico").set("ProductName", "MorniBoard").set("FileDescription", "MorniBoard");
        r.compile().unwrap();
    }
    // Vom Linux-Rechner aus gebaut: Symbol mit llvm-rc einbetten.
    if cfg!(not(windows)) {
        let aus = env::var("OUT_DIR").unwrap();
        let (rc, res) = (Path::new(&aus).join("symbol.rc"), Path::new(&aus).join("symbol.res"));
        let ico = fs::canonicalize("assets/symbol.ico").unwrap();
        fs::write(&rc, format!("1 ICON \"{}\"\n", ico.display())).unwrap();
        let ok = Command::new("llvm-rc").arg("/FO").arg(&res).arg(&rc).status().is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bins={}", res.display());
        }
    }
}
