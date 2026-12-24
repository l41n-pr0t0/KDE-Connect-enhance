//! On Windows, knit.exe carries the logo and its name: the Start menu, search and the task bar read
//! them from the program itself.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/knit.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/knit.ico")
            .set("ProductName", "Knit")
            .set("FileDescription", "Knit")
            .compile()
            .expect("the icon goes into knit.exe (needs windres, from MinGW)");
    }
}
