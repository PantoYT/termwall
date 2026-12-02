//! Name and version in the exes' properties (what Windows shows about them, and what a signing
//! service holds them against). Needs the Windows SDK's rc.exe, so only with the MSVC toolchain,
//! which the releases are built with; a GNU build goes without.

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let target = |k: &str| std::env::var(k).unwrap_or_default();
        if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
            let mut res = winresource::WindowsResource::new(); // the rest comes from Cargo.toml
            res.set("ProductName", "termwall");
            res.set("FileDescription", "termwall");
            res.set("CompanyName", "PantoYT");
            res.set("LegalCopyright", "Copyright PantoYT, MIT License");
            res.compile().expect("the version resource (rc.exe comes with the Windows SDK)");
        }
    }
}
