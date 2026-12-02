//! Вбудовує піктограму й опис у exe; відкладає завантаження cuBLAS до першого розпізнавання.
#[path = "src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = out.join("app.ico");
    std::fs::write(&ico, icon::ico(&[16, 20, 24, 32, 40, 48, 64, 256], icon::ON)).unwrap();

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico.to_str().unwrap())
        .set("FileDescription", "Голосовий ввід (Whisper)")
        .set("ProductName", "Voice Input")
        .set("OriginalFilename", "voice-input.exe")
        .set("CompanyName", "Voice Input")
        .set("LegalCopyright", "© 2026 Voice Input developers. Third-party notices: THIRD-PARTY-NOTICES.txt")
        .set("LegalTrademarks", "Not affiliated with NVIDIA, Microsoft or OpenAI");
    res.compile().expect("rc.exe (Windows SDK) не знайдено");

    // важкі GPU-бібліотеки вантажаться лише при першому розпізнаванні, а не при старті програми
    let delay: &[&str] = if std::env::var("CARGO_FEATURE_CUDA").is_ok() {
        &["cublas64_13.dll"]
    } else if std::env::var("CARGO_FEATURE_VULKAN").is_ok() {
        &["vulkan-1.dll"]
    } else {
        &[]
    };
    for dll in delay {
        println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}");
    }
    if !delay.is_empty() {
        println!("cargo:rustc-link-lib=delayimp");
    }
}
