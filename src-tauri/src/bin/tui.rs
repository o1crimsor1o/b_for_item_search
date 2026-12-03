fn main() -> std::process::ExitCode {
    match b_for_item_search::tui::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("B for Brahmin Item Search: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
