//! The pictures of the page on screen: read away from the screen's thread,
//! only when they are about to be seen and only as big as they are shown.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Context, RenderImage};
use notes_core::assets;

#[derive(Default)]
struct Picture {
    size: Option<(f32, f32)>,
    shown: Option<Arc<RenderImage>>,
    /// The widest it was asked for, in device pixels.
    wanted: u32,
}

pub struct Pictures {
    pub root: PathBuf,
    all: HashMap<String, Picture>,
}

impl Pictures {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| {
            // Pictures leave the graphics memory with their page.
            for picture in this.all.drain().filter_map(|(_, p)| p.shown) {
                cx.drop_image(picture, None);
            }
        })
        .detach();
        Self { root, all: HashMap::new() }
    }

    /// How big the file says it is.
    pub fn size(&mut self, asset: &str) -> Option<(f32, f32)> {
        if let Some(known) = self.all.get(asset) {
            return known.size;
        }
        let size = assets::path(&self.root, asset).and_then(|p| assets::measure(&p)).map(|(w, h)| (w as f32, h as f32));
        self.all.insert(asset.into(), Picture { size, ..Default::default() });
        size
    }

    pub fn shown(&self, asset: &str) -> Option<Arc<RenderImage>> {
        self.all.get(asset)?.shown.clone()
    }

    pub fn want(&mut self, asset: &str, width: f32, cx: &mut Context<Self>) {
        let Some(picture) = self.all.get_mut(asset) else { return };
        let Some((full, _)) = picture.size else { return };
        let width = (width.ceil() as u32).clamp(1, 4096).min(full as u32);
        if picture.wanted >= width {
            return;
        }
        picture.wanted = width;
        let (Some(path), asset) = (assets::path(&self.root, asset), asset.to_owned()) else { return };
        let read = cx.background_executor().spawn(async move {
            let mut pixels = assets::read(&path, width)?;
            // The graphics card takes blue first.
            pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
        });
        cx.spawn(async move |this, cx| {
            let Some(new) = read.await else { return };
            // Nothing to do if the page was closed meanwhile.
            let _ = this.update(cx, |this, cx| {
                let Some(picture) = this.all.get_mut(&asset).filter(|p| p.wanted == width) else { return };
                if let Some(old) = picture.shown.replace(new) {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
