//! Terminal UI entry point.

/// Runs the TUI and maps a startup or runtime error to a failing exit status.
fn main() -> std::process::ExitCode {
    match b_for_item_search::tui::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("B for Brahmin Item Search: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
