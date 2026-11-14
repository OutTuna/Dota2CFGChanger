#[derive(Debug, Clone)]
pub struct AvatarPixels {
    pub id: String,
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn avatar_data_request(id: &str) {
    todo!("{id}")
}

pub fn avatar_data_take_ready() -> Vec<AvatarPixels> {
    todo!()
}

pub fn avatar_data_shutdown() {
    todo!()
}

pub fn avatar_data_request_stop() {
    todo!()
}
