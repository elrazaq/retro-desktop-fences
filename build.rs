fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
    let res_obj = format!("{}/app_res.o", out_dir);

    let status = std::process::Command::new("windres")
        .args(["assets/app.rc", "-O", "coff", "-o", &res_obj])
        .status()
        .expect("Failed to run windres");
    assert!(status.success(), "windres failed");

    println!("cargo:rustc-link-arg={}", res_obj);
}
