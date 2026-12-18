//! Standalone helper binary (used by tests and as a fallback sequence editor).
fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(gitout_core::helper::run_helper(&args).unwrap_or_else(|| {
        eprintln!("usage: gitout-helper --sequence-editor <file>");
        2
    }));
}
