#[cfg(not(feature = "spm"))]
fn main() {}
#[cfg(feature = "spm")]
fn main() {
    if std::env::var("TARGET").as_deref() != Ok("x86_64-pc-windows-msvc") {
        return;
    }
    println!("cargo:rerun-if-changed=spm.cpp");
    println!("cargo:rerun-if-changed=../../fastflow/ff");
    compile_scheduler();
    println!("cargo:rustc-link-lib=vcomp");
}

#[cfg(feature = "spm")]
fn compile_scheduler() {
    cc::Build::new()
        .cpp(true)
        .file("spm.cpp")
        .include("../../fastflow")
        .flag("/std:c++20")
        .flag("/Zc:__cplusplus")
        .flag("/EHsc")
        .flag("/openmp")
        .warnings(false)
        .compile("spm");
}
