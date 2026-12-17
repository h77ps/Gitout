//! Standalone helper binary (used by tests and as a fallback sequence editor).
fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(oxigit_core::helper::run_helper(&args).unwrap_or_else(|| {
        eprintln!("usage: oxigit-helper --sequence-editor <file>");
        2
    }));
}
