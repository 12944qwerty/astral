pub struct Converted {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn to_png(_bytes: &[u8]) -> Option<Converted> {
    None
}

pub fn to_rgba(_bytes: &[u8], _side: u32) -> Option<Converted> {
    None
}
