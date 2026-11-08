pub trait DriveRootsProvider: Send + Sync {
    fn available_roots(&self) -> Vec<String>;
}
