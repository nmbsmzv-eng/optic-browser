use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/zapret_bundle.zip");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dest = out_dir.join("embedded_zapret.zip");
    let src = PathBuf::from("assets/zapret_bundle.zip");

    if src.exists() {
        let _ = fs::copy(&src, &dest);
    } else {
        // Пустой маркер при сборке из чистого git-репозитория без бинарных архивов
        let _ = fs::write(&dest, &[]);
    }
}
