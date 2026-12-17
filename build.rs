fn main() {
    println!("cargo:rerun-if-changed=assets/icons/0xterm.ico");
    println!("cargo:rerun-if-changed=packaging/windows/xterm.manifest.in");

    #[cfg(windows)]
    {
        let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
        let numeric = if version.matches('.').count() == 2 {
            format!("{version}.0")
        } else {
            version.clone()
        };
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let manifest = out.join("xterm.manifest");
        let template = std::fs::read_to_string("packaging/windows/xterm.manifest.in")
            .expect("read manifest template");
        std::fs::write(
            &manifest,
            template
                .replace("@VERSION@", &version)
                .replace("@VERSION_NUMERIC@", &numeric),
        )
        .expect("write manifest");

        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/0xterm.ico")
            .set_manifest_file(manifest.to_string_lossy().as_ref())
            .set_language(0x0409)
            .set("ProductName", "0xTerm")
            .set("FileDescription", "0xTerm Terminal Emulator")
            .set("CompanyName", "toxxxaka (AK)")
            .set("LegalCopyright", "Copyright (c) toxxxaka (AK)")
            .set("OriginalFilename", "0xTerm.exe")
            .set("InternalName", "0xTerm")
            .set("FileVersion", &numeric)
            .set("ProductVersion", &numeric);
        res.compile().expect("compile Windows resources");
    }
}
