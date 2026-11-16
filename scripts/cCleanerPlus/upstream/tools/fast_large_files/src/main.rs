fn main() {
    if let Err(error) = app_fast_ntfs::run_cli() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
