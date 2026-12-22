//! Gives `poc.exe` its icon.

use std::{env, io};

use winresource::WindowsResource;

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=asset/icon.ico");
    // The system that the program is for. `cfg` would give the one that compiles.
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        WindowsResource::new()
            .set_icon("asset/icon.ico")
            .compile()?;
    }
    Ok(())
}
