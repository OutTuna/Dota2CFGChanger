use crate::logic::avatar_data;
use eframe::egui::{self, TextureHandle, TextureOptions};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Avatars {
    textures: BTreeMap<String, TextureHandle>,
}

impl Avatars {
    pub fn get(&self, id: &str) -> Option<&TextureHandle> {
        let found = self.textures.get(id);
        if found.is_none() {
            avatar_data::avatar_data_request(id);
        }
        found
    }

    pub fn flush_pending(&mut self, ctx: &egui::Context) {
        for image in avatar_data::avatar_data_take_ready() {
            let size = [image.width as usize, image.height as usize];
            if size[0] == 0 || image.pixels.len() != size[0] * size[1] * 4 {
                continue;
            }
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image.pixels);
            let texture = ctx.load_texture(format!("avatar_{}", image.id), pixels, TextureOptions::LINEAR);
            self.textures.insert(image.id, texture);
        }
    }

    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    pub fn request_stop(&self) {
        avatar_data::avatar_data_request_stop();
    }

    pub fn shutdown(&mut self) {
        avatar_data::avatar_data_shutdown();
        self.textures.clear();
    }
}
