#[derive(Clone, Debug)]
pub struct RenderedShareCard {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png: Vec<u8>,
}
