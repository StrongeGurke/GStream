//! Embeds icon and version information into the Windows executable, and the cats if they are there.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    pets();
    android_version();
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico")
            .set("ProductName", "GStream")
            .set("FileDescription", "GStream");
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no icon embedded: {e}");
        }
    }
}

/// Android has versions of its own, in the file that Gradle and F-Droid read too.
fn android_version() {
    let path = "../../android/version.properties";
    println!("cargo:rerun-if-changed={path}");
    let file = std::fs::read_to_string(path).expect("android/version.properties");
    let name = (file.lines())
        .find_map(|l| l.strip_prefix("versionName="))
        .expect("versionName in android/version.properties");
    println!("cargo:rustc-env=GSTREAM_ANDROID_VERSION={}", name.trim());
}

/// The cats' licence keeps their pictures out of the repository, see docs/PETS.md. A build without
/// them works and says so. Android builds never have them.
fn pets() {
    // The folder, as a file that doesn't exist would make every build run this again.
    println!("cargo:rerun-if-changed=../../assets/pets");
    let pack = Path::new("../../assets/pets/cats.gspet");
    // An APK is passed on as it is, which that licence doesn't allow, even if the file is there.
    let android = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "android");
    let code = match pack.canonicalize() {
        _ if android => "None".to_owned(),
        Ok(p) => {
            println!("cargo:rerun-if-changed=../../assets/pets/cats.gspet");
            format!("Some(include_bytes!({:?}))", p.display().to_string())
        }
        Err(_) => {
            println!("cargo:warning=assets/pets/cats.gspet is missing, building without the cats");
            "None".to_owned()
        }
    };
    let out = std::env::var("OUT_DIR").expect("set by cargo");
    let code =
        format!("/// The cats, if this build has them.\npub const CATS: Option<&[u8]> = {code};\n");
    std::fs::write(Path::new(&out).join("pets.rs"), code).expect("OUT_DIR is writable");
}
