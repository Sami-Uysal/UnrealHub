use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=locales");
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let mut files: Vec<_> = fs::read_dir(Path::new(&root).join("locales"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    let entries: String = files
        .iter()
        .map(|path| {
            let code = path.file_stem().unwrap().to_str().unwrap();
            format!("({code:?}, include_str!({:?})),\n", path.to_str().unwrap())
        })
        .collect();
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("locales.rs"),
        format!("&[\n{entries}]"),
    )
    .unwrap();
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "UnrealHub")
            .set("FileDescription", "UnrealHub")
            .set("CompanyName", "Sami Uysal")
            .set(
                "LegalCopyright",
                "Copyright (c) 2024 Sami Uysal, MIT License",
            )
            .set("OriginalFilename", "UnrealHub.exe")
            .compile()
            .unwrap();
    }
}
