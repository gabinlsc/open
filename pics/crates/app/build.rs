fn main() {
    // Sans la coque, il n'y a ni fenêtre ni ressources Windows à préparer.
    if ["CARGO_FEATURE_SHELL", "CARGO_FEATURE_BENCH"].iter().any(|f| std::env::var_os(f).is_some()) {
        tauri_build::build();
    }
}
