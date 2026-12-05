pub struct Converted {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn to_png(_bytes: &[u8]) -> Option<Converted> {
    None
}
