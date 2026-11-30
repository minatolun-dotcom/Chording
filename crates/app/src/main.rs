#[cfg(not(target_os = "android"))]
fn main() {
    chordai_app::run();
}

#[cfg(target_os = "android")]
fn main() {}
